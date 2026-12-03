//! Interface do FileRSK (egui/eframe).
//!
//! Toda a lógica de rede vive no núcleo; aqui só há estado de apresentação.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod app;
pub mod assets;
mod theme;

pub use app::FileRskApp;
pub use theme::Theme;
