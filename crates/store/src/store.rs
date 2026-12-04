//! Acesso ao banco: um escritor dedicado, leituras na mesma thread.

use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::thread;

use filersk_domain::{
    AttemptId, BatchId, Direction, HistoryEntry, ItemId, Priority, Protocol, QueueItem,
    RecentConnection, Site, SiteId, TlsMode, TransferMode, TransferState,
};
use rusqlite::{Connection, params};
use tracing::{debug, info};

use crate::error::{Result, StoreError};
use crate::schema;

/// Conexão com o banco. Não é `Sync`: fica confinada a uma thread.
pub struct Store {
    connection: Connection,
}

impl Store {
    /// Abre (ou cria) o banco e aplica as migrações.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let connection = Connection::open(path)?;
        let version = schema::migrate(&connection)?;
        info!(version, path = %path.display(), "banco aberto");
        Ok(Self { connection })
    }

    /// Banco em memória, para testes.
    pub fn in_memory() -> Result<Self> {
        let connection = Connection::open_in_memory()?;
        schema::migrate(&connection)?;
        Ok(Self { connection })
    }

    /// Insere ou atualiza um perfil de conexão.
    pub fn upsert_site(&mut self, site: &Site) -> Result<()> {
        self.connection.execute(
            "INSERT INTO sites (
                id, name, protocol, host, port, username, credential_ref,
                initial_local_dir, initial_remote_dir, tls_mode, max_connections,
                transfer_mode, time_offset_sec, created_at, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                protocol = excluded.protocol,
                host = excluded.host,
                port = excluded.port,
                username = excluded.username,
                credential_ref = excluded.credential_ref,
                initial_local_dir = excluded.initial_local_dir,
                initial_remote_dir = excluded.initial_remote_dir,
                tls_mode = excluded.tls_mode,
                max_connections = excluded.max_connections,
                transfer_mode = excluded.transfer_mode,
                time_offset_sec = excluded.time_offset_sec,
                updated_at = excluded.updated_at",
            params![
                site.id.to_string(),
                site.name,
                site.protocol.as_str(),
                site.host,
                site.port,
                site.username,
                site.credential_ref,
                site.initial_local_dir,
                site.initial_remote_dir,
                tls_mode_str(site.tls_mode),
                site.max_connections,
                site.transfer_mode.as_str(),
                site.time_offset_sec,
                site.created_at,
                site.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Lista os perfis salvos, em ordem alfabética.
    pub fn sites(&self) -> Result<Vec<Site>> {
        let mut statement = self.connection.prepare(
            "SELECT id, name, protocol, host, port, username, credential_ref,
                    initial_local_dir, initial_remote_dir, tls_mode, max_connections,
                    transfer_mode, time_offset_sec, created_at, updated_at
             FROM sites ORDER BY name COLLATE NOCASE",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Site {
                id: SiteId::from_uuid(parse_uuid(&row.get::<_, String>(0)?)?),
                name: row.get(1)?,
                protocol: Protocol::parse(&row.get::<_, String>(2)?).unwrap_or(Protocol::Ftp),
                host: row.get(3)?,
                port: row.get::<_, i64>(4)? as u16,
                username: row.get(5)?,
                credential_ref: row.get(6)?,
                initial_local_dir: row.get(7)?,
                initial_remote_dir: row.get(8)?,
                tls_mode: parse_tls_mode(&row.get::<_, String>(9)?),
                max_connections: row.get::<_, i64>(10)? as u16,
                transfer_mode: parse_transfer_mode(&row.get::<_, String>(11)?),
                time_offset_sec: row.get::<_, i64>(12)? as i32,
                created_at: row.get(13)?,
                updated_at: row.get(14)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Remove um perfil e seus itens de fila.
    pub fn remove_site(&mut self, id: SiteId) -> Result<()> {
        self.connection.execute(
            "DELETE FROM queue_items WHERE site_id = ?1",
            params![id.to_string()],
        )?;
        self.connection
            .execute("DELETE FROM sites WHERE id = ?1", params![id.to_string()])?;
        Ok(())
    }

    /// Registra (ou atualiza) uma conexão recente. Sempre sem senha.
    pub fn record_recent(&mut self, recent: &RecentConnection) -> Result<()> {
        self.connection.execute(
            "INSERT INTO recent_connections (
                site_id, host, port, protocol, username, site_name, last_used_at, use_count
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,1)
             ON CONFLICT(host, port, protocol, username) DO UPDATE SET
                site_id = excluded.site_id,
                site_name = excluded.site_name,
                last_used_at = excluded.last_used_at,
                use_count = recent_connections.use_count + 1",
            params![
                recent.site_id.to_string(),
                recent.host,
                i64::from(recent.port),
                recent.protocol.as_str(),
                recent.username.as_deref().unwrap_or(""),
                recent.site_name,
                recent.last_used_at,
            ],
        )?;
        Ok(())
    }

    /// Lista as conexões mais recentes, da mais nova para a mais antiga.
    pub fn recents(&self, limit: usize) -> Result<Vec<RecentConnection>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut statement = self.connection.prepare(
            "SELECT site_id, host, port, protocol, username, site_name, last_used_at
             FROM recent_connections
             ORDER BY last_used_at DESC, use_count DESC
             LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], |row| {
            let username: String = row.get(4)?;
            Ok(RecentConnection {
                site_id: SiteId::from_uuid(parse_uuid(&row.get::<_, String>(0)?)?),
                host: row.get(1)?,
                port: row.get::<_, i64>(2)? as u16,
                protocol: Protocol::parse(&row.get::<_, String>(3)?).unwrap_or(Protocol::Ftp),
                username: if username.is_empty() {
                    None
                } else {
                    Some(username)
                },
                site_name: row.get(5)?,
                last_used_at: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Apaga o histórico de conexões recentes.
    pub fn clear_recents(&mut self) -> Result<()> {
        self.connection
            .execute("DELETE FROM recent_connections", [])?;
        Ok(())
    }

    /// Insere itens da fila em uma única transação, atribuindo `seq` quando zero.
    pub fn enqueue(&mut self, items: &mut [QueueItem]) -> Result<()> {
        let transaction = self.connection.transaction()?;
        for item in items.iter_mut() {
            if item.seq == 0 {
                item.seq = schema::next_seq(&transaction)?;
            }
            transaction.execute(
                "INSERT INTO queue_items (
                    id, batch_id, site_id, direction, local_path, remote_path, seq,
                    size_bytes, source_mtime, state, priority, immediate, attempt,
                    attempt_id, bytes_done, resume_offset, temp_path, error_class,
                    error_message, created_at, updated_at
                 ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21)",
                params![
                    item.id.to_string(),
                    item.batch_id.map(|b| b.to_string()),
                    item.site_id.to_string(),
                    item.direction.as_str(),
                    item.local_path,
                    item.remote_path,
                    item.seq,
                    item.size_bytes.map(to_i64),
                    item.source_mtime,
                    item.state.as_str(),
                    item.priority.as_u8(),
                    i64::from(item.immediate),
                    item.attempt,
                    item.attempt_id.map(|a| a.to_string()),
                    to_i64(item.bytes_done),
                    to_i64(item.resume_offset),
                    item.temp_path,
                    item.error_class,
                    item.error_message,
                    item.created_at,
                    item.updated_at,
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Atualiza estado e progresso de um item.
    pub fn update_item(&mut self, item: &QueueItem) -> Result<()> {
        self.connection.execute(
            "UPDATE queue_items SET
                state = ?2, priority = ?3, attempt = ?4, attempt_id = ?5,
                bytes_done = ?6, resume_offset = ?7, temp_path = ?8,
                error_class = ?9, error_message = ?10, updated_at = ?11
             WHERE id = ?1",
            params![
                item.id.to_string(),
                item.state.as_str(),
                item.priority.as_u8(),
                item.attempt,
                item.attempt_id.map(|a| a.to_string()),
                to_i64(item.bytes_done),
                to_i64(item.resume_offset),
                item.temp_path,
                item.error_class,
                item.error_message,
                item.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Remove um item da fila.
    pub fn remove_item(&mut self, id: ItemId) -> Result<()> {
        self.connection.execute(
            "DELETE FROM queue_items WHERE id = ?1",
            params![id.to_string()],
        )?;
        Ok(())
    }

    /// Carrega a fila inteira, na ordem de despacho.
    pub fn items(&self) -> Result<Vec<QueueItem>> {
        let mut statement = self.connection.prepare(
            "SELECT id, batch_id, site_id, direction, local_path, remote_path, seq,
                    size_bytes, source_mtime, state, priority, immediate, attempt,
                    attempt_id, bytes_done, resume_offset, temp_path, error_class,
                    error_message, created_at, updated_at
             FROM queue_items
             ORDER BY immediate DESC, priority DESC, seq ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(QueueItem {
                id: ItemId::from_uuid(parse_uuid(&row.get::<_, String>(0)?)?),
                batch_id: row
                    .get::<_, Option<String>>(1)?
                    .and_then(|value| uuid::Uuid::parse_str(&value).ok())
                    .map(BatchId::from_uuid),
                site_id: SiteId::from_uuid(parse_uuid(&row.get::<_, String>(2)?)?),
                direction: Direction::parse(&row.get::<_, String>(3)?).unwrap_or(Direction::Upload),
                local_path: row.get(4)?,
                remote_path: row.get(5)?,
                seq: row.get(6)?,
                size_bytes: row.get::<_, Option<i64>>(7)?.map(|v| v as u64),
                source_mtime: row.get(8)?,
                state: TransferState::parse(&row.get::<_, String>(9)?)
                    .unwrap_or(TransferState::Failed),
                priority: Priority::from_u8(row.get::<_, i64>(10)? as u8)
                    .unwrap_or(Priority::Normal),
                immediate: row.get::<_, i64>(11)? != 0,
                attempt: row.get::<_, i64>(12)? as u32,
                attempt_id: row
                    .get::<_, Option<String>>(13)?
                    .and_then(|value| uuid::Uuid::parse_str(&value).ok())
                    .map(AttemptId::from_uuid),
                bytes_done: row.get::<_, i64>(14)? as u64,
                resume_offset: row.get::<_, i64>(15)? as u64,
                temp_path: row.get(16)?,
                error_class: row.get(17)?,
                error_message: row.get(18)?,
                created_at: row.get(19)?,
                updated_at: row.get(20)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Reaplica a regra de recuperação após crash e devolve quantos itens mudaram.
    pub fn recover(&mut self) -> Result<usize> {
        let items = self.items()?;
        let mut changed = 0_usize;
        for mut item in items {
            let next = item.state.after_crash();
            if next != item.state {
                item.state = next;
                item.attempt_id = None;
                item.updated_at = now();
                self.update_item(&item)?;
                changed += 1;
            }
        }
        if changed > 0 {
            debug!(changed, "fila recuperada após encerramento inesperado");
        }
        Ok(changed)
    }

    /// Arquiva transferências concluídas da sessão anterior no histórico e limpa a fila.
    pub fn archive_session_queue(&mut self) -> Result<usize> {
        let archived = self.connection.execute(
            "INSERT OR IGNORE INTO transfer_history
             (id, direction, local_path, remote_path, size_bytes, state, finished_at)
             SELECT id, direction, local_path, remote_path, size_bytes, state, updated_at
             FROM queue_items
             WHERE state IN ('completed', 'failed', 'cancelled', 'skipped')",
            [],
        )?;
        self.connection.execute("DELETE FROM queue_items", [])?;
        Ok(archived)
    }

    /// Registra (ou atualiza) uma transferência no histórico persistente.
    pub fn record_history(&mut self, item: &QueueItem) -> Result<()> {
        self.connection.execute(
            "INSERT OR REPLACE INTO transfer_history
             (id, direction, local_path, remote_path, size_bytes, state, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                item.id.to_string(),
                item.direction.as_str(),
                item.local_path,
                item.remote_path,
                item.size_bytes.map(to_i64),
                item.state.as_str(),
                item.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Lista o histórico de transferências mais recentes.
    pub fn history(&self, limit: usize) -> Result<Vec<HistoryEntry>> {
        let mut statement = self.connection.prepare(
            "SELECT id, direction, local_path, remote_path, size_bytes, state, finished_at
             FROM transfer_history
             ORDER BY finished_at DESC
             LIMIT ?1",
        )?;
        let rows = statement.query_map(params![to_i64(limit as u64)], |row| {
            Ok(HistoryEntry {
                id: ItemId::from_uuid(parse_uuid(&row.get::<_, String>(0)?)?),
                direction: Direction::parse(&row.get::<_, String>(1)?).unwrap_or(Direction::Upload),
                local_path: row.get(2)?,
                remote_path: row.get(3)?,
                size_bytes: row.get::<_, Option<i64>>(4)?.map(|v| v as u64),
                state: TransferState::parse(&row.get::<_, String>(5)?)
                    .unwrap_or(TransferState::Completed),
                finished_at: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Limpa todo o histórico de transferências.
    pub fn clear_history(&mut self) -> Result<()> {
        self.connection
            .execute("DELETE FROM transfer_history", [])?;
        Ok(())
    }
}

/// Handle seguro para envio entre threads: todas as operações rodam na thread do banco.
#[derive(Clone)]
pub struct StoreHandle {
    sender: std::sync::Arc<Sender<Job>>,
}

enum Job {
    UpsertSite(Site, mpsc::Sender<Result<()>>),
    Sites(mpsc::Sender<Result<Vec<Site>>>),
    RemoveSite(SiteId, mpsc::Sender<Result<()>>),
    RecordRecent(RecentConnection, mpsc::Sender<Result<()>>),
    Recents(usize, mpsc::Sender<Result<Vec<RecentConnection>>>),
    ClearRecents(mpsc::Sender<Result<()>>),
    Enqueue(Vec<QueueItem>, mpsc::Sender<Result<Vec<QueueItem>>>),
    UpdateItem(QueueItem, mpsc::Sender<Result<()>>),
    RemoveItem(ItemId, mpsc::Sender<Result<()>>),
    Items(mpsc::Sender<Result<Vec<QueueItem>>>),
    Recover(mpsc::Sender<Result<usize>>),
    ArchiveSessionQueue(mpsc::Sender<Result<usize>>),
    RecordHistory(QueueItem, mpsc::Sender<Result<()>>),
    History(usize, mpsc::Sender<Result<Vec<HistoryEntry>>>),
    ClearHistory(mpsc::Sender<Result<()>>),
}

impl StoreHandle {
    /// Abre o banco em uma thread dedicada e devolve o handle.
    pub fn open(path: &Path) -> Result<Self> {
        let mut store = Store::open(path)?;
        let recovered = store.recover()?;
        info!(recovered, "estado da fila reconciliado no startup");
        Self::spawn(store)
    }

    /// Banco em memória, para testes.
    pub fn in_memory() -> Result<Self> {
        Self::spawn(Store::in_memory()?)
    }

    fn spawn(mut store: Store) -> Result<Self> {
        let (sender, receiver) = mpsc::channel::<Job>();
        thread::Builder::new()
            .name("filersk-store".to_owned())
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    match job {
                        Job::UpsertSite(site, reply) => {
                            let _ = reply.send(store.upsert_site(&site));
                        }
                        Job::Sites(reply) => {
                            let _ = reply.send(store.sites());
                        }
                        Job::RemoveSite(id, reply) => {
                            let _ = reply.send(store.remove_site(id));
                        }
                        Job::RecordRecent(recent, reply) => {
                            let _ = reply.send(store.record_recent(&recent));
                        }
                        Job::Recents(limit, reply) => {
                            let _ = reply.send(store.recents(limit));
                        }
                        Job::ClearRecents(reply) => {
                            let _ = reply.send(store.clear_recents());
                        }
                        Job::Enqueue(mut items, reply) => {
                            let result = store.enqueue(&mut items).map(|()| items);
                            let _ = reply.send(result);
                        }
                        Job::UpdateItem(item, reply) => {
                            let _ = reply.send(store.update_item(&item));
                        }
                        Job::RemoveItem(id, reply) => {
                            let _ = reply.send(store.remove_item(id));
                        }
                        Job::Items(reply) => {
                            let _ = reply.send(store.items());
                        }
                        Job::Recover(reply) => {
                            let _ = reply.send(store.recover());
                        }
                        Job::ArchiveSessionQueue(reply) => {
                            let _ = reply.send(store.archive_session_queue());
                        }
                        Job::RecordHistory(item, reply) => {
                            let _ = reply.send(store.record_history(&item));
                        }
                        Job::History(limit, reply) => {
                            let _ = reply.send(store.history(limit));
                        }
                        Job::ClearHistory(reply) => {
                            let _ = reply.send(store.clear_history());
                        }
                    }
                }
                debug!("thread de armazenamento encerrada");
            })
            .map_err(StoreError::Io)?;
        Ok(Self {
            sender: std::sync::Arc::new(sender),
        })
    }

    fn call<T>(&self, make: impl FnOnce(mpsc::Sender<Result<T>>) -> Job) -> Result<T> {
        let (reply, receiver) = mpsc::channel();
        self.sender
            .send(make(reply))
            .map_err(|_| StoreError::WorkerGone)?;
        receiver.recv().map_err(|_| StoreError::WorkerGone)?
    }

    pub fn upsert_site(&self, site: &Site) -> Result<()> {
        self.call(|reply| Job::UpsertSite(site.clone(), reply))
    }

    pub fn sites(&self) -> Result<Vec<Site>> {
        self.call(Job::Sites)
    }

    pub fn remove_site(&self, id: SiteId) -> Result<()> {
        self.call(|reply| Job::RemoveSite(id, reply))
    }

    pub fn record_recent(&self, recent: &RecentConnection) -> Result<()> {
        self.call(|reply| Job::RecordRecent(recent.clone(), reply))
    }

    pub fn recents(&self, limit: usize) -> Result<Vec<RecentConnection>> {
        self.call(|reply| Job::Recents(limit, reply))
    }

    pub fn clear_recents(&self) -> Result<()> {
        self.call(Job::ClearRecents)
    }

    /// Enfileira itens e devolve-os já com `seq` atribuído.
    pub fn enqueue(&self, items: Vec<QueueItem>) -> Result<Vec<QueueItem>> {
        self.call(|reply| Job::Enqueue(items, reply))
    }

    pub fn update_item(&self, item: &QueueItem) -> Result<()> {
        self.call(|reply| Job::UpdateItem(item.clone(), reply))
    }

    pub fn remove_item(&self, id: ItemId) -> Result<()> {
        self.call(|reply| Job::RemoveItem(id, reply))
    }

    pub fn items(&self) -> Result<Vec<QueueItem>> {
        self.call(Job::Items)
    }

    pub fn recover(&self) -> Result<usize> {
        self.call(Job::Recover)
    }

    pub fn archive_session_queue(&self) -> Result<usize> {
        self.call(Job::ArchiveSessionQueue)
    }

    pub fn record_history(&self, item: &QueueItem) -> Result<()> {
        self.call(|reply| Job::RecordHistory(item.clone(), reply))
    }

    pub fn history(&self, limit: usize) -> Result<Vec<HistoryEntry>> {
        self.call(|reply| Job::History(limit, reply))
    }

    pub fn clear_history(&self) -> Result<()> {
        self.call(Job::ClearHistory)
    }
}

fn parse_uuid(value: &str) -> rusqlite::Result<uuid::Uuid> {
    uuid::Uuid::parse_str(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

/// Converte `u64` em `i64` saturando em `i64::MAX` (SQLite não tem inteiro sem sinal).
fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn tls_mode_str(mode: TlsMode) -> &'static str {
    match mode {
        TlsMode::Strict => "strict",
        TlsMode::Insecure => "insecure",
    }
}

fn parse_tls_mode(value: &str) -> TlsMode {
    if value == "insecure" {
        TlsMode::Insecure
    } else {
        TlsMode::Strict
    }
}

fn parse_transfer_mode(value: &str) -> TransferMode {
    match value {
        "ascii" => TransferMode::Ascii,
        "binary" => TransferMode::Binary,
        _ => TransferMode::Auto,
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| to_i64(d.as_secs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(site: SiteId, seq: i64) -> QueueItem {
        QueueItem {
            id: ItemId::new(),
            batch_id: None,
            site_id: site,
            direction: Direction::Upload,
            local_path: "C:\\tmp\\a.txt".into(),
            remote_path: "/a.txt".into(),
            seq,
            size_bytes: Some(100),
            source_mtime: Some(1),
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
            created_at: now(),
            updated_at: now(),
        }
    }

    #[test]
    fn site_roundtrip() {
        let mut store = Store::in_memory().expect("memória");
        let mut site =
            Site::new("produção", Protocol::FtpsExplicit, "ftp.example.com").expect("válido");
        site.username = Some("user".into());
        store.upsert_site(&site).expect("grava");

        let sites = store.sites().expect("lê");
        assert_eq!(sites.len(), 1);
        assert_eq!(sites[0].name, "produção");
        assert_eq!(sites[0].protocol, Protocol::FtpsExplicit);
        assert_eq!(sites[0].host, "ftp.example.com");
    }

    #[test]
    fn recents_are_deduplicated_and_ordered_by_last_use() {
        let mut store = Store::in_memory().expect("memória");
        let mut older = RecentConnection {
            site_id: SiteId::new(),
            host: "ftp.example.com".into(),
            port: 21,
            protocol: Protocol::Ftp,
            username: Some("ana".into()),
            site_name: "Exemplo".into(),
            last_used_at: 100,
        };
        let mut newer = RecentConnection {
            site_id: SiteId::new(),
            host: "files.example.net".into(),
            port: 990,
            protocol: Protocol::FtpsImplicit,
            username: None,
            site_name: "Backup".into(),
            last_used_at: 200,
        };
        store.record_recent(&older).expect("grava");
        store.record_recent(&newer).expect("grava");

        let recents = store.recents(10).expect("lê");
        assert_eq!(recents.len(), 2);
        assert_eq!(recents[0].host, "files.example.net");

        older.last_used_at = 300;
        older.site_name = "Exemplo novo".into();
        store.record_recent(&older).expect("atualiza");
        newer.last_used_at = 250;
        store.record_recent(&newer).expect("atualiza");

        let recents = store.recents(10).expect("lê");
        assert_eq!(recents.len(), 2, "chave natural evita duplicata");
        assert_eq!(recents[0].host, "ftp.example.com");
        assert_eq!(recents[0].site_name, "Exemplo novo");
        assert_eq!(recents[0].username.as_deref(), Some("ana"));
        assert_eq!(recents[0].display_target(), "ana@ftp.example.com:21");

        store.clear_recents().expect("limpa");
        assert_eq!(store.recents(10).expect("lê").len(), 0);
    }

    #[test]
    fn enqueue_assigns_sequence_and_lists_in_order() {
        let mut store = Store::in_memory().expect("memória");
        let site = Site::new("s", Protocol::Ftp, "h").expect("válido");
        store.upsert_site(&site).expect("grava");

        let mut items = vec![sample_item(site.id, 0), sample_item(site.id, 0)];
        store.enqueue(&mut items).expect("enfileira");
        assert!(items[0].seq > 0);
        assert!(items[1].seq > items[0].seq);

        let loaded = store.items().expect("lê");
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].id, items[0].id);
    }

    #[test]
    fn crash_recovery_resets_in_flight_items() {
        let mut store = Store::in_memory().expect("memória");
        let site = Site::new("s", Protocol::Ftp, "h").expect("válido");
        store.upsert_site(&site).expect("grava");

        let mut running = sample_item(site.id, 0);
        running.state = TransferState::Running;
        running.attempt = 1;
        running.attempt_id = Some(AttemptId::new());
        store
            .enqueue(std::slice::from_mut(&mut running))
            .expect("enfileira");

        let changed = store.recover().expect("recupera");
        assert_eq!(changed, 1);

        let loaded = store.items().expect("lê");
        assert_eq!(loaded[0].state, TransferState::Queued);
        assert!(loaded[0].attempt_id.is_none());
    }

    #[test]
    fn handle_runs_on_worker_thread() {
        let handle = StoreHandle::in_memory().expect("memória");
        let site = Site::new("s", Protocol::Ftp, "h").expect("válido");
        handle.upsert_site(&site).expect("grava");
        assert_eq!(handle.sites().expect("lê").len(), 1);
        let items = handle
            .enqueue(vec![sample_item(site.id, 0)])
            .expect("enfileira");
        assert_eq!(items.len(), 1);
        assert_eq!(handle.items().expect("lê").len(), 1);
    }

    #[test]
    fn remove_site_cascades_to_queue() {
        let mut store = Store::in_memory().expect("memória");
        let site = Site::new("s", Protocol::Ftp, "h").expect("válido");
        store.upsert_site(&site).expect("grava");
        let mut items = vec![sample_item(site.id, 0)];
        store.enqueue(&mut items).expect("enfileira");

        store.remove_site(site.id).expect("remove");
        assert!(store.items().expect("lê").is_empty());
    }

    #[test]
    fn archive_session_queue_clears_queue_and_preserves_history() {
        let mut store = Store::in_memory().expect("memória");
        let site = Site::new("s", Protocol::Ftp, "h").expect("válido");
        store.upsert_site(&site).expect("grava");

        let mut done = sample_item(site.id, 0);
        done.state = TransferState::Completed;
        let mut pending = sample_item(site.id, 1);
        pending.state = TransferState::Queued;
        let mut items = vec![done.clone(), pending];
        store.enqueue(&mut items).expect("enfileira");

        let archived = store.archive_session_queue().expect("arquiva");
        assert_eq!(archived, 1);
        assert!(store.items().expect("lê fila").is_empty());

        let history = store.history(50).expect("lê histórico");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, done.id);

        store.clear_history().expect("limpa");
        assert_eq!(store.history(50).expect("lê histórico").len(), 0);
    }
}
