//! Thread de aplicação: runtime tokio, store, engine e sessão de navegação.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use filersk_domain::{
    Direction, Entry, ItemId, Priority, QueueItem, RecentConnection, RemotePath, Site, SiteId,
    TransferState,
};
use filersk_engine::{Engine, EngineEvent, LogLevel as EngineLogLevel, ProgressUpdate};
use filersk_protocol::{FtpSession, SessionConfig};
use filersk_store::StoreHandle;
use tokio::sync::mpsc;
use tracing::{info, warn};

use crate::events::{Command, Event, LogLevel, QueueRow};

const KEYRING_SERVICE: &str = "FileRSK";

/// Diretórios usados pela aplicação.
#[derive(Clone, Debug)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
}

impl AppPaths {
    /// Resolve os diretórios padrão em `%LOCALAPPDATA%\FileRSK` (Windows) ou `$XDG_DATA_HOME/FileRSK` (Linux).
    #[must_use]
    pub fn resolve() -> Self {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("XDG_DATA_HOME"))
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
            .or_else(|| {
                std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        let data_dir = base.join("FileRSK");
        let log_dir = data_dir.join("logs");
        Self { data_dir, log_dir }
    }

    /// Caminho do banco de dados.
    #[must_use]
    pub fn database(&self) -> PathBuf {
        self.data_dir.join("queue.db")
    }
}

/// Configuração de inicialização.
#[derive(Clone, Debug)]
pub struct Config {
    pub paths: AppPaths,
    pub max_concurrent: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            paths: AppPaths::resolve(),
            max_concurrent: 4,
        }
    }
}

/// Handle usado pela UI para enviar comandos.
#[derive(Clone)]
pub struct AppHandle {
    commands: mpsc::UnboundedSender<Command>,
}

impl AppHandle {
    /// Inicia a thread de aplicação e devolve o handle e o receptor de eventos.
    ///
    /// `repaint` é chamado após cada evento para acordar a UI.
    pub fn spawn(
        config: Config,
        repaint: Arc<dyn Fn() + Send + Sync>,
    ) -> (Self, std::sync::mpsc::Receiver<Event>) {
        let (commands_tx, commands_rx) = mpsc::unbounded_channel();
        let (events_tx, events_rx) = std::sync::mpsc::channel();
        let spawn_error_tx = events_tx.clone();

        let spawn_result = std::thread::Builder::new()
            .name("filersk-core".to_owned())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(num_workers())
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        let _ = events_tx
                            .send(Event::Error(format!("falha ao criar runtime: {error}")));
                        return;
                    }
                };
                runtime.block_on(run(config, commands_rx, events_tx, repaint));
            })
            .map_err(|error| {
                let _ = spawn_error_tx.send(Event::Error(format!(
                    "falha ao criar thread de aplicação: {error}"
                )));
            });
        if spawn_result.is_err() {
            return (
                Self {
                    commands: commands_tx,
                },
                events_rx,
            );
        }

        (
            Self {
                commands: commands_tx,
            },
            events_rx,
        )
    }

    /// Envia um comando para o núcleo.
    pub fn send(&self, command: Command) {
        if self.commands.send(command).is_err() {
            warn!("núcleo encerrado; comando descartado");
        }
    }

    /// Pede o encerramento ordenado.
    pub fn shutdown(&self) {
        self.send(Command::Shutdown);
    }
}

fn num_workers() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(2, 8))
}

struct Core {
    store: StoreHandle,
    engine: Engine,
    events: std::sync::mpsc::Sender<Event>,
    repaint: Arc<dyn Fn() + Send + Sync>,
    browser: Option<Browser>,
    queue: HashMap<ItemId, QueueRow>,
    last_entries: Vec<Entry>,
}

struct Browser {
    session: FtpSession,
    site: Site,
    cwd: RemotePath,
}

async fn run(
    config: Config,
    mut commands: mpsc::UnboundedReceiver<Command>,
    events: std::sync::mpsc::Sender<Event>,
    repaint: Arc<dyn Fn() + Send + Sync>,
) {
    let store = match StoreHandle::open(&config.paths.database()) {
        Ok(store) => store,
        Err(error) => {
            let _ = events.send(Event::Error(format!("falha ao abrir banco: {error}")));
            return;
        }
    };

    let (engine_tx, mut engine_rx) = mpsc::channel::<EngineEvent>(1024);
    let engine = Engine::new(store.clone(), engine_tx, config.max_concurrent);
    engine.start();

    let mut core = Core {
        store,
        engine,
        events,
        repaint,
        browser: None,
        queue: HashMap::new(),
        last_entries: Vec::new(),
    };

    if let Err(error) = core.store.archive_session_queue() {
        warn!(%error, "falha ao arquivar fila da sessão anterior");
    }
    core.reload_queue();
    core.emit_sites();
    core.emit_recents();
    core.emit_history();

    {
        let events_tx = core.events.clone();
        let repaint_cb = Arc::clone(&core.repaint);
        tokio::spawn(async move {
            if let Some((version, url)) =
                crate::updater::check_latest_release(env!("CARGO_PKG_VERSION")).await
            {
                let _ = events_tx.send(Event::UpdateAvailable { version, url });
                (repaint_cb)();
            }
        });
    }

    loop {
        tokio::select! {
            command = commands.recv() => {
                let Some(command) = command else { break };
                if matches!(command, Command::Shutdown) {
                    break;
                }
                core.handle_command(command).await;
            }
            event = engine_rx.recv() => {
                let Some(event) = event else { break };
                core.handle_engine_event(event).await;
            }
        }
    }

    core.engine.shutdown().await;
    if let Some(browser) = core.browser.take() {
        browser.session.quit().await;
    }
    info!("núcleo encerrado");
}

impl Core {
    fn emit(&self, event: Event) {
        let _ = self.events.send(event);
        (self.repaint)();
    }

    async fn handle_command(&mut self, command: Command) {
        match command {
            Command::Connect {
                site,
                password,
                remote_dir,
            } => self.connect(site, password, remote_dir).await,
            Command::Disconnect => self.disconnect().await,
            Command::ListDir(path) | Command::ChangeDir(path) => self.list_dir(path).await,
            Command::CreateDir(path) => self.create_dir(path).await,
            Command::CreateFile(path) => self.create_file(path).await,
            Command::Rename { from, to } => self.rename_remote(from, to).await,
            Command::MoveRemote { items, target_dir } => {
                self.move_remote(items, target_dir).await;
            }
            Command::DeleteRemote { items } => self.delete_remote(items).await,
            Command::Chmod { path, mode } => self.chmod_remote(path, mode).await,
            Command::Download { remote, local_dir } => self.enqueue_downloads(remote, &local_dir),
            Command::DownloadForEdit { remote, local_path } => {
                self.download_for_edit(remote, local_path).await;
            }
            Command::Upload { local, remote_dir } => self.enqueue_uploads(local, &remote_dir),
            Command::Cancel(id) => {
                self.engine.cancel(id, false);
            }
            Command::Pause(id) => {
                self.engine.cancel(id, true);
            }
            Command::Resume(id) => {
                if let Some(item) = self.find_item(id) {
                    if let Err(error) = self.engine.resume(item) {
                        self.emit(Event::Error(error.to_string()));
                    }
                    self.reload_queue();
                }
            }
            Command::RemoveItem(id) => {
                if let Err(error) = self.store.remove_item(id) {
                    self.emit(Event::Error(error.to_string()));
                }
                self.queue.remove(&id);
                self.emit_queue();
            }
            Command::ClearFinished => self.clear_finished(),
            Command::SetQueueRunning(running) => {
                self.engine.set_queue_running(running);
                self.reload_queue();
            }
            Command::SetMaxConcurrent(limit) => self.engine.set_max_concurrent(limit),
            Command::LoadSites => self.emit_sites(),
            Command::SaveSite { site, password } => self.save_site(site, password),
            Command::DeleteSite(id) => self.delete_site(id),
            Command::LoadRecents => self.emit_recents(),
            Command::ClearRecents => {
                if let Err(error) = self.store.clear_recents() {
                    self.emit(Event::Error(error.to_string()));
                }
                self.emit_recents();
            }
            Command::LoadHistory => self.emit_history(),
            Command::ClearHistory => {
                if let Err(error) = self.store.clear_history() {
                    self.emit(Event::Error(error.to_string()));
                }
                self.emit_history();
            }
            Command::Shutdown => {}
        }
    }

    async fn connect(&mut self, site: Site, password: String, remote_dir: Option<RemotePath>) {
        if let Some(browser) = self.browser.take() {
            browser.session.quit().await;
        }

        let mut config = SessionConfig::new(site.host.clone(), site.protocol);
        config.port = site.port;
        config.username = site
            .username
            .clone()
            .unwrap_or_else(|| "anonymous".to_owned());
        config.password = password.clone();
        config.tls_mode = site.tls_mode;

        self.emit(Event::Log {
            level: LogLevel::Info,
            message: format!("conectando a {}:{}", site.host, site.port),
        });

        match FtpSession::connect(config).await {
            Ok(session) => {
                let start = remote_dir.unwrap_or_else(RemotePath::root);
                let mut session = session;
                if let Err(error) = session.change_dir(&start).await {
                    warn!(%error, "não foi possível entrar em {start}");
                }
                let cwd = session.cwd().clone();
                let capabilities = session.capabilities();

                self.engine.set_credentials(&site, Some(password));
                self.emit(Event::Connected {
                    site_name: site.name.clone(),
                    host: site.host.clone(),
                    port: site.port,
                    tls: site.protocol.is_tls(),
                    cwd: cwd.clone(),
                });
                self.emit(Event::Log {
                    level: LogLevel::Info,
                    message: format!(
                        "conectado: MLSD={} REST={} UTF8={}",
                        capabilities.mlsd, capabilities.rest_stream, capabilities.utf8
                    ),
                });
                self.browser = Some(Browser {
                    session,
                    site: site.clone(),
                    cwd: cwd.clone(),
                });
                self.record_recent(&site);
                self.list_dir(cwd).await;
            }
            Err(error) => {
                self.emit(Event::Error(format!("falha na conexão: {error}")));
                self.emit(Event::Log {
                    level: LogLevel::Error,
                    message: error.to_string(),
                });
            }
        }
    }

    async fn disconnect(&mut self) {
        if let Some(browser) = self.browser.take() {
            self.engine.forget_credentials(browser.site.id);
            browser.session.quit().await;
        }
        self.last_entries.clear();
        self.emit(Event::Disconnected);
    }

    async fn list_dir(&mut self, path: RemotePath) {
        let Some(browser) = self.browser.as_mut() else {
            self.emit(Event::Error("não conectado".to_owned()));
            return;
        };
        match browser.session.list(&path).await {
            Ok(mut entries) => {
                sort_entries(&mut entries);
                browser.cwd = path.clone();
                self.last_entries.clone_from(&entries);
                self.emit(Event::Listing { path, entries });
            }
            Err(error) => {
                self.emit(Event::Error(format!("falha ao listar {path}: {error}")));
            }
        }
    }

    async fn create_dir(&mut self, path: RemotePath) {
        let Some(browser) = self.browser.as_mut() else {
            self.emit(Event::Error("não conectado".to_owned()));
            return;
        };
        let result = browser.session.create_dir(&path).await;
        let cwd = browser.cwd.clone();
        match result {
            Ok(()) => {
                self.emit(Event::Log {
                    level: LogLevel::Info,
                    message: format!("pasta criada: {path}"),
                });
                self.list_dir(cwd).await;
            }
            Err(error) => {
                self.emit(Event::Error(format!(
                    "falha ao criar pasta {path}: {error}"
                )));
            }
        }
    }

    async fn create_file(&mut self, path: RemotePath) {
        let Some(browser) = self.browser.as_mut() else {
            self.emit(Event::Error("não conectado".to_owned()));
            return;
        };
        let result = browser.session.create_empty_file(&path).await;
        let cwd = browser.cwd.clone();
        match result {
            Ok(()) => {
                self.emit(Event::Log {
                    level: LogLevel::Info,
                    message: format!("arquivo criado: {path}"),
                });
                self.list_dir(cwd).await;
            }
            Err(error) => {
                self.emit(Event::Error(format!(
                    "falha ao criar arquivo {path}: {error}"
                )));
            }
        }
    }

    async fn rename_remote(&mut self, from: RemotePath, to: RemotePath) {
        let Some(browser) = self.browser.as_mut() else {
            self.emit(Event::Error("não conectado".to_owned()));
            return;
        };
        let result = browser.session.rename(&from, &to).await;
        let cwd = browser.cwd.clone();
        match result {
            Ok(()) => {
                self.emit(Event::Log {
                    level: LogLevel::Info,
                    message: format!("renomeado: {from} → {to}"),
                });
                self.list_dir(cwd).await;
            }
            Err(error) => {
                self.emit(Event::Error(format!("falha ao renomear {from}: {error}")));
            }
        }
    }

    async fn move_remote(&mut self, items: Vec<RemotePath>, target_dir: RemotePath) {
        let Some(browser) = self.browser.as_mut() else {
            self.emit(Event::Error("não conectado".to_owned()));
            return;
        };
        let cwd = browser.cwd.clone();
        let mut moved = 0usize;
        for from in items {
            let name = from.file_name();
            if name.is_empty() {
                continue;
            }
            let Ok(to) = target_dir.join(name) else {
                continue;
            };
            if from == to || from == target_dir {
                continue;
            }
            match browser.session.rename(&from, &to).await {
                Ok(()) => moved += 1,
                Err(error) => {
                    self.emit(Event::Error(format!("falha ao mover {from}: {error}")));
                    break;
                }
            }
        }
        if moved > 0 {
            self.emit(Event::Log {
                level: LogLevel::Info,
                message: format!("{moved} item(ns) movido(s) para {target_dir}"),
            });
            self.list_dir(cwd).await;
        }
    }

    async fn delete_remote(&mut self, items: Vec<(RemotePath, bool)>) {
        let Some(browser) = self.browser.as_mut() else {
            self.emit(Event::Error("não conectado".to_owned()));
            return;
        };
        let cwd = browser.cwd.clone();
        let mut deleted = 0usize;
        for (path, is_dir) in items {
            if let Err(error) = delete_remote_entry(&mut browser.session, &path, is_dir).await {
                self.emit(Event::Error(format!("falha ao excluir {path}: {error}")));
                break;
            }
            deleted += 1;
        }
        if deleted > 0 {
            self.emit(Event::Log {
                level: LogLevel::Info,
                message: format!("{deleted} item(ns) excluído(s)"),
            });
            self.list_dir(cwd).await;
        }
    }

    async fn chmod_remote(&mut self, path: RemotePath, mode: u32) {
        let Some(browser) = self.browser.as_mut() else {
            self.emit(Event::Error("não conectado".to_owned()));
            return;
        };
        let result = browser.session.chmod(&path, mode).await;
        let cwd = browser.cwd.clone();
        match result {
            Ok(()) => {
                self.emit(Event::Log {
                    level: LogLevel::Info,
                    message: format!("permissões atualizadas: {path} ({mode:04o})"),
                });
                self.list_dir(cwd).await;
            }
            Err(error) => {
                self.emit(Event::Error(format!(
                    "falha ao alterar permissões de {path}: {error}"
                )));
            }
        }
    }

    async fn download_for_edit(&mut self, remote: RemotePath, local_path: PathBuf) {
        let Some(browser) = self.browser.as_mut() else {
            self.emit(Event::Error("não conectado".to_owned()));
            return;
        };
        let cancel = tokio_util::sync::CancellationToken::new();
        match browser
            .session
            .download(&remote, &local_path, 0, &cancel, |_| {})
            .await
        {
            Ok(_) => {
                self.emit(Event::EditReady {
                    local_path,
                    remote_dir: remote.parent(),
                });
            }
            Err(error) => {
                self.emit(Event::Error(format!(
                    "falha ao baixar para edição: {error}"
                )));
            }
        }
    }

    fn enqueue_downloads(&mut self, remote: Vec<RemotePath>, local_dir: &Path) {
        let Some(browser) = self.browser.as_ref() else {
            self.emit(Event::Error("não conectado".to_owned()));
            return;
        };

        let mut items = Vec::with_capacity(remote.len());
        for path in remote {
            let name = path.file_name().to_owned();
            if name.is_empty() {
                continue;
            }
            let size = self
                .last_entries
                .iter()
                .find(|entry| entry.path == path)
                .map(|entry| entry.size);
            items.push(make_item(
                browser.site.id,
                Direction::Download,
                local_dir.join(&name).to_string_lossy().into_owned(),
                path.as_str().to_owned(),
                size,
            ));
        }

        self.persist_new_items(items);
    }

    fn enqueue_uploads(&mut self, local: Vec<PathBuf>, remote_dir: &RemotePath) {
        let Some(browser) = self.browser.as_ref() else {
            self.emit(Event::Error("não conectado".to_owned()));
            return;
        };

        let mut items = Vec::with_capacity(local.len());
        for path in local {
            let Some(name) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            let Ok(remote) = remote_dir.join(&name) else {
                continue;
            };
            let size = std::fs::metadata(&path).ok().map(|metadata| metadata.len());
            items.push(make_item(
                browser.site.id,
                Direction::Upload,
                path.to_string_lossy().into_owned(),
                remote.as_str().to_owned(),
                size,
            ));
        }

        self.persist_new_items(items);
    }

    fn persist_new_items(&mut self, items: Vec<QueueItem>) {
        if items.is_empty() {
            return;
        }
        match self.store.enqueue(items) {
            Ok(items) => {
                for item in &items {
                    self.queue.insert(item.id, row_of(item));
                }
                self.emit_queue();
                self.engine.notify_new_work();
            }
            Err(error) => self.emit(Event::Error(format!("falha ao enfileirar: {error}"))),
        }
    }

    fn find_item(&self, id: ItemId) -> Option<QueueItem> {
        self.store
            .items()
            .ok()?
            .into_iter()
            .find(|item| item.id == id)
    }

    fn clear_finished(&mut self) {
        let finished: Vec<ItemId> = self
            .queue
            .iter()
            .filter(|(_, row)| row.state.is_terminal())
            .map(|(id, _)| *id)
            .collect();
        for id in finished {
            let _ = self.store.remove_item(id);
            self.queue.remove(&id);
        }
        self.emit_queue();
    }

    fn save_site(&mut self, mut site: Site, password: Option<String>) {
        site.updated_at = now();
        if site.created_at == 0 {
            site.created_at = site.updated_at;
        }
        if password.as_deref().is_some_and(|value| !value.is_empty()) {
            site.credential_ref = Some(site.id.to_string());
        }
        if let Err(error) = self.store.upsert_site(&site) {
            self.emit(Event::Error(error.to_string()));
            return;
        }
        if let Some(password) = password {
            if !password.is_empty() {
                match keyring::Entry::new(KEYRING_SERVICE, &site.id.to_string()) {
                    Ok(entry) => {
                        if let Err(error) = entry.set_password(&password) {
                            self.emit(Event::Error(format!("falha ao salvar credencial: {error}")));
                        }
                    }
                    Err(error) => {
                        self.emit(Event::Error(format!("falha no cofre: {error}")));
                    }
                }
            }
            self.engine.set_credentials(&site, Some(password));
        }
        self.emit_sites();
    }

    fn delete_site(&mut self, id: SiteId) {
        if let Err(error) = self.store.remove_site(id) {
            self.emit(Event::Error(error.to_string()));
            return;
        }
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, &id.to_string()) {
            let _ = entry.delete_credential();
        }
        self.engine.forget_credentials(id);
        self.reload_queue();
        self.emit_sites();
    }

    fn emit_sites(&self) {
        match self.store.sites() {
            Ok(sites) => self.emit(Event::Sites(sites)),
            Err(error) => self.emit(Event::Error(error.to_string())),
        }
    }

    /// Registra o uso do site para a lista de recentes e republica a lista.
    fn record_recent(&self, site: &Site) {
        let recent = RecentConnection {
            site_id: site.id,
            host: site.host.clone(),
            port: site.port,
            protocol: site.protocol,
            username: site.username.clone(),
            site_name: site.name.clone(),
            last_used_at: now(),
        };
        if let Err(error) = self.store.record_recent(&recent) {
            warn!(%error, "não foi possível registrar conexão recente");
        }
        self.emit_recents();
    }

    fn emit_recents(&self) {
        match self.store.recents(12) {
            Ok(recents) => self.emit(Event::Recents(recents)),
            Err(error) => self.emit(Event::Error(error.to_string())),
        }
    }

    fn emit_history(&self) {
        match self.store.history(200) {
            Ok(history) => self.emit(Event::History(history)),
            Err(error) => self.emit(Event::Error(error.to_string())),
        }
    }

    fn reload_queue(&mut self) {
        match self.store.items() {
            Ok(items) => {
                self.queue = items.iter().map(|item| (item.id, row_of(item))).collect();
                self.emit_queue();
            }
            Err(error) => self.emit(Event::Error(error.to_string())),
        }
    }

    fn emit_queue(&self) {
        let mut rows: Vec<QueueRow> = self.queue.values().cloned().collect();
        rows.sort_by_key(|row| row.id);
        self.emit(Event::Queue(rows));
    }

    async fn handle_engine_event(&mut self, event: EngineEvent) {
        match event {
            EngineEvent::StateChanged {
                item_id,
                state,
                message,
            } => {
                let mut completed_upload_path: Option<String> = None;
                let mut completed_download = false;
                if let Some(row) = self.queue.get_mut(&item_id) {
                    row.state = state;
                    row.error = message;
                    if state == TransferState::Completed {
                        if let Some(total) = row.total {
                            row.bytes_done = total;
                        }
                        if row.direction == "upload" {
                            completed_upload_path = Some(row.remote_path.clone());
                        } else if row.direction == "download" {
                            completed_download = true;
                        }
                    }
                    if !matches!(state, TransferState::Running | TransferState::Checking) {
                        row.bytes_per_second = 0;
                    }
                } else {
                    self.reload_queue();
                }
                self.emit_queue();

                if state.is_terminal()
                    && let Some(item) = self.find_item(item_id)
                {
                    if let Err(error) = self.store.record_history(&item) {
                        warn!(%error, "falha ao gravar histórico da transferência");
                    } else {
                        self.emit_history();
                    }
                }

                if let Some(remote_path) = completed_upload_path
                    && let Some(browser) = &self.browser
                    && RemotePath::parse(&remote_path)
                        .is_ok_and(|path| path.parent() == browser.cwd)
                {
                    let cwd = browser.cwd.clone();
                    self.list_dir(cwd).await;
                }
                if completed_download {
                    self.emit(Event::LocalChanged);
                }
            }
            EngineEvent::Progress(ProgressUpdate {
                item_id,
                bytes_done,
                total,
                bytes_per_second,
                ..
            }) => {
                if let Some(row) = self.queue.get_mut(&item_id) {
                    row.bytes_done = bytes_done;
                    row.total = total.or(row.total);
                    row.bytes_per_second = bytes_per_second;
                }
                self.emit(Event::Progress {
                    item_id,
                    bytes_done,
                    total,
                    bytes_per_second,
                });
            }
            EngineEvent::Log { level, message } => {
                let level = match level {
                    EngineLogLevel::Info => LogLevel::Info,
                    EngineLogLevel::Warn => LogLevel::Warn,
                    EngineLogLevel::Error => LogLevel::Error,
                };
                self.emit(Event::Log { level, message });
            }
            EngineEvent::QueueChanged => self.reload_queue(),
        }
    }
}

fn delete_remote_entry<'a>(
    session: &'a mut FtpSession,
    path: &'a RemotePath,
    is_dir: bool,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = filersk_protocol::Result<()>> + 'a>> {
    Box::pin(async move {
        if !is_dir {
            return session.remove_file(path).await;
        }
        if session.remove_dir(path).await.is_ok() {
            return Ok(());
        }
        let entries = session.list(path).await?;
        for entry in entries {
            delete_remote_entry(session, &entry.path, entry.is_dir()).await?;
        }
        session.remove_dir(path).await
    })
}

fn make_item(
    site_id: SiteId,
    direction: Direction,
    local_path: String,
    remote_path: String,
    size: Option<u64>,
) -> QueueItem {
    let timestamp = now();
    QueueItem {
        id: ItemId::new(),
        batch_id: None,
        site_id,
        direction,
        local_path,
        remote_path,
        seq: 0,
        size_bytes: size,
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
        created_at: timestamp,
        updated_at: timestamp,
    }
}

fn row_of(item: &QueueItem) -> QueueRow {
    let name = item
        .local_path
        .rsplit(['/', '\\'])
        .next()
        .filter(|segment| !segment.is_empty())
        .map_or_else(|| item.remote_path.clone(), str::to_owned);
    QueueRow {
        id: item.id,
        name,
        remote_path: item.remote_path.clone(),
        direction: item.direction.as_str(),
        state: item.state,
        bytes_done: item.bytes_done,
        total: item.size_bytes,
        bytes_per_second: 0,
        error: item.error_message.clone(),
    }
}

fn sort_entries(entries: &mut [Entry]) {
    entries.sort_by(|a, b| {
        b.is_dir()
            .cmp(&a.is_dir())
            .then_with(|| natord_compare(&a.name, &b.name))
    });
}

fn natord_compare(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}

/// Lê a senha salva para um site.
#[must_use]
pub fn load_password(site_id: SiteId) -> Option<String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, &site_id.to_string()).ok()?;
    entry.get_password().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_use_local_appdata() {
        let paths = AppPaths::resolve();
        assert!(paths.data_dir.ends_with("FileRSK"));
        assert!(paths.database().ends_with("queue.db"));
    }

    #[test]
    fn rows_have_display_name() {
        let item = make_item(
            SiteId::new(),
            Direction::Download,
            "C:\\tmp\\arquivo.txt".into(),
            "/remoto/arquivo.txt".into(),
            Some(10),
        );
        let row = row_of(&item);
        assert_eq!(row.name, "arquivo.txt");
        assert_eq!(row.direction, "download");
        assert_eq!(row.progress(), Some(0.0));
    }

    #[test]
    fn entries_sort_dirs_first() {
        let mut entries = vec![
            Entry::new(
                Arc::from("b.txt"),
                RemotePath::parse("/b.txt").expect("válido"),
                filersk_domain::EntryKind::File,
                1,
                None,
            ),
            Entry::new(
                Arc::from("a"),
                RemotePath::parse("/a").expect("válido"),
                filersk_domain::EntryKind::Directory,
                0,
                None,
            ),
        ];
        sort_entries(&mut entries);
        assert!(entries[0].is_dir());
    }
}
