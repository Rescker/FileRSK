//! Erros de protocolo e classificação para retry.

/// Resultado de operação de protocolo.
pub type Result<T, E = ProtocolError> = std::result::Result<T, E>;

/// Classe do erro, que decide a política de retentativa.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ErrorClass {
    /// Falha de rede ou resposta temporária: retentar com backoff.
    Transient,
    /// Servidor recusou por excesso de conexões (`421`).
    ConnectionsExhausted,
    /// Credencial inválida (`530`): não retentar em loop.
    Auth,
    /// Permissão ou caminho inexistente (`550`, `553`): não retentar.
    Permission,
    /// Falha de TLS: não retentar.
    Tls,
    /// Violação de protocolo ou resposta inesperada: não retentar.
    Protocol,
    /// Erro local (disco, permissão): não retentar automaticamente.
    LocalIo,
    /// Cancelado pelo usuário.
    Cancelled,
}

impl ErrorClass {
    #[must_use]
    pub const fn is_retryable(self) -> bool {
        matches!(self, Self::Transient | Self::ConnectionsExhausted)
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Transient => "transient",
            Self::ConnectionsExhausted => "connections_exhausted",
            Self::Auth => "auth",
            Self::Permission => "permission",
            Self::Tls => "tls",
            Self::Protocol => "protocol",
            Self::LocalIo => "local_io",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Erro de protocolo com classificação embutida.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ProtocolError {
    #[error("falha de conexão: {source}")]
    Io {
        #[source]
        source: std::io::Error,
        class: ErrorClass,
    },

    #[error("falha de TLS: {0}")]
    Tls(String),

    #[error("servidor respondeu {code}: {message}")]
    Server { code: u16, message: String },

    #[error("resposta inesperada do servidor: {0}")]
    Unexpected(String),

    #[error("operação cancelada")]
    Cancelled,

    #[error("caminho remoto inválido: {0}")]
    Path(#[from] filersk_domain::DomainError),

    #[error("falha de I/O local: {source}")]
    LocalIo {
        #[source]
        source: std::io::Error,
    },
}

impl ProtocolError {
    /// Constrói um erro de I/O já classificado.
    #[must_use]
    pub fn io(source: std::io::Error, class: ErrorClass) -> Self {
        Self::Io { source, class }
    }

    /// Classificação usada pela fila para decidir retry.
    #[must_use]
    pub fn class(&self) -> ErrorClass {
        match self {
            Self::Io { class, .. } => *class,
            Self::Tls(_) => ErrorClass::Tls,
            Self::Server { code, .. } => classify_code(*code),
            Self::Unexpected(_) | Self::Path(_) => ErrorClass::Protocol,
            Self::Cancelled => ErrorClass::Cancelled,
            Self::LocalIo { .. } => ErrorClass::LocalIo,
        }
    }

    #[must_use]
    pub fn is_retryable(&self) -> bool {
        self.class().is_retryable()
    }
}

/// Classifica um código de resposta FTP.
#[must_use]
pub const fn classify_code(code: u16) -> ErrorClass {
    match code {
        421 => ErrorClass::ConnectionsExhausted,
        425 | 426 | 450 | 451 | 452 => ErrorClass::Transient,
        530 => ErrorClass::Auth,
        550 | 553 => ErrorClass::Permission,
        _ => ErrorClass::Protocol,
    }
}

impl From<suppaftp::FtpError> for ProtocolError {
    fn from(value: suppaftp::FtpError) -> Self {
        use suppaftp::FtpError;
        match value {
            FtpError::ConnectionError(source) => Self::Io {
                source,
                class: ErrorClass::Transient,
            },
            FtpError::SecureError(message) => Self::Tls(message),
            FtpError::UnexpectedResponse(response) => {
                let code = response.status as u16;
                Self::Server {
                    code,
                    message: String::from_utf8_lossy(&response.body).trim().to_owned(),
                }
            }
            FtpError::BadResponse => Self::Unexpected("resposta com sintaxe inválida".into()),
            FtpError::InvalidAddress(err) => Self::Unexpected(err.to_string()),
            FtpError::DataConnectionAlreadyOpen => {
                Self::Unexpected("conexão de dados já aberta".into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_policy_by_code() {
        assert!(
            ProtocolError::Server {
                code: 421,
                message: String::new()
            }
            .is_retryable()
        );
        assert!(
            ProtocolError::Server {
                code: 426,
                message: String::new()
            }
            .is_retryable()
        );
        assert!(
            !ProtocolError::Server {
                code: 530,
                message: String::new()
            }
            .is_retryable()
        );
        assert!(
            !ProtocolError::Server {
                code: 550,
                message: String::new()
            }
            .is_retryable()
        );
        assert!(
            !ProtocolError::Server {
                code: 500,
                message: String::new()
            }
            .is_retryable()
        );
    }

    #[test]
    fn cancelled_is_terminal() {
        assert_eq!(ProtocolError::Cancelled.class(), ErrorClass::Cancelled);
        assert!(!ProtocolError::Cancelled.is_retryable());
    }
}
