//! Perfis de conexão (Site Manager).

use std::fmt;

use crate::{DomainError, Result, SiteId};

/// Protocolo de transporte.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Protocol {
    #[default]
    Ftp,
    FtpsExplicit,
    FtpsImplicit,
    Sftp,
}

impl Protocol {
    #[must_use]
    pub const fn default_port(self) -> u16 {
        match self {
            Self::Ftp | Self::FtpsExplicit => 21,
            Self::FtpsImplicit => 990,
            Self::Sftp => 22,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ftp => "ftp",
            Self::FtpsExplicit => "ftps_explicit",
            Self::FtpsImplicit => "ftps_implicit",
            Self::Sftp => "sftp",
        }
    }

    /// Reconstrói o protocolo a partir do valor persistido.
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "ftp" => Ok(Self::Ftp),
            "ftps_explicit" => Ok(Self::FtpsExplicit),
            "ftps_implicit" => Ok(Self::FtpsImplicit),
            "sftp" => Ok(Self::Sftp),
            _ => Err(DomainError::InvalidRemotePath {
                reason: "protocolo desconhecido",
            }),
        }
    }

    #[must_use]
    pub const fn is_tls(self) -> bool {
        matches!(self, Self::FtpsExplicit | Self::FtpsImplicit)
    }

    #[must_use]
    pub const fn is_sftp(self) -> bool {
        matches!(self, Self::Sftp)
    }
}

impl fmt::Display for Protocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Como o certificado do servidor é validado.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TlsMode {
    /// Validação completa (padrão).
    #[default]
    Strict,
    /// Aceita certificado inválido; exige confirmação explícita do usuário.
    Insecure,
}

/// Perfil de conexão salvo pelo usuário.
///
/// A senha **nunca** fica aqui: `credential_ref` é a chave no Credential Manager.
#[derive(Clone, Debug)]
pub struct Site {
    pub id: SiteId,
    pub name: String,
    pub protocol: Protocol,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub credential_ref: Option<String>,
    pub initial_local_dir: Option<String>,
    pub initial_remote_dir: Option<String>,
    pub tls_mode: TlsMode,
    pub max_connections: u16,
    pub transfer_mode: TransferMode,
    pub time_offset_sec: i32,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Conexão usada recentemente, para religar com um clique.
///
/// Metadado puro: nunca guarda senha. A credencial continua no Credential Manager,
/// indexada pelo `SiteId` do perfil salvo correspondente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentConnection {
    /// Perfil salvo que originou a conexão (permite buscar a credencial no cofre).
    pub site_id: SiteId,
    pub host: String,
    pub port: u16,
    pub protocol: Protocol,
    pub username: Option<String>,
    pub site_name: String,
    pub last_used_at: i64,
}

impl RecentConnection {
    /// Nome curto para exibição (`usuário@host` quando houver usuário).
    #[must_use]
    pub fn display_target(&self) -> String {
        match &self.username {
            Some(user) if !user.is_empty() => format!("{user}@{}:{}", self.host, self.port),
            _ => format!("{}:{}", self.host, self.port),
        }
    }
}

/// Modo de transferência (`TYPE`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TransferMode {
    /// Detecta por extensão; padrão binário.
    #[default]
    Auto,
    Ascii,
    Binary,
}

impl TransferMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Ascii => "ascii",
            Self::Binary => "binary",
        }
    }
}

impl Site {
    /// Cria um perfil validando host, porta e limite de conexões.
    pub fn new(
        name: impl Into<String>,
        protocol: Protocol,
        host: impl Into<String>,
    ) -> Result<Self> {
        let host = host.into();
        let trimmed = host.trim();
        if trimmed.is_empty() {
            return Err(DomainError::EmptyHost);
        }
        let port = protocol.default_port();
        if port == 0 {
            return Err(DomainError::InvalidPort { port });
        }
        let now = 0;
        Ok(Self {
            id: SiteId::new(),
            name: name.into(),
            protocol,
            host: trimmed.to_owned(),
            port,
            username: None,
            credential_ref: None,
            initial_local_dir: None,
            initial_remote_dir: None,
            tls_mode: TlsMode::Strict,
            max_connections: 4,
            transfer_mode: TransferMode::Auto,
            time_offset_sec: 0,
            created_at: now,
            updated_at: now,
        })
    }

    /// Define o limite total de conexões do site (navegação inclusa).
    pub fn with_max_connections(mut self, limit: u16) -> Result<Self> {
        if limit == 0 || limit > 64 {
            return Err(DomainError::InvalidConnectionLimit(limit));
        }
        self.max_connections = limit;
        Ok(self)
    }

    /// Número de slots livres para transferência, reservando a sessão de navegação.
    #[must_use]
    pub const fn transfer_slots(&self) -> u16 {
        let slots = self.max_connections.saturating_sub(1);
        if slots == 0 { 1 } else { slots }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_ports() {
        assert_eq!(Protocol::Ftp.default_port(), 21);
        assert_eq!(Protocol::FtpsExplicit.default_port(), 21);
        assert_eq!(Protocol::FtpsImplicit.default_port(), 990);
        assert_eq!(Protocol::Sftp.default_port(), 22);
    }

    #[test]
    fn site_validates_host() {
        assert!(Site::new("x", Protocol::Ftp, "  ").is_err());
        let site = Site::new("x", Protocol::Ftp, " example.com ").expect("válido");
        assert_eq!(site.host, "example.com");
        assert_eq!(site.port, 21);
    }

    #[test]
    fn connection_limits() {
        let site = Site::new("x", Protocol::Ftp, "h").expect("válido");
        assert!(site.clone().with_max_connections(0).is_err());
        assert!(site.clone().with_max_connections(65).is_err());
        let site = site.with_max_connections(1).expect("válido");
        assert_eq!(site.transfer_slots(), 1);
    }

    #[test]
    fn protocol_roundtrip() {
        for p in [
            Protocol::Ftp,
            Protocol::FtpsExplicit,
            Protocol::FtpsImplicit,
            Protocol::Sftp,
        ] {
            assert_eq!(Protocol::parse(p.as_str()).expect("válido"), p);
        }
        assert!(Protocol::parse("unknown").is_err());
    }
}
