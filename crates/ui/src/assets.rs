//! Identidade visual embutida no binário.
//!
//! Os assets são RGBA crus, derivados de `id.visual/` e versionados em `assets/`. Nada é
//! decodificado em runtime: `include_bytes!` + `ColorImage` direto, sem decoder e sem I/O de
//! disco no startup.
//!
//! O logo existe em duas variantes, uma por tema:
//! - `logo-dark`: texto branco, para a barra escura.
//! - `logo-light`: versão com fundo branco removido e texto escuro, para a barra clara.

use eframe::egui::{ColorImage, IconData, TextureHandle, TextureOptions};

/// Ícone da janela/barra de tarefas (256x256).
const ICON_RGBA: &[u8] = include_bytes!("../../../assets/icon-256.rgba");
/// Logo para tema escuro (557x114).
const LOGO_DARK_RGBA: &[u8] = include_bytes!("../../../assets/logo-dark.rgba");
/// Logo para tema claro, com fundo branco removido (557x114).
const LOGO_LIGHT_RGBA: &[u8] = include_bytes!("../../../assets/logo-light.rgba");

/// Lado do ícone.
pub const ICON_SIZE: u32 = 256;
/// Dimensões do logo.
pub const LOGO_SIZE: [usize; 2] = [557, 114];

/// Altura do logo na barra superior; a largura é derivada da proporção real.
pub const LOGO_HEIGHT: f32 = 32.0;

/// Ícone para `ViewportBuilder::with_icon`.
#[must_use]
pub fn window_icon() -> IconData {
    IconData {
        rgba: ICON_RGBA.to_vec(),
        width: ICON_SIZE,
        height: ICON_SIZE,
    }
}

/// Carrega as duas variantes do logo.
pub fn load_logos(ctx: &eframe::egui::Context) -> (TextureHandle, TextureHandle) {
    let dark = ColorImage::from_rgba_unmultiplied(LOGO_SIZE, LOGO_DARK_RGBA);
    let light = ColorImage::from_rgba_unmultiplied(LOGO_SIZE, LOGO_LIGHT_RGBA);
    (
        ctx.load_texture("filersk-logo-dark", dark, TextureOptions::LINEAR),
        ctx.load_texture("filersk-logo-light", light, TextureOptions::LINEAR),
    )
}

/// Tamanho do logo na UI, preservando a proporção original.
#[must_use]
pub fn logo_size() -> eframe::egui::Vec2 {
    let aspect = LOGO_SIZE[0] as f32 / LOGO_SIZE[1] as f32;
    eframe::egui::vec2(LOGO_HEIGHT * aspect, LOGO_HEIGHT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_expected_size() {
        let expected = (ICON_SIZE * ICON_SIZE * 4) as usize;
        assert_eq!(ICON_RGBA.len(), expected);
    }

    #[test]
    fn logos_have_expected_size() {
        let expected = LOGO_SIZE[0] * LOGO_SIZE[1] * 4;
        assert_eq!(LOGO_DARK_RGBA.len(), expected);
        assert_eq!(LOGO_LIGHT_RGBA.len(), expected);
    }

    #[test]
    fn icon_is_not_blank() {
        let opaque = ICON_RGBA.chunks_exact(4).filter(|px| px[3] > 0).count();
        assert!(opaque > 1000, "ícone deve ter pixels visíveis");
    }

    #[test]
    fn dark_logo_has_light_wordmark() {
        // A barra superior escura exige letreiro claro: o "File" em navy sobre fundo escuro
        // era ilegível (regressão visual real). Só o ícone pode ser escuro.
        let width = LOGO_SIZE[0];
        let mut light = 0_usize;
        let mut dark = 0_usize;
        for (index, px) in LOGO_DARK_RGBA.chunks_exact(4).enumerate() {
            let x = index % width;
            if x < 170 || px[3] < 200 {
                continue;
            }
            let sum = u16::from(px[0]) + u16::from(px[1]) + u16::from(px[2]);
            if sum > 500 {
                light += 1;
            } else if sum < 200 {
                dark += 1;
            }
        }
        assert!(
            light > 2_000,
            "letreiro do logo escuro precisa ser claro (light={light})"
        );
        assert!(
            dark * 20 < light,
            "letreiro não pode voltar a ser escuro sobre fundo escuro (dark={dark}, light={light})"
        );
    }

    #[test]
    fn light_logo_has_dark_text() {
        // O logo claro precisa ter pixels escuros (o texto) além do azul do ícone.
        let dark_pixels = LOGO_LIGHT_RGBA
            .chunks_exact(4)
            .filter(|px| px[3] > 200 && px[0] < 60 && px[1] < 60 && px[2] < 60)
            .count();
        assert!(dark_pixels > 500, "texto do logo claro deve ser escuro");
    }

    #[test]
    fn light_logo_has_no_white_block() {
        // O fundo branco do arquivo original não pode sobrar como retângulo opaco.
        let corners = [
            0,
            (LOGO_SIZE[0] - 1) * 4,
            (LOGO_SIZE[1] - 1) * LOGO_SIZE[0] * 4,
            (LOGO_SIZE[0] * LOGO_SIZE[1] - 1) * 4,
        ];
        for offset in corners {
            let alpha = LOGO_LIGHT_RGBA[offset + 3];
            assert_eq!(alpha, 0, "canto do logo claro deve ser transparente");
        }
    }

    #[test]
    fn logo_preserves_aspect() {
        let size = logo_size();
        let expected = LOGO_SIZE[0] as f32 / LOGO_SIZE[1] as f32;
        assert!((size.x / size.y - expected).abs() < 0.01);
    }
}
