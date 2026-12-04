//! Sessão FTP/FTPS: conexão, capacidades, listagem e transferência streaming.
//!
//! O transporte é parametrizado por `T` (com ou sem TLS). Cada operação é uma função
//! genérica, e o `enum Inner` apenas escolhe qual instanciar — assim não há duplicação de
//! lógica entre FTP e FTPS.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use filersk_domain::{Entry, Protocol, RemotePath, TlsMode};
use suppaftp::Mode;
use suppaftp::tokio::{AsyncFtpStream, AsyncRustlsFtpStream, ImplAsyncFtpStream, TokioTlsStream};
use suppaftp::types::FileType;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;
use tracing::{debug, instrument, warn};

use crate::error::{ErrorClass, ProtocolError, Result};
use crate::listing;
use crate::sftp::SftpTransport;

/// Tamanho do buffer de transferência: grande o bastante para saturar o link, pequeno o
/// bastante para não inflar a memória de vários workers.
pub const TRANSFER_BUFFER: usize = 256 * 1024;

/// Timeout de resposta de comando.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
/// Timeout de conexão TCP + login.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Dados necessários para abrir uma sessão.
#[derive(Clone)]
pub struct SessionConfig {
    pub host: String,
    pub port: u16,
    pub protocol: Protocol,
    pub username: String,
    pub password: String,
    pub tls_mode: TlsMode,
    /// Usa EPSV antes de PASV; IPv6 exige EPSV.
    pub use_epsv: bool,
}

impl SessionConfig {
    /// Configuração padrão para um host, com credenciais anônimas.
    #[must_use]
    pub fn new(host: impl Into<String>, protocol: Protocol) -> Self {
        let host = host.into();
        Self {
            port: protocol.default_port(),
            protocol,
            host,
            username: "anonymous".to_owned(),
            password: String::new(),
            tls_mode: TlsMode::Strict,
            use_epsv: true,
        }
    }
}

impl std::fmt::Debug for SessionConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("protocol", &self.protocol)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("tls_mode", &self.tls_mode)
            .finish_non_exhaustive()
    }
}

/// Capacidades anunciadas pelo servidor via `FEAT`.
#[expect(
    clippy::struct_excessive_bools,
    reason = "cada campo é uma capacidade independente do protocolo"
)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Capabilities {
    pub mlsd: bool,
    pub epsv: bool,
    pub rest_stream: bool,
    pub utf8: bool,
    pub mfmt: bool,
    pub size: bool,
}

impl Capabilities {
    /// Interpreta o mapa devolvido por `FEAT`, normalizando as chaves.
    #[must_use]
    pub fn from_features(features: &HashMap<String, Option<String>>) -> Self {
        let has = |needle: &str| features.keys().any(|key| key.eq_ignore_ascii_case(needle));
        let rest_stream = features.iter().any(|(key, value)| {
            key.eq_ignore_ascii_case("REST")
                && value
                    .as_deref()
                    .is_some_and(|value| value.to_ascii_uppercase().contains("STREAM"))
        });
        Self {
            mlsd: has("MLST") || has("MLSD"),
            epsv: has("EPSV"),
            rest_stream,
            utf8: has("UTF8"),
            mfmt: has("MFMT"),
            size: has("SIZE"),
        }
    }
}

enum Inner {
    Plain(AsyncFtpStream),
    Tls(AsyncRustlsFtpStream),
    Sftp(Box<SftpTransport>),
}

/// Sessão autenticada e pronta para operar.
pub struct FtpSession {
    inner: Inner,
    config: SessionConfig,
    capabilities: Capabilities,
    cwd: RemotePath,
}

impl std::fmt::Debug for FtpSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FtpSession")
            .field("host", &self.config.host)
            .field("cwd", &self.cwd)
            .field("capabilities", &self.capabilities)
            .finish_non_exhaustive()
    }
}

impl FtpSession {
    /// Abre a conexão, negocia TLS, autentica e lê as capacidades.
    #[instrument(skip_all, fields(host = %config.host, port = config.port, protocol = %config.protocol))]
    pub async fn connect(config: SessionConfig) -> Result<Self> {
        let address = format!("{}:{}", config.host, config.port);

        let inner = match config.protocol {
            Protocol::FtpsImplicit => {
                let connector = Self::connector(&config)?;
                let mut stream = tokio::time::timeout(
                    CONNECT_TIMEOUT,
                    AsyncRustlsFtpStream::connect_secure_implicit(
                        address.as_str(),
                        connector,
                        &config.host,
                    ),
                )
                .await
                .map_err(|_| connect_timeout())??;
                stream
                    .login(config.username.as_str(), config.password.as_str())
                    .await?;
                Inner::Tls(stream)
            }
            Protocol::FtpsExplicit => {
                let connector = Self::connector(&config)?;
                let stream = tokio::time::timeout(
                    CONNECT_TIMEOUT,
                    AsyncRustlsFtpStream::connect(address.as_str()),
                )
                .await
                .map_err(|_| connect_timeout())??;
                let mut stream = stream.into_secure(connector, &config.host).await?;
                stream
                    .login(config.username.as_str(), config.password.as_str())
                    .await?;
                Inner::Tls(stream)
            }
            Protocol::Ftp => {
                let mut stream = tokio::time::timeout(
                    CONNECT_TIMEOUT,
                    AsyncFtpStream::connect(address.as_str()),
                )
                .await
                .map_err(|_| connect_timeout())??;
                stream
                    .login(config.username.as_str(), config.password.as_str())
                    .await?;
                Inner::Plain(stream)
            }
            Protocol::Sftp => {
                let transport = SftpTransport::connect(&config).await?;
                Inner::Sftp(Box::new(transport))
            }
        };

        let is_sftp = matches!(inner, Inner::Sftp(_));
        let mut session = Self {
            inner,
            config,
            capabilities: if is_sftp {
                Capabilities {
                    mlsd: true,
                    epsv: false,
                    rest_stream: true,
                    utf8: true,
                    mfmt: false,
                    size: true,
                }
            } else {
                Capabilities::default()
            },
            cwd: RemotePath::root(),
        };

        if !is_sftp && let Err(error) = session.apply_capabilities().await {
            warn!(%error, "falha ao negociar capacidades; seguindo com padrões");
        }

        Ok(session)
    }

    fn connector(config: &SessionConfig) -> Result<suppaftp::tokio::AsyncRustlsConnector> {
        use rustls_platform_verifier::BuilderVerifierExt;

        let client_config = if config.tls_mode == TlsMode::Insecure {
            warn!(host = %config.host, "TLS sem validação de certificado (modo inseguro)");
            rustls::ClientConfig::builder()
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(NoVerification))
                .with_no_client_auth()
        } else {
            rustls::ClientConfig::builder()
                .with_platform_verifier()
                .map_err(|error| ProtocolError::Tls(error.to_string()))?
                .with_no_client_auth()
        };

        let connector = tokio_rustls::TlsConnector::from(Arc::new(client_config));
        Ok(suppaftp::tokio::AsyncRustlsConnector::from(connector))
    }

    async fn apply_capabilities(&mut self) -> Result<()> {
        let features = self.feat().await?;
        self.capabilities = Capabilities::from_features(&features);
        debug!(?self.capabilities, "capacidades do servidor");

        if self.capabilities.utf8 {
            let _ = self.opts_utf8().await;
        }
        self.set_binary().await?;
        self.configure_data_mode();
        Ok(())
    }

    fn configure_data_mode(&mut self) {
        let mode = if self.config.use_epsv && self.capabilities.epsv {
            Mode::ExtendedPassive
        } else {
            Mode::Passive
        };
        match &mut self.inner {
            Inner::Plain(stream) => stream.set_mode(mode),
            Inner::Tls(stream) => stream.set_mode(mode),
            Inner::Sftp(_) => {}
        }
    }

    /// Executa `FEAT`.
    pub async fn feat(&mut self) -> Result<HashMap<String, Option<String>>> {
        match &mut self.inner {
            Inner::Plain(stream) => op_feat(stream).await,
            Inner::Tls(stream) => op_feat(stream).await,
            Inner::Sftp(_) => Ok(HashMap::new()),
        }
    }

    async fn opts_utf8(&mut self) -> Result<()> {
        match &mut self.inner {
            Inner::Plain(stream) => op_opts(stream).await,
            Inner::Tls(stream) => op_opts(stream).await,
            Inner::Sftp(_) => Ok(()),
        }
    }

    /// Define `TYPE I` (binário). Obrigatório antes de `SIZE` e de retomada.
    pub async fn set_binary(&mut self) -> Result<()> {
        match &mut self.inner {
            Inner::Plain(stream) => op_binary(stream).await,
            Inner::Tls(stream) => op_binary(stream).await,
            Inner::Sftp(_) => Ok(()),
        }
    }

    /// Capacidades negociadas.
    #[must_use]
    pub const fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    /// Diretório de trabalho atual no servidor.
    #[must_use]
    pub fn cwd(&self) -> &RemotePath {
        &self.cwd
    }

    /// Lista um diretório, preferindo `MLSD` e caindo para `LIST`.
    #[instrument(skip(self), fields(path = %path))]
    pub async fn list(&mut self, path: &RemotePath) -> Result<Vec<Entry>> {
        if let Inner::Sftp(transport) = &self.inner {
            return transport.list(path).await;
        }
        let path_text = path.as_str().to_owned();

        if self.capabilities.mlsd {
            let result = match &mut self.inner {
                Inner::Plain(stream) => op_mlsd(stream, &path_text).await,
                Inner::Tls(stream) => op_mlsd(stream, &path_text).await,
                Inner::Sftp(_) => unreachable!(),
            };
            match result {
                Ok(lines) => {
                    let entries = listing::parse_mlsd(&lines, path);
                    if !entries.is_empty() {
                        return Ok(entries);
                    }
                    debug!("MLSD vazio; tentando LIST");
                }
                Err(error) => warn!(%error, "MLSD falhou; usando LIST"),
            }
        }

        let lines = match &mut self.inner {
            Inner::Plain(stream) => op_list(stream, &path_text).await,
            Inner::Tls(stream) => op_list(stream, &path_text).await,
            Inner::Sftp(_) => unreachable!(),
        }?;
        Ok(listing::parse_list(&lines, path))
    }

    /// Troca o diretório de trabalho remoto.
    pub async fn change_dir(&mut self, path: &RemotePath) -> Result<()> {
        let path_text = path.as_str().to_owned();
        match &mut self.inner {
            Inner::Plain(stream) => op_cwd(stream, &path_text).await,
            Inner::Tls(stream) => op_cwd(stream, &path_text).await,
            Inner::Sftp(transport) => transport.check_dir(path).await,
        }?;
        self.cwd = path.clone();
        Ok(())
    }

    /// Tamanho remoto em bytes (`TYPE I` deve estar ativo).
    pub async fn size(&mut self, path: &RemotePath) -> Result<u64> {
        let path_text = path.as_str().to_owned();
        match &mut self.inner {
            Inner::Plain(stream) => op_size(stream, &path_text).await,
            Inner::Tls(stream) => op_size(stream, &path_text).await,
            Inner::Sftp(transport) => transport.size(path).await,
        }
    }

    /// Cria um diretório remoto.
    pub async fn create_dir(&mut self, path: &RemotePath) -> Result<()> {
        let path_text = path.as_str().to_owned();
        match &mut self.inner {
            Inner::Plain(stream) => op_mkdir(stream, &path_text).await,
            Inner::Tls(stream) => op_mkdir(stream, &path_text).await,
            Inner::Sftp(transport) => transport.create_dir(path).await,
        }
    }

    /// Remove um diretório vazio.
    pub async fn remove_dir(&mut self, path: &RemotePath) -> Result<()> {
        let path_text = path.as_str().to_owned();
        match &mut self.inner {
            Inner::Plain(stream) => op_rmdir(stream, &path_text).await,
            Inner::Tls(stream) => op_rmdir(stream, &path_text).await,
            Inner::Sftp(transport) => transport.remove_dir(path).await,
        }
    }

    /// Remove um arquivo.
    pub async fn remove_file(&mut self, path: &RemotePath) -> Result<()> {
        let path_text = path.as_str().to_owned();
        match &mut self.inner {
            Inner::Plain(stream) => op_rm(stream, &path_text).await,
            Inner::Tls(stream) => op_rm(stream, &path_text).await,
            Inner::Sftp(transport) => transport.remove_file(path).await,
        }
    }

    /// Renomeia (ou move) no servidor.
    pub async fn rename(&mut self, from: &RemotePath, to: &RemotePath) -> Result<()> {
        let from_text = from.as_str().to_owned();
        let to_text = to.as_str().to_owned();
        match &mut self.inner {
            Inner::Plain(stream) => op_rename(stream, &from_text, &to_text).await,
            Inner::Tls(stream) => op_rename(stream, &from_text, &to_text).await,
            Inner::Sftp(transport) => transport.rename(from, to).await,
        }
    }

    /// Cria um arquivo vazio remoto.
    pub async fn create_empty_file(&mut self, path: &RemotePath) -> Result<()> {
        let path_text = path.as_str().to_owned();
        match &mut self.inner {
            Inner::Plain(stream) => op_create_empty_file(stream, &path_text).await,
            Inner::Tls(stream) => op_create_empty_file(stream, &path_text).await,
            Inner::Sftp(transport) => transport.create_empty_file(path).await,
        }
    }

    /// Altera permissões Unix no servidor (`SITE CHMOD`).
    pub async fn chmod(&mut self, path: &RemotePath, mode: u32) -> Result<()> {
        if mode > 0o7777 {
            return Err(ProtocolError::Unexpected(format!(
                "modo octal inválido: {mode:o}"
            )));
        }
        let command = format!("CHMOD {mode:04o} {}", path.as_str());
        match &mut self.inner {
            Inner::Plain(stream) => op_site(stream, &command).await,
            Inner::Tls(stream) => op_site(stream, &command).await,
            Inner::Sftp(transport) => transport.chmod(path, mode).await,
        }
    }

    /// Envia `NOOP` para manter a sessão viva.
    pub async fn keepalive(&mut self) -> Result<()> {
        match &mut self.inner {
            Inner::Plain(stream) => op_noop(stream).await,
            Inner::Tls(stream) => op_noop(stream).await,
            Inner::Sftp(transport) => transport.keepalive().await,
        }
    }

    /// Baixa `remote` para `local`, retomando de `offset` quando informado.
    ///
    /// O arquivo é escrito em `local` (normalmente um `.part`) e o chamador renomeia ao final.
    #[instrument(skip(self, cancel, progress), fields(remote = %remote, offset))]
    pub async fn download(
        &mut self,
        remote: &RemotePath,
        local: &Path,
        offset: u64,
        cancel: &CancellationToken,
        progress: impl FnMut(u64),
    ) -> Result<u64> {
        let rest = self.capabilities.rest_stream;
        match &mut self.inner {
            Inner::Plain(stream) => {
                op_download(stream, remote, local, offset, rest, cancel, progress).await
            }
            Inner::Tls(stream) => {
                op_download(stream, remote, local, offset, rest, cancel, progress).await
            }
            Inner::Sftp(transport) => {
                transport
                    .download(remote, local, offset, cancel, progress)
                    .await
            }
        }
    }

    /// Envia `local` para `remote`, retomando de `offset` quando informado.
    #[instrument(skip(self, cancel, progress), fields(remote = %remote, offset))]
    pub async fn upload(
        &mut self,
        local: &Path,
        remote: &RemotePath,
        offset: u64,
        cancel: &CancellationToken,
        progress: impl FnMut(u64),
    ) -> Result<u64> {
        let rest = self.capabilities.rest_stream;
        match &mut self.inner {
            Inner::Plain(stream) => {
                op_upload(stream, local, remote, offset, rest, cancel, progress).await
            }
            Inner::Tls(stream) => {
                op_upload(stream, local, remote, offset, rest, cancel, progress).await
            }
            Inner::Sftp(transport) => {
                transport
                    .upload(local, remote, offset, cancel, progress)
                    .await
            }
        }
    }

    /// Encerra a sessão de forma educada.
    pub async fn quit(self) {
        match self.inner {
            Inner::Plain(stream) => op_quit(stream).await,
            Inner::Tls(stream) => op_quit(stream).await,
            Inner::Sftp(transport) => transport.quit().await,
        }
    }
}

async fn op_feat<T>(stream: &mut ImplAsyncFtpStream<T>) -> Result<HashMap<String, Option<String>>>
where
    T: TokioTlsStream + Send,
{
    let future = stream.feat();
    Ok(tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??)
}

async fn op_opts<T>(stream: &mut ImplAsyncFtpStream<T>) -> Result<()>
where
    T: TokioTlsStream + Send,
{
    let future = stream.opts("UTF8", Some("ON"));
    tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;
    Ok(())
}

async fn op_binary<T>(stream: &mut ImplAsyncFtpStream<T>) -> Result<()>
where
    T: TokioTlsStream + Send,
{
    let future = stream.transfer_type(FileType::Binary);
    tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;
    Ok(())
}

async fn op_mlsd<T>(stream: &mut ImplAsyncFtpStream<T>, path: &str) -> Result<Vec<String>>
where
    T: TokioTlsStream + Send,
{
    let future = stream.mlsd(Some(path));
    Ok(tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??)
}

async fn op_list<T>(stream: &mut ImplAsyncFtpStream<T>, path: &str) -> Result<Vec<String>>
where
    T: TokioTlsStream + Send,
{
    let future = stream.list(Some(path));
    Ok(tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??)
}

async fn op_cwd<T>(stream: &mut ImplAsyncFtpStream<T>, path: &str) -> Result<()>
where
    T: TokioTlsStream + Send,
{
    let future = stream.cwd(path);
    tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;
    Ok(())
}

async fn op_size<T>(stream: &mut ImplAsyncFtpStream<T>, path: &str) -> Result<u64>
where
    T: TokioTlsStream + Send,
{
    let future = stream.size(path);
    let size = tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;
    Ok(size as u64)
}

async fn op_mkdir<T>(stream: &mut ImplAsyncFtpStream<T>, path: &str) -> Result<()>
where
    T: TokioTlsStream + Send,
{
    let future = stream.mkdir(path);
    tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;
    Ok(())
}

async fn op_rmdir<T>(stream: &mut ImplAsyncFtpStream<T>, path: &str) -> Result<()>
where
    T: TokioTlsStream + Send,
{
    let future = stream.rmdir(path);
    tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;
    Ok(())
}

async fn op_rm<T>(stream: &mut ImplAsyncFtpStream<T>, path: &str) -> Result<()>
where
    T: TokioTlsStream + Send,
{
    let future = stream.rm(path);
    tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;
    Ok(())
}

async fn op_rename<T>(stream: &mut ImplAsyncFtpStream<T>, from: &str, to: &str) -> Result<()>
where
    T: TokioTlsStream + Send,
{
    let future = stream.rename(from, to);
    tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;
    Ok(())
}

async fn op_site<T>(stream: &mut ImplAsyncFtpStream<T>, command: &str) -> Result<()>
where
    T: TokioTlsStream + Send,
{
    let future = stream.site(command);
    tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;
    Ok(())
}

async fn op_create_empty_file<T>(stream: &mut ImplAsyncFtpStream<T>, remote: &str) -> Result<()>
where
    T: TokioTlsStream + Send,
{
    op_binary(stream).await?;
    let future = stream.put_with_stream(remote);
    let transfer = tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;
    let finish = transfer.finish();
    tokio::time::timeout(COMMAND_TIMEOUT, finish)
        .await
        .map_err(|_| timeout_error())??;
    Ok(())
}

async fn op_noop<T>(stream: &mut ImplAsyncFtpStream<T>) -> Result<()>
where
    T: TokioTlsStream + Send,
{
    let future = stream.noop();
    tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;
    Ok(())
}

async fn op_quit<T>(mut stream: ImplAsyncFtpStream<T>)
where
    T: TokioTlsStream + Send,
{
    let _ = tokio::time::timeout(Duration::from_secs(5), stream.quit()).await;
}

async fn op_download<T>(
    stream: &mut ImplAsyncFtpStream<T>,
    remote: &RemotePath,
    local: &Path,
    offset: u64,
    rest_supported: bool,
    cancel: &CancellationToken,
    mut progress: impl FnMut(u64),
) -> Result<u64>
where
    T: TokioTlsStream + Send,
{
    op_binary(stream).await?;
    if offset > 0 {
        if !rest_supported {
            return Err(ProtocolError::Unexpected(
                "servidor não anuncia REST STREAM; retomada indisponível".into(),
            ));
        }
        let offset_usize = usize::try_from(offset)
            .map_err(|_| ProtocolError::Unexpected("offset maior que usize".into()))?;
        let future = stream.resume_transfer(offset_usize);
        tokio::time::timeout(COMMAND_TIMEOUT, future)
            .await
            .map_err(|_| timeout_error())??;
    }

    let remote_text = remote.as_str().to_owned();
    let future = stream.retr_as_stream(remote_text.as_str());
    let mut transfer = tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;

    let mut file = if offset > 0 {
        tokio::fs::OpenOptions::new()
            .append(true)
            .open(local)
            .await
            .map_err(|source| ProtocolError::LocalIo { source })?
    } else {
        tokio::fs::File::create(local)
            .await
            .map_err(|source| ProtocolError::LocalIo { source })?
    };

    let mut buffer = vec![0_u8; TRANSFER_BUFFER];
    let mut total = offset;
    loop {
        let read = tokio::select! {
            () = cancel.cancelled() => {
                drop(transfer);
                return Err(ProtocolError::Cancelled);
            }
            result = transfer.read(&mut buffer) => result
                .map_err(|source| ProtocolError::io(source, ErrorClass::Transient))?,
        };
        if read == 0 {
            break;
        }
        let Some(chunk) = buffer.get(..read) else {
            break;
        };
        file.write_all(chunk)
            .await
            .map_err(|source| ProtocolError::LocalIo { source })?;
        total += read as u64;
        progress(total);
    }
    file.flush()
        .await
        .map_err(|source| ProtocolError::LocalIo { source })?;

    // Sempre finaliza: o drop assíncrono não envia close_notify.
    let future = transfer.finish();
    tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;

    Ok(total)
}

async fn op_upload<T>(
    stream: &mut ImplAsyncFtpStream<T>,
    local: &Path,
    remote: &RemotePath,
    offset: u64,
    rest_supported: bool,
    cancel: &CancellationToken,
    mut progress: impl FnMut(u64),
) -> Result<u64>
where
    T: TokioTlsStream + Send,
{
    op_binary(stream).await?;
    if offset > 0 {
        if !rest_supported {
            return Err(ProtocolError::Unexpected(
                "servidor não anuncia REST STREAM; retomada indisponível".into(),
            ));
        }
        let offset_usize = usize::try_from(offset)
            .map_err(|_| ProtocolError::Unexpected("offset maior que usize".into()))?;
        let future = stream.resume_transfer(offset_usize);
        tokio::time::timeout(COMMAND_TIMEOUT, future)
            .await
            .map_err(|_| timeout_error())??;
    }

    let mut file = tokio::fs::File::open(local)
        .await
        .map_err(|source| ProtocolError::LocalIo { source })?;
    if offset > 0 {
        file.seek(std::io::SeekFrom::Start(offset))
            .await
            .map_err(|source| ProtocolError::LocalIo { source })?;
    }

    let remote_text = remote.as_str().to_owned();
    let future = stream.put_with_stream(remote_text.as_str());
    let mut transfer = tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;

    let mut buffer = vec![0_u8; TRANSFER_BUFFER];
    let mut total = offset;
    loop {
        let read = tokio::select! {
            () = cancel.cancelled() => {
                drop(transfer);
                return Err(ProtocolError::Cancelled);
            }
            result = file.read(&mut buffer) => result
                .map_err(|source| ProtocolError::LocalIo { source })?,
        };
        if read == 0 {
            break;
        }
        let Some(chunk) = buffer.get(..read) else {
            break;
        };
        transfer
            .write_all(chunk)
            .await
            .map_err(|source| ProtocolError::io(source, ErrorClass::Transient))?;
        total += read as u64;
        progress(total);
    }
    transfer
        .flush()
        .await
        .map_err(|source| ProtocolError::io(source, ErrorClass::Transient))?;

    let future = transfer.finish();
    tokio::time::timeout(COMMAND_TIMEOUT, future)
        .await
        .map_err(|_| timeout_error())??;

    Ok(total)
}

fn timeout_error() -> ProtocolError {
    ProtocolError::io(
        std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "timeout de resposta do servidor",
        ),
        ErrorClass::Transient,
    )
}

fn connect_timeout() -> ProtocolError {
    ProtocolError::io(
        std::io::Error::new(std::io::ErrorKind::TimedOut, "timeout de conexão"),
        ErrorClass::Transient,
    )
}

/// Verificador que aceita qualquer certificado; só é usado com `TlsMode::Insecure`.
#[derive(Debug)]
struct NoVerification;

impl rustls::client::danger::ServerCertVerifier for NoVerification {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> std::result::Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        vec![
            rustls::SignatureScheme::RSA_PKCS1_SHA256,
            rustls::SignatureScheme::ECDSA_NISTP256_SHA256,
            rustls::SignatureScheme::ED25519,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_from_feat() {
        let mut features = HashMap::new();
        features.insert("MLST".to_string(), Some("type*;size*;modify*;".to_string()));
        features.insert("EPSV".to_string(), None);
        features.insert("REST".to_string(), Some("STREAM".to_string()));
        features.insert("UTF8".to_string(), None);
        features.insert("MFMT".to_string(), None);
        features.insert("SIZE".to_string(), None);

        let caps = Capabilities::from_features(&features);
        assert!(caps.mlsd);
        assert!(caps.epsv);
        assert!(caps.rest_stream);
        assert!(caps.utf8);
        assert!(caps.mfmt);
        assert!(caps.size);
    }

    #[test]
    fn capabilities_absent() {
        let caps = Capabilities::from_features(&HashMap::new());
        assert!(!caps.mlsd);
        assert!(!caps.rest_stream);
    }

    #[test]
    fn session_config_redacts_password() {
        let mut config = SessionConfig::new("example.com", Protocol::Ftp);
        config.password = "segredo".to_owned();
        let debug = format!("{config:?}");
        assert!(!debug.contains("segredo"));
        assert!(debug.contains("redacted"));
    }
}
