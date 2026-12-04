//! Núcleo de aplicação do FileRSK.
//!
//! A UI conversa apenas com esta crate: envia [`Command`] e recebe [`Event`]. Nada de
//! socket, banco ou thread de pintura aqui — apenas orquestração.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod core;
mod events;
mod updater;

pub use core::{AppHandle, AppPaths, Config, load_password as core_password};
pub use events::{Command, Event, LogLevel, QueueRow};
