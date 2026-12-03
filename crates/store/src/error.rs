//! Erros de armazenamento.

/// Resultado de operação de armazenamento.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;

/// Falha ao abrir, migrar ou consultar o banco.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StoreError {
    #[error("falha no banco de dados: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("falha de I/O: {0}")]
    Io(#[from] std::io::Error),

    #[error("registro não encontrado: {0}")]
    NotFound(String),

    #[error("valor inválido no banco: {field}")]
    InvalidValue { field: &'static str },

    #[error("thread de armazenamento encerrada")]
    WorkerGone,

    #[error("versão de schema não suportada: {found} (esperado {expected})")]
    SchemaVersion { found: i64, expected: i64 },
}
