//! Design system: tokens únicos de cor, espaçamento e tipografia.

use egui::{Color32, CornerRadius, Margin, Stroke, Visuals};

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

    #[must_use]
    pub fn bg_app(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x11, 0x13, 0x18)
        } else {
            // Cinza claro em vez de branco: menos luminância, mais conforto em sessões longas.
            Color32::from_rgb(0xD6, 0xD9, 0xDE)
        }
    }

    #[must_use]
    pub fn bg_panel(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x18, 0x1B, 0x21)
        } else {
            Color32::from_rgb(0xE6, 0xE8, 0xEC)
        }
    }

    /// Fundo de campos de texto; um tom abaixo do painel para o campo ficar visível.
    #[must_use]
    pub fn bg_input(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x0D, 0x0F, 0x13)
        } else {
            Color32::from_rgb(0xDC, 0xDF, 0xE4)
        }
    }

    #[must_use]
    pub fn bg_hover(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x22, 0x26, 0x2E)
        } else {
            Color32::from_rgb(0xD8, 0xDB, 0xE0)
        }
    }

    #[must_use]
    pub fn bg_selected(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x1E, 0x33, 0x55)
        } else {
            Color32::from_rgb(0xC5, 0xD7, 0xF4)
        }
    }

    #[must_use]
    pub fn border(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x2A, 0x2F, 0x38)
        } else {
            Color32::from_rgb(0xC3, 0xC7, 0xCE)
        }
    }

    #[must_use]
    pub fn fg_primary(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0xE8, 0xEA, 0xED)
        } else {
            Color32::from_rgb(0x1B, 0x1F, 0x24)
        }
    }

    #[must_use]
    pub fn fg_muted(self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x9A, 0xA1, 0xAC)
        } else {
            Color32::from_rgb(0x5A, 0x62, 0x70)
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

    /// Altura de linha da tabela (densidade compacta).
    pub const ROW_HEIGHT: f32 = 26.0;
    /// Espaçamento base da grade.
    pub const GAP: f32 = 8.0;

    /// Constrói o `Visuals` do egui a partir dos tokens.
    #[must_use]
    pub fn visuals(self) -> Visuals {
        let mut visuals = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.panel_fill = self.bg_panel();
        visuals.window_fill = self.bg_panel();
        visuals.extreme_bg_color = self.bg_input();
        visuals.faint_bg_color = self.bg_hover();
        visuals.override_text_color = Some(self.fg_primary());
        visuals.selection.bg_fill = self.bg_selected();
        visuals.selection.stroke = Stroke::new(1.0, self.accent());
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.border());
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, self.border());
        visuals.widgets.hovered.bg_fill = self.bg_hover();
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, self.accent());
        visuals.widgets.active.bg_fill = self.bg_selected();
        visuals.hyperlink_color = self.accent();
        visuals.window_corner_radius = CornerRadius::same(8);
        visuals.menu_corner_radius = CornerRadius::same(8);

        // Tabelas herdam cores de `faint_bg_color`/widgets; fixa nos tokens para o painel
        // e as linhas não voltarem a ficar brancas no tema claro.
        visuals.table.striped = true;
        visuals.table.stripe_fill = Some(self.bg_hover());
        visuals.table.header_fill = self.bg_panel();
        visuals.table.hovered_row_fill = Some(self.bg_hover());
        visuals.table.selected_row_fill = Some(self.bg_selected());
        visuals.table.row_stroke = Stroke::new(1.0, self.border());
        visuals
    }

    /// Espaçamento padrão de widgets.
    #[must_use]
    pub fn spacing(self) -> egui::Spacing {
        egui::Spacing {
            item_spacing: egui::vec2(Self::GAP, Self::GAP / 2.0),
            button_padding: egui::vec2(10.0, 5.0),
            window_margin: Margin::same(12),
            ..Default::default()
        }
    }
}
