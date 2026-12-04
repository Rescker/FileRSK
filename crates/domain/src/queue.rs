//! Fila de transferência: estados, prioridade e item.

use crate::{AttemptId, BatchId, DomainError, ItemId, SiteId};

/// Sentido da transferência.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Direction {
    #[default]
    Upload,
    Download,
}

impl Direction {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Upload => "upload",
            Self::Download => "download",
        }
    }

    pub fn parse(value: &str) -> crate::Result<Self> {
        match value {
            "upload" => Ok(Self::Upload),
            "download" => Ok(Self::Download),
            _ => Err(DomainError::InvalidRemotePath {
                reason: "direção desconhecida",
            }),
        }
    }
}

/// Prioridade de despacho; maior vence.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Priority {
    Lowest = 0,
    Low = 1,
    #[default]
    Normal = 2,
    High = 3,
    Highest = 4,
}

impl Priority {
    pub fn from_u8(value: u8) -> crate::Result<Self> {
        match value {
            0 => Ok(Self::Lowest),
            1 => Ok(Self::Low),
            2 => Ok(Self::Normal),
            3 => Ok(Self::High),
            4 => Ok(Self::Highest),
            other => Err(DomainError::InvalidPriority(other)),
        }
    }

    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Estado de um item da fila.
///
/// `Running` implica exatamente um `attempt_id` ativo; conclusão de worker antigo é
/// rejeitada por fencing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TransferState {
    #[default]
    Queued,
    WaitingSlot,
    Checking,
    AwaitingDecision,
    Running,
    Pausing,
    Paused,
    RetryWait,
    Cancelling,
    Completed,
    Failed,
    Cancelled,
    Skipped,
}

impl TransferState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::WaitingSlot => "waiting_slot",
            Self::Checking => "checking",
            Self::AwaitingDecision => "awaiting_decision",
            Self::Running => "running",
            Self::Pausing => "pausing",
            Self::Paused => "paused",
            Self::RetryWait => "retry_wait",
            Self::Cancelling => "cancelling",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Skipped => "skipped",
        }
    }

    pub fn parse(value: &str) -> crate::Result<Self> {
        match value {
            "queued" => Ok(Self::Queued),
            "waiting_slot" => Ok(Self::WaitingSlot),
            "checking" => Ok(Self::Checking),
            "awaiting_decision" => Ok(Self::AwaitingDecision),
            "running" => Ok(Self::Running),
            "pausing" => Ok(Self::Pausing),
            "paused" => Ok(Self::Paused),
            "retry_wait" => Ok(Self::RetryWait),
            "cancelling" => Ok(Self::Cancelling),
            "completed" => Ok(Self::Completed),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            "skipped" => Ok(Self::Skipped),
            _ => Err(DomainError::InvalidRemotePath {
                reason: "estado desconhecido",
            }),
        }
    }

    /// Estado terminal não pode sair de si mesmo, exceto por retentativa explícita.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Cancelled | Self::Skipped
        )
    }

    /// Estado que ocupa um slot de conexão.
    #[must_use]
    pub const fn holds_slot(self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Running | Self::Pausing | Self::Cancelling
        )
    }

    /// Transição permitida pela máquina de estados (sem retentativa explícita).
    #[must_use]
    pub const fn can_transition_to(self, next: Self) -> bool {
        use TransferState::{
            AwaitingDecision, Cancelled, Cancelling, Checking, Completed, Failed, Paused, Pausing,
            Queued, RetryWait, Running, Skipped, WaitingSlot,
        };
        matches!(
            (self, next),
            (Queued, WaitingSlot | Checking | Paused | Cancelled | Failed)
                | (WaitingSlot, Checking | Queued | Paused | Cancelled)
                | (
                    Checking,
                    Running | AwaitingDecision | Paused | RetryWait | Failed | Cancelled
                )
                | (AwaitingDecision, Running | Skipped | Cancelled | Failed)
                | (
                    Running,
                    Pausing | Cancelling | RetryWait | Completed | Failed
                )
                | (Pausing, Paused | Failed | Cancelled)
                | (Paused, Queued | Cancelled)
                | (RetryWait, Queued | Cancelled | Failed)
                | (Cancelling, Cancelled | Failed)
        )
    }

    /// Revalidação necessária após um crash: estados em voo voltam para `Queued`.
    #[must_use]
    pub const fn after_crash(self) -> Self {
        match self {
            Self::Checking | Self::Running | Self::Pausing | Self::RetryWait => Self::Queued,
            Self::Cancelling => Self::Cancelled,
            other => other,
        }
    }
}

/// Item persistido da fila.
#[derive(Clone, Debug)]
pub struct QueueItem {
    pub id: ItemId,
    pub batch_id: Option<BatchId>,
    pub site_id: SiteId,
    pub direction: Direction,
    pub local_path: String,
    pub remote_path: String,
    /// Ordem definida pelo usuário; gaps de 1024 permitem reordenar sem reescrever tudo.
    pub seq: i64,
    pub size_bytes: Option<u64>,
    pub source_mtime: Option<i64>,
    pub state: TransferState,
    pub priority: Priority,
    pub immediate: bool,
    pub attempt: u32,
    pub attempt_id: Option<AttemptId>,
    pub bytes_done: u64,
    pub resume_offset: u64,
    pub temp_path: Option<String>,
    pub error_class: Option<String>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Registro histórico de transferência encerrada, exibido sob demanda fora da fila da sessão.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HistoryEntry {
    pub id: ItemId,
    pub direction: Direction,
    pub local_path: String,
    pub remote_path: String,
    pub size_bytes: Option<u64>,
    pub state: TransferState,
    pub finished_at: i64,
}

impl QueueItem {
    /// Progresso entre 0 e 1; `None` quando o tamanho é desconhecido.
    #[must_use]
    pub fn progress(&self) -> Option<f32> {
        let total = self.size_bytes?;
        if total == 0 {
            return Some(1.0);
        }
        Some((self.bytes_done as f32 / total as f32).clamp(0.0, 1.0))
    }

    /// Bytes restantes; `None` quando o tamanho é desconhecido.
    #[must_use]
    pub fn remaining(&self) -> Option<u64> {
        Some(self.size_bytes?.saturating_sub(self.bytes_done))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_states_are_absorbing() {
        for state in [
            TransferState::Completed,
            TransferState::Failed,
            TransferState::Cancelled,
            TransferState::Skipped,
        ] {
            assert!(state.is_terminal());
            for next in [
                TransferState::Queued,
                TransferState::Running,
                TransferState::Completed,
            ] {
                assert!(!state.can_transition_to(next));
            }
        }
    }

    #[test]
    fn happy_path_is_allowed() {
        use TransferState::*;
        let path = [Queued, Checking, Running, Completed];
        for pair in path.windows(2) {
            assert!(
                pair[0].can_transition_to(pair[1]),
                "{:?} -> {:?}",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn pause_and_resume_roundtrip() {
        use TransferState::*;
        assert!(Running.can_transition_to(Pausing));
        assert!(Pausing.can_transition_to(Paused));
        assert!(Paused.can_transition_to(Queued));
        assert!(Queued.can_transition_to(Checking));
    }

    #[test]
    fn illegal_transitions_are_rejected() {
        use TransferState::*;
        assert!(!Queued.can_transition_to(Running));
        assert!(!Completed.can_transition_to(Queued));
        assert!(!Paused.can_transition_to(Running));
    }

    #[test]
    fn crash_recovery() {
        assert_eq!(TransferState::Running.after_crash(), TransferState::Queued);
        assert_eq!(TransferState::Pausing.after_crash(), TransferState::Queued);
        assert_eq!(
            TransferState::Cancelling.after_crash(),
            TransferState::Cancelled
        );
        assert_eq!(TransferState::Paused.after_crash(), TransferState::Paused);
        assert_eq!(
            TransferState::Completed.after_crash(),
            TransferState::Completed
        );
    }

    #[test]
    fn slot_ownership() {
        assert!(TransferState::Running.holds_slot());
        assert!(TransferState::Checking.holds_slot());
        assert!(!TransferState::Queued.holds_slot());
        assert!(!TransferState::Paused.holds_slot());
        assert!(!TransferState::Failed.holds_slot());
    }

    #[test]
    fn state_roundtrip() {
        for state in [
            TransferState::Queued,
            TransferState::WaitingSlot,
            TransferState::Checking,
            TransferState::AwaitingDecision,
            TransferState::Running,
            TransferState::Pausing,
            TransferState::Paused,
            TransferState::RetryWait,
            TransferState::Cancelling,
            TransferState::Completed,
            TransferState::Failed,
            TransferState::Cancelled,
            TransferState::Skipped,
        ] {
            assert_eq!(TransferState::parse(state.as_str()).expect("válido"), state);
        }
        assert!(TransferState::parse("bogus").is_err());
    }

    #[test]
    fn priority_order_and_bounds() {
        assert!(Priority::Highest > Priority::Normal);
        assert!(Priority::Lowest < Priority::Low);
        assert!(Priority::from_u8(5).is_err());
        assert_eq!(Priority::from_u8(2).expect("válido"), Priority::Normal);
    }

    #[test]
    fn progress_clamps() {
        let mut item = QueueItem {
            id: ItemId::new(),
            batch_id: None,
            site_id: SiteId::new(),
            direction: Direction::Upload,
            local_path: "a".into(),
            remote_path: "/a".into(),
            seq: 0,
            size_bytes: Some(100),
            source_mtime: None,
            state: TransferState::Running,
            priority: Priority::Normal,
            immediate: false,
            attempt: 1,
            attempt_id: Some(AttemptId::new()),
            bytes_done: 150,
            resume_offset: 0,
            temp_path: None,
            error_class: None,
            error_message: None,
            created_at: 0,
            updated_at: 0,
        };
        assert_eq!(item.progress(), Some(1.0));
        assert_eq!(item.remaining(), Some(0));
        item.size_bytes = None;
        assert_eq!(item.progress(), None);
    }
}
