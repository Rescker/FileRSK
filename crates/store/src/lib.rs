//! Persistência do FileRSK.
//!
//! Um único escritor (thread dedicada) com uma conexão SQLite em WAL. Toda escrita passa
//! por [`StoreHandle`], o que elimina `SQLITE_BUSY` e mantém a ordem das transições.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod error;
mod schema;
mod store;

pub use error::{Result, StoreError};
pub use store::{Store, StoreHandle};
