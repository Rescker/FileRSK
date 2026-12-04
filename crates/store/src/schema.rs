//! Schema e migrações.
//!
//! Versão atual: 1. Migrações rodam em transação e são idempotentes por `user_version`.

use rusqlite::Connection;

use crate::error::{Result, StoreError};

/// Versão de schema esperada pelo binário.
pub const SCHEMA_VERSION: i64 = 3;

const MIGRATION_V1: &str = r"
CREATE TABLE IF NOT EXISTS sites (
    id                 TEXT PRIMARY KEY,
    name               TEXT NOT NULL,
    protocol           TEXT NOT NULL,
    host               TEXT NOT NULL,
    port               INTEGER NOT NULL,
    username           TEXT,
    credential_ref     TEXT,
    initial_local_dir  TEXT,
    initial_remote_dir TEXT,
    tls_mode           TEXT NOT NULL DEFAULT 'strict',
    max_connections    INTEGER NOT NULL DEFAULT 4,
    transfer_mode      TEXT NOT NULL DEFAULT 'auto',
    time_offset_sec    INTEGER NOT NULL DEFAULT 0,
    created_at         INTEGER NOT NULL,
    updated_at         INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS queue_items (
    id             TEXT PRIMARY KEY,
    batch_id       TEXT,
    site_id        TEXT NOT NULL,
    direction      TEXT NOT NULL,
    local_path     TEXT NOT NULL,
    remote_path    TEXT NOT NULL,
    seq            INTEGER NOT NULL,
    size_bytes     INTEGER,
    source_mtime   INTEGER,
    state          TEXT NOT NULL,
    priority       INTEGER NOT NULL DEFAULT 2,
    immediate      INTEGER NOT NULL DEFAULT 0,
    attempt        INTEGER NOT NULL DEFAULT 0,
    attempt_id     TEXT,
    bytes_done     INTEGER NOT NULL DEFAULT 0,
    resume_offset  INTEGER NOT NULL DEFAULT 0,
    temp_path      TEXT,
    error_class    TEXT,
    error_message  TEXT,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_queue_order
    ON queue_items(state, immediate DESC, priority DESC, seq ASC);
CREATE INDEX IF NOT EXISTS idx_queue_site
    ON queue_items(site_id, state);

CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

/// Conexões recentes: metadados de uso, sem qualquer segredo.
const MIGRATION_V2: &str = r"
CREATE TABLE IF NOT EXISTS recent_connections (
    site_id      TEXT NOT NULL,
    host         TEXT NOT NULL,
    port         INTEGER NOT NULL,
    protocol     TEXT NOT NULL,
    username     TEXT NOT NULL DEFAULT '',
    site_name    TEXT NOT NULL,
    last_used_at INTEGER NOT NULL,
    use_count    INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (host, port, protocol, username)
);

CREATE INDEX IF NOT EXISTS idx_recent_used
    ON recent_connections(last_used_at DESC);
";

/// Histórico persistente de transferências concluídas entre sessões.
const MIGRATION_V3: &str = r"
CREATE TABLE IF NOT EXISTS transfer_history (
    id          TEXT PRIMARY KEY,
    direction   TEXT NOT NULL,
    local_path  TEXT NOT NULL,
    remote_path TEXT NOT NULL,
    size_bytes  INTEGER,
    state       TEXT NOT NULL,
    finished_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_history_finished
    ON transfer_history(finished_at DESC);
";

/// Aplica as migrações pendentes e devolve a versão resultante.
pub fn migrate(connection: &Connection) -> Result<i64> {
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "synchronous", "FULL")?;
    connection.pragma_update(None, "busy_timeout", 5_000)?;
    connection.pragma_update(None, "foreign_keys", "ON")?;
    connection.pragma_update(None, "wal_autocheckpoint", 1_000)?;
    connection.pragma_update(None, "temp_store", "MEMORY")?;

    let mut version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;

    if version > SCHEMA_VERSION {
        return Err(StoreError::SchemaVersion {
            found: version,
            expected: SCHEMA_VERSION,
        });
    }

    if version < 1 {
        connection.execute_batch("BEGIN IMMEDIATE;")?;
        let result = connection
            .execute_batch(MIGRATION_V1)
            .and_then(|()| connection.pragma_update(None, "user_version", 1));
        match result {
            Ok(()) => connection.execute_batch("COMMIT;")?,
            Err(error) => {
                let _ = connection.execute_batch("ROLLBACK;");
                return Err(error.into());
            }
        }
        version = 1;
    }

    if version < 2 {
        connection.execute_batch("BEGIN IMMEDIATE;")?;
        let result = connection
            .execute_batch(MIGRATION_V2)
            .and_then(|()| connection.pragma_update(None, "user_version", 2));
        match result {
            Ok(()) => connection.execute_batch("COMMIT;")?,
            Err(error) => {
                let _ = connection.execute_batch("ROLLBACK;");
                return Err(error.into());
            }
        }
        version = 2;
    }

    if version < 3 {
        connection.execute_batch("BEGIN IMMEDIATE;")?;
        let result = connection
            .execute_batch(MIGRATION_V3)
            .and_then(|()| connection.pragma_update(None, "user_version", 3));
        match result {
            Ok(()) => connection.execute_batch("COMMIT;")?,
            Err(error) => {
                let _ = connection.execute_batch("ROLLBACK;");
                return Err(error.into());
            }
        }
        version = 3;
    }

    Ok(version)
}

/// Reserva e devolve o próximo `seq` da fila (gaps de 1024 permitem reordenar).
pub fn next_seq(connection: &Connection) -> Result<i64> {
    let current: Option<String> = connection
        .query_row("SELECT value FROM meta WHERE key = 'next_seq'", [], |row| {
            row.get(0)
        })
        .ok();

    let next = current
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(1024)
        + 1024;

    connection.execute(
        "INSERT INTO meta (key, value) VALUES ('next_seq', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [next.to_string()],
    )?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> Connection {
        Connection::open_in_memory().expect("memória")
    }

    #[test]
    fn migration_is_idempotent() {
        let connection = memory();
        assert_eq!(migrate(&connection).expect("migra"), SCHEMA_VERSION);
        assert_eq!(migrate(&connection).expect("migra de novo"), SCHEMA_VERSION);
    }

    #[test]
    fn migration_adds_recents_to_v1_database() {
        let connection = memory();
        connection.execute_batch(MIGRATION_V1).expect("schema v1");
        connection
            .pragma_update(None, "user_version", 1)
            .expect("versão v1");

        assert_eq!(migrate(&connection).expect("migra"), SCHEMA_VERSION);
        let rows: i64 = connection
            .query_row("SELECT count(*) FROM recent_connections", [], |row| {
                row.get(0)
            })
            .expect("tabela existe");
        assert_eq!(rows, 0);
    }

    #[test]
    fn sequence_grows() {
        let connection = memory();
        migrate(&connection).expect("migra");
        let first = next_seq(&connection).expect("seq");
        let second = next_seq(&connection).expect("seq");
        assert_eq!(second, first + 1024);
    }
}
