//! Design system: tokens únicos de cor, espaçamento e tipografia.

use egui::{Color32, CornerRadius, FontId, Margin, Shadow, Stroke, TextStyle, Visuals};

/// Paleta e métricas da aplicação.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
}

impl Theme {
    /// Tema escuro (padrão).
    #[must_use]
    pub const fn dark() -> Self {
        Self { dark: true }
    }

    /// Tema claro.
    #[must_use]
    pub const fn light() -> Self {
        Self { dark: false }
    }

    /// Fundo da janela, atrás dos cartões.
    #[must_use]
    pub fn bg_app(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x0B, 0x0E, 0x13)
        } else {
            // Cinza claro em vez de branco: menos luminância, mais conforto em sessões longas.
            Color32::from_rgb(0xEE, 0xF1, 0xF5)
        }
    }

    /// Fundo de painéis e cartões.
    #[must_use]
    pub fn bg_panel(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x12, 0x16, 0x1D)
        } else {
            Color32::from_rgb(0xFF, 0xFF, 0xFF)
        }
    }

    /// Fundo elevado: janelas, menus, cabeçalho de tabela.
    #[must_use]
    pub fn bg_elevated(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x17, 0x1C, 0x25)
        } else {
            Color32::from_rgb(0xF7, 0xF9, 0xFC)
        }
    }

    /// Fundo de campos de texto; um tom abaixo do painel para o campo ficar visível.
    #[must_use]
    pub fn bg_input(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x0D, 0x11, 0x17)
        } else {
            Color32::from_rgb(0xF1, 0xF4, 0xF8)
        }
    }

    #[must_use]
    pub fn bg_hover(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x1B, 0x22, 0x2C)
        } else {
            Color32::from_rgb(0xE8, 0xED, 0xF4)
        }
    }

    #[must_use]
    pub fn bg_selected(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x1E, 0x3A, 0x5F)
        } else {
            Color32::from_rgb(0xD7, 0xE6, 0xFF)
        }
    }

    /// Faixa alternada das linhas da tabela.
    #[must_use]
    pub fn bg_stripe(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x0F, 0x14, 0x1B)
        } else {
            Color32::from_rgb(0xF7, 0xF9, 0xFC)
        }
    }

    #[must_use]
    pub fn border(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x23, 0x2A, 0x35)
        } else {
            Color32::from_rgb(0xDD, 0xE3, 0xEB)
        }
    }

    #[must_use]
    pub fn border_strong(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x30, 0x3A, 0x48)
        } else {
            Color32::from_rgb(0xC7, 0xD0, 0xDB)
        }
    }

    #[must_use]
    pub fn fg_primary(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0xE6, 0xEA, 0xF2)
        } else {
            Color32::from_rgb(0x1B, 0x1F, 0x24)
        }
    }

    #[must_use]
    pub fn fg_muted(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x8B, 0x95, 0xA5)
        } else {
            Color32::from_rgb(0x5E, 0x6A, 0x7A)
        }
    }

    #[must_use]
    pub fn fg_dim(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x66, 0x71, 0x82)
        } else {
            Color32::from_rgb(0x88, 0x93, 0xA2)
        }
    }

    #[must_use]
    pub fn accent(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x4C, 0x8D, 0xFF)
        } else {
            Color32::from_rgb(0x25, 0x63, 0xEB)
        }
    }

    /// Texto sobre o acento (botão primário).
    #[must_use]
    pub fn on_accent(self) -> Color32 {
        Color32::WHITE
    }

    #[must_use]
    pub fn success(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x3D, 0xDC, 0x97)
        } else {
            Color32::from_rgb(0x12, 0x80, 0x5C)
        }
    }

    #[must_use]
    pub fn warning(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0xF5, 0xA5, 0x24)
        } else {
            Color32::from_rgb(0xB4, 0x53, 0x09)
        }
    }

    #[must_use]
    pub fn error(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0xFF, 0x6B, 0x6B)
        } else {
            Color32::from_rgb(0xC0, 0x36, 0x2C)
        }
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
        visuals.window_shadow = Shadow {
            offset: [0, 10],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(if self.dark { 110 } else { 38 }),
        };
        visuals.popup_shadow = Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(if self.dark { 90 } else { 28 }),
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
