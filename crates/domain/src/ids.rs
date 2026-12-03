//! Identificadores tipados.
//!
//! Newtypes impedem trocar um `SiteId` por um `ItemId` por acidente. Todos usam UUIDv7
//! (ordenável por tempo), exceto `SessionId`, que é efêmero e usa v4.

use std::fmt;

use uuid::Uuid;

macro_rules! id_type {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(Uuid);

        impl $name {
            /// Cria um identificador novo, ordenável por tempo (UUIDv7).
            #[must_use]
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }

            /// Reconstrói o identificador a partir do valor persistido.
            #[must_use]
            pub const fn from_uuid(value: Uuid) -> Self {
                Self(value)
            }

            /// Valor bruto, para persistência e logs.
            #[must_use]
            pub const fn as_uuid(&self) -> Uuid {
                self.0
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }
    };
}

id_type!(SiteId, "Perfil de conexão salvo (Site Manager).");
id_type!(ItemId, "Item lógico da fila; sobrevive a retentativas.");
id_type!(
    AttemptId,
    "Tentativa de execução; usado para fencing de worker."
);
id_type!(
    BatchId,
    "Agrupa itens enfileirados juntos (upload recursivo)."
);

/// Sessão de conexão, efêmera por definição.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionId(Uuid);

impl SessionId {
    #[must_use]
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    #[must_use]
    pub const fn from_uuid(value: Uuid) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl Default for SessionId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl fmt::Debug for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SessionId({})", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_v7_is_time_ordered() {
        let a = ItemId::new();
        let b = ItemId::new();
        assert!(a < b, "UUIDv7 deve crescer com o tempo");
    }

    #[test]
    fn roundtrip_preserves_value() {
        let id = SiteId::new();
        assert_eq!(SiteId::from_uuid(id.as_uuid()), id);
    }
}
