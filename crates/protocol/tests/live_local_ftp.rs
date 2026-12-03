#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

//! Teste de integração contra um servidor FTP local.
//!
//! Requer um servidor em `FTP_TEST_ADDR` (padrão `127.0.0.1:2121`) com usuário `FTP_TEST_USER`
//! e senha `FTP_TEST_PASS`. Rode com:
//!
//! `cargo test -p filersk-protocol --test live_local_ftp -- --ignored`
//!
//! O teste fica `#[ignore]` de propósito: a suíte padrão não depende de rede nem de Python.

use filersk_domain::{Protocol, RemotePath};
use filersk_protocol::{FtpSession, SessionConfig};
use tokio_util::sync::CancellationToken;

fn config() -> SessionConfig {
    let addr = std::env::var("FTP_TEST_ADDR").unwrap_or_else(|_| "127.0.0.1:2121".to_owned());
    let (host, port) = addr
        .rsplit_once(':')
        .map_or((addr.as_str(), 2121_u16), |(host, port)| {
            (host, port.parse().unwrap_or(2121))
        });
    let mut config = SessionConfig::new(host, Protocol::Ftp);
    config.port = port;
    config.username = std::env::var("FTP_TEST_USER").unwrap_or_else(|_| "test".to_owned());
    config.password = std::env::var("FTP_TEST_PASS").unwrap_or_else(|_| "test".to_owned());
    config
}

fn payload(size: usize) -> Vec<u8> {
    (0..size).map(|index| (index % 251) as u8).collect()
}

#[tokio::test]
#[ignore = "requer servidor FTP local (pyftpdlib) em FTP_TEST_ADDR"]
async fn upload_list_download_roundtrip() {
    let mut session = FtpSession::connect(config()).await.expect("conecta");

    let base = RemotePath::parse("/filersk-teste").expect("caminho");
    let _ = session.remove_dir(&base).await;
    session.create_dir(&base).await.expect("cria diretório");

    let local_dir = std::env::temp_dir().join("filersk-it");
    std::fs::create_dir_all(&local_dir).expect("temp dir");
    let source = local_dir.join("origem.bin");
    let data = payload(300_000);
    std::fs::write(&source, &data).expect("escreve origem");

    let remote = base.join("origem.bin").expect("caminho");
    let cancel = CancellationToken::new();
    let sent = session
        .upload(&source, &remote, 0, &cancel, |_| {})
        .await
        .expect("upload");
    assert_eq!(sent, data.len() as u64);

    assert_eq!(
        session.size(&remote).await.expect("size"),
        data.len() as u64
    );

    let entries = session.list(&base).await.expect("lista");
    let entry = entries
        .iter()
        .find(|entry| entry.name.as_ref() == "origem.bin")
        .expect("arquivo listado");
    assert_eq!(entry.size, data.len() as u64);

    let target = local_dir.join("destino.bin");
    let _ = std::fs::remove_file(&target);
    let received = session
        .download(&remote, &target, 0, &cancel, |_| {})
        .await
        .expect("download");
    assert_eq!(received, data.len() as u64);
    assert_eq!(std::fs::read(&target).expect("lê destino"), data);

    let renamed = base.join("renomeado.bin").expect("caminho");
    session.rename(&remote, &renamed).await.expect("rename");
    session.remove_file(&renamed).await.expect("remove arquivo");
    session.remove_dir(&base).await.expect("remove diretório");
    session.quit().await;
}

#[tokio::test]
#[ignore = "requer servidor FTP local (pyftpdlib) em FTP_TEST_ADDR"]
async fn capabilities_and_auth_failure() {
    let session = FtpSession::connect(config()).await.expect("conecta");
    let capabilities = session.capabilities();
    assert!(capabilities.mlsd, "pyftpdlib anuncia MLST");
    assert!(capabilities.size, "pyftpdlib anuncia SIZE");
    session.quit().await;

    let mut wrong = config();
    wrong.password = "senha-errada".to_owned();
    let error = FtpSession::connect(wrong).await.expect_err("deve falhar");
    assert_eq!(error.class(), filersk_protocol::ErrorClass::Auth);
}
