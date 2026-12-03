#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    clippy::cast_possible_wrap
)]

//! Teste de integração do motor contra um servidor FTP local.
//!
//! Requer o mesmo servidor do teste de protocolo. Rode com:
//! `cargo test -p filersk-engine --test live_transfer -- --ignored`

use std::time::Duration;

use filersk_domain::{Direction, ItemId, Priority, Protocol, QueueItem, Site, TransferState};
use filersk_engine::{Engine, EngineEvent};
use filersk_store::StoreHandle;

fn site() -> Site {
    let addr = std::env::var("FTP_TEST_ADDR").unwrap_or_else(|_| "127.0.0.1:2121".to_owned());
    let (host, port) = addr
        .rsplit_once(':')
        .map_or((addr.as_str(), 2121_u16), |(host, port)| {
            (host, port.parse().unwrap_or(2121))
        });
    let mut site = Site::new("local", Protocol::Ftp, host).expect("site");
    site.port = port;
    site.username = Some(std::env::var("FTP_TEST_USER").unwrap_or_else(|_| "test".to_owned()));
    site
}

fn item(
    site_id: filersk_domain::SiteId,
    direction: Direction,
    local: &str,
    remote: &str,
) -> QueueItem {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64);
    QueueItem {
        id: ItemId::new(),
        batch_id: None,
        site_id,
        direction,
        local_path: local.to_owned(),
        remote_path: remote.to_owned(),
        seq: 0,
        size_bytes: None,
        source_mtime: None,
        state: TransferState::Queued,
        priority: Priority::Normal,
        immediate: false,
        attempt: 0,
        attempt_id: None,
        bytes_done: 0,
        resume_offset: 0,
        temp_path: None,
        error_class: None,
        error_message: None,
        created_at: now,
        updated_at: now,
    }
}

async fn wait_for(engine: &Engine, store: &StoreHandle, id: ItemId) -> TransferState {
    for _ in 0..200 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if let Ok(items) = store.items() {
            if let Some(item) = items.iter().find(|item| item.id == id) {
                if item.state.is_terminal() {
                    if item.state == TransferState::Failed {
                        eprintln!(
                            "transferência falhou: {:?} — {:?}",
                            item.error_class, item.error_message
                        );
                    }
                    return item.state;
                }
            }
        }
    }
    let _ = engine;
    TransferState::Failed
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requer servidor FTP local (pyftpdlib) em FTP_TEST_ADDR"]
async fn upload_and_download_through_queue() {
    let store = StoreHandle::in_memory().expect("store");
    let site = site();
    store.upsert_site(&site).expect("site");

    let (events, mut events_rx) = tokio::sync::mpsc::channel(256);
    let engine = Engine::new(store.clone(), events, 2);
    engine.set_credentials(
        &site,
        Some(std::env::var("FTP_TEST_PASS").unwrap_or_else(|_| "test".to_owned())),
    );
    engine.start();

    let base = std::env::temp_dir().join("filersk-engine-it");
    std::fs::create_dir_all(&base).expect("temp");
    let source = base.join("engine.bin");
    std::fs::write(&source, vec![7_u8; 120_000]).expect("escreve");

    let remote = format!("/filersk-engine-{}.bin", std::process::id());
    let mut upload = item(
        site.id,
        Direction::Upload,
        &source.to_string_lossy(),
        &remote,
    );
    let queued = store.enqueue(vec![upload.clone()]).expect("enfileira");
    upload = queued.into_iter().next().expect("item");
    engine.notify_new_work();

    let outcome = wait_for(&engine, &store, upload.id).await;
    assert_eq!(outcome, TransferState::Completed, "upload deve concluir");

    let target = base.join("engine-download.bin");
    let mut download = item(
        site.id,
        Direction::Download,
        &target.to_string_lossy(),
        &remote,
    );
    let queued = store.enqueue(vec![download.clone()]).expect("enfileira");
    download = queued.into_iter().next().expect("item");
    engine.notify_new_work();

    let outcome = wait_for(&engine, &store, download.id).await;
    assert_eq!(outcome, TransferState::Completed, "download deve concluir");
    assert_eq!(std::fs::read(&target).expect("lê"), vec![7_u8; 120_000]);

    // Limpeza remota: nova sessão de protocolo.
    let mut config = filersk_protocol::SessionConfig::new(site.host.clone(), site.protocol);
    config.port = site.port;
    config.username = site.username.clone().unwrap_or_default();
    config.password = std::env::var("FTP_TEST_PASS").unwrap_or_else(|_| "test".to_owned());
    if let Ok(mut session) = filersk_protocol::FtpSession::connect(config).await {
        let path = filersk_domain::RemotePath::parse(&remote).expect("caminho");
        let _ = session.remove_file(&path).await;
        session.quit().await;
    }

    let mut saw_progress = false;
    while let Ok(event) = events_rx.try_recv() {
        if matches!(event, EngineEvent::Progress(_)) {
            saw_progress = true;
        }
    }
    assert!(saw_progress, "engine deve emitir progresso");
    engine.shutdown().await;
}
