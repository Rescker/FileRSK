//! Erros do motor.

/// Resultado de operação do motor.
pub type Result<T, E = EngineError> = std::result::Result<T, E>;

/// Falha ao agendar, executar ou persistir uma transferência.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum EngineError {
    #[error("erro de protocolo: {0}")]
    Protocol(#[from] filersk_protocol::ProtocolError),

    #[error("erro de armazenamento: {0}")]
    Store(#[from] filersk_store::StoreError),

    #[error("erro de domínio: {0}")]
    Domain(#[from] filersk_domain::DomainError),

    #[error("item não encontrado na fila: {0}")]
    ItemNotFound(filersk_domain::ItemId),

    #[error("site não encontrado: {0}")]
    SiteNotFound(filersk_domain::SiteId),

    #[error("credenciais ausentes para o site: {0}")]
    MissingCredentials(filersk_domain::SiteId),

    #[error("falha de I/O local: {0}")]
    LocalIo(#[from] std::io::Error),

    #[error("motor encerrado")]
    Shutdown,
}
