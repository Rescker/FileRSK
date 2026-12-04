//! Modelo de diretório: visão filtrada/ordenada, seleção múltipla e cursor.
//!
//! A seleção guarda **índices da lista de origem**, não posições da tabela. Assim ordenar ou
//! filtrar não move a seleção: o usuário nunca "perde" o que marcou.

use std::collections::BTreeSet;

use crate::i18n::{Lang, tr};

/// Coluna de ordenação da tabela.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SortKey {
    #[default]
    Name,
    Size,
    Modified,
}

/// Dados que a tabela precisa de uma linha.
pub trait DirRow {
    fn name(&self) -> &str;
    fn is_dir(&self) -> bool;
    fn size(&self) -> u64;
    fn modified(&self) -> Option<i64>;
    fn size_text(&self) -> &str;
    fn date_text(&self) -> &str;
}

/// Lista visível + seleção de um painel de diretório.
pub struct DirModel<E> {
    entries: Vec<E>,
    view: Vec<u32>,
    positions: Vec<u32>,
    selection: BTreeSet<u32>,
    anchor: Option<u32>,
    cursor: Option<u32>,
    sort: SortKey,
    ascending: bool,
    filter: String,
}

impl<E> Default for DirModel<E> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            view: Vec::new(),
            positions: Vec::new(),
            selection: BTreeSet::new(),
            anchor: None,
            cursor: None,
            sort: SortKey::Name,
            ascending: true,
            filter: String::new(),
        }
    }
}

impl<E: DirRow> DirModel<E> {
    /// Substitui a lista inteira sem perder a seleção por caminho.
    pub fn set_entries(&mut self, entries: Vec<E>) {
        // A seleção é convertida em nomes antes da troca; nomes repetidos em um diretório são
        // raros, mas a seleção guarda o primeiro que casar para não marcar em dobro.
        let selected_names: Vec<String> = self
            .selection
            .iter()
            .filter_map(|index| self.entries.get(*index as usize))
            .map(|entry| entry.name().to_owned())
            .collect();

        self.entries = entries;
        self.rebuild();

        if selected_names.is_empty() {
            self.selection.clear();
            self.anchor = None;
            self.cursor = None;
        } else {
            let mut selection = BTreeSet::new();
            let mut anchor = None;
            for (index, entry) in self.entries.iter().enumerate() {
                if selected_names.iter().any(|name| name == entry.name()) {
                    let index = u32::try_from(index).unwrap_or(u32::MAX);
                    if anchor.is_none() {
                        anchor = Some(index);
                    }
                    selection.insert(index);
                }
            }
            self.selection = selection;
            self.anchor = anchor;
            self.cursor = anchor;
        }
    }

    /// Entradas visíveis, na ordem da tabela.
    pub fn view(&self) -> &[u32] {
        &self.view
    }

    /// Entrada na posição visível `view`.
    pub fn row(&self, view: usize) -> Option<(u32, &E)> {
        let index = *self.view.get(view)?;
        let entry = self.entries.get(index as usize)?;
        Some((index, entry))
    }

    /// Verifica se a linha visível está selecionada.
    pub fn is_selected(&self, view: usize) -> bool {
        self.view
            .get(view)
            .is_some_and(|index| self.selection.contains(index))
    }

    pub fn selection_len(&self) -> usize {
        self.selection.len()
    }

    pub fn selected_bytes(&self) -> u64 {
        self.selection
            .iter()
            .filter_map(|index| self.entries.get(*index as usize))
            .filter(|entry| !entry.is_dir())
            .map(DirRow::size)
            .sum()
    }

    pub fn iter_selected(&self) -> impl Iterator<Item = &E> {
        self.selection
            .iter()
            .filter_map(|index| self.entries.get(*index as usize))
    }

    pub fn sort(&self) -> SortKey {
        self.sort
    }

    pub fn ascending(&self) -> bool {
        self.ascending
    }

    pub fn set_filter(&mut self, filter: String) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        self.rebuild();
        self.selection.retain(|index| {
            self.positions
                .get(*index as usize)
                .is_some_and(|position| *position != u32::MAX)
        });
    }

    /// Ordena pela coluna; clicar de novo inverte a direção.
    pub fn toggle_sort(&mut self, key: SortKey) {
        if self.sort == key {
            self.ascending = !self.ascending;
        } else {
            self.sort = key;
            self.ascending = true;
        }
        self.rebuild();
    }

    /// Aplica um clique de linha com os modificadores do usuário.
    pub fn click(&mut self, view: usize, extend: bool, toggle: bool) {
        let Some(&index) = self.view.get(view) else {
            return;
        };

        if toggle {
            if !self.selection.remove(&index) {
                self.selection.insert(index);
            }
            self.anchor = Some(index);
            self.cursor = Some(index);
        } else if extend {
            if let Some(anchor) = self.anchor {
                self.select_range(anchor, index);
            } else {
                self.selection.clear();
                self.selection.insert(index);
                self.anchor = Some(index);
            }
            self.cursor = Some(index);
        } else {
            self.selection.clear();
            self.selection.insert(index);
            self.anchor = Some(index);
            self.cursor = Some(index);
        }
    }

    /// Marca apenas a linha informada (sem modificadores).
    pub fn select_only(&mut self, view: usize) {
        self.click(view, false, false);
    }

    /// Seleciona todas as linhas visíveis.
    pub fn select_all(&mut self) {
        self.selection.extend(self.view.iter().copied());
        self.anchor = self.view.first().copied();
        self.cursor = self.view.first().copied();
    }

    /// Todas as linhas visíveis estão selecionadas (lista vazia não conta).
    pub fn all_selected(&self) -> bool {
        !self.view.is_empty() && self.view.iter().all(|index| self.selection.contains(index))
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.anchor = None;
    }

    /// Move o cursor pela visão; com `extend`, estende a seleção a partir da âncora.
    pub fn move_cursor(&mut self, delta: isize, extend: bool) {
        if self.view.is_empty() {
            return;
        }
        let Some(current) = self.cursor_position() else {
            if let Some(&index) = self.view.first() {
                self.selection.clear();
                self.selection.insert(index);
                self.anchor = Some(index);
                self.cursor = Some(index);
            }
            return;
        };
        let last = self.view.len() - 1;
        let next = if delta < 0 {
            current.saturating_sub(delta.unsigned_abs())
        } else {
            current.saturating_add(delta as usize).min(last)
        };
        let Some(&index) = self.view.get(next) else {
            return;
        };
        if extend {
            let anchor = self.anchor.unwrap_or(index);
            if self.anchor.is_none() {
                self.anchor = Some(anchor);
            }
            self.select_range(anchor, index);
        } else {
            self.selection.clear();
            self.selection.insert(index);
            self.anchor = Some(index);
        }
        self.cursor = Some(index);
    }

    /// Vai para o primeiro/último item da visão.
    pub fn move_to_edge(&mut self, last: bool, extend: bool) {
        if self.view.is_empty() {
            return;
        }
        let target = if last { self.view.len() - 1 } else { 0 };
        let Some(current) = self.cursor_position() else {
            let Some(&index) = self.view.get(target) else {
                return;
            };
            self.selection.clear();
            self.selection.insert(index);
            self.anchor = Some(index);
            self.cursor = Some(index);
            return;
        };
        let delta = isize::try_from(target).unwrap_or(0) - isize::try_from(current).unwrap_or(0);
        self.move_cursor(delta, extend);
    }

    /// Seleciona o item cujo nome começa com `query` (case-insensitive).
    ///
    /// Com `cycle = true`, avança para o próximo item que casa a partir do cursor atual.
    pub fn type_ahead_match(&mut self, query: &str, cycle: bool) -> Option<usize> {
        let len = self.view.len();
        if len == 0 || query.is_empty() {
            return None;
        }
        let needle = query.to_lowercase();
        let start = if cycle {
            self.cursor_position().map_or(0, |pos| (pos + 1) % len)
        } else {
            0
        };
        for offset in 0..len {
            let view_idx = (start + offset) % len;
            let Some((_, entry)) = self.row(view_idx) else {
                continue;
            };
            if entry.name().to_lowercase().starts_with(&needle) {
                self.select_only(view_idx);
                return Some(view_idx);
            }
        }
        None
    }

    fn cursor_position(&self) -> Option<usize> {
        self.cursor
            .and_then(|index| self.positions.get(index as usize).copied())
            .filter(|position| *position != u32::MAX)
            .map(|position| position as usize)
    }

    fn select_range(&mut self, anchor: u32, target: u32) {
        let (Some(&anchor_position), Some(&target_position)) = (
            self.positions.get(anchor as usize),
            self.positions.get(target as usize),
        ) else {
            self.selection.clear();
            self.selection.insert(target);
            return;
        };
        if anchor_position == u32::MAX || target_position == u32::MAX {
            self.selection.clear();
            self.selection.insert(target);
            return;
        }
        let (start, end) = if anchor_position <= target_position {
            (anchor_position, target_position)
        } else {
            (target_position, anchor_position)
        };
        self.selection.clear();
        for position in start..=end {
            let Some(index) = self.view.get(position as usize).copied() else {
                continue;
            };
            self.selection.insert(index);
        }
    }

    fn rebuild(&mut self) {
        let needle = self.filter.trim();
        let has_filter = !needle.is_empty();

        let mut order: Vec<u32> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| !has_filter || contains_ignore_case(entry.name(), needle))
            .map(|(index, _)| u32::try_from(index).unwrap_or(u32::MAX))
            .collect();

        let sort = self.sort;
        let ascending = self.ascending;
        order.sort_by(|left, right| {
            let (Some(left_entry), Some(right_entry)) = (
                self.entries.get(*left as usize),
                self.entries.get(*right as usize),
            ) else {
                return left.cmp(right);
            };

            // Pastas primeiro; a direção só afeta a coluna escolhida.
            let dirs = right_entry.is_dir().cmp(&left_entry.is_dir());
            if dirs != std::cmp::Ordering::Equal {
                return dirs;
            }
            let ordering = match sort {
                SortKey::Name => natord::compare_ignore_case(left_entry.name(), right_entry.name()),
                SortKey::Size => left_entry.size().cmp(&right_entry.size()),
                SortKey::Modified => left_entry.modified().cmp(&right_entry.modified()),
            };
            let ordering = if ascending {
                ordering
            } else {
                ordering.reverse()
            };
            ordering
                .then_with(|| natord::compare_ignore_case(left_entry.name(), right_entry.name()))
        });

        self.positions.clear();
        self.positions.resize(self.entries.len(), u32::MAX);
        for (position, index) in order.iter().enumerate() {
            if let Some(slot) = self.positions.get_mut(*index as usize) {
                *slot = u32::try_from(position).unwrap_or(u32::MAX);
            }
        }
        self.view = order;

        // Cursor/âncora apontando para item filtrado viram referência morta.
        self.cursor = self
            .cursor
            .filter(|index| self.positions.get(*index as usize) != Some(&u32::MAX));
        self.anchor = self
            .anchor
            .filter(|index| self.positions.get(*index as usize) != Some(&u32::MAX));
    }
}

/// Substring ASCII case-insensitive sem alocar (acentos continuam exatos).
fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    let hay = haystack.as_bytes();
    let nee = needle.as_bytes();
    if nee.is_empty() {
        return true;
    }
    hay.windows(nee.len())
        .any(|window| window.eq_ignore_ascii_case(nee))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Row {
        name: &'static str,
        dir: bool,
        size: u64,
        modified: Option<i64>,
    }

    impl DirRow for Row {
        fn name(&self) -> &str {
            self.name
        }
        fn is_dir(&self) -> bool {
            self.dir
        }
        fn size(&self) -> u64 {
            self.size
        }
        fn modified(&self) -> Option<i64> {
            self.modified
        }
        #[expect(
            clippy::unnecessary_literal_bound,
            reason = "stub de teste sem formatação"
        )]
        fn size_text(&self) -> &str {
            ""
        }
        #[expect(
            clippy::unnecessary_literal_bound,
            reason = "stub de teste sem formatação"
        )]
        fn date_text(&self) -> &str {
            ""
        }
    }

    fn model() -> DirModel<Row> {
        let mut model = DirModel::default();
        model.set_entries(vec![
            Row {
                name: "arquivo10.txt",
                dir: false,
                size: 10,
                modified: Some(3),
            },
            Row {
                name: "arquivo2.txt",
                dir: false,
                size: 2,
                modified: Some(1),
            },
            Row {
                name: "pasta",
                dir: true,
                size: 0,
                modified: Some(2),
            },
        ]);
        model
    }

    #[test]
    fn sorts_naturally_with_dirs_first() {
        let model = model();
        let names: Vec<&str> = (0..model.view().len())
            .filter_map(|view| model.row(view))
            .map(|(_, entry)| entry.name())
            .collect();
        assert_eq!(names, ["pasta", "arquivo2.txt", "arquivo10.txt"]);
    }

    #[test]
    fn selection_survives_sorting() {
        let mut model = model();
        model.select_only(1); // arquivo2.txt
        model.toggle_sort(SortKey::Size);
        let selected: Vec<&str> = model.iter_selected().map(DirRow::name).collect();
        assert_eq!(selected, ["arquivo2.txt"]);
    }

    #[test]
    fn shift_click_selects_range_in_view_order() {
        let mut model = model();
        // Visão: pasta(0), arquivo2(1), arquivo10(2)
        model.click(0, false, false);
        model.click(2, true, false);
        let selected: Vec<&str> = model.iter_selected().map(DirRow::name).collect();
        assert_eq!(selected.len(), 3);
        assert_eq!(model.selection_len(), 3);
    }

    #[test]
    fn ctrl_click_toggles() {
        let mut model = model();
        model.click(0, false, false);
        model.click(1, false, true);
        assert_eq!(model.selection_len(), 2);
        model.click(1, false, true);
        assert_eq!(model.selection_len(), 1);
    }

    #[test]
    fn filter_hides_and_prunes_selection() {
        let mut model = model();
        model.click(2, false, false); // arquivo10.txt
        model.set_filter("arquivo2".to_owned());
        assert_eq!(model.view().len(), 1);
        assert_eq!(model.selection_len(), 0);
    }

    #[test]
    fn all_selected_tracks_view() {
        let mut model = model();
        assert!(!model.all_selected());
        model.select_all();
        assert!(model.all_selected());

        // Filtrar para menos linhas mantém "tudo selecionado" no subconjunto visível.
        model.set_filter("arquivo".to_owned());
        assert!(model.all_selected());

        model.clear_selection();
        assert!(!model.all_selected());
        assert!(!DirModel::<Row>::default().all_selected());
    }

    #[test]
    fn keyboard_extends_from_anchor() {
        let mut model = model();
        model.select_only(0);
        model.move_cursor(2, true);
        assert_eq!(model.selection_len(), 3);
    }

    #[test]
    fn keyboard_without_extend_replaces_selection() {
        let mut model = model();
        model.select_only(0);
        model.move_cursor(1, false);
        assert_eq!(model.selection_len(), 1);
        assert_eq!(
            model.iter_selected().next().map(DirRow::name),
            Some("arquivo2.txt")
        );
    }

    #[test]
    fn type_ahead_matches_prefix_and_cycles() {
        let mut model = model();
        // Visão: pasta(0), arquivo2.txt(1), arquivo10.txt(2)
        assert_eq!(model.type_ahead_match("a", false), Some(1));
        assert_eq!(
            model.iter_selected().next().map(DirRow::name),
            Some("arquivo2.txt")
        );
        // Pressionar "a" novamente cicla para o próximo item com "a"
        assert_eq!(model.type_ahead_match("a", true), Some(2));
        assert_eq!(
            model.iter_selected().next().map(DirRow::name),
            Some("arquivo10.txt")
        );
        // Prefixo mais específico
        assert_eq!(model.type_ahead_match("P", false), Some(0));
        assert_eq!(
            model.iter_selected().next().map(DirRow::name),
            Some("pasta")
        );
    }
}

/// Estado da renomeação inline diretamente na linha da tabela.
#[derive(Clone, Debug)]
pub struct InlineRename {
    pub view: usize,
    pub text: String,
    pub focus_pending: bool,
}

/// Estado da criação inline de nova pasta ou arquivo diretamente no topo da tabela.
#[derive(Clone, Debug)]
pub struct InlineCreate {
    pub is_dir: bool,
    pub text: String,
    pub focus_pending: bool,
}

/// Edição inline ativa na tabela.
pub enum TableEdit<'a> {
    Rename(&'a mut InlineRename),
    Create(&'a mut InlineCreate),
}

/// Ação disparada por um menu de contexto da tabela.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TableCommand {
    Open,
    Edit,
    Transfer,
    Cut,
    Paste,
    Rename,
    Delete,
    CreateDir,
    CreateFile,
    Properties,
    CopyName,
    SelectAll,
    Refresh,
}

/// Opções por frame para renderização da tabela.
pub struct TableContext<'a> {
    pub lang: Lang,
    pub transfer_label: &'a str,
    pub drag_active: bool,
    pub inline_edit: Option<TableEdit<'a>>,
    pub scroll_to_row: Option<usize>,
    pub cut_names: Option<&'a BTreeSet<String>>,
    pub can_paste: bool,
    pub file_icons: Option<&'a mut crate::icons::FileIconCache>,
    pub local_dir: Option<&'a std::path::Path>,
}

/// Evento produzido pela tabela em um frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TableEvent {
    Click {
        view: usize,
        extend: bool,
        toggle: bool,
    },
    Open {
        view: usize,
    },
    DragStart {
        view: usize,
    },
    RenameCommit,
    RenameCancel,
    CreateCommit,
    CreateCancel,
    Sort(SortKey),
    Command {
        view: usize,
        command: TableCommand,
    },
}

/// Resultado de um frame de renderização da tabela.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct TableOutput {
    pub event: Option<TableEvent>,
    pub hovered_dir: Option<usize>,
}

/// Desenha a tabela virtualizada de um painel.
///
/// Só as linhas visíveis viram widgets; a seleção pinta a linha inteira via
/// `TableRow::set_selected`. Retorna no máximo um evento por frame.
#[expect(
    clippy::too_many_lines,
    reason = "cabeçalho, linhas virtualizadas, edição inline e menu de contexto no mesmo fluxo"
)]
pub fn draw_table<E: DirRow>(
    ui: &mut egui::Ui,
    theme: crate::theme::Theme,
    id_salt: &str,
    model: &DirModel<E>,
    height: f32,
    mut ctx: TableContext<'_>,
) -> TableOutput {
    use egui_extras::{Column, TableBuilder};

    let modifiers = ui.input(|input| input.modifiers);
    let pointer_pos = if ctx.drag_active {
        ui.input(|input| {
            input
                .pointer
                .hover_pos()
                .or_else(|| input.pointer.interact_pos())
        })
    } else {
        None
    };
    let layer_id = ui.layer_id();
    let mut event: Option<TableEvent> = None;
    let mut sort_click: Option<SortKey> = None;
    let mut hovered_dir: Option<usize> = None;
    let create_offset = usize::from(matches!(ctx.inline_edit, Some(TableEdit::Create(_))));
    let rows = model.view().len() + create_offset;
    // `height` é a caixa total do painel reservada para a tabela: o cabeçalho e a linha
    // separadora cabem dentro dela, e o corpo rola no que sobrar. O corpo é arredondado para
    // baixo em linhas inteiras para nenhum item aparecer cortado no rodapé.
    let row_stride = crate::theme::Theme::ROW_HEIGHT + 4.0;
    let raw_body = (height - crate::theme::Theme::HEADER_HEIGHT - 4.0).max(40.0);
    let body_height = ((raw_body / row_stride).floor() * row_stride).max(row_stride);

    let lang = ctx.lang;
    let sort = model.sort();
    let ascending = model.ascending();

    ui.scope(|ui| {
        // Impede cursor de seleção de texto nos nomes/metadados da tabela; o clique e o
        // arrasto devem ir para a linha inteira (cópia de nome é via F2 + Ctrl+C).
        ui.style_mut().interaction.selectable_labels = false;

        let mut builder = TableBuilder::new(ui)
            .id_salt(id_salt)
            .sense(egui::Sense::click_and_drag())
            .striped(true)
            .auto_shrink([false, true])
            .min_scrolled_height(body_height)
            .max_scroll_height(body_height)
            .cell_margin(egui::Margin::symmetric(8, 2))
            .column(Column::initial(320.0).at_least(140.0).clip(true))
            .column(Column::initial(90.0).at_least(70.0))
            .column(Column::remainder().at_least(130.0));
        if let Some(target_row) = ctx.scroll_to_row {
            builder = builder.scroll_to_row(target_row + create_offset, None);
        }

        builder
            .header(crate::theme::Theme::HEADER_HEIGHT, |mut header| {
                header.col(|ui| {
                    if sort_header(
                        ui,
                        theme,
                        tr(lang, "Nome", "Name"),
                        sort,
                        ascending,
                        SortKey::Name,
                    ) {
                        sort_click = Some(SortKey::Name);
                    }
                });
                header.col(|ui| {
                    if sort_header(
                        ui,
                        theme,
                        tr(lang, "Tamanho", "Size"),
                        sort,
                        ascending,
                        SortKey::Size,
                    ) {
                        sort_click = Some(SortKey::Size);
                    }
                });
                header.col(|ui| {
                    if sort_header(
                        ui,
                        theme,
                        tr(lang, "Modificado", "Modified"),
                        sort,
                        ascending,
                        SortKey::Modified,
                    ) {
                        sort_click = Some(SortKey::Modified);
                    }
                });
            })
            .body(|body| {
                body.rows(crate::theme::Theme::ROW_HEIGHT, rows, |mut row| {
                    let row_idx = row.index();
                    if create_offset == 1 && row_idx == 0 {
                        row.set_selected(true);
                        row.col(|ui| {
                            ui.horizontal(|ui| {
                                if let Some(TableEdit::Create(create)) = ctx.inline_edit.as_mut() {
                                    crate::widgets::kind_icon(ui, theme, create.is_dir);
                                    let hint = if create.is_dir {
                                        tr(lang, "Nome da pasta", "Folder name")
                                    } else {
                                        tr(
                                            lang,
                                            "Nome do arquivo (ex: application.yml)",
                                            "File name (e.g. application.yml)",
                                        )
                                    };
                                    let edit = ui.add_sized(
                                        [
                                            ui.available_width(),
                                            crate::theme::Theme::ROW_HEIGHT - 4.0,
                                        ],
                                        egui::TextEdit::singleline(&mut create.text)
                                            .hint_text(hint),
                                    );
                                    if create.focus_pending {
                                        edit.request_focus();
                                        create.focus_pending = false;
                                    }
                                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                    if escape {
                                        event = Some(TableEvent::CreateCancel);
                                    } else if enter || edit.lost_focus() {
                                        event = Some(TableEvent::CreateCommit);
                                    }
                                }
                            });
                        });
                        row.col(|_| {});
                        row.col(|_| {});
                        return;
                    }

                    let view = row_idx - create_offset;
                    let selected = model.is_selected(view);
                    row.set_selected(selected);
                    let Some((_, entry)) = model.row(view) else {
                        return;
                    };
                    let is_cut = ctx
                        .cut_names
                        .is_some_and(|names| names.contains(entry.name()));
                    let fg_primary = if is_cut {
                        theme.fg_primary().gamma_multiply(0.45)
                    } else {
                        theme.fg_primary()
                    };
                    let fg_muted = if is_cut {
                        theme.fg_muted().gamma_multiply(0.45)
                    } else {
                        theme.fg_muted()
                    };

                    row.col(|ui| {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let native_icon = if entry.is_dir() {
                                None
                            } else {
                                ctx.file_icons
                                    .as_deref_mut()
                                    .and_then(|cache| cache.icon_for(entry.name(), ctx.local_dir))
                            };
                            if let Some(tex_id) = native_icon {
                                let tint = if is_cut {
                                    egui::Color32::from_white_alpha(115)
                                } else {
                                    egui::Color32::WHITE
                                };
                                ui.add(
                                    egui::Image::new((tex_id, egui::vec2(15.0, 15.0))).tint(tint),
                                );
                            } else {
                                let (glyph, icon_color) = if entry.is_dir() {
                                    (crate::icons::FOLDER, theme.accent())
                                } else {
                                    (crate::icons::FILE, theme.fg_dim())
                                };
                                let icon_color = if is_cut {
                                    icon_color.gamma_multiply(0.45)
                                } else {
                                    icon_color
                                };
                                ui.label(egui::RichText::new(glyph).size(14.0).color(icon_color));
                            }

                            if let Some(TableEdit::Rename(rename)) = ctx.inline_edit.as_mut()
                                && rename.view == view
                            {
                                let edit = ui.add_sized(
                                    [ui.available_width(), crate::theme::Theme::ROW_HEIGHT - 4.0],
                                    egui::TextEdit::singleline(&mut rename.text),
                                );
                                if rename.focus_pending {
                                    edit.request_focus();
                                    rename.focus_pending = false;
                                }
                                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                if escape {
                                    event = Some(TableEvent::RenameCancel);
                                } else if enter || edit.lost_focus() {
                                    event = Some(TableEvent::RenameCommit);
                                }
                            } else {
                                let text = egui::RichText::new(entry.name()).color(fg_primary);
                                ui.add(egui::Label::new(text).truncate());
                            }
                        });
                    });
                    row.col(|ui| {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(entry.size_text())
                                        .size(12.0)
                                        .color(fg_muted),
                                )
                                .truncate(),
                            );
                        });
                    });
                    row.col(|ui| {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(entry.date_text())
                                        .size(12.0)
                                        .color(fg_muted),
                                )
                                .truncate(),
                            );
                        });
                    });

                    let response = row.response();
                    if response.drag_started() {
                        event = Some(TableEvent::DragStart { view });
                    } else if response.double_clicked() {
                        event = Some(TableEvent::Open { view });
                    } else if response.clicked() {
                        event = Some(TableEvent::Click {
                            view,
                            extend: modifiers.shift,
                            toggle: modifiers.command,
                        });
                    }

                    if ctx.drag_active
                        && entry.is_dir()
                        && pointer_pos.is_some_and(|pos| response.rect.contains(pos))
                    {
                        hovered_dir = Some(view);
                        response.ctx.layer_painter(layer_id).rect(
                            response.rect,
                            egui::CornerRadius::same(4),
                            theme.accent().gamma_multiply(0.14),
                            egui::Stroke::new(1.5, theme.accent()),
                            egui::StrokeKind::Inside,
                        );
                    }

                    response.context_menu(|ui| {
                        ui.set_min_width(190.0);
                        let open_label = if entry.is_dir() {
                            tr(lang, "Abrir", "Open")
                        } else {
                            tr(lang, "Transferir", "Transfer")
                        };
                        if ui.button(open_label).clicked() {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::Open,
                            });
                            ui.close();
                        }
                        if !entry.is_dir()
                            && ui
                                .button(tr(lang, "Abrir / Editar", "Open / Edit"))
                                .clicked()
                        {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::Edit,
                            });
                            ui.close();
                        }
                        if ui.button(ctx.transfer_label).clicked() {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::Transfer,
                            });
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .button(tr(lang, "Recortar (Ctrl+X)", "Cut (Ctrl+X)"))
                            .clicked()
                        {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::Cut,
                            });
                            ui.close();
                        }
                        if ctx.can_paste
                            && ui
                                .button(tr(lang, "Colar (Ctrl+V)", "Paste (Ctrl+V)"))
                                .clicked()
                        {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::Paste,
                            });
                            ui.close();
                        }
                        if ui
                            .button(tr(lang, "Renomear (F2)", "Rename (F2)"))
                            .clicked()
                        {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::Rename,
                            });
                            ui.close();
                        }
                        if ui
                            .button(tr(lang, "Excluir (Del)", "Delete (Del)"))
                            .clicked()
                        {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::Delete,
                            });
                            ui.close();
                        }
                        if ui.button(tr(lang, "Nova pasta…", "New folder…")).clicked() {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::CreateDir,
                            });
                            ui.close();
                        }
                        if ui.button(tr(lang, "Novo arquivo…", "New file…")).clicked() {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::CreateFile,
                            });
                            ui.close();
                        }
                        if ui
                            .button(tr(lang, "Propriedades…", "Properties…"))
                            .clicked()
                        {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::Properties,
                            });
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(tr(lang, "Copiar nome", "Copy name")).clicked() {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::CopyName,
                            });
                            ui.close();
                        }
                        if ui
                            .button(tr(lang, "Selecionar tudo", "Select all"))
                            .clicked()
                        {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::SelectAll,
                            });
                            ui.close();
                        }
                        if ui.button(tr(lang, "Atualizar", "Refresh")).clicked() {
                            event = Some(TableEvent::Command {
                                view,
                                command: TableCommand::Refresh,
                            });
                            ui.close();
                        }
                    });
                });
            });
    });

    if let Some(key) = sort_click {
        event = Some(TableEvent::Sort(key));
    }
    TableOutput { event, hovered_dir }
}

fn sort_header(
    ui: &mut egui::Ui,
    theme: crate::theme::Theme,
    label: &str,
    current: SortKey,
    ascending: bool,
    key: SortKey,
) -> bool {
    let active = current == key;
    let color = if active {
        theme.fg_primary()
    } else {
        theme.fg_muted()
    };
    let text = if active {
        format!("{label} {}", if ascending { "▲" } else { "▼" })
    } else {
        label.to_owned()
    };
    ui.add(
        egui::Button::new(egui::RichText::new(text).size(10.5).strong().color(color)).frame(false),
    )
    .clicked()
}
