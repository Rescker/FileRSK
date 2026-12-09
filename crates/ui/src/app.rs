//! Janela principal do FileRSK.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, Align, CornerRadius, Layout, Margin, RichText, Sense, Stroke};
use filersk_app::{AppHandle, Command, Event, LogLevel, QueueRow};
use filersk_domain::{
    Direction, Entry, HistoryEntry, ItemId, RecentConnection, RemotePath, Site, SiteId,
    TransferState,
};

use crate::assets;
use crate::dirview::{
    self, DirModel, DirRow, InlineCreate, InlineRename, TableCommand, TableContext, TableEdit,
    TableEvent,
};
use crate::i18n::{self, Lang, UiPrefs, tr};
use crate::theme::Theme;
use crate::widgets;

const LOG_CAPACITY: usize = 2_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PaneKind {
    Local,
    Remote,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LogFilter {
    All,
    Info,
    Warn,
    Error,
}

impl LogFilter {
    fn matches(self, level: LogLevel) -> bool {
        match self {
            Self::All => true,
            Self::Info => level == LogLevel::Info,
            Self::Warn => level == LogLevel::Warn,
            Self::Error => level == LogLevel::Error,
        }
    }
}

struct LocalEntry {
    name: Arc<str>,
    path: PathBuf,
    is_dir: bool,
    size: u64,
    modified: Option<i64>,
    size_text: Arc<str>,
    date_text: Arc<str>,
}

impl DirRow for LocalEntry {
    fn name(&self) -> &str {
        &self.name
    }
    fn is_dir(&self) -> bool {
        self.is_dir
    }
    fn size(&self) -> u64 {
        self.size
    }
    fn modified(&self) -> Option<i64> {
        self.modified
    }
    fn size_text(&self) -> &str {
        &self.size_text
    }
    fn date_text(&self) -> &str {
        &self.date_text
    }
}

impl DirRow for Entry {
    fn name(&self) -> &str {
        &self.name
    }
    fn is_dir(&self) -> bool {
        Entry::is_dir(self)
    }
    fn size(&self) -> u64 {
        self.size
    }
    fn modified(&self) -> Option<i64> {
        self.modified
    }
    fn size_text(&self) -> &str {
        &self.size_text
    }
    fn date_text(&self) -> &str {
        &self.date_text
    }
}

struct LocalPane {
    path: PathBuf,
    path_edit: String,
    model: DirModel<LocalEntry>,
    filter: String,
}

struct RemotePane {
    path: RemotePath,
    model: DirModel<Entry>,
    filter: String,
    loading: bool,
}

struct ConnectForm {
    host: String,
    port: String,
    username: String,
    password: String,
    show_password: bool,
    protocol: filersk_domain::Protocol,
    site_name: String,
}

impl Default for ConnectForm {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: "21".to_owned(),
            username: "anonymous".to_owned(),
            password: String::new(),
            show_password: false,
            protocol: filersk_domain::Protocol::Ftp,
            site_name: String::new(),
        }
    }
}

#[derive(Clone)]
struct ConnectedInfo {
    site_name: String,
    host: String,
    port: u16,
    tls: bool,
}

struct LogLine {
    level: LogLevel,
    message: String,
}

#[derive(Clone)]
struct DragFiles {
    source: PaneKind,
    local_items: Vec<(PathBuf, bool)>,
    remote_items: Vec<(RemotePath, bool)>,
    label: String,
}

enum RenameTarget {
    Local(PathBuf),
    Remote(RemotePath),
}

struct InlineRenameState {
    pane: PaneKind,
    target: RenameTarget,
    original_name: String,
    inline: InlineRename,
}

enum DeleteItems {
    Local(Vec<(PathBuf, bool)>),
    Remote(Vec<(RemotePath, bool)>),
}

struct DeleteDialog {
    items: DeleteItems,
    summary: String,
    has_dirs: bool,
}

enum PropertiesTarget {
    Local {
        path: PathBuf,
        readonly: bool,
    },
    Remote {
        path: RemotePath,
        mode: u32,
        octal_input: String,
        server_reported: bool,
    },
}

struct PropertiesDialog {
    name: String,
    location: String,
    kind: String,
    size: String,
    modified: String,
    target: PropertiesTarget,
}

struct InlineCreateState {
    pane: PaneKind,
    inline: InlineCreate,
}

struct CutClipboard {
    source: PaneKind,
    local_dir: PathBuf,
    remote_dir: RemotePath,
    local_items: Vec<(PathBuf, bool)>,
    remote_items: Vec<(RemotePath, bool)>,
    names: BTreeSet<String>,
}

enum UndoAction {
    LocalMoves(Vec<(PathBuf, PathBuf)>),
    RemoteMoves(Vec<(RemotePath, RemotePath)>),
}

#[derive(Default)]
struct TypeAheadState {
    query: String,
    last_at: Option<std::time::Instant>,
}

struct UpdateBanner {
    version: String,
    url: String,
    slide: f32,
}

/// Estado da aplicação de UI.
#[expect(
    clippy::struct_excessive_bools,
    reason = "flags independentes de painéis e do ciclo da fila"
)]
pub struct FileRskApp {
    handle: AppHandle,
    events: std::sync::mpsc::Receiver<Event>,
    theme: Theme,
    target_dark: bool,
    theme_blend: f32,
    lang: Lang,
    file_icons: crate::icons::FileIconCache,
    logo_dark: egui::TextureHandle,
    logo_light: egui::TextureHandle,
    local: LocalPane,
    remote: RemotePane,
    queue: Vec<QueueRow>,
    history: Vec<HistoryEntry>,
    sites: Vec<Site>,
    recents: Vec<RecentConnection>,
    connected: Option<ConnectedInfo>,
    logs: VecDeque<LogLine>,
    log_filter: LogFilter,
    form: ConnectForm,
    show_log: bool,
    show_history: bool,
    show_sites: bool,
    show_settings: bool,
    show_queue: bool,
    show_save_site: bool,
    save_site_name: String,
    renaming_site: Option<(SiteId, String, bool)>,
    inline_rename: Option<InlineRenameState>,
    inline_create: Option<InlineCreateState>,
    delete_dialog: Option<DeleteDialog>,
    properties_dialog: Option<PropertiesDialog>,
    cut_clipboard: Option<CutClipboard>,
    undo_stack: Vec<UndoAction>,
    type_ahead: TypeAheadState,
    update_banner: Option<UpdateBanner>,
    ignored_version: Option<String>,
    local_scroll_to: Option<usize>,
    remote_scroll_to: Option<usize>,
    drag_payload: Option<DragFiles>,
    local_hovered_dir: Option<usize>,
    remote_hovered_dir: Option<usize>,
    local_card_rect: Option<egui::Rect>,
    remote_card_rect: Option<egui::Rect>,
    last_pointer_pos: Option<egui::Pos2>,
    os_drop: Option<crate::win_dnd::OsDropReceiver>,
    os_hover_pos: Option<egui::Pos2>,
    next_edit_id: u64,
    edit_watcher: EditWatcher,
    active: PaneKind,
    status: String,
    error: Option<String>,
    queue_running: bool,
    max_concurrent: usize,
}

impl FileRskApp {
    /// Cria a janela e dispara o núcleo.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let repaint: Arc<dyn Fn() + Send + Sync> = {
            let ctx = ctx.clone();
            Arc::new(move || ctx.request_repaint())
        };
        let (handle, events) =
            AppHandle::spawn(filersk_app::Config::default(), Arc::clone(&repaint));

        let prefs = i18n::load_prefs();
        let theme = if prefs.dark {
            Theme::dark()
        } else {
            Theme::light()
        };
        crate::icons::install(&ctx);
        apply_theme(&ctx, theme);
        let logos = assets::load_logos(&ctx);

        let local_path = i18n::default_local_dir();
        let path_edit = local_path.to_string_lossy().into_owned();
        let mut app = Self {
            handle,
            events,
            theme,
            target_dark: prefs.dark,
            theme_blend: if prefs.dark { 1.0 } else { 0.0 },
            lang: prefs.lang,
            file_icons: crate::icons::FileIconCache::new(),
            logo_dark: logos.0,
            logo_light: logos.1,
            local: LocalPane {
                path: local_path,
                path_edit,
                model: DirModel::default(),
                filter: String::new(),
            },
            remote: RemotePane {
                path: RemotePath::root(),
                model: DirModel::default(),
                filter: String::new(),
                loading: false,
            },
            queue: Vec::new(),
            history: Vec::new(),
            sites: Vec::new(),
            recents: Vec::new(),
            connected: None,
            logs: VecDeque::with_capacity(LOG_CAPACITY),
            log_filter: LogFilter::All,
            form: ConnectForm::default(),
            show_log: false,
            show_history: false,
            show_sites: false,
            show_settings: false,
            show_queue: true,
            show_save_site: false,
            save_site_name: String::new(),
            renaming_site: None,
            inline_rename: None,
            inline_create: None,
            delete_dialog: None,
            properties_dialog: None,
            cut_clipboard: None,
            undo_stack: Vec::new(),
            type_ahead: TypeAheadState::default(),
            update_banner: None,
            ignored_version: prefs.ignored_version,
            local_scroll_to: None,
            remote_scroll_to: None,
            drag_payload: None,
            local_hovered_dir: None,
            remote_hovered_dir: None,
            local_card_rect: None,
            remote_card_rect: None,
            last_pointer_pos: None,
            os_drop: crate::win_dnd::OsDropReceiver::register(cc),
            os_hover_pos: None,
            next_edit_id: 1,
            edit_watcher: EditWatcher::new(Arc::clone(&repaint)),
            active: PaneKind::Local,
            status: String::new(),
            error: None,
            queue_running: true,
            max_concurrent: 4,
        };
        app.reload_local();
        app.handle.send(Command::LoadSites);
        app.handle.send(Command::LoadRecents);
        app
    }

    fn reload_local(&mut self) {
        self.local.model.set_entries(read_local(&self.local.path));
    }

    fn navigate_local(&mut self, path: PathBuf) {
        if self.local.path != path {
            self.local.model.clear_selection();
            self.local.path = path;
        }
        self.local.path_edit = self.local.path.to_string_lossy().into_owned();
        self.reload_local();
    }

    fn drain_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Connected {
                    site_name,
                    host,
                    port,
                    tls,
                    cwd,
                } => {
                    self.connected = Some(ConnectedInfo {
                        site_name,
                        host: host.clone(),
                        port,
                        tls,
                    });
                    self.remote.path = cwd;
                    self.remote.loading = true;
                    self.status = match self.lang {
                        Lang::PtBr => format!("Conectado a {host}:{port}"),
                        Lang::En => format!("Connected to {host}:{port}"),
                    };
                    self.form.password.clear();
                    self.active = PaneKind::Remote;
                }
                Event::Disconnected => {
                    self.connected = None;
                    self.remote.model.set_entries(Vec::new());
                    self.remote.model.clear_selection();
                    self.remote.path = RemotePath::root();
                    self.remote.loading = false;
                    self.edit_watcher.clear();
                    tr(self.lang, "Desconectado", "Disconnected").clone_into(&mut self.status);
                }
                Event::Listing { path, entries } => {
                    if self.remote.path != path {
                        self.remote.model.clear_selection();
                    }
                    self.remote.path = path;
                    self.remote.model.set_entries(entries);
                    self.remote.loading = false;
                }
                Event::LocalChanged => self.reload_local(),
                Event::EditReady {
                    local_path,
                    remote_dir,
                } => self.open_downloaded_for_edit(&local_path, remote_dir),
                Event::Queue(rows) => self.queue = rows,
                Event::Progress {
                    item_id,
                    bytes_done,
                    total,
                    bytes_per_second,
                } => {
                    if let Some(row) = self.queue.iter_mut().find(|row| row.id == item_id) {
                        row.bytes_done = bytes_done;
                        row.total = total.or(row.total);
                        row.bytes_per_second = bytes_per_second;
                    }
                }
                Event::Log { level, message } => self.push_log(level, message),
                Event::Sites(sites) => self.sites = sites,
                Event::Recents(recents) => self.recents = recents,
                Event::History(history) => self.history = history,
                Event::UpdateAvailable { version, url } => {
                    if self.ignored_version.as_deref() != Some(&version) {
                        self.update_banner = Some(UpdateBanner {
                            version,
                            url,
                            slide: 0.0,
                        });
                    }
                }
                Event::Error(message) => {
                    self.remote.loading = false;
                    if self.connected.is_none() && self.status.starts_with("Conectando") {
                        "Falha na conexão".clone_into(&mut self.status);
                    }
                    self.error = Some(message.clone());
                    self.push_log(LogLevel::Error, message);
                }
            }
        }
    }

    fn push_log(&mut self, level: LogLevel, message: String) {
        if self.logs.len() == LOG_CAPACITY {
            self.logs.pop_front();
        }
        self.logs.push_back(LogLine { level, message });
    }

    fn build_site(&self, name_override: Option<&str>) -> Result<Site, String> {
        let host = self.form.host.trim();
        if host.is_empty() {
            return Err(tr(self.lang, "Informe o host.", "Please enter a host.").to_owned());
        }
        let port = self
            .form
            .port
            .trim()
            .parse::<u16>()
            .unwrap_or_else(|_| self.form.protocol.default_port());

        let mut name = self.form.site_name.trim().to_owned();
        if let Some(provided) = name_override {
            let provided = provided.trim();
            if !provided.is_empty() {
                provided.clone_into(&mut name);
            }
        }
        if name.is_empty() {
            host.clone_into(&mut name);
        }

        let mut site =
            Site::new(name, self.form.protocol, host).map_err(|error| error.to_string())?;
        site.port = port;
        let username = self.form.username.trim();
        site.username = if username.is_empty() {
            None
        } else {
            Some(username.to_owned())
        };
        site.initial_local_dir = Some(self.local.path.to_string_lossy().into_owned());
        site.initial_remote_dir = Some(self.remote.path.as_str().to_owned());
        Ok(site)
    }

    fn connect(&mut self) {
        let site = match self.build_site(None) {
            Ok(site) => site,
            Err(message) => {
                self.error = Some(message);
                return;
            }
        };
        let password = self.form.password.clone();
        self.send_connect(site, password);
    }

    fn send_connect(&mut self, site: Site, password: String) {
        self.status = match self.lang {
            Lang::PtBr => format!("Conectando a {}:{}…", site.host, site.port),
            Lang::En => format!("Connecting to {}:{}…", site.host, site.port),
        };
        self.remote.loading = true;
        self.handle.send(Command::Connect {
            site,
            password,
            remote_dir: None,
        });
    }

    fn fill_form_from_site(&mut self, site: &Site) {
        self.form.host.clone_from(&site.host);
        self.form.port = site.port.to_string();
        self.form.username = site
            .username
            .clone()
            .unwrap_or_else(|| "anonymous".to_owned());
        self.form.protocol = site.protocol;
        self.form.site_name.clone_from(&site.name);
    }

    fn connect_saved(&mut self, site: Site) {
        let password = filersk_app::core_password(site.id).unwrap_or_default();
        self.fill_form_from_site(&site);
        self.form.password.clone_from(&password);
        self.send_connect(site, password);
    }

    fn connect_recent(&mut self, recent: &RecentConnection) {
        let saved = self
            .sites
            .iter()
            .find(|site| site.id == recent.site_id)
            .or_else(|| {
                self.sites.iter().find(|site| {
                    site.host == recent.host
                        && site.port == recent.port
                        && site.protocol == recent.protocol
                        && site.username == recent.username
                })
            })
            .cloned();
        let password = saved
            .as_ref()
            .and_then(|site| filersk_app::core_password(site.id))
            .or_else(|| filersk_app::core_password(recent.site_id))
            .unwrap_or_default();

        self.form.host.clone_from(&recent.host);
        self.form.port = recent.port.to_string();
        self.form.username = recent
            .username
            .clone()
            .unwrap_or_else(|| "anonymous".to_owned());
        self.form.protocol = recent.protocol;
        self.form.site_name.clone_from(&recent.site_name);
        self.form.password.clone_from(&password);

        let anonymous = recent
            .username
            .as_deref()
            .is_none_or(|user| user == "anonymous");
        if password.is_empty() && !anonymous {
            // Sem credencial salva, religar exige senha: preenche tudo e aponta o campo.
            self.status = match self.lang {
                Lang::PtBr => format!(
                    "Informe a senha de {} e clique em Conectar",
                    recent.display_target()
                ),
                Lang::En => format!(
                    "Enter the password for {} and click Connect",
                    recent.display_target()
                ),
            };
            self.show_sites = false;
            return;
        }

        let site = if let Some(site) = saved {
            site
        } else {
            let mut site = match Site::new(
                recent.site_name.clone(),
                recent.protocol,
                recent.host.clone(),
            ) {
                Ok(site) => site,
                Err(error) => {
                    self.error = Some(error.to_string());
                    return;
                }
            };
            site.port = recent.port;
            site.username.clone_from(&recent.username);
            site
        };
        self.send_connect(site, password);
    }

    fn open_save_dialog(&mut self) {
        if self.form.host.trim().is_empty() {
            self.error = Some(
                tr(
                    self.lang,
                    "Informe o host antes de salvar a conexão.",
                    "Please enter a host before saving the connection.",
                )
                .to_owned(),
            );
            return;
        }
        self.save_site_name = if self.form.site_name.trim().is_empty() {
            self.form.host.trim().to_owned()
        } else {
            self.form.site_name.trim().to_owned()
        };
        self.show_sites = false;
        self.show_save_site = true;
    }

    fn save_site(&mut self) {
        let name = self.save_site_name.clone();
        let mut site = match self.build_site(Some(&name)) {
            Ok(site) => site,
            Err(message) => {
                self.error = Some(message);
                return;
            }
        };
        // Salvar de novo o mesmo perfil atualiza em vez de duplicar.
        if let Some(existing) = self.sites.iter().find(|saved| {
            saved.host.eq_ignore_ascii_case(&site.host)
                && saved.port == site.port
                && saved.protocol == site.protocol
                && saved.username == site.username
        }) {
            site.id = existing.id;
            site.created_at = existing.created_at;
            site.credential_ref.clone_from(&existing.credential_ref);
        }
        let password = if self.form.password.is_empty() {
            None
        } else {
            Some(self.form.password.clone())
        };
        self.handle.send(Command::SaveSite { site, password });
        self.form.site_name.clone_from(&self.save_site_name);
        "Conexão salva".clone_into(&mut self.status);
        self.show_save_site = false;
    }

    fn transfer_selection(&mut self) {
        let remote: Vec<RemotePath> = self
            .remote
            .model
            .iter_selected()
            .filter(|entry| !entry.is_dir())
            .map(|entry| entry.path.clone())
            .collect();
        if remote.is_empty() {
            return;
        }
        self.handle.send(Command::Download {
            remote,
            local_dir: self.local.path.clone(),
        });
    }

    fn upload_selection(&mut self) {
        let local: Vec<PathBuf> = self
            .local
            .model
            .iter_selected()
            .filter(|entry| !entry.is_dir)
            .map(|entry| entry.path.clone())
            .collect();
        if local.is_empty() {
            return;
        }
        self.handle.send(Command::Upload {
            local,
            remote_dir: self.remote.path.clone(),
        });
    }

    fn open_local_selected(&mut self) {
        let target = self
            .local
            .model
            .iter_selected()
            .next()
            .map(|entry| (entry.is_dir, entry.path.clone()));
        match target {
            Some((true, path)) => self.navigate_local(path),
            Some((false, _)) => self.upload_selection(),
            None => {}
        }
    }

    fn open_remote_selected(&mut self) {
        let target = self
            .remote
            .model
            .iter_selected()
            .next()
            .map(|entry| (entry.is_dir(), entry.path.clone()));
        match target {
            Some((true, path)) => {
                self.remote.loading = true;
                self.handle.send(Command::ListDir(path));
            }
            Some((false, _)) => self.transfer_selection(),
            None => {}
        }
    }

    fn edit_local_selected(&mut self) {
        let Some(entry) = self.local.model.iter_selected().next() else {
            return;
        };
        if entry.is_dir {
            self.navigate_local(entry.path.clone());
            return;
        }
        if let Err(error) = open_with_system(&entry.path) {
            self.error = Some(error);
        }
    }

    fn edit_remote_selected(&mut self) {
        if self.connected.is_none() {
            return;
        }
        let Some(entry) = self.remote.model.iter_selected().next() else {
            return;
        };
        if entry.is_dir() {
            self.remote.loading = true;
            self.handle.send(Command::ListDir(entry.path.clone()));
            return;
        }
        let name = entry.name().to_owned();
        if let Err(reason) = validate_entry_name(&name, true, self.lang) {
            self.error = Some(reason.to_owned());
            return;
        }
        let edit_id = self.next_edit_id;
        self.next_edit_id = self.next_edit_id.wrapping_add(1);
        let temp_dir = std::env::temp_dir()
            .join("filersk-edit")
            .join(format!("s-{edit_id}"));
        if let Err(error) = std::fs::create_dir_all(&temp_dir) {
            self.error = Some(format!("Falha ao preparar pasta temporária: {error}"));
            return;
        }
        let local_path = temp_dir.join(&name);
        self.status = match self.lang {
            Lang::PtBr => format!("Baixando {name} para edição…"),
            Lang::En => format!("Downloading {name} for editing…"),
        };
        self.handle.send(Command::DownloadForEdit {
            remote: entry.path.clone(),
            local_path,
        });
    }

    fn open_downloaded_for_edit(&mut self, local_path: &Path, remote_dir: RemotePath) {
        if let Err(error) = open_with_system(local_path) {
            self.error = Some(error);
            return;
        }
        let mtime = std::fs::metadata(local_path)
            .and_then(|m| m.modified())
            .ok();
        self.edit_watcher.watch(WatchedEdit {
            local_path: local_path.to_path_buf(),
            remote_dir,
            last_mtime: mtime,
        });
        let name = local_path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        self.status = match self.lang {
            Lang::PtBr => {
                format!("Editando {name} — alterações salvas serão reenviadas")
            }
            Lang::En => format!("Editing {name} — saved changes will auto-upload"),
        };
    }

    fn poll_edit_watcher(&mut self) {
        let changed = self.edit_watcher.poll();
        if changed.is_empty() || self.connected.is_none() {
            return;
        }
        for item in changed {
            let name = item
                .local_path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            self.status = match self.lang {
                Lang::PtBr => format!("Reenviando arquivo editado: {name}…"),
                Lang::En => format!("Re-uploading edited file: {name}…"),
            };
            self.handle.send(Command::Upload {
                local: vec![item.local_path],
                remote_dir: item.remote_dir,
            });
        }
    }

    fn handle_local_event(&mut self, ctx: &egui::Context, event: TableEvent) {
        self.active = PaneKind::Local;
        match event {
            TableEvent::Click {
                view,
                extend,
                toggle,
            } => self.local.model.click(view, extend, toggle),
            TableEvent::Open { view } => {
                self.local.model.select_only(view);
                self.open_local_selected();
            }
            TableEvent::DragStart { view } => self.start_drag(PaneKind::Local, view),
            TableEvent::RenameCommit => self.commit_inline_rename(),
            TableEvent::RenameCancel => self.inline_rename = None,
            TableEvent::CreateCommit => self.commit_inline_create(),
            TableEvent::CreateCancel => self.inline_create = None,
            TableEvent::Sort(key) => self.local.model.toggle_sort(key),
            TableEvent::Command { view, command } => {
                if !self.local.model.is_selected(view) {
                    self.local.model.select_only(view);
                }
                match command {
                    TableCommand::Open => self.open_local_selected(),
                    TableCommand::Edit => self.edit_local_selected(),
                    TableCommand::Transfer => self.upload_selection(),
                    TableCommand::Cut => self.cut_selection(),
                    TableCommand::Paste => self.paste_clipboard(),
                    TableCommand::Rename => self.start_inline_rename_view(PaneKind::Local, view),
                    TableCommand::Delete => self.open_delete_selected(),
                    TableCommand::CreateDir => self.open_create_inline(PaneKind::Local, true),
                    TableCommand::CreateFile => self.open_create_inline(PaneKind::Local, false),
                    TableCommand::Properties => self.open_properties(PaneKind::Local, view),
                    TableCommand::CopyName => {
                        if let Some((_, entry)) = self.local.model.row(view) {
                            ctx.copy_text(entry.name().to_owned());
                        }
                    }
                    TableCommand::SelectAll => self.local.model.select_all(),
                    TableCommand::Refresh => self.reload_local(),
                }
            }
        }
    }

    fn handle_remote_event(&mut self, ctx: &egui::Context, event: TableEvent) {
        self.active = PaneKind::Remote;
        match event {
            TableEvent::Click {
                view,
                extend,
                toggle,
            } => self.remote.model.click(view, extend, toggle),
            TableEvent::Open { view } => {
                self.remote.model.select_only(view);
                self.open_remote_selected();
            }
            TableEvent::DragStart { view } => self.start_drag(PaneKind::Remote, view),
            TableEvent::RenameCommit => self.commit_inline_rename(),
            TableEvent::RenameCancel => self.inline_rename = None,
            TableEvent::CreateCommit => self.commit_inline_create(),
            TableEvent::CreateCancel => self.inline_create = None,
            TableEvent::Sort(key) => self.remote.model.toggle_sort(key),
            TableEvent::Command { view, command } => {
                if !self.remote.model.is_selected(view) {
                    self.remote.model.select_only(view);
                }
                match command {
                    TableCommand::Open => self.open_remote_selected(),
                    TableCommand::Edit => self.edit_remote_selected(),
                    TableCommand::Transfer => self.transfer_selection(),
                    TableCommand::Cut => self.cut_selection(),
                    TableCommand::Paste => self.paste_clipboard(),
                    TableCommand::Rename => self.start_inline_rename_view(PaneKind::Remote, view),
                    TableCommand::Delete => self.open_delete_selected(),
                    TableCommand::CreateDir => self.open_create_inline(PaneKind::Remote, true),
                    TableCommand::CreateFile => self.open_create_inline(PaneKind::Remote, false),
                    TableCommand::Properties => self.open_properties(PaneKind::Remote, view),
                    TableCommand::CopyName => {
                        if let Some((_, entry)) = self.remote.model.row(view) {
                            ctx.copy_text(entry.path.as_str().to_owned());
                        }
                    }
                    TableCommand::SelectAll => self.remote.model.select_all(),
                    TableCommand::Refresh => {
                        let path = self.remote.path.clone();
                        self.remote.loading = true;
                        self.handle.send(Command::ListDir(path));
                    }
                }
            }
        }
    }

    fn has_open_modal(&self) -> bool {
        self.delete_dialog.is_some()
            || self.properties_dialog.is_some()
            || self.show_save_site
            || self.show_settings
            || self.show_history
            || self.error.is_some()
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.has_open_modal() || ctx.egui_wants_keyboard_input() {
            return;
        }
        let keys = Shortcuts::read(ctx);

        if keys.select_all {
            match self.active {
                PaneKind::Local => self.local.model.select_all(),
                PaneKind::Remote => self.remote.model.select_all(),
            }
        }
        if keys.escape && self.drag_payload.take().is_none() && self.cut_clipboard.take().is_none()
        {
            match self.active {
                PaneKind::Local => self.local.model.clear_selection(),
                PaneKind::Remote => self.remote.model.clear_selection(),
            }
        }
        if keys.cut {
            self.cut_selection();
        }
        if keys.paste {
            self.paste_clipboard();
        }
        if keys.undo {
            self.undo_last_action();
        }
        if keys.rename {
            self.open_rename_selected();
        }
        if keys.delete {
            self.open_delete_selected();
        }
        self.handle_navigation_shortcuts(&keys);
        if keys.tab {
            self.active = match self.active {
                PaneKind::Local => PaneKind::Remote,
                PaneKind::Remote => PaneKind::Local,
            };
        }
        if keys.refresh {
            match self.active {
                PaneKind::Local => self.reload_local(),
                PaneKind::Remote => {
                    let path = self.remote.path.clone();
                    self.remote.loading = true;
                    self.handle.send(Command::ListDir(path));
                }
            }
        }
        if keys.enter {
            match self.active {
                PaneKind::Local => self.open_local_selected(),
                PaneKind::Remote => self.open_remote_selected(),
            }
        }
        if keys.toggle_queue {
            self.queue_running = !self.queue_running;
            self.handle
                .send(Command::SetQueueRunning(self.queue_running));
        }
        if keys.save_site {
            self.open_save_dialog();
        }
        self.handle_type_ahead(ctx);
    }

    fn handle_type_ahead(&mut self, ctx: &egui::Context) {
        let text: String = ctx.input(|input| {
            if input.modifiers.command || input.modifiers.ctrl || input.modifiers.alt {
                return String::new();
            }
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Text(value) => Some(value.as_str()),
                    _ => None,
                })
                .collect()
        });
        let filtered: String = text.chars().filter(|c| !c.is_control()).collect();
        if filtered.is_empty() {
            return;
        }
        let now = std::time::Instant::now();
        let expired = self
            .type_ahead
            .last_at
            .is_none_or(|prev| now.duration_since(prev).as_millis() > 800);
        if expired {
            self.type_ahead.query.clear();
        }
        self.type_ahead.last_at = Some(now);

        let same_single =
            filtered.chars().count() == 1 && self.type_ahead.query.eq_ignore_ascii_case(&filtered);
        let cycle = if same_single {
            true
        } else {
            self.type_ahead.query.push_str(&filtered);
            false
        };

        let query = self.type_ahead.query.clone();
        match self.active {
            PaneKind::Local => {
                self.local_scroll_to = self.local.model.type_ahead_match(&query, cycle);
            }
            PaneKind::Remote => {
                if self.connected.is_some() {
                    self.remote_scroll_to = self.remote.model.type_ahead_match(&query, cycle);
                }
            }
        }
    }

    fn handle_navigation_shortcuts(&mut self, keys: &Shortcuts) {
        if keys.up {
            match self.active {
                PaneKind::Local => self.local.model.move_cursor(-1, keys.shift),
                PaneKind::Remote => self.remote.model.move_cursor(-1, keys.shift),
            }
        }
        if keys.down {
            match self.active {
                PaneKind::Local => self.local.model.move_cursor(1, keys.shift),
                PaneKind::Remote => self.remote.model.move_cursor(1, keys.shift),
            }
        }
        if keys.page_up {
            match self.active {
                PaneKind::Local => self.local.model.move_cursor(-10, keys.shift),
                PaneKind::Remote => self.remote.model.move_cursor(-10, keys.shift),
            }
        }
        if keys.page_down {
            match self.active {
                PaneKind::Local => self.local.model.move_cursor(10, keys.shift),
                PaneKind::Remote => self.remote.model.move_cursor(10, keys.shift),
            }
        }
        if keys.home {
            match self.active {
                PaneKind::Local => self.local.model.move_to_edge(false, keys.shift),
                PaneKind::Remote => self.remote.model.move_to_edge(false, keys.shift),
            }
        }
        if keys.end {
            match self.active {
                PaneKind::Local => self.local.model.move_to_edge(true, keys.shift),
                PaneKind::Remote => self.remote.model.move_to_edge(true, keys.shift),
            }
        }
    }

    fn recent_menu(&mut self, ui: &mut egui::Ui) {
        let mut chosen: Option<RecentConnection> = None;
        let mut clear = false;
        let count = self.recents.len();
        let lang = self.lang;
        let title = if count == 0 {
            widgets::icon_text(
                crate::icons::CLOCK_COUNTER_CLOCKWISE,
                tr(lang, "Recentes", "Recents"),
            )
        } else {
            widgets::icon_text(
                crate::icons::CLOCK_COUNTER_CLOCKWISE,
                &format!("{} ({count})", tr(lang, "Recentes", "Recents")),
            )
        };
        let button = egui::Button::new(RichText::new(title).size(12.0)).frame(false);
        egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
            ui.set_min_width(300.0);
            if self.recents.is_empty() {
                ui.label(
                    RichText::new(tr(lang, "Nenhuma conexão recente", "No recent connections"))
                        .color(self.theme.fg_muted()),
                );
            }
            for recent in &self.recents {
                let text = format!("{}  ·  {}", recent.site_name, recent.display_target());
                if ui.button(text).clicked() {
                    chosen = Some(recent.clone());
                    ui.close();
                }
            }
            if !self.recents.is_empty() {
                ui.separator();
                if ui
                    .button(tr(lang, "Limpar histórico", "Clear history"))
                    .clicked()
                {
                    clear = true;
                    ui.close();
                }
            }
        });
        if let Some(recent) = chosen {
            self.connect_recent(&recent);
        }
        if clear {
            self.handle.send(Command::ClearRecents);
        }
    }

    fn draw_top(&mut self, ui: &mut egui::Ui, is_maximized: bool) {
        let theme = self.theme;
        egui::Panel::top("top")
            .frame(
                egui::Frame::NONE
                    .fill(theme.bg_panel())
                    .inner_margin(Margin::symmetric(Theme::MARGIN_I8, 8)),
            )
            .show(ui, |ui| {
                // Zona de arraste e duplo clique registrada antes dos botões para que os
                // controles do cabeçalho mantenham prioridade no hit-test do egui.
                let title_bar_rect = egui::Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(ui.available_width(), assets::logo_size().y),
                );
                let title_bar_resp = ui.interact(
                    title_bar_rect,
                    ui.scope_id().with("window_title_bar"),
                    Sense::click_and_drag(),
                );

                ui.horizontal(|ui| {
                    let logo = if self.theme.dark {
                        &self.logo_dark
                    } else {
                        &self.logo_light
                    };
                    ui.add(egui::Image::from_texture(logo).fit_to_exact_size(assets::logo_size()));
                    ui.add_space(12.0);
                    let (label, color) = match &self.connected {
                        Some(info) => (info.site_name.clone(), theme.success()),
                        None => (
                            tr(self.lang, "Desconectado", "Disconnected").to_owned(),
                            theme.fg_dim(),
                        ),
                    };
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 3.5, color);
                    ui.label(RichText::new(label).size(12.0).color(theme.fg_muted()));

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.draw_window_controls(ui, is_maximized);

                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);

                        if widgets::icon_button(
                            ui,
                            theme,
                            crate::icons::GEAR,
                            tr(self.lang, "Configurações", "Settings"),
                        )
                        .clicked()
                        {
                            self.show_settings = !self.show_settings;
                            if self.show_settings {
                                self.show_log = false;
                                self.show_sites = false;
                            }
                        }
                        if widgets::ghost_button(
                            ui,
                            &widgets::icon_text(crate::icons::SCROLL, "Log"),
                        )
                        .clicked()
                        {
                            self.show_log = !self.show_log;
                            if self.show_log {
                                self.show_sites = false;
                                self.show_settings = false;
                            }
                        }
                        if widgets::ghost_button(
                            ui,
                            &widgets::icon_text(
                                crate::icons::HARD_DRIVES,
                                tr(self.lang, "Servidores", "Servers"),
                            ),
                        )
                        .clicked()
                        {
                            self.show_sites = true;
                            self.show_log = false;
                            self.show_settings = false;
                        }
                        self.recent_menu(ui);
                    });
                });

                if title_bar_resp.drag_started_by(egui::PointerButton::Primary) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if title_bar_resp.double_clicked_by(egui::PointerButton::Primary) {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                }

                ui.add_space(6.0);
                if self.connected.is_some() {
                    self.draw_connected_bar(ui);
                } else {
                    self.draw_connect_form(ui);
                }
            });
    }

    fn draw_window_controls(&self, ui: &mut egui::Ui, is_maximized: bool) {
        let theme = self.theme;
        if widgets::window_control_button(
            ui,
            theme,
            crate::icons::X,
            tr(self.lang, "Fechar", "Close"),
            true,
        )
        .clicked()
        {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let (max_icon, max_tip) = if is_maximized {
            (crate::icons::COPY, tr(self.lang, "Restaurar", "Restore"))
        } else {
            (crate::icons::SQUARE, tr(self.lang, "Maximizar", "Maximize"))
        };
        if widgets::window_control_button(ui, theme, max_icon, max_tip, false).clicked() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
        }
        if widgets::window_control_button(
            ui,
            theme,
            crate::icons::MINUS,
            tr(self.lang, "Minimizar", "Minimize"),
            false,
        )
        .clicked()
        {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    fn draw_connect_form(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let lang = self.lang;
        ui.horizontal(|ui| {
            ui.add_sized(
                [190.0, 28.0],
                egui::TextEdit::singleline(&mut self.form.host).hint_text(tr(
                    lang,
                    "Servidor (host)",
                    "Host",
                )),
            )
            .on_hover_text(tr(lang, "Endereço do servidor FTP", "FTP server address"));
            ui.add_sized(
                [54.0, 28.0],
                egui::TextEdit::singleline(&mut self.form.port)
                    .hint_text(tr(lang, "Porta", "Port")),
            );
            ui.add_sized(
                [126.0, 28.0],
                egui::TextEdit::singleline(&mut self.form.username)
                    .hint_text(tr(lang, "Usuário", "Username")),
            );
            ui.add_sized(
                [104.0, 28.0],
                egui::TextEdit::singleline(&mut self.form.password)
                    .password(!self.form.show_password)
                    .hint_text(tr(lang, "Senha", "Password")),
            );
            // Olho para conferir o que foi digitado sem trocar o campo.
            let (eye, tip) = if self.form.show_password {
                (
                    crate::icons::EYE_SLASH,
                    tr(lang, "Ocultar senha", "Hide password"),
                )
            } else {
                (
                    crate::icons::EYE,
                    tr(lang, "Mostrar senha", "Show password"),
                )
            };
            if widgets::icon_button(ui, theme, eye, tip).clicked() {
                self.form.show_password = !self.form.show_password;
            }
            let prev_protocol = self.form.protocol;
            egui::ComboBox::from_id_salt("protocol")
                .width(136.0)
                .selected_text(protocol_label(lang, self.form.protocol))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.form.protocol,
                        filersk_domain::Protocol::Ftp,
                        "FTP",
                    );
                    ui.selectable_value(
                        &mut self.form.protocol,
                        filersk_domain::Protocol::FtpsExplicit,
                        tr(lang, "FTPS explícito", "FTPS explicit"),
                    );
                    ui.selectable_value(
                        &mut self.form.protocol,
                        filersk_domain::Protocol::FtpsImplicit,
                        tr(lang, "FTPS implícito", "FTPS implicit"),
                    );
                    ui.selectable_value(
                        &mut self.form.protocol,
                        filersk_domain::Protocol::Sftp,
                        "SFTP (SSH)",
                    );
                });
            if self.form.protocol != prev_protocol
                && self.form.port.trim() == prev_protocol.default_port().to_string()
            {
                self.form.port = self.form.protocol.default_port().to_string();
            }
            if widgets::primary_button(ui, theme, tr(lang, "Conectar", "Connect")).clicked() {
                self.connect();
            }
            if widgets::ghost_button(ui, tr(lang, "Salvar", "Save")).clicked() {
                self.open_save_dialog();
            }
        });
    }

    fn draw_connected_bar(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let lang = self.lang;
        let Some(info) = self.connected.clone() else {
            return;
        };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&info.site_name)
                    .size(13.0)
                    .strong()
                    .color(theme.fg_primary()),
            );
            ui.label(
                RichText::new(format!("{}:{}", info.host, info.port))
                    .size(12.0)
                    .color(theme.fg_muted()),
            );
            if info.tls {
                widgets::badge(ui, theme.success(), "TLS");
            }
            widgets::badge(ui, theme.accent(), protocol_label(lang, self.form.protocol));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::ghost_button(ui, tr(lang, "Desconectar", "Disconnect")).clicked() {
                    self.handle.send(Command::Disconnect);
                }
                if !self.is_current_server_saved()
                    && widgets::ghost_button(ui, tr(lang, "Salvar servidor", "Save server"))
                        .clicked()
                {
                    self.open_save_dialog();
                }
            });
        });
    }

    fn is_current_server_saved(&self) -> bool {
        let username = self.form.username.trim();
        let form_user = if username.is_empty() {
            None
        } else {
            Some(username)
        };
        let host = self.form.host.trim();
        let port = self
            .form
            .port
            .trim()
            .parse::<u16>()
            .unwrap_or_else(|_| self.form.protocol.default_port());
        self.sites.iter().any(|saved| {
            saved.host == host
                && saved.port == port
                && saved.protocol == self.form.protocol
                && saved.username.as_deref() == form_user
        })
    }

    fn draw_status(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let (active, pending, up, down) = queue_metrics(&self.queue);
        let selected = match self.active {
            PaneKind::Local => self.local.model.selection_len(),
            PaneKind::Remote => self.remote.model.selection_len(),
        };

        egui::Panel::bottom("status")
            .frame(
                egui::Frame::NONE
                    .fill(theme.bg_panel())
                    .inner_margin(Margin::symmetric(Theme::MARGIN_I8, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (dot, color) = if self.connected.is_some() {
                        ("●", theme.success())
                    } else {
                        ("●", theme.fg_dim())
                    };
                    ui.label(RichText::new(dot).color(color).size(9.0));
                    let connection = self.connected.as_ref().map_or_else(
                        || tr(self.lang, "Desconectado", "Disconnected").to_owned(),
                        |info| {
                            format!(
                                "{} — {}:{}{}",
                                info.site_name,
                                info.host,
                                info.port,
                                if info.tls { " · TLS" } else { "" }
                            )
                        },
                    );
                    ui.label(RichText::new(connection).size(11.5));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "{active} {} · {pending} {}",
                            tr(self.lang, "ativas", "active"),
                            tr(self.lang, "na fila", "queued"),
                        ))
                        .size(11.5)
                        .color(theme.fg_muted()),
                    );
                    ui.label(
                        RichText::new(format!(
                            "↑ {}/s · ↓ {}/s",
                            filersk_domain::entry::format_size(up),
                            filersk_domain::entry::format_size(down)
                        ))
                        .size(11.5)
                        .color(theme.fg_muted()),
                    );
                    if selected > 0 {
                        widgets::badge(ui, theme.accent(), &selection_label(self.lang, selected));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button(
                            ui,
                            theme,
                            if self.show_queue {
                                crate::icons::CARET_DOWN
                            } else {
                                crate::icons::CARET_RIGHT
                            },
                            tr(self.lang, "Mostrar/ocultar fila", "Show/hide queue"),
                        )
                        .clicked()
                        {
                            self.show_queue = !self.show_queue;
                        }
                        ui.label(
                            RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                                .size(11.0)
                                .color(theme.fg_dim()),
                        );
                        if !self.status.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&self.status)
                                    .size(11.0)
                                    .color(theme.fg_muted()),
                            );
                        }
                    });
                });
            });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "painel de fila com tabela e ações em um único fluxo de UI"
    )]
    fn draw_queue(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let lang = self.lang;
        // `resizable` + `set_min_size`: o `Panel` persiste o retângulo do conteúdo; sem
        // preencher a área, a fila vazia encolhia de volta ao mínimo após o arrasto.
        // O teto deixa sempre espaço para o painel duplo e a barra de status.
        let available = ui.available_height();
        let max_height = (available * 0.55).max(96.0);
        egui::Panel::bottom("queue")
            .resizable(true)
            .min_size(72.0)
            .max_size(max_height)
            .default_size(if self.queue.is_empty() { 96.0 } else { 180.0 })
            .frame(
                egui::Frame::NONE
                    .fill(theme.bg_panel())
                    .inner_margin(Margin::symmetric(Theme::MARGIN_I8, 6)),
            )
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr(lang, "Fila", "Queue")).strong());
                    if !self.queue.is_empty() {
                        widgets::badge(ui, theme.accent(), &self.queue.len().to_string());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let history_label = if self.history.is_empty() {
                            tr(lang, "Histórico", "History").to_owned()
                        } else {
                            format!(
                                "{} ({})",
                                tr(lang, "Histórico", "History"),
                                self.history.len()
                            )
                        };
                        if widgets::ghost_button(ui, &history_label).clicked() {
                            self.show_history = true;
                            self.handle.send(Command::LoadHistory);
                        }
                        if widgets::ghost_button(
                            ui,
                            tr(lang, "Limpar concluídos", "Clear completed"),
                        )
                        .clicked()
                        {
                            self.handle.send(Command::ClearFinished);
                        }
                        let has_running_or_queued = self.queue.iter().any(|item| {
                            matches!(item.state, TransferState::Running | TransferState::Queued)
                        });
                        let has_paused = self
                            .queue
                            .iter()
                            .any(|item| item.state == TransferState::Paused);
                        let effective_running =
                            self.queue_running && (!has_paused || has_running_or_queued);
                        if widgets::ghost_button(
                            ui,
                            if effective_running {
                                tr(lang, "Pausar", "Pause")
                            } else {
                                tr(lang, "Retomar", "Resume")
                            },
                        )
                        .clicked()
                        {
                            self.queue_running = !effective_running;
                            self.handle
                                .send(Command::SetQueueRunning(self.queue_running));
                        }
                        ui.label(
                            RichText::new(format!(
                                "{} {}",
                                self.max_concurrent,
                                tr(lang, "conexões", "connections")
                            ))
                            .size(11.0)
                            .color(theme.fg_muted()),
                        );
                    });
                });
                ui.add_space(4.0);

                if self.queue.is_empty() {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Nenhuma transferência na fila",
                            "No transfers in queue",
                        ))
                        .size(11.5)
                        .color(theme.fg_dim()),
                    );
                    return;
                }

                let mut actions: Vec<(u8, ItemId)> = Vec::new();
                // O corpo rola dentro do que sobra do painel. `min_scrolled_height` fica baixo:
                // se ele exigir a altura toda, o painel cresce a cada frame e o arrasto da
                // divisória "volta" sozinho.
                let body_height = (ui.available_height() - Theme::HEADER_HEIGHT - 4.0).max(40.0);
                egui_extras::TableBuilder::new(ui)
                    .id_salt("queue_table")
                    .striped(false)
                    .auto_shrink([false, true])
                    .min_scrolled_height(40.0)
                    .max_scroll_height(body_height)
                    .cell_margin(Margin::symmetric(6, 2))
                    .column(
                        egui_extras::Column::initial(250.0)
                            .at_least(140.0)
                            .clip(true),
                    )
                    .column(egui_extras::Column::initial(70.0))
                    .column(egui_extras::Column::remainder().at_least(170.0))
                    .column(egui_extras::Column::initial(90.0))
                    .column(egui_extras::Column::initial(220.0))
                    .header(Theme::HEADER_HEIGHT, |mut header| {
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Arquivo", "File"))
                                    .size(10.5)
                                    .strong()
                                    .color(theme.fg_muted()),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Ação", "Action"))
                                    .size(10.5)
                                    .strong()
                                    .color(theme.fg_muted()),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Progresso", "Progress"))
                                    .size(10.5)
                                    .strong()
                                    .color(theme.fg_muted()),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Velocidade", "Speed"))
                                    .size(10.5)
                                    .strong()
                                    .color(theme.fg_muted()),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Estado", "Status"))
                                    .size(10.5)
                                    .strong()
                                    .color(theme.fg_muted()),
                            );
                        });
                    })
                    .body(|body| {
                        body.rows(Theme::ROW_HEIGHT, self.queue.len(), |mut row| {
                            let index = row.index();
                            let Some(item) = self.queue.get(index) else {
                                return;
                            };
                            row.col(|ui| {
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&item.name).color(theme.fg_primary()),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&item.remote_path);
                                });
                            });
                            row.col(|ui| {
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(direction_label(lang, item.direction))
                                            .size(11.0)
                                            .color(theme.fg_muted()),
                                    );
                                });
                            });
                            row.col(|ui| {
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    draw_queue_progress(ui, theme, item);
                                });
                            });
                            row.col(|ui| {
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    let speed_text = if item.state == TransferState::Running {
                                        format!(
                                            "{}/s",
                                            filersk_domain::entry::format_size(
                                                item.bytes_per_second
                                            )
                                        )
                                    } else {
                                        "—".to_owned()
                                    };
                                    let speed_color = if item.state == TransferState::Running {
                                        theme.fg_muted()
                                    } else {
                                        theme.fg_dim()
                                    };
                                    ui.label(
                                        RichText::new(speed_text).size(11.0).color(speed_color),
                                    );
                                });
                            });
                            row.col(|ui| {
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    widgets::badge(
                                        ui,
                                        widgets::state_color(theme, item.state),
                                        state_label(lang, item.state),
                                    );
                                    if item.state == TransferState::Running {
                                        if widgets::icon_button(
                                            ui,
                                            theme,
                                            crate::icons::PAUSE,
                                            tr(lang, "Pausar", "Pause"),
                                        )
                                        .clicked()
                                        {
                                            actions.push((0, item.id));
                                        }
                                        if widgets::icon_button(
                                            ui,
                                            theme,
                                            crate::icons::X,
                                            tr(lang, "Cancelar", "Cancel"),
                                        )
                                        .clicked()
                                        {
                                            actions.push((1, item.id));
                                        }
                                    } else if matches!(
                                        item.state,
                                        TransferState::Paused | TransferState::Failed
                                    ) {
                                        if widgets::icon_button(
                                            ui,
                                            theme,
                                            crate::icons::PLAY,
                                            tr(lang, "Retomar", "Resume"),
                                        )
                                        .clicked()
                                        {
                                            actions.push((2, item.id));
                                        }
                                        if item.state == TransferState::Paused
                                            && widgets::icon_button(
                                                ui,
                                                theme,
                                                crate::icons::X,
                                                tr(lang, "Cancelar", "Cancel"),
                                            )
                                            .clicked()
                                        {
                                            actions.push((1, item.id));
                                        }
                                    } else if matches!(
                                        item.state,
                                        TransferState::Queued
                                            | TransferState::WaitingSlot
                                            | TransferState::RetryWait
                                    ) && widgets::icon_button(
                                        ui,
                                        theme,
                                        crate::icons::X,
                                        tr(lang, "Cancelar", "Cancel"),
                                    )
                                    .clicked()
                                    {
                                        actions.push((1, item.id));
                                    }
                                    if item.state.is_terminal()
                                        && widgets::icon_button(
                                            ui,
                                            theme,
                                            crate::icons::TRASH,
                                            tr(lang, "Remover", "Remove"),
                                        )
                                        .clicked()
                                    {
                                        actions.push((3, item.id));
                                    }
                                });
                            });
                        });
                    });

                for (action, id) in actions {
                    match action {
                        0 => self.handle.send(Command::Pause(id)),
                        1 => self.handle.send(Command::Cancel(id)),
                        2 => self.handle.send(Command::Resume(id)),
                        _ => self.handle.send(Command::RemoveItem(id)),
                    }
                }
            });
    }

    fn draw_log(&mut self, ui: &mut egui::Ui) {
        if !self.show_log {
            return;
        }
        let theme = self.theme;
        let lang = self.lang;
        let mut open = true;
        let mut clear = false;
        egui::Window::new("Log")
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ui.ctx().content_rect().center())
            .default_size([760.0, 380.0])
            .show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    for filter in [
                        LogFilter::All,
                        LogFilter::Info,
                        LogFilter::Warn,
                        LogFilter::Error,
                    ] {
                        let label = match filter {
                            LogFilter::All => tr(lang, "Tudo", "All"),
                            LogFilter::Info => "Info",
                            LogFilter::Warn => tr(lang, "Avisos", "Warnings"),
                            LogFilter::Error => tr(lang, "Erros", "Errors"),
                        };
                        ui.selectable_value(&mut self.log_filter, filter, label);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::ghost_button(ui, tr(lang, "Limpar", "Clear")).clicked() {
                            clear = true;
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for line in &self.logs {
                            if !self.log_filter.matches(line.level) {
                                continue;
                            }
                            let color = match line.level {
                                LogLevel::Info => theme.fg_primary(),
                                LogLevel::Warn => theme.warning(),
                                LogLevel::Error => theme.error(),
                            };
                            ui.label(
                                RichText::new(&line.message)
                                    .color(color)
                                    .monospace()
                                    .size(11.5),
                            );
                        }
                    });
            });
        self.show_log = open;
        if clear {
            self.logs.clear();
        }
    }

    fn draw_history(&mut self, ui: &mut egui::Ui) {
        if !self.show_history {
            return;
        }
        let theme = self.theme;
        let lang = self.lang;
        let mut open = true;
        let mut close_clicked = false;
        let mut clear = false;
        egui::Window::new(tr(lang, "Histórico de transferências", "Transfer history"))
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ui.ctx().content_rect().center())
            .collapsible(false)
            .resizable(false)
            .auto_sized()
            .show(ui.ctx(), |ui| {
                ui.set_width(680.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Transferências realizadas em sessões anteriores e nesta sessão",
                            "Transfers from previous sessions and this session",
                        ))
                        .size(11.5)
                        .color(theme.fg_muted()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !self.history.is_empty()
                            && widgets::ghost_button(
                                ui,
                                tr(lang, "Limpar histórico", "Clear history"),
                            )
                            .clicked()
                        {
                            clear = true;
                        }
                    });
                });
                ui.separator();

                if self.history.is_empty() {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Nenhuma transferência no histórico",
                                "No transfers in history",
                            ))
                            .size(12.5)
                            .color(theme.fg_dim()),
                        );
                    });
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(280.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for entry in &self.history {
                                draw_history_row(ui, theme, lang, entry);
                                ui.add_space(2.0);
                            }
                        });
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close_clicked = true;
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 28.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        if widgets::outline_button(ui, theme, tr(lang, "Fechar", "Close")).clicked()
                        {
                            close_clicked = true;
                        }
                        if !self.history.is_empty() {
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                let count = self.history.len();
                                let label = match lang {
                                    Lang::PtBr if count == 1 => "1 registro".to_owned(),
                                    Lang::PtBr => format!("{count} registros"),
                                    Lang::En if count == 1 => "1 entry".to_owned(),
                                    Lang::En => format!("{count} entries"),
                                };
                                ui.label(RichText::new(label).size(11.0).color(theme.fg_dim()));
                            });
                        }
                    },
                );
            });

        if clear {
            self.handle.send(Command::ClearHistory);
        }
        self.show_history = open && !close_clicked;
    }

    fn recents_footer(&self, ui: &mut egui::Ui, clear: &mut bool) {
        if self.recents.is_empty() {
            return;
        }
        let theme = self.theme;
        let lang = self.lang;
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr(
                    lang,
                    "Histórico de conexões recentes",
                    "Recent connections history",
                ))
                .size(11.0)
                .color(theme.fg_muted()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::ghost_button(ui, tr(lang, "Limpar recentes", "Clear recents")).clicked()
                {
                    *clear = true;
                }
            });
        });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "lista de sites salvos com cartões e rodapé de recentes"
    )]
    fn draw_sites(&mut self, ui: &mut egui::Ui) {
        if !self.show_sites {
            return;
        }
        let theme = self.theme;
        let lang = self.lang;
        let mut open = true;
        let mut connect: Option<Site> = None;
        let mut delete: Option<SiteId> = None;
        let mut start_rename: Option<(SiteId, String)> = None;
        let mut commit_rename: Option<(Site, String)> = None;
        let mut cancel_rename = false;
        let mut clear_recents = false;

        egui::Window::new(tr(lang, "Servidores salvos", "Saved servers"))
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ui.ctx().content_rect().center())
            .default_size([560.0, 440.0])
            .show(ui.ctx(), |ui| {
                if self.sites.is_empty() {
                    ui.add_space(12.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(tr(lang, "Nenhum servidor salvo", "No saved servers"))
                                .size(13.0)
                                .color(theme.fg_muted()),
                        );
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Preencha a barra de conexão e clique em Salvar.",
                                "Fill in the connection bar and click Save.",
                            ))
                            .size(11.0)
                            .color(theme.fg_dim()),
                        );
                    });
                }
                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for site in &self.sites {
                            let is_renaming = self
                                .renaming_site
                                .as_ref()
                                .is_some_and(|(id, _, _)| *id == site.id);
                            egui::Frame::NONE
                                .fill(theme.bg_elevated())
                                .stroke(Stroke::new(1.0, theme.border()))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            if is_renaming
                                                && let Some((_, draft, focus_pending)) =
                                                    self.renaming_site.as_mut()
                                            {
                                                let edit = ui.add_sized(
                                                    [220.0, 26.0],
                                                    egui::TextEdit::singleline(draft),
                                                );
                                                if *focus_pending {
                                                    edit.request_focus();
                                                    *focus_pending = false;
                                                }
                                                let enter =
                                                    ui.input(|i| i.key_pressed(egui::Key::Enter));
                                                let escape =
                                                    ui.input(|i| i.key_pressed(egui::Key::Escape));
                                                if escape {
                                                    cancel_rename = true;
                                                } else if enter {
                                                    commit_rename = Some((
                                                        site.clone(),
                                                        draft.trim().to_owned(),
                                                    ));
                                                }
                                            } else {
                                                ui.label(
                                                    RichText::new(&site.name)
                                                        .strong()
                                                        .color(theme.fg_primary()),
                                                );
                                            }
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}:{} · {}",
                                                    site.host,
                                                    site.port,
                                                    protocol_label(lang, site.protocol)
                                                ))
                                                .size(11.0)
                                                .color(theme.fg_muted()),
                                            );
                                        });
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if is_renaming {
                                                    if widgets::ghost_button(
                                                        ui,
                                                        tr(lang, "Cancelar", "Cancel"),
                                                    )
                                                    .clicked()
                                                    {
                                                        cancel_rename = true;
                                                    }
                                                    if widgets::primary_button(
                                                        ui,
                                                        theme,
                                                        tr(lang, "Salvar", "Save"),
                                                    )
                                                    .clicked()
                                                        && let Some((_, draft, _)) =
                                                            &self.renaming_site
                                                    {
                                                        commit_rename = Some((
                                                            site.clone(),
                                                            draft.trim().to_owned(),
                                                        ));
                                                    }
                                                } else {
                                                    if widgets::ghost_button(
                                                        ui,
                                                        tr(lang, "Excluir", "Delete"),
                                                    )
                                                    .clicked()
                                                    {
                                                        delete = Some(site.id);
                                                    }
                                                    if widgets::ghost_button(
                                                        ui,
                                                        tr(lang, "Renomear", "Rename"),
                                                    )
                                                    .clicked()
                                                    {
                                                        start_rename =
                                                            Some((site.id, site.name.clone()));
                                                    }
                                                    if widgets::primary_button(
                                                        ui,
                                                        theme,
                                                        tr(lang, "Conectar", "Connect"),
                                                    )
                                                    .clicked()
                                                    {
                                                        connect = Some(site.clone());
                                                    }
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(6.0);
                        }
                    });

                self.recents_footer(ui, &mut clear_recents);
            });

        if let Some((id, name)) = start_rename {
            self.renaming_site = Some((id, name, true));
        }
        if let Some((mut site, new_name)) = commit_rename {
            if !new_name.is_empty() {
                site.name = new_name;
                self.handle.send(Command::SaveSite {
                    site,
                    password: None,
                });
            }
            self.renaming_site = None;
        }
        if cancel_rename || !open {
            self.renaming_site = None;
        }

        if let Some(site) = connect {
            self.connect_saved(site);
            open = false;
        }
        if let Some(id) = delete {
            self.handle.send(Command::DeleteSite(id));
        }
        if clear_recents {
            self.handle.send(Command::ClearRecents);
        }
        self.show_sites = open;
    }

    fn draw_settings_dialog(&mut self, ui: &mut egui::Ui) {
        if !self.show_settings {
            return;
        }
        let theme = self.theme;
        let lang = self.lang;
        let mut open = true;
        let mut close = false;
        let prev_dark = self.target_dark;
        let prev_lang = self.lang;

        egui::Window::new(tr(lang, "Configurações", "Settings"))
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ui.ctx().content_rect().center())
            .collapsible(false)
            .resizable(false)
            .auto_sized()
            .show(ui.ctx(), |ui| {
                ui.set_width(290.0);
                egui::Grid::new("settings_grid")
                    .num_columns(2)
                    .spacing([14.0, 12.0])
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(tr(lang, "Tema", "Theme"))
                                .size(12.0)
                                .strong()
                                .color(theme.fg_primary()),
                        );
                        theme_pill_switcher(ui, theme, lang, &mut self.target_dark);
                        ui.end_row();

                        ui.label(
                            RichText::new(tr(lang, "Idioma", "Language"))
                                .size(12.0)
                                .strong()
                                .color(theme.fg_primary()),
                        );
                        let lang_label = match self.lang {
                            Lang::PtBr => "Português (BR)",
                            Lang::En => "English",
                        };
                        egui::ComboBox::from_id_salt("settings_lang")
                            .width(170.0)
                            .selected_text(lang_label)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.lang, Lang::PtBr, "Português (BR)");
                                ui.selectable_value(&mut self.lang, Lang::En, "English");
                            });
                        ui.end_row();
                    });

                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 28.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        if widgets::outline_button(ui, theme, tr(lang, "Fechar", "Close")).clicked()
                        {
                            close = true;
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.label(
                                RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                                    .size(11.0)
                                    .color(theme.fg_dim()),
                            );
                        });
                    },
                );
            });

        if self.target_dark != prev_dark || self.lang != prev_lang {
            self.persist_prefs();
            ui.ctx().request_repaint();
        }
        if close || !open {
            self.show_settings = false;
        }
    }

    fn draw_save_site(&mut self, ui: &mut egui::Ui) {
        if !self.show_save_site {
            return;
        }
        let theme = self.theme;
        let lang = self.lang;
        let mut open = true;
        let mut save = false;
        egui::Window::new(tr(lang, "Salvar conexão", "Save connection"))
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ui.ctx().content_rect().center())
            .collapsible(false)
            .resizable(false)
            .default_width(360.0)
            .show(ui.ctx(), |ui| {
                ui.label(
                    RichText::new(tr(lang, "Nome do servidor", "Server name"))
                        .size(11.0)
                        .color(theme.fg_muted()),
                );
                ui.add_sized(
                    [320.0, 28.0],
                    egui::TextEdit::singleline(&mut self.save_site_name),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr(
                        lang,
                        "A senha fica no Windows Credential Manager.",
                        "The password is stored in Windows Credential Manager.",
                    ))
                    .size(10.5)
                    .color(theme.fg_dim()),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if widgets::primary_button(ui, theme, tr(lang, "Salvar", "Save")).clicked() {
                        save = true;
                    }
                    if widgets::outline_button(ui, theme, tr(lang, "Cancelar", "Cancel")).clicked()
                    {
                        self.show_save_site = false;
                    }
                });
            });
        if save {
            self.save_site();
        } else if !open {
            self.show_save_site = false;
        }
    }

    fn open_rename_selected(&mut self) {
        let view = match self.active {
            PaneKind::Local => {
                (0..self.local.model.view().len()).find(|&view| self.local.model.is_selected(view))
            }
            PaneKind::Remote => {
                if self.connected.is_none() {
                    return;
                }
                (0..self.remote.model.view().len())
                    .find(|&view| self.remote.model.is_selected(view))
            }
        };
        if let Some(view) = view {
            self.start_inline_rename_view(self.active, view);
        }
    }

    fn start_inline_rename_view(&mut self, pane: PaneKind, view: usize) {
        match pane {
            PaneKind::Local => {
                let Some((_, entry)) = self.local.model.row(view) else {
                    return;
                };
                let original = entry.name.to_string();
                self.inline_rename = Some(InlineRenameState {
                    pane,
                    target: RenameTarget::Local(entry.path.clone()),
                    original_name: original.clone(),
                    inline: InlineRename {
                        view,
                        text: original,
                        focus_pending: true,
                    },
                });
            }
            PaneKind::Remote => {
                if self.connected.is_none() {
                    return;
                }
                let Some((_, entry)) = self.remote.model.row(view) else {
                    return;
                };
                let original = entry.name.to_string();
                self.inline_rename = Some(InlineRenameState {
                    pane,
                    target: RenameTarget::Remote(entry.path.clone()),
                    original_name: original.clone(),
                    inline: InlineRename {
                        view,
                        text: original,
                        focus_pending: true,
                    },
                });
            }
        }
    }

    fn commit_inline_rename(&mut self) {
        let Some(state) = self.inline_rename.take() else {
            return;
        };
        let local = matches!(state.target, RenameTarget::Local(_));
        let name = match validate_entry_name(&state.inline.text, local, self.lang) {
            Ok(name) => name.to_owned(),
            Err(message) => {
                self.error = Some(message.to_owned());
                return;
            }
        };
        if name == state.original_name {
            return;
        }
        match state.target {
            RenameTarget::Local(from) => {
                let Some(parent) = from.parent() else {
                    self.error = Some("Caminho inválido para renomear.".to_owned());
                    return;
                };
                let to = parent.join(&name);
                if to.exists() {
                    self.error = Some(format!("Já existe um item chamado \"{name}\"."));
                    return;
                }
                if let Err(error) = std::fs::rename(&from, &to) {
                    self.error = Some(format!("Falha ao renomear: {error}"));
                } else {
                    self.push_undo(UndoAction::LocalMoves(vec![(to, from)]));
                    self.status = format!("Renomeado para {name}");
                    self.reload_local();
                }
            }
            RenameTarget::Remote(from) => {
                let parent = from.parent();
                let Ok(to) = parent.join(&name) else {
                    self.error = Some("Caminho remoto inválido.".to_owned());
                    return;
                };
                self.push_undo(UndoAction::RemoteMoves(vec![(to.clone(), from.clone())]));
                self.remote.loading = true;
                self.handle.send(Command::Rename { from, to });
            }
        }
    }

    fn open_delete_selected(&mut self) {
        match self.active {
            PaneKind::Local => {
                let items: Vec<(PathBuf, bool)> = self
                    .local
                    .model
                    .iter_selected()
                    .map(|e| (e.path.clone(), e.is_dir))
                    .collect();
                if items.is_empty() {
                    return;
                }
                let has_dirs = items.iter().any(|(_, is_dir)| *is_dir);
                let summary = if items.len() == 1 {
                    let name = self
                        .local
                        .model
                        .iter_selected()
                        .next()
                        .map_or("item", |e| e.name.as_ref());
                    match self.lang {
                        Lang::PtBr => format!("Excluir \"{name}\"?"),
                        Lang::En => format!("Delete \"{name}\"?"),
                    }
                } else {
                    match self.lang {
                        Lang::PtBr => format!("Excluir {} itens selecionados?", items.len()),
                        Lang::En => format!("Delete {} selected items?", items.len()),
                    }
                };
                self.delete_dialog = Some(DeleteDialog {
                    items: DeleteItems::Local(items),
                    summary,
                    has_dirs,
                });
            }
            PaneKind::Remote => {
                if self.connected.is_none() {
                    return;
                }
                let items: Vec<(RemotePath, bool)> = self
                    .remote
                    .model
                    .iter_selected()
                    .map(|e| (e.path.clone(), e.is_dir()))
                    .collect();
                if items.is_empty() {
                    return;
                }
                let has_dirs = items.iter().any(|(_, is_dir)| *is_dir);
                let summary = if items.len() == 1 {
                    let name = self
                        .remote
                        .model
                        .iter_selected()
                        .next()
                        .map_or("item", |e| e.name.as_ref());
                    match self.lang {
                        Lang::PtBr => format!("Excluir \"{name}\" do servidor?"),
                        Lang::En => format!("Delete \"{name}\" from server?"),
                    }
                } else {
                    match self.lang {
                        Lang::PtBr => {
                            format!("Excluir {} itens selecionados do servidor?", items.len())
                        }
                        Lang::En => {
                            format!("Delete {} selected items from server?", items.len())
                        }
                    }
                };
                self.delete_dialog = Some(DeleteDialog {
                    items: DeleteItems::Remote(items),
                    summary,
                    has_dirs,
                });
            }
        }
    }

    fn draw_delete_dialog(&mut self, ui: &mut egui::Ui) {
        let Some(dialog) = self.delete_dialog.take() else {
            return;
        };
        let theme = self.theme;
        let lang = self.lang;
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;

        egui::Window::new(tr(lang, "Confirmar exclusão", "Confirm deletion"))
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ui.ctx().content_rect().center())
            .collapsible(false)
            .resizable(false)
            .default_width(360.0)
            .show(ui.ctx(), |ui| {
                ui.label(RichText::new(&dialog.summary).color(theme.fg_primary()));
                if dialog.has_dirs {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Pastas selecionadas serão excluídas com todo o seu conteúdo.",
                            "Selected folders will be deleted with all their contents.",
                        ))
                        .size(11.0)
                        .color(theme.warning()),
                    );
                }
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    confirm = true;
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if widgets::primary_button(ui, theme, tr(lang, "Excluir", "Delete")).clicked() {
                        confirm = true;
                    }
                    if widgets::outline_button(ui, theme, tr(lang, "Cancelar", "Cancel")).clicked()
                    {
                        cancel = true;
                    }
                });
            });

        if cancel || !open {
            return;
        }
        if confirm {
            self.execute_delete(dialog.items);
        } else {
            self.delete_dialog = Some(dialog);
        }
    }

    fn execute_delete(&mut self, items: DeleteItems) {
        match items {
            DeleteItems::Local(items) => {
                let mut deleted = 0usize;
                for (path, is_dir) in items {
                    let result = if is_dir {
                        std::fs::remove_dir_all(&path)
                    } else {
                        std::fs::remove_file(&path)
                    };
                    if let Err(error) = result {
                        self.error = Some(format!("Falha ao excluir: {error}"));
                        break;
                    }
                    deleted += 1;
                }
                if deleted > 0 {
                    self.status = format!("{deleted} item(ns) excluído(s)");
                    self.reload_local();
                }
            }
            DeleteItems::Remote(items) => {
                self.remote.loading = true;
                self.handle.send(Command::DeleteRemote { items });
            }
        }
    }

    fn open_properties(&mut self, pane: PaneKind, view: usize) {
        match pane {
            PaneKind::Local => {
                let Some((_, entry)) = self.local.model.row(view) else {
                    return;
                };
                let readonly =
                    std::fs::metadata(&entry.path).is_ok_and(|m| m.permissions().readonly());
                let size = if entry.is_dir {
                    tr(self.lang, "Pasta", "Folder").to_owned()
                } else {
                    format!(
                        "{} ({} bytes)",
                        filersk_domain::entry::format_size(entry.size),
                        entry.size
                    )
                };
                self.properties_dialog = Some(PropertiesDialog {
                    name: entry.name.to_string(),
                    location: entry.path.to_string_lossy().into_owned(),
                    kind: if entry.is_dir {
                        tr(self.lang, "Pasta local", "Local folder").to_owned()
                    } else {
                        tr(self.lang, "Arquivo local", "Local file").to_owned()
                    },
                    size,
                    modified: entry.date_text.to_string(),
                    target: PropertiesTarget::Local {
                        path: entry.path.clone(),
                        readonly,
                    },
                });
            }
            PaneKind::Remote => {
                if self.connected.is_none() {
                    return;
                }
                let Some((_, entry)) = self.remote.model.row(view) else {
                    return;
                };
                let server_reported = entry.permissions.is_some();
                let mode = entry
                    .permissions
                    .unwrap_or(if entry.is_dir() { 0o755 } else { 0o644 });
                let size = if entry.is_dir() {
                    tr(self.lang, "Pasta", "Folder").to_owned()
                } else {
                    format!(
                        "{} ({} bytes)",
                        filersk_domain::entry::format_size(entry.size),
                        entry.size
                    )
                };
                self.properties_dialog = Some(PropertiesDialog {
                    name: entry.name.to_string(),
                    location: entry.path.as_str().to_owned(),
                    kind: entry.kind_text.to_string(),
                    size,
                    modified: entry.date_text.to_string(),
                    target: PropertiesTarget::Remote {
                        path: entry.path.clone(),
                        mode,
                        octal_input: format!("{mode:03o}"),
                        server_reported,
                    },
                });
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "diálogo de propriedades com metadados e grade de permissões CHMOD"
    )]
    fn draw_properties_dialog(&mut self, ui: &mut egui::Ui) {
        let Some(mut dialog) = self.properties_dialog.take() else {
            return;
        };
        let theme = self.theme;
        let lang = self.lang;
        let mut open = true;
        let mut apply = false;
        let mut close = false;

        egui::Window::new(tr(lang, "Propriedades", "Properties"))
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ui.ctx().content_rect().center())
            .collapsible(false)
            .resizable(false)
            .default_width(380.0)
            .show(ui.ctx(), |ui| {
                egui::Grid::new("props_info_grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(tr(lang, "Nome", "Name"))
                                .size(11.5)
                                .color(theme.fg_muted()),
                        );
                        ui.label(RichText::new(&dialog.name).color(theme.fg_primary()));
                        ui.end_row();
                        ui.label(
                            RichText::new(tr(lang, "Caminho", "Path"))
                                .size(11.5)
                                .color(theme.fg_muted()),
                        );
                        ui.label(
                            RichText::new(&dialog.location)
                                .monospace()
                                .size(11.5)
                                .color(theme.fg_primary()),
                        );
                        ui.end_row();
                        ui.label(
                            RichText::new(tr(lang, "Tipo", "Type"))
                                .size(11.5)
                                .color(theme.fg_muted()),
                        );
                        ui.label(RichText::new(&dialog.kind).color(theme.fg_primary()));
                        ui.end_row();
                        ui.label(
                            RichText::new(tr(lang, "Tamanho", "Size"))
                                .size(11.5)
                                .color(theme.fg_muted()),
                        );
                        ui.label(RichText::new(&dialog.size).color(theme.fg_primary()));
                        ui.end_row();
                        ui.label(
                            RichText::new(tr(lang, "Modificado", "Modified"))
                                .size(11.5)
                                .color(theme.fg_muted()),
                        );
                        ui.label(RichText::new(&dialog.modified).color(theme.fg_primary()));
                        ui.end_row();
                    });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                match &mut dialog.target {
                    PropertiesTarget::Local { readonly, .. } => {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Atributos (Windows)",
                                "Attributes (Windows)",
                            ))
                            .size(12.0)
                            .strong()
                            .color(theme.fg_primary()),
                        );
                        ui.add_space(4.0);
                        ui.checkbox(readonly, tr(lang, "Somente leitura", "Read-only"));
                    }
                    PropertiesTarget::Remote {
                        mode,
                        octal_input,
                        server_reported,
                        ..
                    } => {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Permissões do arquivo (CHMOD)",
                                "File permissions (CHMOD)",
                            ))
                            .size(12.0)
                            .strong()
                            .color(theme.fg_primary()),
                        );
                        if !*server_reported {
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "Permissão atual não informada pelo servidor; exibindo padrão sugerido.",
                                    "Current permissions not reported by server; showing suggested default.",
                                ))
                                .size(10.5)
                                .color(theme.fg_dim()),
                            );
                        }
                        ui.add_space(4.0);
                        let before_mode = *mode;
                        egui::Grid::new("chmod_grid")
                            .num_columns(4)
                            .spacing([14.0, 4.0])
                            .show(ui, |ui| {
                                ui.label("");
                                ui.label(
                                    RichText::new(tr(lang, "Ler", "Read"))
                                        .size(11.0)
                                        .color(theme.fg_muted()),
                                );
                                ui.label(
                                    RichText::new(tr(lang, "Gravar", "Write"))
                                        .size(11.0)
                                        .color(theme.fg_muted()),
                                );
                                ui.label(
                                    RichText::new(tr(lang, "Executar", "Execute"))
                                        .size(11.0)
                                        .color(theme.fg_muted()),
                                );
                                ui.end_row();
                                permission_row(
                                    ui,
                                    tr(lang, "Dono", "Owner"),
                                    mode,
                                    0o400,
                                    0o200,
                                    0o100,
                                );
                                permission_row(
                                    ui,
                                    tr(lang, "Grupo", "Group"),
                                    mode,
                                    0o040,
                                    0o020,
                                    0o010,
                                );
                                permission_row(
                                    ui,
                                    tr(lang, "Público", "Public"),
                                    mode,
                                    0o004,
                                    0o002,
                                    0o001,
                                );
                            });
                        if *mode != before_mode {
                            *octal_input = format!("{mode:03o}");
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Valor numérico:", "Numeric value:"))
                                    .size(11.5)
                                    .color(theme.fg_muted()),
                            );
                            let edit = ui.add_sized(
                                [72.0, 24.0],
                                egui::TextEdit::singleline(octal_input).font(egui::TextStyle::Monospace),
                            );
                            if edit.changed()
                                && let Ok(parsed) = u32::from_str_radix(octal_input.trim(), 8)
                                && parsed <= 0o7777
                            {
                                *mode = parsed;
                            }
                        });
                    }
                }

                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if widgets::primary_button(ui, theme, tr(lang, "Aplicar", "Apply")).clicked()
                    {
                        apply = true;
                    }
                    if widgets::outline_button(ui, theme, tr(lang, "Fechar", "Close")).clicked() {
                        close = true;
                    }
                });
            });

        if close || !open {
            return;
        }
        if apply {
            self.apply_properties(dialog);
        } else {
            self.properties_dialog = Some(dialog);
        }
    }

    fn apply_properties(&mut self, dialog: PropertiesDialog) {
        match dialog.target {
            PropertiesTarget::Local { path, readonly } => {
                match std::fs::metadata(&path).map(|m| m.permissions()) {
                    Ok(mut perms) => {
                        perms.set_readonly(readonly);
                        if let Err(error) = std::fs::set_permissions(&path, perms) {
                            self.error = Some(format!("Falha ao aplicar atributos: {error}"));
                        } else {
                            "Atributos atualizados".clone_into(&mut self.status);
                            self.reload_local();
                        }
                    }
                    Err(error) => {
                        self.error = Some(format!("Falha ao ler atributos: {error}"));
                    }
                }
            }
            PropertiesTarget::Remote {
                path,
                mode,
                octal_input,
                ..
            } => {
                let parsed = u32::from_str_radix(octal_input.trim(), 8).ok();
                let Some(final_mode) = parsed.filter(|&m| m <= 0o7777).or(Some(mode)) else {
                    self.error = Some("Valor octal inválido (use 000–7777).".to_owned());
                    return;
                };
                self.remote.loading = true;
                self.handle.send(Command::Chmod {
                    path,
                    mode: final_mode,
                });
            }
        }
    }

    fn open_create_inline(&mut self, pane: PaneKind, is_dir: bool) {
        if pane == PaneKind::Remote && self.connected.is_none() {
            return;
        }
        self.active = pane;
        self.inline_rename = None;
        self.inline_create = Some(InlineCreateState {
            pane,
            inline: InlineCreate {
                is_dir,
                text: String::new(),
                focus_pending: true,
            },
        });
    }

    fn commit_inline_create(&mut self) {
        let Some(state) = self.inline_create.take() else {
            return;
        };
        if state.inline.text.trim().is_empty() {
            return;
        }
        let local = state.pane == PaneKind::Local;
        let name = match validate_entry_name(&state.inline.text, local, self.lang) {
            Ok(name) => name.to_owned(),
            Err(message) => {
                self.error = Some(message.to_owned());
                return;
            }
        };
        match (state.pane, state.inline.is_dir) {
            (PaneKind::Local, true) => {
                let target = self.local.path.join(&name);
                if target.exists() {
                    self.error = Some(format!("Já existe um item chamado \"{name}\"."));
                    return;
                }
                if let Err(error) = std::fs::create_dir(&target) {
                    self.error = Some(format!("Falha ao criar pasta: {error}"));
                } else {
                    self.status = format!("Pasta \"{name}\" criada");
                    self.reload_local();
                }
            }
            (PaneKind::Local, false) => {
                let target = self.local.path.join(&name);
                if target.exists() {
                    self.error = Some(format!("Já existe um item chamado \"{name}\"."));
                    return;
                }
                if let Err(error) = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&target)
                {
                    self.error = Some(format!("Falha ao criar arquivo: {error}"));
                } else {
                    self.status = format!("Arquivo \"{name}\" criado");
                    self.reload_local();
                }
            }
            (PaneKind::Remote, true) => {
                let Ok(target) = self.remote.path.join(&name) else {
                    self.error = Some("Caminho remoto inválido.".to_owned());
                    return;
                };
                self.remote.loading = true;
                self.handle.send(Command::CreateDir(target));
            }
            (PaneKind::Remote, false) => {
                let Ok(target) = self.remote.path.join(&name) else {
                    self.error = Some("Caminho remoto inválido.".to_owned());
                    return;
                };
                self.remote.loading = true;
                self.handle.send(Command::CreateFile(target));
            }
        }
    }

    fn start_drag(&mut self, source: PaneKind, view: usize) {
        match source {
            PaneKind::Local => {
                if !self.local.model.is_selected(view) {
                    self.local.model.select_only(view);
                }
                let local_items: Vec<(PathBuf, bool)> = self
                    .local
                    .model
                    .iter_selected()
                    .map(|entry| (entry.path.clone(), entry.is_dir))
                    .collect();
                if local_items.is_empty() {
                    return;
                }
                let label = if local_items.len() == 1 {
                    self.local
                        .model
                        .iter_selected()
                        .next()
                        .map_or_else(|| "1 item".to_owned(), |e| e.name.to_string())
                } else {
                    format!("{} itens", local_items.len())
                };
                self.drag_payload = Some(DragFiles {
                    source,
                    local_items,
                    remote_items: Vec::new(),
                    label,
                });
            }
            PaneKind::Remote => {
                if self.connected.is_none() {
                    return;
                }
                if !self.remote.model.is_selected(view) {
                    self.remote.model.select_only(view);
                }
                let remote_items: Vec<(RemotePath, bool)> = self
                    .remote
                    .model
                    .iter_selected()
                    .map(|entry| (entry.path.clone(), entry.is_dir()))
                    .collect();
                if remote_items.is_empty() {
                    return;
                }
                let label = if remote_items.len() == 1 {
                    self.remote
                        .model
                        .iter_selected()
                        .next()
                        .map_or_else(|| "1 item".to_owned(), |e| e.name.to_string())
                } else {
                    format!("{} itens", remote_items.len())
                };
                self.drag_payload = Some(DragFiles {
                    source,
                    local_items: Vec::new(),
                    remote_items,
                    label,
                });
            }
        }
    }

    fn draw_error(&mut self, ui: &mut egui::Ui) {
        let Some(error) = self.error.clone() else {
            return;
        };
        let theme = self.theme;
        let lang = self.lang;
        let mut open = true;
        egui::Window::new(tr(lang, "Erro", "Error"))
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ui.ctx().content_rect().center())
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                ui.label(RichText::new(error).color(theme.error()));
                ui.add_space(6.0);
                if widgets::outline_button(ui, theme, tr(lang, "Fechar", "Close")).clicked() {
                    self.error = None;
                }
            });
        if !open {
            self.error = None;
        }
    }

    fn draw_panes(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let theme = self.theme;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme.bg_app()))
            .show(ui, |ui| {
                // Retângulos explícitos a partir da janela: margem externa e vão central usam
                // o mesmo token, então os painéis ficam simétricos, com a mesma altura e
                // nenhum encosta na borda.
                let area = ui.available_rect_before_wrap();
                let content = ui.ctx().content_rect();
                let margin = Theme::MARGIN;
                let gap = Theme::PANE_GAP;
                let inner = egui::Rect::from_min_max(
                    egui::pos2(content.min.x + margin, area.min.y + margin),
                    egui::pos2(content.max.x - margin, area.max.y - margin),
                );
                if inner.height() < 120.0 {
                    return;
                }
                let width = ((inner.width() - gap) / 2.0).max(160.0);
                let size = egui::vec2(width, inner.height());
                let left = egui::Rect::from_min_size(inner.min, size);
                let right = egui::Rect::from_min_size(
                    egui::pos2(inner.min.x + width + gap, inner.min.y),
                    size,
                );
                self.local_card_rect = Some(left);
                self.remote_card_rect = Some(right);
                self.local_hovered_dir = None;
                self.remote_hovered_dir = None;
                self.draw_local_pane(ui, frame, left);
                self.draw_remote_pane(ui, right);
                self.handle_drag_and_drop(ui.ctx());
            });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "painel local: cabeçalho, filtro, tabela e rodapé"
    )]
    fn draw_local_pane(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame, rect: egui::Rect) {
        let theme = self.theme;
        let lang = self.lang;
        let active = self.active == PaneKind::Local;
        let drag_active =
            self.drag_payload.is_some() || ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
        let mut event: Option<TableEvent> = None;
        let mut nav: Option<PathBuf> = None;
        let mut refresh = false;
        let mut up = false;
        let mut pick = false;
        let mut create_dir = false;
        let mut create_file = false;
        let mut filter_changed = false;
        let mut toggle_all: Option<bool> = None;
        let mut upload = false;

        widgets::card(ui, theme, rect, active, |ui, inner| {
            ui.horizontal(|ui| {
                widgets::pane_title(ui, theme, "LOCAL", active);
                ui.add_space(2.0);
                if widgets::icon_button(
                    ui,
                    theme,
                    crate::icons::ARROW_LEFT,
                    tr(lang, "Voltar um nível", "Up one level"),
                )
                .clicked()
                {
                    up = true;
                }
                if widgets::icon_button(
                    ui,
                    theme,
                    crate::icons::ARROWS_CLOCKWISE,
                    tr(lang, "Atualizar", "Refresh"),
                )
                .clicked()
                {
                    refresh = true;
                }
                if widgets::icon_button(
                    ui,
                    theme,
                    crate::icons::FOLDER_PLUS,
                    tr(lang, "Nova pasta", "New folder"),
                )
                .clicked()
                {
                    create_dir = true;
                }
                if widgets::icon_button(
                    ui,
                    theme,
                    crate::icons::FILE_PLUS,
                    tr(lang, "Novo arquivo", "New file"),
                )
                .clicked()
                {
                    create_file = true;
                }
                if widgets::icon_button(
                    ui,
                    theme,
                    crate::icons::FOLDER_OPEN,
                    tr(lang, "Abrir pasta no Windows Explorer", "Browse folder"),
                )
                .clicked()
                {
                    pick = true;
                }
                let response = ui.add_sized(
                    [ui.available_width(), 26.0],
                    egui::TextEdit::singleline(&mut self.local.path_edit)
                        .font(egui::TextStyle::Monospace)
                        .hint_text(tr(lang, "Caminho local", "Local path")),
                );
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    nav = Some(PathBuf::from(self.local.path_edit.clone()));
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let response = ui.add_sized(
                    [180.0, 26.0],
                    egui::TextEdit::singleline(&mut self.local.filter).hint_text(tr(
                        lang,
                        "Filtrar nesta pasta…",
                        "Filter this folder…",
                    )),
                );
                if response.changed() {
                    filter_changed = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let selected = self.local.model.selection_len();
                    let all_selected = self.local.model.all_selected();
                    let can_upload = selected > 0 && self.connected.is_some();
                    let label =
                        widgets::icon_text(crate::icons::ARROW_RIGHT, tr(lang, "Enviar", "Upload"));
                    let transfer = if can_upload {
                        widgets::primary_button(ui, theme, &label)
                    } else {
                        ui.add_enabled(false, egui::Button::new(label))
                    };
                    if transfer.clicked() {
                        upload = true;
                    }
                    ui.add_space(Theme::GAP);
                    let toggle_label = if all_selected {
                        tr(lang, "Desselecionar tudo", "Clear selection")
                    } else {
                        tr(lang, "Selecionar tudo", "Select all")
                    };
                    if widgets::ghost_button(ui, toggle_label).clicked() {
                        toggle_all = Some(!all_selected);
                    }
                });
            });
            ui.add_space(2.0);

            // Rodapé ancorado no fundo do cartão; a tabela ocupa exatamente o espaço entre o
            // cursor atual e o topo do rodapé, então nenhuma linha fica cortada por ele.
            let footer_height = 32.0;
            let footer_top = inner.bottom() - footer_height;
            let table_height = (footer_top - ui.cursor().top() - 2.0).max(60.0);
            let has_inline_create = self
                .inline_create
                .as_ref()
                .is_some_and(|c| c.pane == PaneKind::Local);
            if self.local.model.view().is_empty() && !has_inline_create {
                let (empty_rect, empty_response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), table_height),
                    Sense::click(),
                );
                if empty_response.clicked() || empty_response.secondary_clicked() {
                    self.active = PaneKind::Local;
                }
                empty_response.context_menu(|ui| {
                    ui.set_min_width(180.0);
                    if ui.button(tr(lang, "Nova pasta…", "New folder…")).clicked() {
                        create_dir = true;
                        ui.close();
                    }
                    if ui.button(tr(lang, "Novo arquivo…", "New file…")).clicked() {
                        create_file = true;
                        ui.close();
                    }
                    if self.cut_clipboard.is_some()
                        && ui
                            .button(tr(lang, "Colar (Ctrl+V)", "Paste (Ctrl+V)"))
                            .clicked()
                    {
                        event = Some(TableEvent::Command {
                            view: 0,
                            command: TableCommand::Paste,
                        });
                        ui.close();
                    }
                    if ui
                        .button(tr(lang, "Atualizar (F5)", "Refresh (F5)"))
                        .clicked()
                    {
                        refresh = true;
                        ui.close();
                    }
                });
                ui.scope_builder(egui::UiBuilder::new().max_rect(empty_rect), |ui| {
                    ui.allocate_ui_with_layout(
                        empty_rect.size(),
                        Layout::top_down(Align::Center),
                        |ui| {
                            ui.add_space((table_height / 2.0 - 18.0).max(8.0));
                            let message = if self.local.filter.trim().is_empty() {
                                tr(lang, "Pasta vazia", "Empty folder")
                            } else {
                                tr(lang, "Nada corresponde ao filtro", "No matches")
                            };
                            ui.label(RichText::new(message).size(12.0).color(theme.fg_muted()));
                        },
                    );
                });
            } else {
                // Retângulo fixo + clip: a tabela nunca invade o rodapé do painel.
                let (table_rect, table_response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), table_height),
                    Sense::click(),
                );
                if table_response.secondary_clicked() {
                    self.active = PaneKind::Local;
                }
                table_response.context_menu(|ui| {
                    ui.set_min_width(180.0);
                    if ui.button(tr(lang, "Nova pasta…", "New folder…")).clicked() {
                        create_dir = true;
                        ui.close();
                    }
                    if ui.button(tr(lang, "Novo arquivo…", "New file…")).clicked() {
                        create_file = true;
                        ui.close();
                    }
                    if self.cut_clipboard.is_some()
                        && ui
                            .button(tr(lang, "Colar (Ctrl+V)", "Paste (Ctrl+V)"))
                            .clicked()
                    {
                        event = Some(TableEvent::Command {
                            view: 0,
                            command: TableCommand::Paste,
                        });
                        ui.close();
                    }
                    if ui
                        .button(tr(lang, "Selecionar tudo", "Select all"))
                        .clicked()
                    {
                        toggle_all = Some(true);
                        ui.close();
                    }
                    if ui
                        .button(tr(lang, "Atualizar (F5)", "Refresh (F5)"))
                        .clicked()
                    {
                        refresh = true;
                        ui.close();
                    }
                });
                let scroll_to = self.local_scroll_to.take();
                ui.scope_builder(egui::UiBuilder::new().max_rect(table_rect), |ui| {
                    ui.set_clip_rect(table_rect);
                    let inline_edit = if let Some(create) = self
                        .inline_create
                        .as_mut()
                        .filter(|c| c.pane == PaneKind::Local)
                    {
                        Some(TableEdit::Create(&mut create.inline))
                    } else {
                        self.inline_rename
                            .as_mut()
                            .filter(|r| r.pane == PaneKind::Local)
                            .map(|r| TableEdit::Rename(&mut r.inline))
                    };
                    let cut_names = self
                        .cut_clipboard
                        .as_ref()
                        .filter(|c| c.source == PaneKind::Local && c.local_dir == self.local.path)
                        .map(|c| &c.names);
                    let output = dirview::draw_table(
                        ui,
                        theme,
                        "local_table",
                        &self.local.model,
                        table_height,
                        TableContext {
                            lang,
                            transfer_label: tr(lang, "Enviar", "Upload"),
                            drag_active,
                            inline_edit,
                            scroll_to_row: scroll_to,
                            cut_names,
                            can_paste: self.cut_clipboard.is_some(),
                            file_icons: Some(&mut self.file_icons),
                            local_dir: Some(&self.local.path),
                        },
                    );
                    event = output.event;
                    self.local_hovered_dir = output.hovered_dir;
                });
            }
            if let Some(event) = event {
                self.handle_local_event(ui.ctx(), event);
            }
            let footer = egui::Rect::from_min_size(
                egui::pos2(inner.left(), footer_top),
                egui::vec2(inner.width(), footer_height),
            );
            widgets::footer_bar(ui, theme, footer);
            ui.scope_builder(egui::UiBuilder::new().max_rect(footer), |ui| {
                ui.set_clip_rect(footer);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let count = self.local.model.view().len();
                    let selected = self.local.model.selection_len();
                    ui.label(
                        RichText::new(items_label(lang, count))
                            .size(11.0)
                            .color(theme.fg_muted()),
                    );
                    if selected > 0 {
                        // O contador de selecionados já vive na barra de status; aqui fica só o
                        // tamanho, que a barra não mostra.
                        ui.label(
                            RichText::new(format!(
                                "· {}",
                                filersk_domain::entry::format_size(
                                    self.local.model.selected_bytes()
                                )
                            ))
                            .size(11.0)
                            .color(theme.fg_muted()),
                        );
                    }
                });
            });
        });

        if filter_changed {
            let filter = self.local.filter.clone();
            self.local.model.set_filter(filter);
        }
        if let Some(select) = toggle_all {
            if select {
                self.local.model.select_all();
            } else {
                self.local.model.clear_selection();
            }
        }
        if upload {
            self.upload_selection();
        }
        if refresh {
            self.reload_local();
        }
        if up {
            self.go_up_local();
        }
        if create_dir {
            self.open_create_inline(PaneKind::Local, true);
        }
        if create_file {
            self.open_create_inline(PaneKind::Local, false);
        }
        if pick {
            // `set_parent` faz o diálogo ser *owned* pela janela principal: sem isso o
            // Explorer abre atrás do app, sem z-order garantido.
            if let Some(folder) = rfd::FileDialog::new()
                .set_parent(frame)
                .set_directory(&self.local.path)
                .pick_folder()
            {
                self.navigate_local(folder);
            }
        }
        if let Some(path) = nav {
            self.navigate_local(path);
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "painel remoto: cabeçalho, trilha, filtro, tabela e rodapé"
    )]
    fn draw_remote_pane(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let theme = self.theme;
        let lang = self.lang;
        let active = self.active == PaneKind::Remote;
        let drag_active =
            self.drag_payload.is_some() || ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
        let mut event: Option<TableEvent> = None;
        let mut refresh = false;
        let mut up = false;
        let mut create_dir = false;
        let mut create_file = false;
        let mut filter_changed = false;
        let mut toggle_all: Option<bool> = None;
        let mut download = false;
        let mut recent_click: Option<RecentConnection> = None;

        widgets::card(ui, theme, rect, active, |ui, inner| {
            ui.horizontal(|ui| {
                widgets::pane_title(ui, theme, tr(lang, "REMOTO", "REMOTE"), active);
                ui.add_space(2.0);
                if widgets::icon_button(
                    ui,
                    theme,
                    crate::icons::ARROW_LEFT,
                    tr(lang, "Voltar um nível", "Up one level"),
                )
                .clicked()
                {
                    up = true;
                }
                if widgets::icon_button(
                    ui,
                    theme,
                    crate::icons::ARROWS_CLOCKWISE,
                    tr(lang, "Atualizar", "Refresh"),
                )
                .clicked()
                {
                    refresh = true;
                }
                if self.connected.is_some()
                    && widgets::icon_button(
                        ui,
                        theme,
                        crate::icons::FOLDER_PLUS,
                        tr(lang, "Nova pasta", "New folder"),
                    )
                    .clicked()
                {
                    create_dir = true;
                }
                if self.connected.is_some()
                    && widgets::icon_button(
                        ui,
                        theme,
                        crate::icons::FILE_PLUS,
                        tr(lang, "Novo arquivo", "New file"),
                    )
                    .clicked()
                {
                    create_file = true;
                }
                if self.remote.loading {
                    ui.spinner();
                }
                draw_remote_breadcrumbs(ui, theme, lang, &self.remote.path, &self.handle);
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let response = ui.add_sized(
                    [180.0, 26.0],
                    egui::TextEdit::singleline(&mut self.remote.filter).hint_text(tr(
                        lang,
                        "Filtrar nesta pasta…",
                        "Filter this folder…",
                    )),
                );
                if response.changed() {
                    filter_changed = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let selected = self.remote.model.selection_len();
                    let all_selected = self.remote.model.all_selected();
                    let can_download = selected > 0 && self.connected.is_some();
                    let label = widgets::icon_text(
                        crate::icons::ARROW_LEFT,
                        tr(lang, "Baixar", "Download"),
                    );
                    let transfer = if can_download {
                        widgets::primary_button(ui, theme, &label)
                    } else {
                        ui.add_enabled(false, egui::Button::new(label))
                    };
                    if transfer.clicked() {
                        download = true;
                    }
                    ui.add_space(Theme::GAP);
                    let toggle_label = if all_selected {
                        tr(lang, "Desselecionar tudo", "Clear selection")
                    } else {
                        tr(lang, "Selecionar tudo", "Select all")
                    };
                    if widgets::ghost_button(ui, toggle_label).clicked() {
                        toggle_all = Some(!all_selected);
                    }
                });
            });
            ui.add_space(2.0);

            if self.connected.is_none() {
                // `available_height` não é recortado pelo cartão; usamos o cursor atual
                // até o fim do retângulo do painel para centralizar de verdade.
                let height = (ui.max_rect().bottom() - ui.cursor().top()).max(120.0);
                let recents = self.recents.len().min(5);
                // Altura do bloco (título + subtítulo + botões de recentes).
                let block = 20.0 + 4.0 + 16.0 + 14.0 + recents as f32 * 28.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), height),
                    Layout::top_down(Align::Center),
                    |ui| {
                        ui.add_space(((height - block) / 2.0).max(16.0));
                        ui.label(
                            RichText::new(tr(lang, "Conecte-se para navegar", "Connect to browse"))
                                .size(15.0)
                                .color(theme.fg_muted()),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Use a barra acima ou retome uma conexão recente.",
                                "Use the bar above or resume a recent connection.",
                            ))
                            .size(11.5)
                            .color(theme.fg_dim()),
                        );
                        ui.add_space(14.0);
                        for recent in self.recents.iter().take(5) {
                            let text =
                                format!("{}  ·  {}", recent.site_name, recent.display_target());
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(text).size(12.0).color(theme.fg_primary()),
                                    )
                                    .fill(theme.bg_elevated())
                                    .stroke(Stroke::new(1.0, theme.border()))
                                    .corner_radius(CornerRadius::same(Theme::RADIUS_CONTROL))
                                    .min_size(egui::vec2(0.0, 26.0)),
                                )
                                .clicked()
                            {
                                recent_click = Some(recent.clone());
                            }
                            ui.add_space(2.0);
                        }
                    },
                );
                return;
            }

            let footer_height = 32.0;
            let footer_top = inner.bottom() - footer_height;
            let table_height = (footer_top - ui.cursor().top() - 2.0).max(60.0);
            let has_inline_create = self
                .inline_create
                .as_ref()
                .is_some_and(|c| c.pane == PaneKind::Remote);
            if self.remote.model.view().is_empty() && !has_inline_create {
                let (empty_rect, empty_response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), table_height),
                    Sense::click(),
                );
                if empty_response.clicked() || empty_response.secondary_clicked() {
                    self.active = PaneKind::Remote;
                }
                empty_response.context_menu(|ui| {
                    ui.set_min_width(180.0);
                    if ui.button(tr(lang, "Nova pasta…", "New folder…")).clicked() {
                        create_dir = true;
                        ui.close();
                    }
                    if ui.button(tr(lang, "Novo arquivo…", "New file…")).clicked() {
                        create_file = true;
                        ui.close();
                    }
                    if self.cut_clipboard.is_some()
                        && self.connected.is_some()
                        && ui
                            .button(tr(lang, "Colar (Ctrl+V)", "Paste (Ctrl+V)"))
                            .clicked()
                    {
                        event = Some(TableEvent::Command {
                            view: 0,
                            command: TableCommand::Paste,
                        });
                        ui.close();
                    }
                    if ui
                        .button(tr(lang, "Atualizar (F5)", "Refresh (F5)"))
                        .clicked()
                    {
                        refresh = true;
                        ui.close();
                    }
                });
                ui.scope_builder(egui::UiBuilder::new().max_rect(empty_rect), |ui| {
                    ui.allocate_ui_with_layout(
                        empty_rect.size(),
                        Layout::top_down(Align::Center),
                        |ui| {
                            ui.add_space((table_height / 2.0 - 18.0).max(8.0));
                            let message = if self.remote.filter.trim().is_empty() {
                                tr(lang, "Pasta vazia", "Empty folder")
                            } else {
                                tr(lang, "Nada corresponde ao filtro", "No matches")
                            };
                            ui.label(RichText::new(message).size(12.0).color(theme.fg_muted()));
                        },
                    );
                });
            } else {
                // Retângulo fixo + clip, igual ao painel local: nada invade o rodapé.
                let (table_rect, table_response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), table_height),
                    Sense::click(),
                );
                if table_response.secondary_clicked() {
                    self.active = PaneKind::Remote;
                }
                table_response.context_menu(|ui| {
                    ui.set_min_width(180.0);
                    if ui.button(tr(lang, "Nova pasta…", "New folder…")).clicked() {
                        create_dir = true;
                        ui.close();
                    }
                    if ui.button(tr(lang, "Novo arquivo…", "New file…")).clicked() {
                        create_file = true;
                        ui.close();
                    }
                    if self.cut_clipboard.is_some()
                        && self.connected.is_some()
                        && ui
                            .button(tr(lang, "Colar (Ctrl+V)", "Paste (Ctrl+V)"))
                            .clicked()
                    {
                        event = Some(TableEvent::Command {
                            view: 0,
                            command: TableCommand::Paste,
                        });
                        ui.close();
                    }
                    if ui
                        .button(tr(lang, "Selecionar tudo", "Select all"))
                        .clicked()
                    {
                        toggle_all = Some(true);
                        ui.close();
                    }
                    if ui
                        .button(tr(lang, "Atualizar (F5)", "Refresh (F5)"))
                        .clicked()
                    {
                        refresh = true;
                        ui.close();
                    }
                });
                let scroll_to = self.remote_scroll_to.take();
                ui.scope_builder(egui::UiBuilder::new().max_rect(table_rect), |ui| {
                    ui.set_clip_rect(table_rect);
                    let inline_edit = if let Some(create) = self
                        .inline_create
                        .as_mut()
                        .filter(|c| c.pane == PaneKind::Remote)
                    {
                        Some(TableEdit::Create(&mut create.inline))
                    } else {
                        self.inline_rename
                            .as_mut()
                            .filter(|r| r.pane == PaneKind::Remote)
                            .map(|r| TableEdit::Rename(&mut r.inline))
                    };
                    let cut_names = self
                        .cut_clipboard
                        .as_ref()
                        .filter(|c| {
                            c.source == PaneKind::Remote && c.remote_dir == self.remote.path
                        })
                        .map(|c| &c.names);
                    let output = dirview::draw_table(
                        ui,
                        theme,
                        "remote_table",
                        &self.remote.model,
                        table_height,
                        TableContext {
                            lang,
                            transfer_label: tr(lang, "Baixar", "Download"),
                            drag_active,
                            inline_edit,
                            scroll_to_row: scroll_to,
                            cut_names,
                            can_paste: self.cut_clipboard.is_some() && self.connected.is_some(),
                            file_icons: Some(&mut self.file_icons),
                            local_dir: None,
                        },
                    );
                    event = output.event;
                    self.remote_hovered_dir = output.hovered_dir;
                });
            }
            if let Some(event) = event {
                self.handle_remote_event(ui.ctx(), event);
            }
            let footer = egui::Rect::from_min_size(
                egui::pos2(inner.left(), footer_top),
                egui::vec2(inner.width(), footer_height),
            );
            widgets::footer_bar(ui, theme, footer);
            ui.scope_builder(egui::UiBuilder::new().max_rect(footer), |ui| {
                ui.set_clip_rect(footer);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let count = self.remote.model.view().len();
                    let selected = self.remote.model.selection_len();
                    ui.label(
                        RichText::new(items_label(lang, count))
                            .size(11.0)
                            .color(theme.fg_muted()),
                    );
                    if selected > 0 {
                        ui.label(
                            RichText::new(format!(
                                "· {}",
                                filersk_domain::entry::format_size(
                                    self.remote.model.selected_bytes()
                                )
                            ))
                            .size(11.0)
                            .color(theme.fg_muted()),
                        );
                    }
                });
            });
        });

        if filter_changed {
            let filter = self.remote.filter.clone();
            self.remote.model.set_filter(filter);
        }
        if let Some(select) = toggle_all {
            if select {
                self.remote.model.select_all();
            } else {
                self.remote.model.clear_selection();
            }
        }
        if download {
            self.transfer_selection();
        }
        if refresh {
            let path = self.remote.path.clone();
            self.remote.loading = true;
            self.handle.send(Command::ListDir(path));
        }
        if up {
            self.go_up_remote();
        }
        if create_dir {
            self.open_create_inline(PaneKind::Remote, true);
        }
        if create_file {
            self.open_create_inline(PaneKind::Remote, false);
        }
        if let Some(recent) = recent_click {
            self.connect_recent(&recent);
        }
    }

    fn go_up_local(&mut self) {
        if let Some(parent) = self.local.path.parent() {
            let parent = parent.to_path_buf();
            self.navigate_local(parent);
        }
    }

    fn go_up_remote(&mut self) {
        if self.connected.is_none() {
            return;
        }
        let parent = self.remote.path.parent();
        self.remote.loading = true;
        self.handle.send(Command::ListDir(parent));
    }

    fn handle_drag_and_drop(&mut self, ctx: &egui::Context) {
        let pointer_pos = ctx.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
        if pointer_pos.is_some() {
            self.last_pointer_pos = pointer_pos;
        }
        let mut os_dropped: Vec<(Option<egui::Pos2>, Vec<PathBuf>)> = Vec::new();
        if let Some(receiver) = &self.os_drop {
            for ev in receiver.drain() {
                match ev {
                    crate::win_dnd::OsDropEvent::Hover(pos) => {
                        self.os_hover_pos = Some(pos);
                    }
                    crate::win_dnd::OsDropEvent::Leave => {
                        self.os_hover_pos = None;
                    }
                    crate::win_dnd::OsDropEvent::Drop { pos, paths } => {
                        self.os_hover_pos = None;
                        os_dropped.push((Some(pos), paths));
                    }
                }
            }
        }
        let hovered_os =
            self.os_hover_pos.is_some() || ctx.input(|i| !i.raw.hovered_files.is_empty());
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        let os_pos = self.os_hover_pos.or_else(|| {
            if hovered_os || !dropped.is_empty() {
                win_cursor::cursor_pos_in_viewport(ctx)
            } else {
                None
            }
        });
        let effective_pos = os_pos.or(pointer_pos).or(self.last_pointer_pos);

        if self.drag_payload.is_some() || hovered_os {
            self.paint_drop_target_border(ctx, effective_pos, hovered_os);
        }

        if let Some(payload) = self.drag_payload.clone() {
            if let Some(pos) = pointer_pos {
                self.paint_drag_preview(ctx, pos, &payload);
            }
            let released = ctx.input(|i| i.pointer.any_released());
            if released {
                self.drag_payload = None;
                if let Some(pos) = pointer_pos.or(self.last_pointer_pos) {
                    self.complete_internal_drop(pos, payload);
                }
            }
        }

        for (pos, paths) in os_dropped {
            self.complete_os_drop(pos, paths);
        }
        if !dropped.is_empty() {
            self.complete_os_drop(effective_pos, dropped);
        }
    }

    fn paint_drop_target_border(
        &self,
        ctx: &egui::Context,
        pos: Option<egui::Pos2>,
        hovered_os: bool,
    ) {
        let theme = self.theme;
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::NULL.with("dnd_pane_highlight"),
        ));
        let target_rect = if let Some(pos) = pos {
            if self.remote_card_rect.is_some_and(|r| r.contains(pos)) && self.connected.is_some() {
                self.remote_card_rect
            } else if self.local_card_rect.is_some_and(|r| r.contains(pos)) {
                self.local_card_rect
            } else if hovered_os && self.connected.is_some() {
                self.remote_card_rect
            } else {
                None
            }
        } else if hovered_os && self.connected.is_some() {
            self.remote_card_rect
        } else {
            None
        };
        if let Some(rect) = target_rect {
            painter.rect_stroke(
                rect,
                CornerRadius::same(Theme::RADIUS_PANEL),
                Stroke::new(2.0, theme.accent()),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn paint_drag_preview(&self, ctx: &egui::Context, pos: egui::Pos2, payload: &DragFiles) {
        let theme = self.theme;
        let action = self.describe_drop_action(pos, payload);
        egui::Area::new(egui::Id::NULL.with("dnd_preview"))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .fixed_pos(pos + egui::vec2(14.0, 14.0))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(theme.bg_elevated())
                    .stroke(Stroke::new(1.0, theme.accent()))
                    .corner_radius(CornerRadius::same(Theme::RADIUS_CONTROL))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.label(RichText::new(action).size(12.0).color(theme.fg_primary()));
                    });
            });
    }

    fn describe_drop_action(&self, pos: egui::Pos2, payload: &DragFiles) -> String {
        let over_local = self.local_card_rect.is_some_and(|r| r.contains(pos));
        let over_remote = self.remote_card_rect.is_some_and(|r| r.contains(pos));
        match payload.source {
            PaneKind::Local if over_remote && self.connected.is_some() => {
                if let Some(view) = self.remote_hovered_dir
                    && let Some((_, entry)) = self.remote.model.row(view)
                {
                    return format!("Enviar {} → {}", payload.label, entry.name);
                }
                format!("Enviar {} → {}", payload.label, self.remote.path)
            }
            PaneKind::Local if over_local => {
                if let Some(view) = self.local_hovered_dir
                    && let Some((_, entry)) = self.local.model.row(view)
                {
                    return format!("Mover {} → {}", payload.label, entry.name);
                }
                format!("Arrastando {}", payload.label)
            }
            PaneKind::Remote if over_local => {
                if let Some(view) = self.local_hovered_dir
                    && let Some((_, entry)) = self.local.model.row(view)
                {
                    return format!("Baixar {} → {}", payload.label, entry.name);
                }
                format!("Baixar {}", payload.label)
            }
            PaneKind::Remote if over_remote => {
                if let Some(view) = self.remote_hovered_dir
                    && let Some((_, entry)) = self.remote.model.row(view)
                {
                    return format!("Mover {} → {}", payload.label, entry.name);
                }
                format!("Arrastando {}", payload.label)
            }
            _ => format!("Arrastando {}", payload.label),
        }
    }

    fn complete_internal_drop(&mut self, pos: egui::Pos2, payload: DragFiles) {
        let over_local = self.local_card_rect.is_some_and(|r| r.contains(pos));
        let over_remote = self.remote_card_rect.is_some_and(|r| r.contains(pos));

        match payload.source {
            PaneKind::Local if over_remote && self.connected.is_some() => {
                let target_dir = self
                    .remote_hovered_dir
                    .and_then(|view| self.remote.model.row(view))
                    .map_or_else(|| self.remote.path.clone(), |(_, e)| e.path.clone());
                let files: Vec<PathBuf> = payload
                    .local_items
                    .into_iter()
                    .filter(|(_, is_dir)| !*is_dir)
                    .map(|(path, _)| path)
                    .collect();
                if files.is_empty() {
                    "Envio de pastas inteiras ainda não suportado; selecione arquivos."
                        .clone_into(&mut self.status);
                    return;
                }
                self.handle.send(Command::Upload {
                    local: files,
                    remote_dir: target_dir,
                });
            }
            PaneKind::Local if over_local => {
                let Some(view) = self.local_hovered_dir else {
                    return;
                };
                let Some((_, target_entry)) = self.local.model.row(view) else {
                    return;
                };
                let target_dir = target_entry.path.clone();
                let items: Vec<PathBuf> = payload
                    .local_items
                    .into_iter()
                    .map(|(path, _)| path)
                    .filter(|path| path != &target_dir)
                    .collect();
                self.move_local_items(&items, &target_dir);
            }
            PaneKind::Remote if over_local => {
                let target_dir = self
                    .local_hovered_dir
                    .and_then(|view| self.local.model.row(view))
                    .map_or_else(|| self.local.path.clone(), |(_, e)| e.path.clone());
                let files: Vec<RemotePath> = payload
                    .remote_items
                    .into_iter()
                    .filter(|(_, is_dir)| !*is_dir)
                    .map(|(path, _)| path)
                    .collect();
                if files.is_empty() {
                    "Download de pastas inteiras ainda não suportado; selecione arquivos."
                        .clone_into(&mut self.status);
                    return;
                }
                self.handle.send(Command::Download {
                    remote: files,
                    local_dir: target_dir,
                });
            }
            PaneKind::Remote if over_remote => {
                let Some(view) = self.remote_hovered_dir else {
                    return;
                };
                let Some((_, target_entry)) = self.remote.model.row(view) else {
                    return;
                };
                let target_dir = target_entry.path.clone();
                let items: Vec<RemotePath> = payload
                    .remote_items
                    .into_iter()
                    .map(|(path, _)| path)
                    .filter(|path| path != &target_dir)
                    .collect();
                if !items.is_empty() {
                    let undo_pairs: Vec<(RemotePath, RemotePath)> = items
                        .iter()
                        .filter_map(|from| {
                            let name = from.file_name();
                            if name.is_empty() {
                                return None;
                            }
                            let to = target_dir.join(name).ok()?;
                            (from != &to).then_some((to, from.clone()))
                        })
                        .collect();
                    if !undo_pairs.is_empty() {
                        self.push_undo(UndoAction::RemoteMoves(undo_pairs));
                    }
                    self.remote.loading = true;
                    self.handle.send(Command::MoveRemote { items, target_dir });
                }
            }
            _ => {}
        }
    }

    fn paste_from_os_clipboard(&mut self) {
        let Ok(mut cb) = arboard::Clipboard::new() else {
            return;
        };
        let paths = cb
            .get()
            .file_list()
            .ok()
            .filter(|list| !list.is_empty())
            .or_else(|| {
                cb.get_text()
                    .ok()
                    .map(|text| crate::win_dnd::parse_uri_or_path_lines(&text))
                    .filter(|list| !list.is_empty())
            });
        let Some(paths) = paths else {
            return;
        };
        match self.active {
            PaneKind::Remote if self.connected.is_some() => {
                let files: Vec<PathBuf> = paths.into_iter().filter(|p| !p.is_dir()).collect();
                if files.is_empty() {
                    tr(
                        self.lang,
                        "Envio de pastas inteiras ainda não suportado; cole arquivos.",
                        "Uploading entire folders is not supported yet; paste files.",
                    )
                    .clone_into(&mut self.status);
                    return;
                }
                self.handle.send(Command::Upload {
                    local: files,
                    remote_dir: self.remote.path.clone(),
                });
            }
            PaneKind::Local => {
                let target_dir = self.local.path.clone();
                self.copy_dropped_files_local(&paths, &target_dir);
            }
            PaneKind::Remote => {}
        }
    }

    fn complete_os_drop(&mut self, pos: Option<egui::Pos2>, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let over_remote = pos.is_some_and(|p| self.remote_card_rect.is_some_and(|r| r.contains(p)));
        let over_local = pos.is_some_and(|p| self.local_card_rect.is_some_and(|r| r.contains(p)));

        if over_remote || (!over_local && self.connected.is_some()) {
            if self.connected.is_none() {
                tr(
                    self.lang,
                    "Conecte-se a um servidor para enviar arquivos.",
                    "Connect to a server to upload files.",
                )
                .clone_into(&mut self.status);
                return;
            }
            let target_dir = self
                .remote_hovered_dir
                .and_then(|view| self.remote.model.row(view))
                .map_or_else(|| self.remote.path.clone(), |(_, e)| e.path.clone());
            let files: Vec<PathBuf> = paths.into_iter().filter(|p| !p.is_dir()).collect();
            if files.is_empty() {
                tr(
                    self.lang,
                    "Envio de pastas inteiras ainda não suportado; arraste arquivos.",
                    "Uploading entire folders is not supported yet; drag files.",
                )
                .clone_into(&mut self.status);
                return;
            }
            self.handle.send(Command::Upload {
                local: files,
                remote_dir: target_dir,
            });
        } else if over_local {
            let target_dir = self
                .local_hovered_dir
                .and_then(|view| self.local.model.row(view))
                .map_or_else(|| self.local.path.clone(), |(_, e)| e.path.clone());
            self.copy_dropped_files_local(&paths, &target_dir);
        }
    }

    fn move_local_items(&mut self, items: &[PathBuf], target_dir: &Path) {
        let mut moved_pairs = Vec::new();
        for src in items {
            let Some(name) = src.file_name() else {
                continue;
            };
            let dest = target_dir.join(name);
            if src == &dest {
                continue;
            }
            if dest.exists() {
                self.error = Some(format!(
                    "Já existe \"{}\" na pasta de destino.",
                    name.to_string_lossy()
                ));
                break;
            }
            if let Err(error) = std::fs::rename(src, &dest) {
                self.error = Some(format!("Falha ao mover: {error}"));
                break;
            }
            moved_pairs.push((dest, src.clone()));
        }
        if !moved_pairs.is_empty() {
            let count = moved_pairs.len();
            self.push_undo(UndoAction::LocalMoves(moved_pairs));
            self.status = format!("{count} item(ns) movido(s)");
            self.reload_local();
        }
    }

    fn cut_selection(&mut self) {
        match self.active {
            PaneKind::Local => {
                let local_items: Vec<(PathBuf, bool)> = self
                    .local
                    .model
                    .iter_selected()
                    .map(|e| (e.path.clone(), e.is_dir))
                    .collect();
                if local_items.is_empty() {
                    return;
                }
                let names: BTreeSet<String> = self
                    .local
                    .model
                    .iter_selected()
                    .map(|e| e.name.to_string())
                    .collect();
                let count = local_items.len();
                self.cut_clipboard = Some(CutClipboard {
                    source: PaneKind::Local,
                    local_dir: self.local.path.clone(),
                    remote_dir: RemotePath::root(),
                    local_items,
                    remote_items: Vec::new(),
                    names,
                });
                self.status = format!("{count} item(ns) recortado(s) — use Ctrl+V para colar");
            }
            PaneKind::Remote => {
                if self.connected.is_none() {
                    return;
                }
                let remote_items: Vec<(RemotePath, bool)> = self
                    .remote
                    .model
                    .iter_selected()
                    .map(|e| (e.path.clone(), e.is_dir()))
                    .collect();
                if remote_items.is_empty() {
                    return;
                }
                let names: BTreeSet<String> = self
                    .remote
                    .model
                    .iter_selected()
                    .map(|e| e.name.to_string())
                    .collect();
                let count = remote_items.len();
                self.cut_clipboard = Some(CutClipboard {
                    source: PaneKind::Remote,
                    local_dir: PathBuf::new(),
                    remote_dir: self.remote.path.clone(),
                    local_items: Vec::new(),
                    remote_items,
                    names,
                });
                self.status = format!("{count} item(ns) recortado(s) — use Ctrl+V para colar");
            }
        }
    }

    fn paste_clipboard(&mut self) {
        let Some(clip) = self.cut_clipboard.take() else {
            self.paste_from_os_clipboard();
            return;
        };
        match (clip.source, self.active) {
            (PaneKind::Local, PaneKind::Local) => {
                let items: Vec<PathBuf> = clip.local_items.into_iter().map(|(p, _)| p).collect();
                let target_dir = self.local.path.clone();
                self.move_local_items(&items, &target_dir);
            }
            (PaneKind::Remote, PaneKind::Remote) if self.connected.is_some() => {
                let target_dir = self.remote.path.clone();
                let items: Vec<RemotePath> =
                    clip.remote_items.into_iter().map(|(p, _)| p).collect();
                let undo_pairs: Vec<(RemotePath, RemotePath)> = items
                    .iter()
                    .filter_map(|from| {
                        let name = from.file_name();
                        if name.is_empty() {
                            return None;
                        }
                        let to = target_dir.join(name).ok()?;
                        (from != &to).then_some((to, from.clone()))
                    })
                    .collect();
                if !undo_pairs.is_empty() {
                    self.push_undo(UndoAction::RemoteMoves(undo_pairs));
                    self.remote.loading = true;
                    self.handle.send(Command::MoveRemote { items, target_dir });
                }
            }
            (PaneKind::Local, PaneKind::Remote) if self.connected.is_some() => {
                let files: Vec<PathBuf> = clip
                    .local_items
                    .into_iter()
                    .filter(|(_, is_dir)| !*is_dir)
                    .map(|(p, _)| p)
                    .collect();
                if files.is_empty() {
                    "Envio de pastas inteiras ainda não suportado; selecione arquivos."
                        .clone_into(&mut self.status);
                    return;
                }
                self.handle.send(Command::Upload {
                    local: files,
                    remote_dir: self.remote.path.clone(),
                });
            }
            (PaneKind::Remote, PaneKind::Local) => {
                let files: Vec<RemotePath> = clip
                    .remote_items
                    .into_iter()
                    .filter(|(_, is_dir)| !*is_dir)
                    .map(|(p, _)| p)
                    .collect();
                if files.is_empty() {
                    "Download de pastas inteiras ainda não suportado; selecione arquivos."
                        .clone_into(&mut self.status);
                    return;
                }
                self.handle.send(Command::Download {
                    remote: files,
                    local_dir: self.local.path.clone(),
                });
            }
            _ => {}
        }
    }

    fn push_undo(&mut self, action: UndoAction) {
        if self.undo_stack.len() >= 20 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(action);
    }

    fn undo_last_action(&mut self) {
        let Some(action) = self.undo_stack.pop() else {
            return;
        };
        match action {
            UndoAction::LocalMoves(pairs) => {
                let mut undone = 0usize;
                for (current, original) in pairs {
                    if !current.exists() || original.exists() {
                        continue;
                    }
                    if let Err(error) = std::fs::rename(&current, &original) {
                        self.error = Some(format!("Falha ao desfazer: {error}"));
                        break;
                    }
                    undone += 1;
                }
                if undone > 0 {
                    "Ação desfeita (Ctrl+Z)".clone_into(&mut self.status);
                    self.reload_local();
                }
            }
            UndoAction::RemoteMoves(pairs) => {
                if self.connected.is_none() {
                    return;
                }
                self.remote.loading = true;
                for (current, original) in pairs {
                    self.handle.send(Command::Rename {
                        from: current,
                        to: original,
                    });
                }
                "Ação desfeita (Ctrl+Z)".clone_into(&mut self.status);
            }
        }
    }

    fn copy_dropped_files_local(&mut self, paths: &[PathBuf], target_dir: &Path) {
        let mut copied = 0usize;
        for src in paths {
            if src.is_dir() {
                continue;
            }
            let Some(name) = src.file_name() else {
                continue;
            };
            let dest = target_dir.join(name);
            if src == &dest {
                continue;
            }
            if dest.exists() {
                self.error = Some(format!(
                    "Já existe \"{}\" na pasta de destino.",
                    name.to_string_lossy()
                ));
                break;
            }
            if let Err(error) = std::fs::copy(src, &dest) {
                self.error = Some(format!("Falha ao copiar arquivo: {error}"));
                break;
            }
            copied += 1;
        }
        if copied > 0 {
            self.status = format!("{copied} arquivo(s) copiado(s)");
            self.reload_local();
        }
    }
    fn persist_prefs(&self) {
        i18n::save_prefs(&UiPrefs {
            dark: self.target_dark,
            lang: self.lang,
            ignored_version: self.ignored_version.clone(),
        });
    }

    fn draw_update_banner(&mut self, ui: &mut egui::Ui) {
        let Some(mut banner) = self.update_banner.take() else {
            return;
        };
        if banner.slide < 1.0 {
            let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.001, 0.05);
            banner.slide = (banner.slide + dt / 0.18).min(1.0);
            ui.ctx().request_repaint();
        }
        let theme = self.theme;
        let lang = self.lang;
        let mut accept = false;
        let mut dismiss = false;
        let pad_v = (6.0 * banner.slide).round() as i8;

        egui::Panel::top("update_banner")
            .frame(
                egui::Frame::NONE
                    .fill(theme.bg_banner())
                    .stroke(Stroke::new(1.0, theme.border_banner()))
                    .inner_margin(Margin::symmetric(Theme::MARGIN_I8, pad_v)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let message = match lang {
                        Lang::PtBr => format!(
                            "Nova versão v{} encontrada — deseja atualizar?",
                            banner.version
                        ),
                        Lang::En => format!(
                            "New version v{} available — would you like to update?",
                            banner.version
                        ),
                    };
                    ui.label(RichText::new(message).size(12.0).color(theme.fg_primary()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::ghost_button(ui, tr(lang, "Agora não", "Not now")).clicked() {
                            dismiss = true;
                        }
                        if widgets::primary_button(ui, theme, tr(lang, "Atualizar", "Update"))
                            .clicked()
                        {
                            accept = true;
                        }
                    });
                });
            });

        if accept {
            if banner
                .url
                .starts_with("https://github.com/Rescker/FileRSK/releases/")
                && !banner.url.chars().any(char::is_control)
            {
                let _ = std::process::Command::new("cmd")
                    .args(["/C", "start", "", &banner.url])
                    .spawn();
            }
            return;
        }
        if dismiss {
            self.ignored_version = Some(banner.version);
            self.persist_prefs();
            return;
        }
        self.update_banner = Some(banner);
    }

    fn step_theme_fade(&mut self, ctx: &egui::Context) {
        let target = if self.target_dark { 1.0_f32 } else { 0.0_f32 };
        if (self.theme_blend - target).abs() > 0.005 {
            let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
            let step = dt / 0.18;
            if self.theme_blend < target {
                self.theme_blend = (self.theme_blend + step).min(target);
            } else {
                self.theme_blend = (self.theme_blend - step).max(target);
            }
            self.theme = Theme::at(self.theme_blend);
            apply_theme(ctx, self.theme);
            ctx.request_repaint();
        } else if (self.theme.blend - target).abs() > f32::EPSILON {
            self.theme_blend = target;
            self.theme = Theme::at(target);
            apply_theme(ctx, self.theme);
        }
    }
}

impl eframe::App for FileRskApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.step_theme_fade(ui.ctx());
        self.file_icons.poll(ui.ctx());
        self.drain_events();
        self.poll_edit_watcher();
        self.handle_shortcuts(ui.ctx());

        let is_maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        handle_window_resize(ui.ctx(), is_maximized);

        self.draw_top(ui, is_maximized);
        self.draw_update_banner(ui);
        self.draw_status(ui);
        if self.show_queue {
            self.draw_queue(ui);
        }
        self.draw_panes(ui, frame);
        self.draw_log(ui);
        self.draw_history(ui);
        self.draw_sites(ui);
        self.draw_settings_dialog(ui);
        self.draw_save_site(ui);
        self.draw_delete_dialog(ui);
        self.draw_properties_dialog(ui);
        self.draw_error(ui);

        if !is_maximized {
            let border_painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                ui.make_persistent_id("window_border"),
            ));
            border_painter.rect_stroke(
                ui.ctx().content_rect(),
                CornerRadius::ZERO,
                Stroke::new(1.0, self.theme.border()),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.handle.shutdown();
    }
}

/// Redimensionamento pelas bordas para janela sem decorações nativas.
fn handle_window_resize(ctx: &egui::Context, is_maximized: bool) {
    const BORDER: f32 = 5.0;
    if is_maximized || ctx.egui_is_using_pointer() {
        return;
    }
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let rect = ctx.content_rect();
    let left = pos.x - rect.left() <= BORDER;
    let right = rect.right() - pos.x <= BORDER;
    let top = pos.y - rect.top() <= BORDER;
    let bottom = rect.bottom() - pos.y <= BORDER;

    let dir = match (left, right, top, bottom) {
        (true, _, true, _) => Some(egui::ResizeDirection::NorthWest),
        (_, true, true, _) => Some(egui::ResizeDirection::NorthEast),
        (true, _, _, true) => Some(egui::ResizeDirection::SouthWest),
        (_, true, _, true) => Some(egui::ResizeDirection::SouthEast),
        (true, _, _, _) => Some(egui::ResizeDirection::West),
        (_, true, _, _) => Some(egui::ResizeDirection::East),
        (_, _, true, _) => Some(egui::ResizeDirection::North),
        (_, _, _, true) => Some(egui::ResizeDirection::South),
        _ => None,
    };

    if let Some(dir) = dir {
        let cursor = match dir {
            egui::ResizeDirection::North | egui::ResizeDirection::South => {
                egui::CursorIcon::ResizeVertical
            }
            egui::ResizeDirection::East | egui::ResizeDirection::West => {
                egui::CursorIcon::ResizeHorizontal
            }
            egui::ResizeDirection::NorthWest | egui::ResizeDirection::SouthEast => {
                egui::CursorIcon::ResizeNwSe
            }
            egui::ResizeDirection::NorthEast | egui::ResizeDirection::SouthWest => {
                egui::CursorIcon::ResizeNeSw
            }
        };
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flags de teclas lidas de uma vez do contexto do egui"
)]
struct Shortcuts {
    tab: bool,
    refresh: bool,
    rename: bool,
    delete: bool,
    enter: bool,
    escape: bool,
    select_all: bool,
    cut: bool,
    paste: bool,
    undo: bool,
    toggle_queue: bool,
    save_site: bool,
    up: bool,
    down: bool,
    home: bool,
    end: bool,
    page_up: bool,
    page_down: bool,
    shift: bool,
}

impl Shortcuts {
    fn read(ctx: &egui::Context) -> Self {
        ctx.input(|input| Self {
            tab: input.key_pressed(egui::Key::Tab),
            refresh: input.key_pressed(egui::Key::F5),
            rename: input.key_pressed(egui::Key::F2),
            delete: input.key_pressed(egui::Key::Delete),
            enter: input.key_pressed(egui::Key::Enter),
            escape: input.key_pressed(egui::Key::Escape),
            select_all: input.modifiers.command && input.key_pressed(egui::Key::A),
            cut: (input.modifiers.command && input.key_pressed(egui::Key::X))
                || input.events.iter().any(|e| matches!(e, egui::Event::Cut)),
            paste: (input.modifiers.command && input.key_pressed(egui::Key::V))
                || input
                    .events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Paste(_))),
            undo: input.modifiers.command && input.key_pressed(egui::Key::Z),
            toggle_queue: input.modifiers.command && input.key_pressed(egui::Key::P),
            save_site: input.modifiers.command && input.key_pressed(egui::Key::S),
            up: input.key_pressed(egui::Key::ArrowUp),
            down: input.key_pressed(egui::Key::ArrowDown),
            home: input.key_pressed(egui::Key::Home),
            end: input.key_pressed(egui::Key::End),
            page_up: input.key_pressed(egui::Key::PageUp),
            page_down: input.key_pressed(egui::Key::PageDown),
            shift: input.modifiers.shift,
        })
    }
}

/// Aplica o tema nos dois slots (claro e escuro) e força o ativo.
///
/// `Context::set_visuals` só afeta o tema ativo no momento; como o padrão é seguir o sistema,
/// é preciso escrever nos dois e fixar a preferência.
fn apply_theme(ctx: &egui::Context, theme: Theme) {
    let visuals = theme.visuals();
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals);
    ctx.set_theme(if theme.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ctx.all_styles_mut(|style| {
        style.spacing = theme.spacing();
        style.animation_time = 0.12;
        Theme::apply_text_styles(style);
    });
}

fn draw_remote_breadcrumbs(
    ui: &mut egui::Ui,
    theme: Theme,
    lang: Lang,
    path: &RemotePath,
    handle: &AppHandle,
) {
    let root = ui
        .add(
            egui::Button::new(
                RichText::new(crate::icons::HOUSE)
                    .size(14.0)
                    .color(theme.fg_muted()),
            )
            .fill(theme.bg_input())
            .stroke(Stroke::new(1.0, theme.border()))
            .corner_radius(CornerRadius::same(Theme::RADIUS_CONTROL))
            .min_size(egui::vec2(26.0, 26.0)),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr(lang, "Raiz do servidor", "Server root"));
    if root.clicked() {
        handle.send(Command::ListDir(RemotePath::root()));
    }
    let mut prefix = String::new();
    for segment in path.segments() {
        prefix.push('/');
        prefix.push_str(segment);
        ui.label(RichText::new("/").size(11.0).color(theme.fg_dim()));
        if ui
            .add(
                egui::Button::new(RichText::new(segment).size(11.5).color(theme.fg_muted()))
                    .frame(false),
            )
            .clicked()
        {
            if let Ok(target) = RemotePath::parse(&prefix) {
                handle.send(Command::ListDir(target));
            }
        }
    }
}

fn theme_pill_switcher(ui: &mut egui::Ui, theme: Theme, lang: Lang, target_dark: &mut bool) {
    egui::Frame::NONE
        .fill(theme.bg_input())
        .stroke(Stroke::new(1.0, theme.border()))
        .corner_radius(CornerRadius::same(18))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (is_dark, icon, label) in [
                    (true, crate::icons::MOON, tr(lang, "Escuro", "Dark")),
                    (false, crate::icons::SUN, tr(lang, "Claro", "Light")),
                ] {
                    let active = *target_dark == is_dark;
                    let text_color = if active {
                        theme.on_accent()
                    } else {
                        theme.fg_muted()
                    };
                    let fill = if active {
                        theme.accent()
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(widgets::icon_text(icon, label))
                                    .size(12.0)
                                    .color(text_color),
                            )
                            .fill(fill)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(14))
                            .min_size(egui::vec2(92.0, 26.0)),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        *target_dark = is_dark;
                    }
                }
            });
        });
}

fn protocol_label(lang: Lang, protocol: filersk_domain::Protocol) -> &'static str {
    match protocol {
        filersk_domain::Protocol::Ftp => "FTP",
        filersk_domain::Protocol::FtpsExplicit => tr(lang, "FTPS explícito", "FTPS explicit"),
        filersk_domain::Protocol::FtpsImplicit => tr(lang, "FTPS implícito", "FTPS implicit"),
        filersk_domain::Protocol::Sftp => "SFTP",
    }
}

fn draw_history_row(ui: &mut egui::Ui, theme: Theme, lang: Lang, entry: &HistoryEntry) {
    let file_name = std::path::Path::new(&entry.local_path)
        .file_name()
        .map_or_else(
            || entry.remote_path.clone(),
            |n| n.to_string_lossy().into_owned(),
        );
    let dir_label = match entry.direction {
        Direction::Upload => tr(lang, "Envio", "Upload"),
        Direction::Download => tr(lang, "Download", "Download"),
    };
    let size_text = entry
        .size_bytes
        .map_or_else(|| "—".to_owned(), filersk_domain::entry::format_size);
    let date_text = filersk_domain::entry::format_timestamp(Some(entry.finished_at));

    ui.horizontal(|ui| {
        widgets::badge(
            ui,
            widgets::state_color(theme, entry.state),
            state_label(lang, entry.state),
        );
        ui.label(RichText::new(dir_label).size(11.0).color(theme.fg_muted()));
        ui.add(
            egui::Label::new(
                RichText::new(&file_name)
                    .size(12.0)
                    .color(theme.fg_primary()),
            )
            .truncate(),
        )
        .on_hover_text(&entry.remote_path);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(date_text).size(11.0).color(theme.fg_dim()));
            ui.label(RichText::new(size_text).size(11.0).color(theme.fg_muted()));
        });
    });
}

fn draw_queue_progress(ui: &mut egui::Ui, theme: Theme, item: &filersk_app::QueueRow) {
    let completed = item.state == TransferState::Completed;
    let fraction = if completed {
        1.0
    } else {
        item.progress().unwrap_or(0.0).clamp(0.0, 1.0)
    };
    let done_bytes = if completed {
        item.total.unwrap_or(item.bytes_done)
    } else {
        item.bytes_done
    };
    let size_text = match item.total {
        Some(total) => format!(
            "{} / {}",
            filersk_domain::entry::format_size(done_bytes),
            filersk_domain::entry::format_size(total)
        ),
        None => filersk_domain::entry::format_size(done_bytes),
    };
    let pct_text = if completed || item.total.is_some() {
        format!("{}%", (fraction * 100.0).round() as u32)
    } else {
        "—".to_owned()
    };

    let width = (ui.available_width() - 8.0).max(60.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 22.0), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }

    let painter = ui.painter();
    let label_color = if item.state == TransferState::Queued {
        theme.fg_muted()
    } else {
        theme.fg_primary()
    };
    let pct_color = if item.state == TransferState::Queued {
        theme.fg_dim()
    } else {
        widgets::state_color(theme, item.state)
    };

    let font = egui::FontId::proportional(10.5);
    painter.text(
        egui::pos2(rect.left(), rect.top() + 1.0),
        egui::Align2::LEFT_TOP,
        size_text,
        font.clone(),
        label_color,
    );
    painter.text(
        egui::pos2(rect.right(), rect.top() + 1.0),
        egui::Align2::RIGHT_TOP,
        pct_text,
        font,
        pct_color,
    );

    let bar_rect = egui::Rect::from_min_max(
        egui::pos2(rect.left(), rect.bottom() - 5.0),
        egui::pos2(rect.right(), rect.bottom()),
    );
    let radius = CornerRadius::same(3);
    painter.rect_filled(bar_rect, radius, theme.bg_input());
    painter.rect_stroke(
        bar_rect,
        radius,
        Stroke::new(0.75, theme.border()),
        egui::StrokeKind::Inside,
    );
    if fraction > 0.0 {
        let fill_w = (bar_rect.width() * fraction).clamp(5.0, bar_rect.width());
        let fill_rect =
            egui::Rect::from_min_size(bar_rect.min, egui::vec2(fill_w, bar_rect.height()));
        painter.rect_filled(fill_rect, radius, widgets::state_color(theme, item.state));
    }
}

fn direction_label(lang: Lang, direction: &str) -> &'static str {
    if direction == "upload" {
        tr(lang, "Envio", "Upload")
    } else {
        "Download"
    }
}

fn items_label(lang: Lang, count: usize) -> String {
    if count == 1 {
        "1 item".to_owned()
    } else {
        format!("{count} {}", tr(lang, "itens", "items"))
    }
}

fn selection_label(lang: Lang, count: usize) -> String {
    if count == 1 {
        tr(lang, "1 selecionado", "1 selected").to_owned()
    } else {
        format!("{count} {}", tr(lang, "selecionados", "selected"))
    }
}

fn state_label(lang: Lang, state: TransferState) -> &'static str {
    match state {
        TransferState::Queued => tr(lang, "Na fila", "Queued"),
        TransferState::WaitingSlot => tr(lang, "Aguardando", "Waiting"),
        TransferState::Checking => tr(lang, "Verificando", "Checking"),
        TransferState::AwaitingDecision => tr(lang, "Decisão", "Decision"),
        TransferState::Running => tr(lang, "Transferindo", "Transferring"),
        TransferState::Pausing => tr(lang, "Pausando", "Pausing"),
        TransferState::Paused => tr(lang, "Pausado", "Paused"),
        TransferState::RetryWait => tr(lang, "Retentando", "Retrying"),
        TransferState::Cancelling => tr(lang, "Cancelando", "Cancelling"),
        TransferState::Completed => tr(lang, "Concluído", "Completed"),
        TransferState::Failed => tr(lang, "Falhou", "Failed"),
        TransferState::Cancelled => tr(lang, "Cancelado", "Cancelled"),
        TransferState::Skipped => tr(lang, "Pulado", "Skipped"),
    }
}

#[cfg(target_os = "windows")]
#[expect(
    unsafe_code,
    reason = "GetCursorPos é necessário porque o winit não emite CursorMoved durante OLE drag-and-drop do Windows Explorer"
)]
mod win_cursor {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    pub fn cursor_pos_in_viewport(ctx: &eframe::egui::Context) -> Option<eframe::egui::Pos2> {
        let inner_rect = ctx.input(|i| i.viewport().inner_rect)?;
        let ppp = ctx.pixels_per_point();
        if ppp <= 0.0 {
            return None;
        }
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: `pt` é uma variável local válida na stack passada como ponteiro mutável para GetCursorPos.
        let ok = unsafe { GetCursorPos(&raw mut pt) };
        if ok == 0 {
            return None;
        }
        let x = pt.x as f32 / ppp - inner_rect.min.x;
        let y = pt.y as f32 / ppp - inner_rect.min.y;
        Some(eframe::egui::pos2(x, y))
    }
}

#[cfg(not(target_os = "windows"))]
mod win_cursor {
    pub const fn cursor_pos_in_viewport(
        _ctx: &eframe::egui::Context,
    ) -> Option<eframe::egui::Pos2> {
        None
    }
}

#[derive(Clone)]
struct WatchedEdit {
    local_path: PathBuf,
    remote_dir: RemotePath,
    last_mtime: Option<std::time::SystemTime>,
}

enum WatchMsg {
    Add(WatchedEdit),
    Clear,
}

struct EditWatcher {
    cmd_tx: std::sync::mpsc::SyncSender<WatchMsg>,
    changed_rx: std::sync::mpsc::Receiver<WatchedEdit>,
}

impl EditWatcher {
    fn new(repaint: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (cmd_tx, cmd_rx) = std::sync::mpsc::sync_channel::<WatchMsg>(64);
        let (changed_tx, changed_rx) = std::sync::mpsc::channel::<WatchedEdit>();
        let _ = std::thread::Builder::new()
            .name("filersk-edit-watch".to_owned())
            .spawn(move || {
                let mut watched: Vec<WatchedEdit> = Vec::new();
                loop {
                    while let Ok(msg) = cmd_rx.try_recv() {
                        match msg {
                            WatchMsg::Add(item) => {
                                watched.retain(|w| w.local_path != item.local_path);
                                watched.push(item);
                            }
                            WatchMsg::Clear => watched.clear(),
                        }
                    }
                    let mut any_changed = false;
                    for item in &mut watched {
                        if let Ok(meta) = std::fs::metadata(&item.local_path)
                            && let Ok(mtime) = meta.modified()
                            && item.last_mtime.is_none_or(|prev| mtime > prev)
                        {
                            item.last_mtime = Some(mtime);
                            let _ = changed_tx.send(item.clone());
                            any_changed = true;
                        }
                    }
                    if any_changed {
                        (repaint)();
                    }
                    std::thread::sleep(std::time::Duration::from_millis(500));
                }
            });
        Self { cmd_tx, changed_rx }
    }

    fn watch(&self, item: WatchedEdit) {
        let _ = self.cmd_tx.try_send(WatchMsg::Add(item));
    }

    fn clear(&self) {
        let _ = self.cmd_tx.try_send(WatchMsg::Clear);
    }

    fn poll(&self) -> Vec<WatchedEdit> {
        let mut out = Vec::new();
        while let Ok(item) = self.changed_rx.try_recv() {
            out.push(item);
        }
        out
    }
}

fn open_with_system(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let program = "explorer.exe";
    #[cfg(target_os = "linux")]
    let program = "xdg-open";
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let program = "open";

    std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Falha ao abrir arquivo: {error}"))
}

fn read_local(path: &Path) -> Vec<LocalEntry> {
    let Ok(reader) = std::fs::read_dir(path) else {
        return Vec::new();
    };

    let entries: Vec<LocalEntry> = reader
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = metadata.is_dir();
            let size = metadata.len();
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX));
            Some(LocalEntry {
                name: Arc::from(name.as_str()),
                path: entry.path(),
                is_dir,
                size,
                modified,
                size_text: Arc::from(if is_dir {
                    String::new()
                } else {
                    filersk_domain::entry::format_size(size)
                }),
                date_text: Arc::from(filersk_domain::entry::format_timestamp(modified)),
            })
        })
        .collect();

    entries
}

fn permission_row(
    ui: &mut egui::Ui,
    label: &str,
    mode: &mut u32,
    read_bit: u32,
    write_bit: u32,
    exec_bit: u32,
) {
    ui.label(label);
    for bit in [read_bit, write_bit, exec_bit] {
        let mut checked = (*mode & bit) != 0;
        if ui.checkbox(&mut checked, "").changed() {
            if checked {
                *mode |= bit;
            } else {
                *mode &= !bit;
            }
        }
    }
    ui.end_row();
}

fn queue_metrics(queue: &[QueueRow]) -> (usize, usize, u64, u64) {
    let active = queue
        .iter()
        .filter(|row| row.state == TransferState::Running)
        .count();
    let pending = queue
        .iter()
        .filter(|row| {
            matches!(
                row.state,
                TransferState::Queued | TransferState::WaitingSlot
            )
        })
        .count();
    let up = queue
        .iter()
        .filter(|row| row.direction == "upload")
        .map(|row| row.bytes_per_second)
        .sum();
    let down = queue
        .iter()
        .filter(|row| row.direction == "download")
        .map(|row| row.bytes_per_second)
        .sum();
    (active, pending, up, down)
}

fn validate_entry_name(raw: &str, local: bool, lang: Lang) -> Result<&str, &'static str> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(tr(lang, "Informe um nome.", "Please enter a name."));
    }
    if name == "." || name == ".." {
        return Err(tr(lang, "Nome inválido.", "Invalid name."));
    }
    if name.contains('/') || name.contains('\\') || name.chars().any(char::is_control) {
        return Err(tr(
            lang,
            "O nome não pode conter barras ou caracteres de controle.",
            "Name cannot contain slashes or control characters.",
        ));
    }
    if local {
        if name.contains(':') || name.ends_with('.') || name.ends_with(' ') {
            return Err(tr(
                lang,
                "Nome inválido para arquivo ou pasta no Windows.",
                "Invalid Windows file or folder name.",
            ));
        }
        let stem = name.split('.').next().unwrap_or(name);
        let upper = stem.to_ascii_uppercase();
        if matches!(
            upper.as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        ) {
            return Err(tr(
                lang,
                "Nome reservado pelo Windows.",
                "Reserved Windows name.",
            ));
        }
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_entry_name_accepts_valid_names() {
        assert_eq!(validate_entry_name("docs", true, Lang::PtBr), Ok("docs"));
        assert_eq!(
            validate_entry_name("  relatorio.pdf  ", false, Lang::En),
            Ok("relatorio.pdf")
        );
    }

    #[test]
    fn validate_entry_name_rejects_traversal_and_separators() {
        assert!(validate_entry_name("", true, Lang::PtBr).is_err());
        assert!(validate_entry_name(".", true, Lang::En).is_err());
        assert!(validate_entry_name("..", false, Lang::PtBr).is_err());
        assert!(validate_entry_name("a/b", false, Lang::En).is_err());
        assert!(validate_entry_name("a\\b", true, Lang::PtBr).is_err());
        assert!(validate_entry_name("a\nb", false, Lang::En).is_err());
    }

    #[test]
    fn validate_entry_name_rejects_windows_reserved_for_local() {
        assert!(validate_entry_name("CON", true, Lang::PtBr).is_err());
        assert!(validate_entry_name("nul.txt", true, Lang::En).is_err());
        assert!(validate_entry_name("C:file", true, Lang::PtBr).is_err());
        assert!(validate_entry_name("file.", true, Lang::En).is_err());
        assert!(validate_entry_name("CON", false, Lang::En).is_ok());
    }
}
