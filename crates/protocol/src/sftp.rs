//! Transporte SFTP (SSH File Transfer Protocol) via `russh` + `russh-sftp`.

use std::io::SeekFrom;
use std::path::Path;
use std::sync::Arc;

use filersk_domain::{Entry, EntryKind, RemotePath};
use russh::Disconnect;
use russh::client::{self, Handle};
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::{FileAttributes, OpenFlags};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use crate::client::{COMMAND_TIMEOUT, CONNECT_TIMEOUT, SessionConfig, TRANSFER_BUFFER};
use crate::error::{ErrorClass, ProtocolError, Result};

struct SftpHandler;

impl client::Handler for SftpHandler {
    type Error = russh::Error;

    fn check_server_key(
        &mut self,
        _server_public_key: &russh::keys::PublicKeyOrCertificate,
    ) -> impl std::future::Future<Output = std::result::Result<bool, Self::Error>> {
        std::future::ready(Ok(true))
    }
}

/// Sessão SFTP autenticada sobre um canal SSH.
pub struct SftpTransport {
    session: Handle<SftpHandler>,
    sftp: SftpSession,
}

impl SftpTransport {
    /// Abre conexão TCP/SSH, autentica com usuário e senha e inicia o subsistema SFTP.
    pub async fn connect(config: &SessionConfig) -> Result<Self> {
        let ssh_config = Arc::new(client::Config::default());
        let addr = (config.host.as_str(), config.port);
        let mut session = tokio::time::timeout(
            CONNECT_TIMEOUT,
            client::connect(ssh_config, addr, SftpHandler),
        )
        .await
        .map_err(|_| timeout_err("tempo esgotado ao conectar via SSH"))?
        .map_err(map_ssh_err)?;

        let auth = tokio::time::timeout(
            CONNECT_TIMEOUT,
            session.authenticate_password(config.username.as_str(), config.password.as_str()),
        )
        .await
        .map_err(|_| timeout_err("tempo esgotado na autenticação SSH"))?
        .map_err(map_ssh_err)?;

        if !auth.success() {
            return Err(ProtocolError::Server {
                code: 530,
                message: "autenticação SFTP recusada".to_owned(),
            });
        }

        let channel = tokio::time::timeout(COMMAND_TIMEOUT, session.channel_open_session())
            .await
            .map_err(|_| timeout_err("tempo esgotado ao abrir canal SSH"))?
            .map_err(map_ssh_err)?;

        tokio::time::timeout(COMMAND_TIMEOUT, channel.request_subsystem(true, "sftp"))
            .await
            .map_err(|_| timeout_err("tempo esgotado ao solicitar subsistema SFTP"))?
            .map_err(map_ssh_err)?;

        let sftp = tokio::time::timeout(COMMAND_TIMEOUT, SftpSession::new(channel.into_stream()))
            .await
            .map_err(|_| timeout_err("tempo esgotado ao iniciar sessão SFTP"))?
            .map_err(map_sftp_err)?;

        Ok(Self { session, sftp })
    }

    /// Lista os itens do diretório `path`.
    pub async fn list(&self, path: &RemotePath) -> Result<Vec<Entry>> {
        let entries = tokio::time::timeout(COMMAND_TIMEOUT, self.sftp.read_dir(path.as_str()))
            .await
            .map_err(|_| timeout_err("tempo esgotado ao listar diretório SFTP"))?
            .map_err(map_sftp_err)?;

        let mut out = Vec::new();
        for item in entries {
            let name = item.file_name();
            if name == "." || name == ".." {
                continue;
            }
            let Ok(entry_path) = path.join(&name) else {
                continue;
            };
            let meta = item.metadata();
            let kind = if meta.is_dir() {
                EntryKind::Directory
            } else if meta.is_symlink() {
                EntryKind::Symlink
            } else {
                EntryKind::File
            };
            let size = meta.size.unwrap_or(0);
            let modified = meta.mtime.map(i64::from);
            let mut entry = Entry::new(Arc::from(name), entry_path, kind, size, modified);
            entry.permissions = meta.permissions.map(|p| p & 0o7777);
            out.push(entry);
        }
        Ok(out)
    }

    /// Verifica se `path` existe e é um diretório navegável.
    pub async fn check_dir(&self, path: &RemotePath) -> Result<()> {
        let meta = tokio::time::timeout(COMMAND_TIMEOUT, self.sftp.metadata(path.as_str()))
            .await
            .map_err(|_| timeout_err("tempo esgotado ao verificar diretório SFTP"))?
            .map_err(map_sftp_err)?;
        if !meta.is_dir() {
            return Err(ProtocolError::Server {
                code: 550,
                message: format!("não é um diretório: {path}"),
            });
        }
        Ok(())
    }

    pub async fn size(&self, path: &RemotePath) -> Result<u64> {
        let meta = tokio::time::timeout(COMMAND_TIMEOUT, self.sftp.metadata(path.as_str()))
            .await
            .map_err(|_| timeout_err("tempo esgotado ao consultar tamanho SFTP"))?
            .map_err(map_sftp_err)?;
        Ok(meta.size.unwrap_or(0))
    }

    pub async fn create_dir(&self, path: &RemotePath) -> Result<()> {
        tokio::time::timeout(COMMAND_TIMEOUT, self.sftp.create_dir(path.as_str()))
            .await
            .map_err(|_| timeout_err("tempo esgotado ao criar diretório SFTP"))?
            .map_err(map_sftp_err)
    }

    pub async fn remove_dir(&self, path: &RemotePath) -> Result<()> {
        tokio::time::timeout(COMMAND_TIMEOUT, self.sftp.remove_dir(path.as_str()))
            .await
            .map_err(|_| timeout_err("tempo esgotado ao remover diretório SFTP"))?
            .map_err(map_sftp_err)
    }

    pub async fn remove_file(&self, path: &RemotePath) -> Result<()> {
        tokio::time::timeout(COMMAND_TIMEOUT, self.sftp.remove_file(path.as_str()))
            .await
            .map_err(|_| timeout_err("tempo esgotado ao remover arquivo SFTP"))?
            .map_err(map_sftp_err)
    }

    pub async fn rename(&self, from: &RemotePath, to: &RemotePath) -> Result<()> {
        tokio::time::timeout(
            COMMAND_TIMEOUT,
            self.sftp.rename(from.as_str(), to.as_str()),
        )
        .await
        .map_err(|_| timeout_err("tempo esgotado ao renomear via SFTP"))?
        .map_err(map_sftp_err)
    }

    pub async fn create_empty_file(&self, path: &RemotePath) -> Result<()> {
        let mut file = tokio::time::timeout(COMMAND_TIMEOUT, self.sftp.create(path.as_str()))
            .await
            .map_err(|_| timeout_err("tempo esgotado ao criar arquivo SFTP"))?
            .map_err(map_sftp_err)?;
        file.shutdown().await.map_err(|source| ProtocolError::Io {
            source,
            class: ErrorClass::Transient,
        })?;
        Ok(())
    }

    pub async fn chmod(&self, path: &RemotePath, mode: u32) -> Result<()> {
        let attrs = FileAttributes {
            permissions: Some(mode),
            ..Default::default()
        };
        tokio::time::timeout(
            COMMAND_TIMEOUT,
            self.sftp.set_metadata(path.as_str(), attrs),
        )
        .await
        .map_err(|_| timeout_err("tempo esgotado ao alterar permissões SFTP"))?
        .map_err(map_sftp_err)
    }

    pub async fn keepalive(&self) -> Result<()> {
        tokio::time::timeout(COMMAND_TIMEOUT, self.sftp.canonicalize("."))
            .await
            .map_err(|_| timeout_err("tempo esgotado no keepalive SFTP"))?
            .map_err(map_sftp_err)?;
        Ok(())
    }

    pub async fn download(
        &self,
        remote: &RemotePath,
        local: &Path,
        offset: u64,
        cancel: &CancellationToken,
        mut progress: impl FnMut(u64),
    ) -> Result<u64> {
        let mut local_file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(offset == 0)
            .open(local)
            .await
            .map_err(|source| ProtocolError::LocalIo { source })?;
        if offset > 0 {
            local_file
                .seek(SeekFrom::Start(offset))
                .await
                .map_err(|source| ProtocolError::LocalIo { source })?;
        }

        let mut remote_file =
            tokio::time::timeout(COMMAND_TIMEOUT, self.sftp.open(remote.as_str()))
                .await
                .map_err(|_| timeout_err("tempo esgotado ao abrir arquivo remoto SFTP"))?
                .map_err(map_sftp_err)?;
        if offset > 0 {
            remote_file
                .seek(SeekFrom::Start(offset))
                .await
                .map_err(|source| ProtocolError::Io {
                    source,
                    class: ErrorClass::Transient,
                })?;
        }

        let mut buffer = vec![0_u8; TRANSFER_BUFFER];
        let mut transferred = offset;
        loop {
            if cancel.is_cancelled() {
                return Err(ProtocolError::Cancelled);
            }
            let read = tokio::select! {
                () = cancel.cancelled() => return Err(ProtocolError::Cancelled),
                res = remote_file.read(&mut buffer) => {
                    res.map_err(|source| ProtocolError::Io {
                        source,
                        class: ErrorClass::Transient,
                    })?
                }
            };
            if read == 0 {
                break;
            }
            let chunk = buffer.get(..read).ok_or(ProtocolError::Cancelled)?;
            local_file
                .write_all(chunk)
                .await
                .map_err(|source| ProtocolError::LocalIo { source })?;
            transferred = transferred.saturating_add(read as u64);
            progress(transferred);
        }

        local_file
            .flush()
            .await
            .map_err(|source| ProtocolError::LocalIo { source })?;
        Ok(transferred)
    }

    pub async fn upload(
        &self,
        local: &Path,
        remote: &RemotePath,
        offset: u64,
        cancel: &CancellationToken,
        mut progress: impl FnMut(u64),
    ) -> Result<u64> {
        let mut local_file = tokio::fs::File::open(local)
            .await
            .map_err(|source| ProtocolError::LocalIo { source })?;
        if offset > 0 {
            local_file
                .seek(SeekFrom::Start(offset))
                .await
                .map_err(|source| ProtocolError::LocalIo { source })?;
        }

        let flags = if offset > 0 {
            OpenFlags::CREATE | OpenFlags::WRITE
        } else {
            OpenFlags::CREATE | OpenFlags::WRITE | OpenFlags::TRUNCATE
        };
        let mut remote_file = tokio::time::timeout(
            COMMAND_TIMEOUT,
            self.sftp.open_with_flags(remote.as_str(), flags),
        )
        .await
        .map_err(|_| timeout_err("tempo esgotado ao abrir arquivo remoto para envio SFTP"))?
        .map_err(map_sftp_err)?;
        if offset > 0 {
            remote_file
                .seek(SeekFrom::Start(offset))
                .await
                .map_err(|source| ProtocolError::Io {
                    source,
                    class: ErrorClass::Transient,
                })?;
        }

        let mut buffer = vec![0_u8; TRANSFER_BUFFER];
        let mut transferred = offset;
        loop {
            if cancel.is_cancelled() {
                return Err(ProtocolError::Cancelled);
            }
            let read = local_file
                .read(&mut buffer)
                .await
                .map_err(|source| ProtocolError::LocalIo { source })?;
            if read == 0 {
                break;
            }
            let chunk = buffer.get(..read).ok_or(ProtocolError::Cancelled)?;
            tokio::select! {
                () = cancel.cancelled() => return Err(ProtocolError::Cancelled),
                res = remote_file.write_all(chunk) => {
                    res.map_err(|source| ProtocolError::Io {
                        source,
                        class: ErrorClass::Transient,
                    })?;
                }
            }
            transferred = transferred.saturating_add(read as u64);
            progress(transferred);
        }

        remote_file
            .shutdown()
            .await
            .map_err(|source| ProtocolError::Io {
                source,
                class: ErrorClass::Transient,
            })?;
        Ok(transferred)
    }

    pub async fn quit(self) {
        let _ = self.sftp.close().await;
        let _ = self
            .session
            .disconnect(Disconnect::ByApplication, "", "")
            .await;
    }
}

fn timeout_err(msg: &'static str) -> ProtocolError {
    ProtocolError::Io {
        source: std::io::Error::new(std::io::ErrorKind::TimedOut, msg),
        class: ErrorClass::Transient,
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "usado diretamente como função em .map_err(map_ssh_err)"
)]
fn map_ssh_err(error: russh::Error) -> ProtocolError {
    ProtocolError::Io {
        source: std::io::Error::other(error.to_string()),
        class: ErrorClass::Transient,
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "usado diretamente como função em .map_err(map_sftp_err)"
)]
fn map_sftp_err(error: russh_sftp::client::error::Error) -> ProtocolError {
    ProtocolError::Unexpected(error.to_string())
}
