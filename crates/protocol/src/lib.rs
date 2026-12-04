//! Cliente FTP/FTPS do FileRSK.
//!
//! Esta crate é a única que fala o protocolo. Ela não conhece fila, banco nem UI: recebe um
//! [`SessionConfig`] e expõe operações de alto nível.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

pub mod client;
pub mod error;
pub mod listing;
mod sftp;

pub use client::{FtpSession, SessionConfig};
pub use error::{ErrorClass, ProtocolError, Result};
