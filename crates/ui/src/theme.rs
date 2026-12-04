//! Design system: tokens únicos de cor, espaçamento e tipografia.

use egui::{Color32, CornerRadius, FontId, Margin, Shadow, Stroke, TextStyle, Visuals};

/// Paleta e métricas da aplicação.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
    pub blend: f32,
}

impl Theme {
    /// Tema escuro (padrão).
    #[must_use]
    pub const fn dark() -> Self {
        Self {
            dark: true,
            blend: 1.0,
        }
    }

    /// Tema claro suave (tons foscos sem branco estourado).
    #[must_use]
    pub const fn light() -> Self {
        Self {
            dark: false,
            blend: 0.0,
        }
    }

    /// Tema interpolado entre claro (`0.0`) e escuro (`1.0`) para transição suave.
    #[must_use]
    pub fn at(blend: f32) -> Self {
        let blend = blend.clamp(0.0, 1.0);
        Self {
            dark: blend >= 0.5,
            blend,
        }
    }

    fn mix(self, light: Color32, dark: Color32) -> Color32 {
        lerp_color(light, dark, self.blend)
    }

    /// Fundo da janela, atrás dos cartões.
    #[must_use]
    pub fn bg_app(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0xD9, 0xDF, 0xE7),
            Color32::from_rgb(0x0B, 0x0E, 0x13),
        )
    }

    /// Fundo de painéis e cartões.
    #[must_use]
    pub fn bg_panel(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0xE6, 0xEB, 0xF1),
            Color32::from_rgb(0x12, 0x16, 0x1D),
        )
    }

    /// Fundo elevado: janelas, menus, cabeçalho de tabela.
    #[must_use]
    pub fn bg_elevated(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0xDD, 0xE3, 0xEB),
            Color32::from_rgb(0x17, 0x1C, 0x25),
        )
    }

    /// Fundo de campos de texto; um tom abaixo do painel para o campo ficar visível.
    #[must_use]
    pub fn bg_input(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0xED, 0xF1, 0xF6),
            Color32::from_rgb(0x0D, 0x11, 0x17),
        )
    }

    #[must_use]
    pub fn bg_hover(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0xD2, 0xDA, 0xE4),
            Color32::from_rgb(0x1B, 0x22, 0x2C),
        )
    }

    #[must_use]
    pub fn bg_selected(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0xC7, 0xDA, 0xF7),
            Color32::from_rgb(0x1E, 0x3A, 0x5F),
        )
    }

    /// Faixa alternada das linhas da tabela.
    #[must_use]
    pub fn bg_stripe(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0xE0, 0xE5, 0xEC),
            Color32::from_rgb(0x0F, 0x14, 0x1B),
        )
    }

    /// Fundo opaco da faixa de atualização (evita transparência sobre o clear color).
    #[must_use]
    pub fn bg_banner(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0xD2, 0xE1, 0xF7),
            Color32::from_rgb(0x16, 0x23, 0x38),
        )
    }

    /// Borda da faixa de atualização no topo.
    #[must_use]
    pub fn border_banner(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0x9D, 0xBE, 0xEE),
            Color32::from_rgb(0x28, 0x42, 0x6B),
        )
    }

    #[must_use]
    pub fn border(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0xC5, 0xCE, 0xDB),
            Color32::from_rgb(0x23, 0x2A, 0x35),
        )
    }

    #[must_use]
    pub fn border_strong(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0xAE, 0xB9, 0xC9),
            Color32::from_rgb(0x30, 0x3A, 0x48),
        )
    }

    #[must_use]
    pub fn fg_primary(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0x1E, 0x24, 0x2B),
            Color32::from_rgb(0xE6, 0xEA, 0xF2),
        )
    }

    #[must_use]
    pub fn fg_muted(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0x55, 0x60, 0x70),
            Color32::from_rgb(0x8B, 0x95, 0xA5),
        )
    }

    #[must_use]
    pub fn fg_dim(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0x76, 0x82, 0x92),
            Color32::from_rgb(0x66, 0x71, 0x82),
        )
    }

    #[must_use]
    pub fn accent(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0x25, 0x63, 0xEB),
            Color32::from_rgb(0x4C, 0x8D, 0xFF),
        )
    }

    /// Texto sobre o acento (botão primário).
    #[must_use]
    pub fn on_accent(self) -> Color32 {
        Color32::WHITE
    }

    #[must_use]
    pub fn success(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0x12, 0x80, 0x5C),
            Color32::from_rgb(0x3D, 0xDC, 0x97),
        )
    }

    #[must_use]
    pub fn warning(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0xB4, 0x53, 0x09),
            Color32::from_rgb(0xF5, 0xA5, 0x24),
        )
    }

    #[must_use]
    pub fn error(self) -> Color32 {
        self.mix(
            Color32::from_rgb(0xC0, 0x36, 0x2C),
            Color32::from_rgb(0xFF, 0x6B, 0x6B),
        )
    }

    /// Altura de linha da tabela (densidade confortável).
    pub const ROW_HEIGHT: f32 = 28.0;
    /// Altura do cabeçalho da tabela.
    pub const HEADER_HEIGHT: f32 = 28.0;
    /// Espaçamento base da grade.
    pub const GAP: f32 = 8.0;
    /// Margem externa do conteúdo (painéis, barras e cartões).
    pub const MARGIN: f32 = 10.0;
    /// A mesma margem como inteiro, para `Margin`/`CornerRadius` do egui.
    pub const MARGIN_I8: i8 = 10;
    /// Vão entre os dois painéis; igual à margem para o layout ficar simétrico.
    pub const PANE_GAP: f32 = 10.0;
    /// Raio de cartões e painéis.
    pub const RADIUS_PANEL: u8 = 10;
    /// Raio de controles (botões, campos).
    pub const RADIUS_CONTROL: u8 = 6;

    /// Constrói o `Visuals` do egui a partir dos tokens.
    #[must_use]
    pub fn visuals(self) -> Visuals {
        let mut visuals = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.panel_fill = self.bg_app();
        visuals.window_fill = self.bg_elevated();
        visuals.window_stroke = Stroke::new(1.0, self.border());
        visuals.window_corner_radius = CornerRadius::same(Self::RADIUS_PANEL);
        let shadow = 28.0 + 82.0 * self.blend;
        let popup_shadow = 20.0 + 70.0 * self.blend;
        visuals.window_shadow = Shadow {
            offset: [0, 10],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(shadow as u8),
        };
        visuals.popup_shadow = Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(popup_shadow as u8),
        };
        visuals.extreme_bg_color = self.bg_input();
        visuals.text_edit_bg_color = Some(self.bg_input());
        visuals.faint_bg_color = self.bg_panel();
        visuals.override_text_color = Some(self.fg_primary());
        visuals.selection.bg_fill = self.bg_selected();
        visuals.selection.stroke = Stroke::new(1.0, self.accent());
        visuals.hyperlink_color = self.accent();
        visuals.warn_fg_color = self.warning();
        visuals.error_fg_color = self.error();

        visuals.widgets.noninteractive.bg_fill = self.bg_panel();
        visuals.widgets.noninteractive.weak_bg_fill = self.bg_panel();
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.border());
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.fg_muted());
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(Self::RADIUS_CONTROL);

        visuals.widgets.inactive.bg_fill = self.bg_input();
        visuals.widgets.inactive.weak_bg_fill = self.bg_elevated();
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, self.border());
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.fg_primary());
        visuals.widgets.inactive.corner_radius = CornerRadius::same(Self::RADIUS_CONTROL);

        visuals.widgets.hovered.bg_fill = self.bg_hover();
        visuals.widgets.hovered.weak_bg_fill = self.bg_hover();
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, self.border_strong());
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.fg_primary());
        visuals.widgets.hovered.corner_radius = CornerRadius::same(Self::RADIUS_CONTROL);

        visuals.widgets.active.bg_fill = self.bg_selected();
        visuals.widgets.active.weak_bg_fill = self.bg_selected();
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, self.border_strong());
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.fg_primary());
        visuals.widgets.active.corner_radius = CornerRadius::same(Self::RADIUS_CONTROL);

        visuals.widgets.open = visuals.widgets.hovered;

        // Tabelas herdam cores de `faint_bg_color`/widgets; fixa nos tokens.
        visuals.table.striped = true;
        visuals.table.stripe_fill = Some(self.bg_stripe());
        visuals.table.header_fill = self.bg_elevated();
        visuals.table.hovered_row_fill = Some(self.bg_hover());
        visuals.table.selected_row_fill = Some(self.bg_selected());
        visuals.table.row_stroke = Stroke::NONE;
        visuals.table.outer_stroke = Stroke::NONE;
        visuals.table.cell_margin = Margin::symmetric(8, 2);
        visuals
    }

    /// Espaçamento padrão de widgets.
    #[must_use]
    pub fn spacing(self) -> egui::Spacing {
        egui::Spacing {
            item_spacing: egui::vec2(Self::GAP, Self::GAP / 2.0),
            button_padding: egui::vec2(10.0, 5.0),
            interact_size: egui::vec2(40.0, 28.0),
            window_margin: Margin::same(12),
            menu_margin: Margin::same(8),
            text_edit_width: 220.0,
            combo_width: 160.0,
            scroll: egui::style::ScrollStyle {
                floating: true,
                bar_width: 8.0,
                floating_width: 4.0,
                handle_min_length: 28.0,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// Tipografia base (Segoe UI quando disponível via provider do sistema).
    pub fn apply_text_styles(style: &mut egui::Style) {
        let proportional = egui::FontFamily::Proportional;
        let monospace = egui::FontFamily::Monospace;
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(13.0, proportional.clone()));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::new(13.0, proportional.clone()));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::new(11.0, proportional.clone()));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::new(15.0, proportional));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::new(12.0, monospace));
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let lerp = |x: u8, y: u8| -> u8 {
        let xf = f32::from(x);
        let yf = f32::from(y);
        (xf + (yf - xf) * t).round().clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
        lerp(a.a(), b.a()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb_sum(color: Color32) -> f32 {
        f32::from(color.r()) + f32::from(color.g()) + f32::from(color.b())
    }

    #[test]
    fn banner_colors_are_opaque_and_contrast_with_text() {
        let light = Theme::light();
        let dark = Theme::dark();

        assert_eq!(light.bg_banner().a(), 255);
        assert_eq!(dark.bg_banner().a(), 255);
        assert_eq!(light.border_banner().a(), 255);
        assert_eq!(dark.border_banner().a(), 255);

        // No tema claro o fundo da faixa deve ser bem mais claro que o texto primário.
        assert!(rgb_sum(light.bg_banner()) > rgb_sum(light.fg_primary()) + 300.0);

        // No tema escuro o texto primário deve ser bem mais claro que o fundo da faixa.
        assert!(rgb_sum(dark.fg_primary()) > rgb_sum(dark.bg_banner()) + 300.0);
    }
}
