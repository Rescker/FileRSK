//! Scheduler e workers de transferência.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use parking_lot::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use filersk_domain::{
    AttemptId, Direction, ItemId, QueueItem, RemotePath, Site, SiteId, TransferState,
};
use filersk_protocol::{FtpSession, ProtocolError, SessionConfig};
use filersk_store::StoreHandle;
use tokio::sync::{Notify, Semaphore, mpsc};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, instrument, warn};

use crate::error::{EngineError, Result};

/// Intervalo mínimo entre atualizações de progresso enviadas à UI.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// Tentativas por item antes de considerar falha permanente.
const MAX_ATTEMPTS: u32 = 3;

/// Progresso de um item, agregado a ~10 Hz.
#[derive(Clone, Debug)]
pub struct ProgressUpdate {
    pub item_id: ItemId,
    pub bytes_done: u64,
    pub total: Option<u64>,
    pub state: TransferState,
    pub bytes_per_second: u64,
}

/// Eventos emitidos pelo motor.
#[derive(Clone, Debug)]
pub enum EngineEvent {
    /// Estado de um item mudou (já persistido).
    StateChanged {
        item_id: ItemId,
        state: TransferState,
        message: Option<String>,
    },
    /// Progresso agregado de um item em execução.
    Progress(ProgressUpdate),
    /// Linha de log para o painel da UI.
    Log { level: LogLevel, message: String },
    /// Fila mudou (item adicionado ou removido).
    QueueChanged,
}

/// Severidade de log exibida na UI.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

struct SiteRuntime {
    site: Site,
    semaphore: Arc<Semaphore>,
    password: Option<String>,
}

struct Shared {
    store: StoreHandle,
    events: mpsc::Sender<EngineEvent>,
    sites: Mutex<HashMap<SiteId, SiteRuntime>>,
    cancels: Mutex<HashMap<ItemId, CancellationToken>>,
    paused: Mutex<HashMap<ItemId, CancellationToken>>,
    running: AtomicUsize,
    max_concurrent: AtomicUsize,
    queue_running: AtomicBool,
    notify: Notify,
    shutdown: CancellationToken,
    tasks: tokio_util::task::TaskTracker,
}

/// Motor de transferências compartilhável.
#[derive(Clone)]
pub struct Engine {
    shared: Arc<Shared>,
}

/// Alias público para o handle usado pela camada de aplicação.
pub type EngineHandle = Engine;

impl Engine {
    /// Cria o motor. As credenciais são registradas depois com [`Engine::set_credentials`].
    #[must_use]
    pub fn new(
        store: StoreHandle,
        events: mpsc::Sender<EngineEvent>,
        max_concurrent: usize,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                store,
                events,
                sites: Mutex::new(HashMap::new()),
                cancels: Mutex::new(HashMap::new()),
                paused: Mutex::new(HashMap::new()),
                running: AtomicUsize::new(0),
                max_concurrent: AtomicUsize::new(max_concurrent.clamp(1, 16)),
                queue_running: AtomicBool::new(true),
                notify: Notify::new(),
                shutdown: CancellationToken::new(),
                tasks: tokio_util::task::TaskTracker::new(),
            }),
        }
    }

    /// Registra a senha em memória para um site (vinda do Credential Manager).
    pub fn set_credentials(&self, site: &Site, password: Option<String>) {
        let semaphore = Arc::new(Semaphore::new(usize::from(site.transfer_slots())));
        let mut sites = self.shared.sites.lock();
        sites.insert(
            site.id,
            SiteRuntime {
                site: site.clone(),
                semaphore,
                password,
            },
        );
    }

    /// Remove as credenciais em memória de um site.
    pub fn forget_credentials(&self, site_id: SiteId) {
        let mut sites = self.shared.sites.lock();
        sites.remove(&site_id);
    }

    /// Inicia o laço do scheduler. Deve ser chamado uma vez, dentro do runtime.
    pub fn start(&self) {
        let shared = Arc::clone(&self.shared);
        let task_shared = Arc::clone(&shared);
        let engine = self.clone();
        shared.tasks.spawn(async move {
            engine.schedule_loop(task_shared).await;
        });
        info!("scheduler iniciado");
    }

    async fn schedule_loop(self, shared: Arc<Shared>) {
        loop {
            if shared.shutdown.is_cancelled() {
                break;
            }
            if !shared.queue_running.load(Ordering::Relaxed) {
                tokio::select! {
                    () = shared.shutdown.cancelled() => break,
                    () = tokio::time::sleep(Duration::from_millis(250)) => continue,
                }
            }

            let dispatched = self.dispatch_ready();
            if dispatched == 0 {
                tokio::select! {
                    () = shared.shutdown.cancelled() => break,
                    () = shared.notify.notified() => {}
                    () = tokio::time::sleep(Duration::from_millis(500)) => {}
                }
            }
        }
        debug!("scheduler encerrado");
    }

    fn dispatch_ready(&self) -> usize {
        let shared = Arc::clone(&self.shared);
        let max = shared.max_concurrent.load(Ordering::Relaxed);
        let mut dispatched = 0_usize;

        loop {
            if shared.running.load(Ordering::Relaxed) >= max {
                break;
            }

            let items = match tokio::task::block_in_place(|| shared.store.items()) {
                Ok(items) => items,
                Err(error) => {
                    error!(%error, "falha ao ler a fila");
                    break;
                }
            };

            let Some(mut item) = items.into_iter().find(|item| {
                item.state == TransferState::Queued && !shared.cancels.lock().contains_key(&item.id)
            }) else {
                break;
            };

            if self.site_of(item.site_id).is_none() {
                warn!(site = %item.site_id, "item órfão: site removido");
                item.state = TransferState::Failed;
                item.error_message = Some("site removido".to_owned());
                item.updated_at = now();
                let _ = tokio::task::block_in_place(|| shared.store.update_item(&item));
                self.emit_state(&item);
                continue;
            }

            let runtime = {
                let sites = shared.sites.lock();
                sites
                    .get(&item.site_id)
                    .map(|runtime| runtime.semaphore.clone())
            };
            let Some(runtime) = runtime else {
                warn!(site = %item.site_id, "credenciais não registradas");
                item.state = TransferState::Failed;
                item.error_message = Some("credenciais ausentes".to_owned());
                item.updated_at = now();
                let _ = tokio::task::block_in_place(|| shared.store.update_item(&item));
                self.emit_state(&item);
                continue;
            };

            let Ok(permit) = runtime.try_acquire_owned() else {
                break;
            };

            // Persiste `Checking` e registra o cancel antes de dar spawn para que a próxima
            // iteração do loop não dispare outro worker para o mesmo item.
            item.state = TransferState::Checking;
            item.updated_at = now();
            if let Err(error) = tokio::task::block_in_place(|| shared.store.update_item(&item)) {
                error!(%error, item = %item.id, "falha ao reservar item na fila");
                break;
            }
            let cancel = CancellationToken::new();
            shared.cancels.lock().insert(item.id, cancel.clone());
            self.emit_state(&item);

            shared.running.fetch_add(1, Ordering::SeqCst);
            let engine = self.clone();
            let item_id = item.id;
            shared.tasks.spawn(async move {
                let _permit = permit;
                engine.run_item(item, cancel).await;
                engine.shared.running.fetch_sub(1, Ordering::SeqCst);
                engine.shared.notify.notify_waiters();
                debug!(%item_id, "worker liberado");
            });
            dispatched += 1;
        }

        dispatched
    }

    fn site_of(&self, site_id: SiteId) -> Option<Site> {
        if let Some(site) = self
            .shared
            .sites
            .lock()
            .get(&site_id)
            .map(|runtime| runtime.site.clone())
        {
            return Some(site);
        }
        let store = self.shared.store.clone();
        let sites = store.sites().ok()?;
        sites.into_iter().find(|site| site.id == site_id)
    }

    #[instrument(skip_all, fields(item = %item.id, direction = item.direction.as_str()))]
    async fn run_item(&self, mut item: QueueItem, cancel: CancellationToken) {
        let result = self.execute(&mut item, &cancel).await;

        {
            let mut cancels = self.shared.cancels.lock();
            cancels.remove(&item.id);
        }

        match result {
            Ok(()) => {
                item.state = TransferState::Completed;
                item.error_class = None;
                item.error_message = None;
                item.bytes_done = item.size_bytes.unwrap_or(item.bytes_done);
            }
            Err(EngineError::Protocol(ProtocolError::Cancelled)) => {
                item.state = if self.was_paused(item.id) {
                    TransferState::Paused
                } else {
                    TransferState::Cancelled
                };
            }
            Err(error) => {
                item.state = TransferState::Failed;
                item.error_class = Some(class_of(&error).to_owned());
                item.error_message = Some(error.to_string());
                self.log(LogLevel::Error, format!("{}: {error}", item.remote_path));
            }
        }

        item.updated_at = now();
        let shared = Arc::clone(&self.shared);
        let snapshot = item.clone();
        let persist = tokio::task::block_in_place(|| shared.store.update_item(&snapshot));
        if let Err(error) = persist {
            error!(%error, "falha ao persistir estado final");
        }

        self.emit(EngineEvent::StateChanged {
            item_id: item.id,
            state: item.state,
            message: item.error_message.clone(),
        });
    }

    async fn execute(&self, item: &mut QueueItem, cancel: &CancellationToken) -> Result<()> {
        let mut attempt = 0_u32;
        loop {
            attempt += 1;
            item.attempt = attempt;
            item.attempt_id = Some(AttemptId::new());
            item.state = TransferState::Checking;
            item.updated_at = now();
            self.persist(item)?;
            self.emit_state(item);

            let outcome = self.transfer_once(item, cancel).await;
            match outcome {
                Ok(bytes) => {
                    item.bytes_done = bytes;
                    return Ok(());
                }
                Err(error) => {
                    let class = class_of(&error);
                    let retryable =
                        matches!(class, "transient" | "connections_exhausted" | "protocol")
                            && attempt < MAX_ATTEMPTS;

                    if !retryable {
                        return Err(error);
                    }

                    item.state = TransferState::RetryWait;
                    item.error_class = Some(class.to_owned());
                    item.error_message = Some(error.to_string());
                    item.updated_at = now();
                    self.persist(item)?;
                    self.emit_state(item);

                    let delay = Duration::from_secs(1_u64 << (attempt - 1).min(5));
                    self.log(
                        LogLevel::Warn,
                        format!(
                            "{}: tentativa {attempt} falhou ({error}); nova tentativa em {}s",
                            item.remote_path,
                            delay.as_secs()
                        ),
                    );
                    tokio::select! {
                        () = cancel.cancelled() => {
                            return Err(EngineError::Protocol(ProtocolError::Cancelled));
                        }
                        () = tokio::time::sleep(delay) => {}
                    }
                }
            }
        }
    }

    async fn transfer_once(&self, item: &mut QueueItem, cancel: &CancellationToken) -> Result<u64> {
        let site = self
            .site_of(item.site_id)
            .ok_or(EngineError::SiteNotFound(item.site_id))?;
        let password = {
            let sites = self.shared.sites.lock();
            sites
                .get(&item.site_id)
                .and_then(|runtime| runtime.password.clone())
        };

        let mut config = SessionConfig::new(site.host.clone(), site.protocol);
        config.port = site.port;
        config.username = site
            .username
            .clone()
            .unwrap_or_else(|| "anonymous".to_owned());
        config.password = password.unwrap_or_default();
        config.tls_mode = site.tls_mode;

        let mut session = FtpSession::connect(config).await?;
        self.log(
            LogLevel::Info,
            format!("conectado a {}:{}", site.host, site.port),
        );

        item.state = TransferState::Running;
        item.updated_at = now();
        self.persist(item)?;
        self.emit_state(item);

        let remote = RemotePath::parse(&item.remote_path)?;
        let result = match item.direction {
            Direction::Download => self.download(item, &mut session, &remote, cancel).await,
            Direction::Upload => self.upload(item, &mut session, &remote, cancel).await,
        };

        session.quit().await;
        result
    }

    async fn download(
        &self,
        item: &QueueItem,
        session: &mut FtpSession,
        remote: &RemotePath,
        cancel: &CancellationToken,
    ) -> Result<u64> {
        let final_path = PathBuf::from(&item.local_path);
        if let Some(parent) = final_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let part_path = part_path(&final_path);

        let offset = match tokio::fs::metadata(&part_path).await {
            Ok(metadata) => metadata.len(),
            Err(_) => 0,
        };

        let total = session.size(remote).await.ok().or(item.size_bytes);
        let progress = self.progress_reporter(item.id, total);
        let bytes = session
            .download(remote, &part_path, offset, cancel, progress)
            .await?;

        tokio::fs::rename(&part_path, &final_path).await?;
        self.log(
            LogLevel::Info,
            format!("baixado {} ({} bytes)", item.remote_path, bytes),
        );
        Ok(bytes)
    }

    async fn upload(
        &self,
        item: &QueueItem,
        session: &mut FtpSession,
        remote: &RemotePath,
        cancel: &CancellationToken,
    ) -> Result<u64> {
        let local = PathBuf::from(&item.local_path);
        // O temporário fica no mesmo diretório do destino, não dentro do próprio arquivo.
        let temp_name = format!(".filersk-{}.part", item.id);
        let temp_remote = remote.parent().join(&temp_name)?;

        let total = tokio::fs::metadata(&local)
            .await
            .map(|metadata| metadata.len())
            .ok();
        let progress = self.progress_reporter(item.id, total);
        let bytes = session
            .upload(&local, &temp_remote, 0, cancel, progress)
            .await?;

        match session.rename(&temp_remote, remote).await {
            Ok(()) => {}
            Err(error) => {
                warn!(%error, "rename atômico falhou; mantendo temporário");
                return Err(EngineError::Protocol(error));
            }
        }

        self.log(
            LogLevel::Info,
            format!("enviado {} ({} bytes)", item.remote_path, bytes),
        );
        Ok(bytes)
    }

    fn progress_reporter(
        &self,
        item_id: ItemId,
        total: Option<u64>,
    ) -> impl FnMut(u64) + Send + 'static {
        let events = self.shared.events.clone();
        let mut last_emit = Instant::now()
            .checked_sub(PROGRESS_INTERVAL)
            .unwrap_or_else(Instant::now);
        let mut last_bytes = 0_u64;
        move |bytes_done: u64| {
            if last_emit.elapsed() < PROGRESS_INTERVAL {
                return;
            }
            let elapsed = last_emit.elapsed().as_secs_f64().max(0.001);
            let speed = ((bytes_done.saturating_sub(last_bytes)) as f64 / elapsed) as u64;
            last_emit = Instant::now();
            last_bytes = bytes_done;

            let update = ProgressUpdate {
                item_id,
                bytes_done,
                total,
                state: TransferState::Running,
                bytes_per_second: speed,
            };
            let _ = events.try_send(EngineEvent::Progress(update));
        }
    }

    fn persist(&self, item: &QueueItem) -> Result<()> {
        let store = self.shared.store.clone();
        let snapshot = item.clone();
        tokio::task::block_in_place(|| store.update_item(&snapshot))?;
        Ok(())
    }

    fn emit_state(&self, item: &QueueItem) {
        self.emit(EngineEvent::StateChanged {
            item_id: item.id,
            state: item.state,
            message: item.error_message.clone(),
        });
    }

    fn emit(&self, event: EngineEvent) {
        let _ = self.shared.events.try_send(event);
    }

    fn log(&self, level: LogLevel, message: String) {
        match level {
            LogLevel::Info => info!("{message}"),
            LogLevel::Warn => warn!("{message}"),
            LogLevel::Error => error!("{message}"),
        }
        self.emit(EngineEvent::Log { level, message });
    }

    /// Enfileira transferências já persistidas e acorda o scheduler.
    pub fn notify_new_work(&self) {
        self.emit(EngineEvent::QueueChanged);
        self.shared.notify.notify_waiters();
    }

    /// Cancela (ou pausa) um item.
    pub fn cancel(&self, item_id: ItemId, pause: bool) {
        if pause {
            let mut paused = self.shared.paused.lock();
            paused.insert(item_id, CancellationToken::new());
        }
        let token = {
            let cancels = self.shared.cancels.lock();
            cancels.get(&item_id).cloned()
        };
        if let Some(token) = token {
            token.cancel();
            return;
        }
        if !pause
            && let Ok(items) = tokio::task::block_in_place(|| self.shared.store.items())
            && let Some(mut item) = items.into_iter().find(|item| item.id == item_id)
            && !item.state.is_terminal()
        {
            item.state = TransferState::Cancelled;
            item.attempt_id = None;
            item.updated_at = now();
            if self.shared.store.update_item(&item).is_ok() {
                self.emit_state(&item);
                self.emit(EngineEvent::QueueChanged);
            }
        }
    }

    fn was_paused(&self, item_id: ItemId) -> bool {
        let mut paused = self.shared.paused.lock();
        paused.remove(&item_id).is_some()
    }

    /// Retoma um item pausado.
    pub fn resume(&self, item: QueueItem) -> Result<()> {
        let mut item = item;
        item.state = TransferState::Queued;
        item.updated_at = now();
        let store = self.shared.store.clone();
        store.update_item(&item)?;
        self.emit_state(&item);
        self.shared.notify.notify_waiters();
        Ok(())
    }

    /// Pausa ou retoma o processamento da fila inteira.
    pub fn set_queue_running(&self, running: bool) {
        self.shared.queue_running.store(running, Ordering::Relaxed);
        if running {
            if let Ok(items) = tokio::task::block_in_place(|| self.shared.store.items()) {
                for mut item in items {
                    if item.state == TransferState::Paused {
                        item.state = TransferState::Queued;
                        item.updated_at = now();
                        if self.shared.store.update_item(&item).is_ok() {
                            self.emit_state(&item);
                        }
                    }
                }
            }
            self.shared.notify.notify_waiters();
        } else {
            let active_ids: Vec<ItemId> = {
                let cancels = self.shared.cancels.lock();
                cancels.keys().copied().collect()
            };
            for id in active_ids {
                self.cancel(id, true);
            }
        }
        self.emit(EngineEvent::QueueChanged);
    }

    /// Indica se a fila está processando.
    #[must_use]
    pub fn is_queue_running(&self) -> bool {
        self.shared.queue_running.load(Ordering::Relaxed)
    }

    /// Ajusta o limite de transferências simultâneas.
    pub fn set_max_concurrent(&self, limit: usize) {
        self.shared
            .max_concurrent
            .store(limit.clamp(1, 16), Ordering::Relaxed);
        self.shared.notify.notify_waiters();
    }

    /// Encerra o motor, aguardando as tasks em andamento.
    pub async fn shutdown(&self) {
        self.shared.shutdown.cancel();
        self.shared.notify.notify_waiters();
        self.shared.tasks.close();
        let _ = tokio::time::timeout(Duration::from_secs(10), self.shared.tasks.wait()).await;
    }
}

fn part_path(final_path: &Path) -> PathBuf {
    let mut name = final_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    name.push_str(".part");
    final_path.with_file_name(name)
}

fn class_of(error: &EngineError) -> &'static str {
    match error {
        EngineError::Protocol(error) => error.class().as_str(),
        EngineError::Store(_) | EngineError::LocalIo(_) => "local_io",
        _ => "protocol",
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_path_appends_suffix() {
        let path = part_path(Path::new("C:\\tmp\\a.txt"));
        assert_eq!(path.to_string_lossy(), "C:\\tmp\\a.txt.part");
    }

    #[test]
    fn part_path_without_file_name() {
        let path = part_path(Path::new(""));
        assert!(path.to_string_lossy().ends_with(".part"));
    }

    #[test]
    fn adhoc_site_is_resolved_from_memory() {
        let db_path =
            std::env::temp_dir().join(format!("filersk-engine-{}.db", uuid::Uuid::new_v4()));
        {
            let store = StoreHandle::open(&db_path).expect("store");
            let (tx, _rx) = mpsc::channel(8);
            let engine = Engine::new(store, tx, 2);

            let site = Site::new(
                "Adhoc".to_owned(),
                filersk_domain::Protocol::Ftp,
                "100.117.229.47".to_owned(),
            )
            .expect("site");
            assert!(engine.site_of(site.id).is_none());

            engine.set_credentials(&site, Some("secret".to_owned()));
            let resolved = engine.site_of(site.id);
            assert_eq!(resolved.as_ref().map(|s| s.id), Some(site.id));
            assert_eq!(
                resolved.as_ref().map(|s| s.host.as_str()),
                Some("100.117.229.47")
            );

            engine.forget_credentials(site.id);
            assert!(engine.site_of(site.id).is_none());
        }
        let _ = std::fs::remove_file(&db_path);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dispatch_ready_does_not_spawn_duplicate_workers_for_same_item() {
        let db_path =
            std::env::temp_dir().join(format!("filersk-dispatch-{}.db", uuid::Uuid::new_v4()));
        {
            let store = StoreHandle::open(&db_path).expect("store");
            let (tx, _rx) = mpsc::channel(16);
            let engine = Engine::new(store.clone(), tx, 4);

            let site = Site::new(
                "Adhoc".to_owned(),
                filersk_domain::Protocol::Ftp,
                "127.0.0.1".to_owned(),
            )
            .expect("site");
            engine.set_credentials(&site, None);

            let ts = now();
            let item = QueueItem {
                id: ItemId::new(),
                batch_id: None,
                site_id: site.id,
                direction: Direction::Upload,
                local_path: "C:\\tmp\\inexistente.bin".to_owned(),
                remote_path: "/inexistente.bin".to_owned(),
                seq: 0,
                size_bytes: Some(1),
                source_mtime: None,
                state: TransferState::Queued,
                priority: filersk_domain::Priority::Normal,
                immediate: false,
                attempt: 0,
                attempt_id: None,
                bytes_done: 0,
                resume_offset: 0,
                temp_path: None,
                error_class: None,
                error_message: None,
                created_at: ts,
                updated_at: ts,
            };
            let item_id = item.id;
            store.enqueue(vec![item]).expect("enqueue");

            let dispatched = engine.dispatch_ready();
            assert_eq!(dispatched, 1);

            engine.cancel(item_id, false);
            engine.shutdown().await;
        }
        let _ = std::fs::remove_file(&db_path);
    }
}
