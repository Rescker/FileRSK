//! Motor de transferências.
//!
//! Responsabilidades: decidir o que roda, abrir sessões, executar o streaming, persistir
//! transições e emitir progresso agregado. Não conhece UI.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod engine;
mod error;

pub use engine::{Engine, EngineEvent, EngineHandle, LogLevel, ProgressUpdate};
pub use error::{EngineError, Result};
