//! Política de resolução de conflito.

use crate::DomainError;

/// O que fazer quando o destino já existe.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ConflictPolicy {
    /// Perguntar ao usuário.
    #[default]
    Ask,
    Overwrite,
    OverwriteIfNewer,
    OverwriteIfDifferentSize,
    OverwriteIfDifferentSizeOrNewer,
    Resume,
    Rename,
    Skip,
}

impl ConflictPolicy {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Overwrite => "overwrite",
            Self::OverwriteIfNewer => "overwrite_if_newer",
            Self::OverwriteIfDifferentSize => "overwrite_if_different_size",
            Self::OverwriteIfDifferentSizeOrNewer => "overwrite_if_different_size_or_newer",
            Self::Resume => "resume",
            Self::Rename => "rename",
            Self::Skip => "skip",
        }
    }

    pub fn parse(value: &str) -> crate::Result<Self> {
        match value {
            "ask" => Ok(Self::Ask),
            "overwrite" => Ok(Self::Overwrite),
            "overwrite_if_newer" => Ok(Self::OverwriteIfNewer),
            "overwrite_if_different_size" => Ok(Self::OverwriteIfDifferentSize),
            "overwrite_if_different_size_or_newer" => Ok(Self::OverwriteIfDifferentSizeOrNewer),
            "resume" => Ok(Self::Resume),
            "rename" => Ok(Self::Rename),
            "skip" => Ok(Self::Skip),
            _ => Err(DomainError::InvalidRemotePath {
                reason: "política de conflito desconhecida",
            }),
        }
    }

    /// Decisão para um conflito, dados origem e destino.
    ///
    /// Tamanho é o sinal forte; data só desempata quando a precisão permite
    /// (tolerância de 2 s cobre FAT e arredondamento de minuto).
    #[must_use]
    pub fn decide(self, source: FileStat, target: FileStat) -> Decision {
        const TIME_TOLERANCE_SECS: i64 = 2;

        let source_is_newer = match (source.modified, target.modified) {
            (Some(s), Some(t)) => s - t > TIME_TOLERANCE_SECS,
            _ => false,
        };
        let size_differs = source.size != target.size;

        match self {
            Self::Ask => Decision::Ask,
            Self::Overwrite => Decision::Overwrite,
            Self::Skip => Decision::Skip,
            Self::Rename => Decision::Rename,
            Self::Resume => Decision::Resume,
            Self::OverwriteIfNewer => {
                if source_is_newer {
                    Decision::Overwrite
                } else {
                    Decision::Skip
                }
            }
            Self::OverwriteIfDifferentSize => {
                if size_differs {
                    Decision::Overwrite
                } else {
                    Decision::Skip
                }
            }
            Self::OverwriteIfDifferentSizeOrNewer => {
                if size_differs || source_is_newer {
                    Decision::Overwrite
                } else {
                    Decision::Skip
                }
            }
        }
    }
}

/// Resultado da avaliação de conflito.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Decision {
    Ask,
    Overwrite,
    Resume,
    Rename,
    Skip,
}

/// Metadados mínimos para comparar origem e destino.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FileStat {
    pub size: u64,
    /// Timestamp Unix em segundos, se conhecido.
    pub modified: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(size: u64, modified: Option<i64>) -> FileStat {
        FileStat { size, modified }
    }

    #[test]
    fn overwrite_if_newer_uses_tolerance() {
        let policy = ConflictPolicy::OverwriteIfNewer;
        assert_eq!(
            policy.decide(stat(10, Some(1000)), stat(10, Some(999))),
            Decision::Skip,
            "diferença de 1 s é ruído de precisão"
        );
        assert_eq!(
            policy.decide(stat(10, Some(1010)), stat(10, Some(1000))),
            Decision::Overwrite
        );
        assert_eq!(
            policy.decide(stat(10, None), stat(10, Some(1000))),
            Decision::Skip
        );
    }

    #[test]
    fn size_is_the_strong_signal() {
        let policy = ConflictPolicy::OverwriteIfDifferentSize;
        assert_eq!(
            policy.decide(stat(20, Some(1)), stat(10, Some(2))),
            Decision::Overwrite
        );
        assert_eq!(
            policy.decide(stat(20, Some(1)), stat(20, Some(2))),
            Decision::Skip
        );
    }

    #[test]
    fn combined_policy() {
        let policy = ConflictPolicy::OverwriteIfDifferentSizeOrNewer;
        assert_eq!(
            policy.decide(stat(20, Some(1000)), stat(10, Some(1000))),
            Decision::Overwrite
        );
        assert_eq!(
            policy.decide(stat(20, Some(2000)), stat(20, Some(1000))),
            Decision::Overwrite
        );
        assert_eq!(
            policy.decide(stat(20, Some(1000)), stat(20, Some(1000))),
            Decision::Skip
        );
    }

    #[test]
    fn roundtrip_all_policies() {
        for p in [
            ConflictPolicy::Ask,
            ConflictPolicy::Overwrite,
            ConflictPolicy::OverwriteIfNewer,
            ConflictPolicy::OverwriteIfDifferentSize,
            ConflictPolicy::OverwriteIfDifferentSizeOrNewer,
            ConflictPolicy::Resume,
            ConflictPolicy::Rename,
            ConflictPolicy::Skip,
        ] {
            assert_eq!(ConflictPolicy::parse(p.as_str()).expect("válido"), p);
        }
        assert!(ConflictPolicy::parse("nope").is_err());
    }
}
