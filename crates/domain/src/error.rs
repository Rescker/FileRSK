//! Erros de domínio.
//!
//! Erros aqui são de validação e política; falhas de rede ficam em `filersk-protocol`
//! e falhas de armazenamento em `filersk-store`.

/// Resultado de operação de domínio.
pub type Result<T, E = DomainError> = std::result::Result<T, E>;

/// Violação de invariante ou entrada inválida.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum DomainError {
    #[error("caminho remoto inválido: {reason}")]
    InvalidRemotePath { reason: &'static str },

    #[error("porta fora da faixa válida: {port}")]
    InvalidPort { port: u16 },

    #[error("host vazio")]
    EmptyHost,

    #[error("limite de conexões inválido: {0}")]
    InvalidConnectionLimit(u16),

    #[error("transição de estado proibida: {from} -> {to}")]
    InvalidTransition {
        from: &'static str,
        to: &'static str,
    },

    #[error("prioridade inválida: {0}")]
    InvalidPriority(u8),
}
