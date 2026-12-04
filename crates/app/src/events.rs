//! Contratos entre UI e núcleo.

use std::path::PathBuf;

use filersk_domain::{
    Entry, HistoryEntry, ItemId, RecentConnection, RemotePath, Site, SiteId, TransferState,
};

/// Ações que a UI pode pedir ao núcleo.
#[derive(Clone, Debug)]
pub enum Command {
    Connect {
        site: Site,
        password: String,
        remote_dir: Option<RemotePath>,
    },
    Disconnect,
    ListDir(RemotePath),
    ChangeDir(RemotePath),
    CreateDir(RemotePath),
    CreateFile(RemotePath),
    Rename {
        from: RemotePath,
        to: RemotePath,
    },
    MoveRemote {
        items: Vec<RemotePath>,
        target_dir: RemotePath,
    },
    DeleteRemote {
        items: Vec<(RemotePath, bool)>,
    },
    Chmod {
        path: RemotePath,
        mode: u32,
    },
    Download {
        remote: Vec<RemotePath>,
        local_dir: PathBuf,
    },
    DownloadForEdit {
        remote: RemotePath,
        local_path: PathBuf,
    },
    Upload {
        local: Vec<PathBuf>,
        remote_dir: RemotePath,
    },
    Cancel(ItemId),
    Pause(ItemId),
    Resume(ItemId),
    RemoveItem(ItemId),
    ClearFinished,
    SetQueueRunning(bool),
    SetMaxConcurrent(usize),
    LoadSites,
    SaveSite {
        site: Site,
        password: Option<String>,
    },
    DeleteSite(SiteId),
    LoadRecents,
    ClearRecents,
    LoadHistory,
    ClearHistory,
    Shutdown,
}

/// Eventos que o núcleo publica para a UI.
#[derive(Clone, Debug)]
pub enum Event {
    Connected {
        site_name: String,
        host: String,
        port: u16,
        tls: bool,
        cwd: RemotePath,
    },
    Disconnected,
    Listing {
        path: RemotePath,
        entries: Vec<Entry>,
    },
    LocalChanged,
    EditReady {
        local_path: PathBuf,
        remote_dir: RemotePath,
    },
    Queue(Vec<QueueRow>),
    Progress {
        item_id: ItemId,
        bytes_done: u64,
        total: Option<u64>,
        bytes_per_second: u64,
    },
    Log {
        level: LogLevel,
        message: String,
    },
    Sites(Vec<Site>),
    Recents(Vec<RecentConnection>),
    History(Vec<HistoryEntry>),
    UpdateAvailable {
        version: String,
        url: String,
    },
    Error(String),
}

/// Severidade exibida no painel de log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

/// Linha da fila pronta para exibição.
#[derive(Clone, Debug)]
pub struct QueueRow {
    pub id: ItemId,
    pub name: String,
    pub remote_path: String,
    pub direction: &'static str,
    pub state: TransferState,
    pub bytes_done: u64,
    pub total: Option<u64>,
    pub bytes_per_second: u64,
    pub error: Option<String>,
}

impl QueueRow {
    /// Progresso entre 0 e 1, ou `None` se o tamanho é desconhecido.
    #[must_use]
    pub fn progress(&self) -> Option<f32> {
        let total = self.total?;
        if total == 0 {
            return Some(1.0);
        }
        Some((self.bytes_done as f32 / total as f32).clamp(0.0, 1.0))
    }
}
