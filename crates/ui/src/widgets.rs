//! Pequenos widgets reutilizáveis — todos derivados dos tokens do tema.

use eframe::egui::{
    self, Color32, CornerRadius, Margin, Response, RichText, Stroke, StrokeKind, vec2,
};

use crate::theme::Theme;

/// Botão de ação primária (fundo de acento, texto claro).
pub fn primary_button(ui: &mut egui::Ui, theme: Theme, label: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(theme.on_accent()).strong())
            .fill(theme.accent())
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(Theme::RADIUS_CONTROL))
            .min_size(vec2(0.0, 28.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Botão secundário: sem moldura parado, com fundo de hover.
pub fn ghost_button(ui: &mut egui::Ui, label: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label))
            .frame_when_inactive(false)
            .corner_radius(CornerRadius::same(Theme::RADIUS_CONTROL))
            .min_size(vec2(0.0, 28.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Botão secundário com contorno visível (ideal para fechar/cancelar em modais).
pub fn outline_button(ui: &mut egui::Ui, theme: Theme, label: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(theme.fg_primary()))
            .fill(theme.bg_input())
            .stroke(Stroke::new(1.0, theme.border_strong()))
            .corner_radius(CornerRadius::same(Theme::RADIUS_CONTROL))
            .min_size(vec2(76.0, 28.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Botão de ícone compacto com tooltip.
///
/// Contorno cinza permanente é o que sinaliza "isto é clicável"; nada de halo colorido.
pub fn icon_button(ui: &mut egui::Ui, theme: Theme, glyph: &str, tooltip: &str) -> Response {
    let response = ui
        .add(
            egui::Button::new(RichText::new(glyph).size(15.0).color(theme.fg_muted()))
                .fill(theme.bg_input())
                .stroke(Stroke::new(1.0, theme.border()))
                .corner_radius(CornerRadius::same(Theme::RADIUS_CONTROL))
                .min_size(vec2(26.0, 26.0)),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.on_hover_text(tooltip)
}

/// Botão de controle da janela (minimizar, maximizar/restaurar, fechar) integrado ao cabeçalho.
pub fn window_control_button(
    ui: &mut egui::Ui,
    theme: Theme,
    glyph: &str,
    tooltip: &str,
    is_close: bool,
) -> Response {
    let size = vec2(30.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let bg = if hovered {
            if is_close {
                theme.error()
            } else {
                theme.bg_hover()
            }
        } else {
            Color32::TRANSPARENT
        };
        let fg = if hovered {
            if is_close {
                theme.on_accent()
            } else {
                theme.fg_primary()
            }
        } else {
            theme.fg_muted()
        };
        if bg != Color32::TRANSPARENT {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(Theme::RADIUS_CONTROL), bg);
        }
        let galley =
            ui.painter()
                .layout_no_wrap(glyph.to_owned(), egui::FontId::proportional(14.0), fg);
        let text_pos = rect.center() - galley.size() * 0.5;
        ui.painter().galley(text_pos, galley, fg);
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

/// Cartão de painel com geometria exata: o fundo é pintado no retângulo informado e o
/// conteúdo fica recortado nele, então dois cartões lado a lado têm sempre a mesma altura.
///
/// O retângulo interno é entregue ao conteúdo para que ele posicione rodapé e tabela por
/// coordenadas — `available_height` não basta, porque o espaçamento entre widgets empurra o
/// rodapé para fora do cartão.
pub fn card(
    ui: &mut egui::Ui,
    theme: Theme,
    rect: egui::Rect,
    active: bool,
    add: impl FnOnce(&mut egui::Ui, egui::Rect),
) {
    let stroke = Stroke::new(
        1.0,
        if active {
            theme.border_strong()
        } else {
            theme.border()
        },
    );
    ui.painter().rect(
        rect,
        CornerRadius::same(Theme::RADIUS_PANEL),
        theme.bg_panel(),
        stroke,
        StrokeKind::Inside,
    );
    let inner = rect.shrink(Theme::MARGIN);
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        ui.set_clip_rect(inner);
        add(ui, inner);
    });
}

/// Rodapé de cartão: fundo opaco + hairline, para a última linha da tabela ser cortada
/// limpa em vez de aparecer atrás do texto.
pub fn footer_bar(ui: &mut egui::Ui, theme: Theme, rect: egui::Rect) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::ZERO, theme.bg_panel());
    painter.hline(rect.x_range(), rect.top(), Stroke::new(1.0, theme.border()));
}

/// Selo compacto (TLS, contagem, estado).
pub fn badge(ui: &mut egui::Ui, color: Color32, label: &str) -> Response {
    egui::Frame::NONE
        .fill(color.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.38)))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.0).color(color));
        })
        .response
}

/// Título de painel com indicador de foco.
pub fn pane_title(ui: &mut egui::Ui, theme: Theme, label: &str, active: bool) -> Response {
    let color = if active {
        theme.accent()
    } else {
        theme.fg_muted()
    };
    egui::Frame::NONE
        .fill(if active {
            theme.accent().gamma_multiply(0.14)
        } else {
            theme.bg_elevated()
        })
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(10.5).strong().color(color));
        })
        .response
}

/// Ícone de pasta/arquivo a partir da fonte de ícones.
pub fn kind_icon(ui: &mut egui::Ui, theme: Theme, is_dir: bool) {
    let (glyph, color) = if is_dir {
        (crate::icons::FOLDER, theme.accent())
    } else {
        (crate::icons::FILE, theme.fg_dim())
    };
    ui.label(RichText::new(glyph).size(14.0).color(color));
}

/// Texto com ícone à esquerda (`"ícone texto"`), usado em botões e rótulos.
#[must_use]
pub fn icon_text(icon: &str, label: &str) -> String {
    format!("{icon} {label}")
}

/// Status colorido de uma transferência.
pub fn state_color(theme: Theme, state: filersk_domain::TransferState) -> Color32 {
    match state {
        filersk_domain::TransferState::Running => theme.accent(),
        filersk_domain::TransferState::Completed => theme.success(),
        filersk_domain::TransferState::Failed => theme.error(),
        filersk_domain::TransferState::Cancelled | filersk_domain::TransferState::Skipped => {
            theme.fg_muted()
        }
        filersk_domain::TransferState::Paused
        | filersk_domain::TransferState::Pausing
        | filersk_domain::TransferState::RetryWait
        | filersk_domain::TransferState::WaitingSlot => theme.warning(),
        filersk_domain::TransferState::Queued
        | filersk_domain::TransferState::Checking
        | filersk_domain::TransferState::AwaitingDecision
        | filersk_domain::TransferState::Cancelling => theme.fg_primary(),
    }
}
