//! Janela principal do FileRSK.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use egui_extras::{Column, TableBuilder};
use filersk_app::{AppHandle, Command, Event, LogLevel, QueueRow};
use filersk_domain::{Entry, Protocol, RemotePath, Site, TransferState};

use crate::assets;
use crate::theme::Theme;

const LOG_CAPACITY: usize = 2_000;

struct LocalEntry {
    name: Arc<str>,
    path: PathBuf,
    is_dir: bool,
    size_text: Arc<str>,
    date_text: Arc<str>,
}

struct LocalPane {
    path: PathBuf,
    entries: Vec<LocalEntry>,
    selection: BTreeSet<usize>,
}

struct RemotePane {
    path: RemotePath,
    entries: Vec<Entry>,
    selection: BTreeSet<usize>,
}

struct ConnectForm {
    host: String,
    port: String,
    username: String,
    password: String,
    protocol: Protocol,
    site_name: String,
}

impl Default for ConnectForm {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: "21".to_owned(),
            username: "anonymous".to_owned(),
            password: String::new(),
            protocol: Protocol::Ftp,
            site_name: String::new(),
        }
    }
}

struct ConnectedInfo {
    site_name: String,
    host: String,
    port: u16,
    tls: bool,
}

struct LogLine {
    level: LogLevel,
    message: String,
}

/// Estado da aplicação de UI.
pub struct FileRskApp {
    handle: AppHandle,
    events: std::sync::mpsc::Receiver<Event>,
    theme: Theme,
    logo_dark: egui::TextureHandle,
    logo_light: egui::TextureHandle,
    local: LocalPane,
    remote: RemotePane,
    queue: Vec<QueueRow>,
    sites: Vec<Site>,
    connected: Option<ConnectedInfo>,
    logs: VecDeque<LogLine>,
    form: ConnectForm,
    show_log: bool,
    show_sites: bool,
    status: String,
    error: Option<String>,
    queue_running: bool,
    max_concurrent: usize,
    last_local_dir: Option<PathBuf>,
}

impl FileRskApp {
    /// Cria a janela e dispara o núcleo.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let repaint: Arc<dyn Fn() + Send + Sync> = {
            let ctx = ctx.clone();
            Arc::new(move || ctx.request_repaint())
        };
        let (handle, events) = AppHandle::spawn(filersk_app::Config::default(), repaint);

        let theme = Theme::dark();
        apply_theme(&ctx, theme);
        let logos = assets::load_logos(&ctx);

        let local_path = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = Self {
            handle,
            events,
            theme,
            logo_dark: logos.0,
            logo_light: logos.1,
            local: LocalPane {
                path: local_path,
                entries: Vec::new(),
                selection: BTreeSet::new(),
            },
            remote: RemotePane {
                path: RemotePath::root(),
                entries: Vec::new(),
                selection: BTreeSet::new(),
            },
            queue: Vec::new(),
            sites: Vec::new(),
            connected: None,
            logs: VecDeque::with_capacity(LOG_CAPACITY),
            form: ConnectForm::default(),
            show_log: false,
            show_sites: false,
            status: "Desconectado".to_owned(),
            error: None,
            queue_running: true,
            max_concurrent: 4,
            last_local_dir: None,
        };
        app.reload_local();
        app.handle.send(Command::LoadSites);
        app
    }

    fn reload_local(&mut self) {
        self.local.entries = read_local(&self.local.path);
        self.local.selection.clear();
        self.last_local_dir = Some(self.local.path.clone());
    }

    fn drain_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Connected {
                    site_name,
                    host,
                    port,
                    tls,
                    cwd,
                } => {
                    self.connected = Some(ConnectedInfo {
                        site_name,
                        host: host.clone(),
                        port,
                        tls,
                    });
                    self.remote.path = cwd;
                    self.status = format!("Conectado a {host}:{port}");
                    self.form.password.clear();
                }
                Event::Disconnected => {
                    self.connected = None;
                    self.remote.entries.clear();
                    self.remote.selection.clear();
                    self.status.clear();
                    self.status.push_str("Desconectado");
                }
                Event::Listing { path, entries } => {
                    self.remote.path = path;
                    self.remote.entries = entries;
                    self.remote.selection.clear();
                }
                Event::Queue(rows) => self.queue = rows,
                Event::Progress {
                    item_id,
                    bytes_done,
                    total,
                    bytes_per_second,
                } => {
                    if let Some(row) = self.queue.iter_mut().find(|row| row.id == item_id) {
                        row.bytes_done = bytes_done;
                        row.total = total.or(row.total);
                        row.bytes_per_second = bytes_per_second;
                    }
                }
                Event::Log { level, message } => {
                    if self.logs.len() == LOG_CAPACITY {
                        self.logs.pop_front();
                    }
                    self.logs.push_back(LogLine { level, message });
                }
                Event::Sites(sites) => self.sites = sites,
                Event::Error(message) => {
                    self.error = Some(message.clone());
                    if self.logs.len() == LOG_CAPACITY {
                        self.logs.pop_front();
                    }
                    self.logs.push_back(LogLine {
                        level: LogLevel::Error,
                        message,
                    });
                }
            }
        }
    }

    fn connect(&mut self) {
        let host = self.form.host.trim().to_owned();
        if host.is_empty() {
            self.error = Some("informe o host".to_owned());
            return;
        }
        let port = self
            .form
            .port
            .trim()
            .parse::<u16>()
            .unwrap_or_else(|_| self.form.protocol.default_port());

        let mut site = match Site::new(
            if self.form.site_name.trim().is_empty() {
                host.clone()
            } else {
                self.form.site_name.trim().to_owned()
            },
            self.form.protocol,
            host.clone(),
        ) {
            Ok(site) => site,
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
        site.port = port;
        site.username = Some(self.form.username.clone());

        self.status = format!("Conectando a {host}:{port}…");
        self.handle.send(Command::Connect {
            site,
            password: self.form.password.clone(),
            remote_dir: None,
        });
    }

    fn transfer_selection(&mut self) {
        if self.remote.selection.is_empty() {
            return;
        }
        let Some(dir) = self.last_local_dir.clone() else {
            return;
        };
        let remote: Vec<RemotePath> = self
            .remote
            .selection
            .iter()
            .filter_map(|&index| self.remote.entries.get(index))
            .filter(|entry| !entry.is_dir())
            .map(|entry| entry.path.clone())
            .collect();
        if remote.is_empty() {
            return;
        }
        self.handle.send(Command::Download {
            remote,
            local_dir: dir,
        });
    }

    fn upload_selection(&mut self) {
        if self.local.selection.is_empty() {
            return;
        }
        let remote_dir = self.remote.path.clone();
        let local: Vec<PathBuf> = self
            .local
            .selection
            .iter()
            .filter_map(|&index| self.local.entries.get(index))
            .filter(|entry| !entry.is_dir)
            .map(|entry| entry.path.clone())
            .collect();
        if local.is_empty() {
            return;
        }
        self.handle.send(Command::Upload { local, remote_dir });
    }

    fn open_remote_selected(&mut self) {
        let Some(&index) = self.remote.selection.iter().next() else {
            return;
        };
        let Some(entry) = self.remote.entries.get(index) else {
            return;
        };
        if entry.is_dir() {
            let path = entry.path.clone();
            self.handle.send(Command::ListDir(path));
        } else {
            self.transfer_selection();
        }
    }

    fn open_local_selected(&mut self) {
        let Some(&index) = self.local.selection.iter().next() else {
            return;
        };
        let Some(entry) = self.local.entries.get(index) else {
            return;
        };
        if entry.is_dir {
            self.local.path = entry.path.clone();
            self.reload_local();
        }
    }

    fn go_up_local(&mut self) {
        if let Some(parent) = self.local.path.parent() {
            self.local.path = parent.to_path_buf();
            self.reload_local();
        }
    }

    fn go_up_remote(&mut self) {
        let parent = self.remote.path.parent();
        self.handle.send(Command::ListDir(parent));
    }

    fn draw_top(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        egui::Panel::top("top")
            .frame(
                egui::Frame::NONE
                    .fill(theme.bg_panel())
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let logo = if self.theme.dark {
                        &self.logo_dark
                    } else {
                        &self.logo_light
                    };
                    ui.add(
                        egui::Image::from_texture(logo).fit_to_exact_size(assets::logo_size()),
                    );
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(10.0);

                    ui.label("Host");
                    ui.add_sized(
                        [180.0, 24.0],
                        egui::TextEdit::singleline(&mut self.form.host)
                            .hint_text("ftp.exemplo.com"),
                    );
                    ui.label("Porta");
                    ui.add_sized(
                        [52.0, 24.0],
                        egui::TextEdit::singleline(&mut self.form.port),
                    );
                    ui.label("Usuário");
                    ui.add_sized(
                        [120.0, 24.0],
                        egui::TextEdit::singleline(&mut self.form.username),
                    );
                    ui.label("Senha");
                    ui.add_sized(
                        [120.0, 24.0],
                        egui::TextEdit::singleline(&mut self.form.password).password(true),
                    );

                    egui::ComboBox::from_id_salt("protocol")
                        .selected_text(match self.form.protocol {
                            Protocol::Ftp => "FTP",
                            Protocol::FtpsExplicit => "FTPS (explícito)",
                            Protocol::FtpsImplicit => "FTPS (implícito)",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.form.protocol, Protocol::Ftp, "FTP");
                            ui.selectable_value(
                                &mut self.form.protocol,
                                Protocol::FtpsExplicit,
                                "FTPS (explícito)",
                            );
                            ui.selectable_value(
                                &mut self.form.protocol,
                                Protocol::FtpsImplicit,
                                "FTPS (implícito)",
                            );
                        });

                    if ui.button("Conectar").clicked() {
                        self.connect();
                    }
                    if ui.button("Sites").clicked() {
                        self.show_sites = true;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if self.theme.dark { "Claro" } else { "Escuro" };
                        if ui.button(label).clicked() {
                            self.theme = if self.theme.dark {
                                Theme::light()
                            } else {
                                Theme::dark()
                            };
                            apply_theme(ui.ctx(), self.theme);
                        }
                        if ui.button("Log").clicked() {
                            self.show_log = !self.show_log;
                        }
                    });
                });
            });
    }

    fn draw_status(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let active = self
            .queue
            .iter()
            .filter(|row| row.state == TransferState::Running)
            .count();
        let pending = self
            .queue
            .iter()
            .filter(|row| {
                matches!(
                    row.state,
                    TransferState::Queued | TransferState::WaitingSlot
                )
            })
            .count();
        let up: u64 = self
            .queue
            .iter()
            .filter(|row| row.direction == "upload")
            .map(|row| row.bytes_per_second)
            .sum();
        let down: u64 = self
            .queue
            .iter()
            .filter(|row| row.direction == "download")
            .map(|row| row.bytes_per_second)
            .sum();

        egui::Panel::bottom("status")
            .frame(
                egui::Frame::NONE
                    .fill(theme.bg_panel())
                    .inner_margin(egui::Margin::symmetric(12, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (dot, color) = if self.connected.is_some() {
                        ("•", theme.success())
                    } else {
                        ("•", theme.fg_muted())
                    };
                    ui.label(egui::RichText::new(dot).color(color));
                    let connection = self.connected.as_ref().map_or_else(
                        || "Desconectado".to_owned(),
                        |info| {
                            format!(
                                "{} — {}:{}{}",
                                info.site_name,
                                info.host,
                                info.port,
                                if info.tls { " · TLS" } else { "" }
                            )
                        },
                    );
                    ui.label(connection);
                    ui.separator();
                    ui.label(format!("{active} ativas · {pending} na fila"));
                    ui.separator();
                    ui.label(format!(
                        "↑ {}/s · ↓ {}/s",
                        filersk_domain::entry::format_size(up),
                        filersk_domain::entry::format_size(down)
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(&self.status).color(theme.fg_muted()));
                    });
                });
            });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "painel de fila com tabela e ações em um único fluxo de UI"
    )]
    fn draw_queue(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        egui::Panel::bottom("queue")
            .resizable(true)
            .default_size(200.0)
            .min_size(120.0)
            .frame(
                egui::Frame::NONE
                    .fill(theme.bg_panel())
                    .inner_margin(egui::Margin::symmetric(12, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Fila").strong());
                    if ui
                        .button(if self.queue_running {
                            "Pausar"
                        } else {
                            "Retomar"
                        })
                        .clicked()
                    {
                        self.queue_running = !self.queue_running;
                        self.handle
                            .send(Command::SetQueueRunning(self.queue_running));
                    }
                    if ui.button("Limpar concluídos").clicked() {
                        self.handle.send(Command::ClearFinished);
                    }
                    ui.label(
                        egui::RichText::new(format!("{}/{} conexões", self.max_concurrent, 10))
                            .color(theme.fg_muted()),
                    );
                });

                if self.queue.is_empty() {
                    ui.label(egui::RichText::new("Nenhuma transferência.").color(theme.fg_muted()));
                    return;
                }

                let mut actions: Vec<(u8, filersk_domain::ItemId)> = Vec::new();
                TableBuilder::new(ui)
                    .id_salt("queue_table")
                    .striped(true)
                    .cell_margin(egui::Margin::symmetric(6, 2))
                    .column(Column::initial(240.0).at_least(140.0).clip(true))
                    .column(Column::initial(70.0))
                    .column(Column::remainder().at_least(160.0))
                    .column(Column::initial(150.0))
                    .header(22.0, |mut header| {
                        header.col(|ui| {
                            ui.strong("Arquivo");
                        });
                        header.col(|ui| {
                            ui.strong("Ação");
                        });
                        header.col(|ui| {
                            ui.strong("Progresso");
                        });
                        header.col(|ui| {
                            ui.strong("Estado");
                        });
                    })
                    .body(|body| {
                        body.rows(Theme::ROW_HEIGHT, self.queue.len(), |mut row| {
                            let index = row.index();
                            let Some(item) = self.queue.get(index) else {
                                return;
                            };
                            row.col(|ui| {
                                ui.label(item.name.as_str());
                            });
                            row.col(|ui| {
                                ui.label(item.direction);
                            });
                            row.col(|ui| {
                                let progress = item.progress().unwrap_or(0.0);
                                ui.add(
                                    egui::ProgressBar::new(progress)
                                        .desired_width(ui.available_width() - 4.0)
                                        .text(match item.progress() {
                                            Some(value) => format!("{:.0}%", value * 100.0),
                                            None => "—".to_owned(),
                                        }),
                                );
                            });
                            row.col(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(state_label(item.state));
                                    if item.state == TransferState::Running {
                                        if ui.small_button("Pausar").clicked() {
                                            actions.push((0, item.id));
                                        }
                                        if ui.small_button("Cancelar").clicked() {
                                            actions.push((1, item.id));
                                        }
                                    } else if matches!(
                                        item.state,
                                        TransferState::Paused | TransferState::Failed
                                    ) && ui.small_button("Retomar").clicked()
                                    {
                                        actions.push((2, item.id));
                                    }
                                    if item.state.is_terminal()
                                        && ui.small_button("Remover").clicked()
                                    {
                                        actions.push((3, item.id));
                                    }
                                });
                            });
                        });
                    });

                for (action, id) in actions {
                    match action {
                        0 => self.handle.send(Command::Pause(id)),
                        1 => self.handle.send(Command::Cancel(id)),
                        2 => self.handle.send(Command::Resume(id)),
                        _ => self.handle.send(Command::RemoveItem(id)),
                    }
                }
            });
    }

    fn draw_log(&mut self, ui: &mut egui::Ui) {
        if !self.show_log {
            return;
        }
        let theme = self.theme;
        let mut open = true;
        egui::Window::new("Log")
            .open(&mut open)
            .default_size([640.0, 320.0])
            .show(ui.ctx(), |ui| {
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.logs {
                            let color = match line.level {
                                LogLevel::Info => theme.fg_primary(),
                                LogLevel::Warn => theme.warning(),
                                LogLevel::Error => theme.error(),
                            };
                            ui.label(
                                egui::RichText::new(&line.message)
                                    .color(color)
                                    .monospace()
                                    .size(12.0),
                            );
                        }
                    });
            });
        self.show_log = open;
    }

    fn draw_sites(&mut self, ui: &mut egui::Ui) {
        if !self.show_sites {
            return;
        }
        let theme = self.theme;
        let mut open = true;
        let mut connect: Option<Site> = None;
        let mut delete: Option<filersk_domain::SiteId> = None;

        egui::Window::new("Sites salvos")
            .open(&mut open)
            .default_size([420.0, 320.0])
            .show(ui.ctx(), |ui| {
                if self.sites.is_empty() {
                    ui.label(egui::RichText::new("Nenhum site salvo.").color(theme.fg_muted()));
                }
                for site in &self.sites {
                    ui.horizontal(|ui| {
                        ui.label(format!("{} ({})", site.name, site.host));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Excluir").clicked() {
                                delete = Some(site.id);
                            }
                            if ui.small_button("Conectar").clicked() {
                                connect = Some(site.clone());
                            }
                        });
                    });
                    ui.separator();
                }
            });

        if let Some(site) = connect {
            self.form.host.clone_from(&site.host);
            self.form.port = site.port.to_string();
            self.form.username = site
                .username
                .clone()
                .unwrap_or_else(|| "anonymous".to_owned());
            self.form.protocol = site.protocol;
            self.form.site_name.clone_from(&site.name);
            let password = filersk_app::core_password(site.id).unwrap_or_default();
            self.handle.send(Command::Connect {
                site,
                password,
                remote_dir: None,
            });
            self.show_sites = false;
        }
        if let Some(id) = delete {
            self.handle.send(Command::DeleteSite(id));
        }
        self.show_sites = open;
    }

    fn draw_panes(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(theme.bg_app())
                    .inner_margin(egui::Margin::same(8)),
            )
            .show(ui, |ui| {
                let width = (ui.available_width() - Theme::GAP) / 2.0;
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, ui.available_height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| self.draw_local_pane(ui),
                    );
                    ui.add_space(Theme::GAP);
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, ui.available_height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| self.draw_remote_pane(ui),
                    );
                });
            });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "painel local: barra de caminho, tabela e ações de seleção"
    )]
    fn draw_local_pane(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        egui::Frame::NONE
            .fill(theme.bg_panel())
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("LOCAL")
                            .size(11.0)
                            .color(theme.fg_muted()),
                    );
                    if ui.small_button("↑").clicked() {
                        self.go_up_local();
                    }
                    if ui.small_button("⟳").clicked() {
                        self.reload_local();
                    }
                    if ui
                        .small_button("Pasta…")
                        .on_hover_text("Escolher pasta local")
                        .clicked()
                    {
                        if let Some(folder) = rfd::FileDialog::new()
                            .set_directory(&self.local.path)
                            .pick_folder()
                        {
                            self.local.path = folder;
                            self.reload_local();
                        }
                    }
                    let mut path_text = self.local.path.to_string_lossy().into_owned();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut path_text)
                                .desired_width(ui.available_width() - 8.0),
                        )
                        .lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        self.local.path = PathBuf::from(path_text);
                        self.reload_local();
                    }
                });
                ui.add_space(4.0);

                let mut open_dir: Option<PathBuf> = None;
                let mut clicked: Option<(usize, bool)> = None;
                let entries = &self.local.entries;
                let selection = &mut self.local.selection;
                let mut selection_local = selection.clone();

                TableBuilder::new(ui)
                    .id_salt("local_table")
                    .striped(true)
                    .cell_margin(egui::Margin::symmetric(6, 1))
                    .column(Column::initial(260.0).at_least(120.0).clip(true))
                    .column(Column::initial(80.0))
                    .column(Column::remainder().at_least(110.0))
                    .header(22.0, |mut header| {
                        header.col(|ui| {
                            ui.strong("Nome");
                        });
                        header.col(|ui| {
                            ui.strong("Tamanho");
                        });
                        header.col(|ui| {
                            ui.strong("Modificado");
                        });
                    })
                    .body(|body| {
                        body.rows(Theme::ROW_HEIGHT, entries.len(), |mut row| {
                            let index = row.index();
                            let Some(entry) = entries.get(index) else {
                                return;
                            };
                            let is_selected = selection_local.contains(&index);
                            row.col(|ui| {
                                let label = if entry.is_dir {
                                    format!("▸ {}", entry.name)
                                } else {
                                    format!("  {}", entry.name)
                                };
                                let response =
                                    ui.selectable_label(is_selected, egui::RichText::new(label));
                                if response.clicked() {
                                    clicked = Some((index, false));
                                }
                                if response.double_clicked() {
                                    clicked = Some((index, true));
                                }
                            });
                            row.col(|ui| {
                                ui.label(entry.size_text.as_ref());
                            });
                            row.col(|ui| {
                                ui.label(entry.date_text.as_ref());
                            });
                        });
                    });

                if let Some((index, double)) = clicked {
                    let modifiers = ui.input(|input| input.modifiers);
                    if modifiers.ctrl || modifiers.command {
                        if !selection_local.remove(&index) {
                            selection_local.insert(index);
                        }
                    } else if modifiers.shift {
                        selection_local.insert(index);
                    } else {
                        selection_local.clear();
                        selection_local.insert(index);
                    }
                    if double {
                        if let Some(entry) = entries.get(index) {
                            if entry.is_dir {
                                open_dir = Some(entry.path.clone());
                            }
                        }
                    }
                }

                *selection = selection_local;
                if let Some(path) = open_dir {
                    self.local.path = path;
                    self.reload_local();
                }
            });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "painel remoto: barra de caminho, tabela e ações de transferência"
    )]
    fn draw_remote_pane(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        egui::Frame::NONE
            .fill(theme.bg_panel())
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("REMOTO")
                            .size(11.0)
                            .color(theme.fg_muted()),
                    );
                    if ui.small_button("↑").clicked() {
                        self.go_up_remote();
                    }
                    if ui.small_button("⟳").clicked() {
                        let path = self.remote.path.clone();
                        self.handle.send(Command::ListDir(path));
                    }
                    ui.label(egui::RichText::new(self.remote.path.as_str()).monospace());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Enviar ↑").clicked() {
                            self.upload_selection();
                        }
                        if ui.button("Baixar ↓").clicked() {
                            self.transfer_selection();
                        }
                    });
                });
                ui.add_space(4.0);

                let mut clicked: Option<(usize, bool)> = None;
                let mut open_dir: Option<RemotePath> = None;
                let entries = &self.remote.entries;
                let mut selection_local = self.remote.selection.clone();

                TableBuilder::new(ui)
                    .id_salt("remote_table")
                    .striped(true)
                    .cell_margin(egui::Margin::symmetric(6, 1))
                    .column(Column::initial(260.0).at_least(120.0).clip(true))
                    .column(Column::initial(80.0))
                    .column(Column::remainder().at_least(110.0))
                    .header(22.0, |mut header| {
                        header.col(|ui| {
                            ui.strong("Nome");
                        });
                        header.col(|ui| {
                            ui.strong("Tamanho");
                        });
                        header.col(|ui| {
                            ui.strong("Modificado");
                        });
                    })
                    .body(|body| {
                        body.rows(Theme::ROW_HEIGHT, entries.len(), |mut row| {
                            let index = row.index();
                            let Some(entry) = entries.get(index) else {
                                return;
                            };
                            let is_selected = selection_local.contains(&index);
                            row.col(|ui| {
                                let label = if entry.is_dir() {
                                    format!("▸ {}", entry.name)
                                } else {
                                    format!("  {}", entry.name)
                                };
                                let response =
                                    ui.selectable_label(is_selected, egui::RichText::new(label));
                                if response.clicked() {
                                    clicked = Some((index, false));
                                }
                                if response.double_clicked() {
                                    clicked = Some((index, true));
                                }
                            });
                            row.col(|ui| {
                                ui.label(entry.size_text.as_ref());
                            });
                            row.col(|ui| {
                                ui.label(entry.date_text.as_ref());
                            });
                        });
                    });

                if let Some((index, double)) = clicked {
                    let modifiers = ui.input(|input| input.modifiers);
                    if modifiers.ctrl || modifiers.command {
                        if !selection_local.remove(&index) {
                            selection_local.insert(index);
                        }
                    } else if modifiers.shift {
                        selection_local.insert(index);
                    } else {
                        selection_local.clear();
                        selection_local.insert(index);
                    }
                    if double {
                        if let Some(entry) = entries.get(index) {
                            if entry.is_dir() {
                                open_dir = Some(entry.path.clone());
                            } else {
                                self.remote.selection.clone_from(&selection_local);
                                self.transfer_selection();
                            }
                        }
                    }
                }

                self.remote.selection = selection_local;
                if let Some(path) = open_dir {
                    self.handle.send(Command::ListDir(path));
                }
            });
    }
}

impl eframe::App for FileRskApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.drain_events();

        if ui.ctx().input(|input| input.key_pressed(egui::Key::F5)) {
            if let Some(info) = &self.connected {
                let _ = info;
                let path = self.remote.path.clone();
                self.handle.send(Command::ListDir(path));
            }
        }

        if ui.ctx().input(|input| input.key_pressed(egui::Key::Enter)) {
            if self.remote.selection.is_empty() {
                self.open_local_selected();
            } else {
                self.open_remote_selected();
            }
        }

        self.draw_top(ui);
        self.draw_status(ui);
        self.draw_queue(ui);
        self.draw_panes(ui);
        self.draw_log(ui);
        self.draw_sites(ui);

        if let Some(error) = self.error.clone() {
            let mut open = true;
            egui::Window::new("Erro")
                .collapsible(false)
                .open(&mut open)
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(error).color(self.theme.error()));
                    if ui.button("Fechar").clicked() {
                        self.error = None;
                    }
                });
            if !open {
                self.error = None;
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.handle.shutdown();
    }
}

/// Aplica o tema nos dois slots (claro e escuro) e força o ativo.
///
/// `Context::set_visuals` só afeta o tema ativo no momento; como o padrão é seguir o sistema,
/// é preciso escrever nos dois e fixar a preferência.
fn apply_theme(ctx: &egui::Context, theme: Theme) {
    let visuals = theme.visuals();
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals);
    ctx.set_theme(if theme.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ctx.all_styles_mut(|style| style.spacing = theme.spacing());
}

fn state_label(state: TransferState) -> &'static str {
    match state {
        TransferState::Queued => "Na fila",
        TransferState::WaitingSlot => "Aguardando",
        TransferState::Checking => "Verificando",
        TransferState::AwaitingDecision => "Decisão",
        TransferState::Running => "Transferindo",
        TransferState::Pausing => "Pausando",
        TransferState::Paused => "Pausado",
        TransferState::RetryWait => "Retentando",
        TransferState::Cancelling => "Cancelando",
        TransferState::Completed => "Concluído",
        TransferState::Failed => "Falhou",
        TransferState::Cancelled => "Cancelado",
        TransferState::Skipped => "Pulado",
    }
}

fn read_local(path: &Path) -> Vec<LocalEntry> {
    let Ok(reader) = std::fs::read_dir(path) else {
        return Vec::new();
    };

    let mut entries: Vec<LocalEntry> = reader
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = metadata.is_dir();
            let size = metadata.len();
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX));
            Some(LocalEntry {
                name: Arc::from(name.as_str()),
                path: entry.path(),
                is_dir,
                size_text: Arc::from(if is_dir {
                    String::new()
                } else {
                    filersk_domain::entry::format_size(size)
                }),
                date_text: Arc::from(filersk_domain::entry::format_timestamp(modified)),
            })
        })
        .collect();

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| natord::compare_ignore_case(&a.name, &b.name))
    });
    entries
}
