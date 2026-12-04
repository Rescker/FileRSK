//! Tipos de domínio do FileRSK.
//!
//! Esta crate não faz I/O e não conhece UI, rede ou banco. Tudo aqui é dado puro,
//! testável e determinístico.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

pub mod conflict;
pub mod entry;
pub mod error;
pub mod ids;
pub mod queue;
pub mod site;

pub use conflict::ConflictPolicy;
pub use entry::{Entry, EntryKind, RemotePath};
pub use error::{DomainError, Result};
pub use ids::{AttemptId, BatchId, ItemId, SessionId, SiteId};
pub use queue::{Direction, HistoryEntry, Priority, QueueItem, TransferState};
pub use site::{Protocol, RecentConnection, Site, TlsMode, TransferMode};
