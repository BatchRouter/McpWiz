mod config;

use std::{
    env,
    io::Cursor,
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

use eframe::egui::{self, Context, Ui};
use wiz_ui::{
    Button, Header, Icon, Product, fonts, metrics,
    settings::{SettingsPage, SettingsState, settings_card, settings_view},
};

use crate::{
    adapters::catalog,
    runtime::{Backend, Backends, Executables},
};
use config::{Configs, Draft};

const PRODUCT: Product = Product::McpWiz;
const CLIENT_GUIDE: &str = "https://batchrouter.github.io/DocWiz/mcpwiz/";
const STARTWIZ: &str = "https://batchrouter.github.io/StartWiz/#terminal";

pub(crate) fn run(root: Option<PathBuf>) -> Result<(), String> {
    let exe = env::current_exe().map_err(|error| format!("Find the McpWiz executable: {error}"))?;
    let mut app = Desktop::new(exe, root);
    eframe::run_native(
        "McpWiz",
        eframe::NativeOptions {
            viewport: wiz_ui::frameless(egui::ViewportBuilder::default())
                .with_icon(window_icon()?)
                .with_app_id("io.github.batchrouter.mcpwiz")
                .with_inner_size([1050.0, 775.0])
                .with_min_inner_size([550.0, 460.0]),
            ..Default::default()
        },
        Box::new(move |creation| {
            wiz_ui::configure_product(&creation.egui_ctx, PRODUCT);
            app.refresh(&creation.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| error.to_string())
}

fn window_icon() -> Result<egui::IconData, String> {
    let png = include_bytes!("../assets/mcpwiz-64.png");
    let mut decoder = png::Decoder::new(Cursor::new(png));
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().map_err(|error| error.to_string())?;
    let mut rgba = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("McpWiz icon is too large.")?
    ];
    let frame = reader
        .next_frame(&mut rgba)
        .map_err(|error| error.to_string())?;
    rgba.truncate(frame.buffer_size());
    Ok(egui::IconData {
        rgba,
        width: frame.width,
        height: frame.height,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Setup,
    Backends,
    Guides,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Client {
    Codex,
    Claude,
}

struct Desktop {
    command: PathBuf,
    draft: Draft,
    view: View,
    client: Client,
    executables: Executables,
    status_check: Option<Receiver<Result<Executables, String>>>,
    status_error: Option<String>,
    setup_check: Option<(Draft, Receiver<Result<Configs, String>>)>,
    setup_result: Option<Result<Configs, String>>,
    copied: bool,
    query: String,
    settings: Option<SettingsState>,
    settings_error: Option<String>,
}

impl Desktop {
    fn new(command: PathBuf, root: Option<PathBuf>) -> Self {
        let mut draft = Draft::new();
        let mut setup_result = None;
        if let Some(root) = root {
            match root.into_os_string().into_string() {
                Ok(root) => draft.root = root,
                Err(_) => {
                    setup_result =
                        Some(Err("Choose a workspace folder with a Unicode path.".into()))
                }
            }
        }
        Self {
            command,
            draft,
            view: View::Setup,
            client: Client::Codex,
            executables: Executables::default(),
            status_check: None,
            status_error: None,
            setup_check: None,
            setup_result,
            copied: false,
            query: String::new(),
            settings: None,
            settings_error: None,
        }
    }

    fn refresh(&mut self, context: &Context) {
        self.status_error = None;
        match background(context, || Executables::discover(Backends::default())) {
            Ok(receiver) => self.status_check = Some(receiver),
            Err(error) => self.status_error = Some(error),
        }
    }

    fn generate(&mut self, context: &Context) {
        self.copied = false;
        self.setup_result = None;
        let draft = self.draft.clone();
        let command = self.command.clone();
        match background(context, move || draft.check(&command)) {
            Ok(receiver) => self.setup_check = Some((self.draft.clone(), receiver)),
            Err(error) => self.setup_result = Some(Err(error)),
        }
    }

    fn receive_checks(&mut self) {
        if let Some(receiver) = &self.status_check
            && let Some(result) = receive(receiver)
        {
            self.status_check = None;
            match result {
                Ok(executables) => self.executables = executables,
                Err(error) => self.status_error = Some(error),
            }
        }
        if let Some((draft, receiver)) = &self.setup_check
            && let Some(result) = receive(receiver)
        {
            if draft == &self.draft {
                self.setup_result = Some(result);
            }
            self.setup_check = None;
        }
    }

    fn setup(&mut self, ui: &mut Ui) {
        title(ui, "Connect a local MCP client");
        muted(
            ui,
            "Choose a workspace and copy launch settings for your client.",
        );
        ui.add_space(metrics::SECTION_GAP);
        if ui.available_width() >= 820.0 {
            ui.columns(2, |columns| {
                self.workspace(&mut columns[0]);
                self.client_config(&mut columns[1]);
            });
        } else {
            self.workspace(ui);
            ui.add_space(metrics::SECTION_GAP);
            self.client_config(ui);
        }
    }

    fn workspace(&mut self, ui: &mut Ui) {
        let previous = self.draft.clone();
        settings_card(ui, "Workspace", None, |ui| {
            let label = ui.label("Root folder");
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 115.0).max(0.0);
                ui.add(
                    wiz_ui::text_edit(ui, &mut self.draft.root)
                        .hint_text("Choose an existing folder")
                        .desired_width(width),
                )
                .labelled_by(label.id);
                if ui.add(Button::secondary(Icon::Folder, "Browse")).clicked() {
                    let mut dialog = rfd::FileDialog::new().set_title("Choose the MCP workspace");
                    if !self.draft.root.is_empty() {
                        dialog = dialog.set_directory(&self.draft.root);
                    }
                    if let Some(root) = dialog.pick_folder() {
                        match root.into_os_string().into_string() {
                            Ok(root) => self.draft.root = root,
                            Err(_) => {
                                self.setup_result = Some(Err(
                                    "Choose a workspace folder with a Unicode path.".into(),
                                ))
                            }
                        }
                    }
                }
            });
            muted(ui, "File tools use paths relative to this folder.");
        });
        ui.add_space(metrics::CARD_PADDING);
        settings_card(ui, "Permissions", None, |ui| {
            wiz_ui::checkbox(ui, &mut self.draft.allow_write, "Allow writing new files");
            muted(
                ui,
                "Enable copies, archive creation and extraction to new destinations, and temporary I/O benchmarks.",
            );
            ui.add_space(metrics::GAP);
            wiz_ui::checkbox(
                ui,
                &mut self.draft.allow_process_list,
                "Share process activity",
            );
            muted(
                ui,
                "TaskWiz can show process names and resource use across this computer.",
            );
            if cfg!(windows) {
                ui.add_space(metrics::GAP);
                wiz_ui::checkbox(
                    ui,
                    &mut self.draft.allow_desktop,
                    "Allow Windows app launches",
                );
                muted(
                    ui,
                    "FileWiz, KeyWiz and ShellWiz run under your account outside the MCP workspace controls.",
                );
            }
            ui.add_space(metrics::GAP);
            let label = ui.label("Approved HTTP GET URLs");
            ui.add(
                egui::TextEdit::multiline(&mut self.draft.urls)
                    .hint_text("One exact URL per line")
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(label.id);
            muted(
                ui,
                "Leave blank to disable HTTP. Use trusted URLs without credentials.",
            );
        });
        if previous != self.draft {
            self.setup_result = None;
            self.copied = false;
        }
    }

    fn client_config(&mut self, ui: &mut Ui) {
        settings_card(ui, "Client configuration", None, |ui| {
            ui.horizontal(|ui| {
                let previous = self.client;
                wiz_ui::radio_value(ui, &mut self.client, Client::Codex, "Codex");
                wiz_ui::radio_value(ui, &mut self.client, Client::Claude, "Claude Desktop");
                if previous != self.client {
                    self.copied = false;
                }
            });
            let hint = match self.client {
                Client::Codex => "Merge the entry into ~/.codex/config.toml, then restart Codex.",
                Client::Claude => {
                    "Merge the entry under mcpServers in claude_desktop_config.json, then restart Claude Desktop."
                }
            };
            ui.label(hint);
            ui.hyperlink_to("Client setup guide", CLIENT_GUIDE);
            ui.add_space(metrics::GAP);
            if wiz_ui::checkbox(
                ui,
                &mut self.draft.pin_backends,
                "Use absolute backend paths",
            )
            .changed()
            {
                self.setup_result = None;
                self.copied = false;
            }
            muted(
                ui,
                "Use the detected executable paths when the client and this app have different PATH entries.",
            );
            ui.add_space(metrics::GAP);
            let busy = self.setup_check.is_some();
            if ui
                .add_enabled(
                    !busy && !self.draft.root.trim().is_empty(),
                    Button::primary(Icon::Code, "Generate config"),
                )
                .clicked()
            {
                self.generate(ui.ctx());
            }
            if busy {
                wiz_ui::activity_bar(ui);
                muted(ui, "Checking the workspace and installed tools…");
            }
            match &self.setup_result {
                Some(Ok(configs)) => {
                    ui.add_space(metrics::GAP);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(fonts::weight(ui.ctx(), "Workspace verified", fonts::LABEL));
                        muted(ui, &configs.root);
                    });
                    let mut snippet = match self.client {
                        Client::Codex => configs.toml.as_str(),
                        Client::Claude => configs.json.as_str(),
                    };
                    egui::ScrollArea::both()
                        .id_salt("mcpwiz-config")
                        .max_height(190.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut snippet)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                    if ui
                        .add(Button::secondary(Icon::Copy, "Copy configuration"))
                        .clicked()
                    {
                        ui.ctx().copy_text(snippet.to_owned());
                        self.copied = true;
                    }
                    if self.copied {
                        muted(ui, "Configuration copied.");
                    }
                    ui.collapsing(
                        format!("{} tools advertised by the server", configs.tools.len()),
                        |ui| {
                            for tool in &configs.tools {
                                ui.monospace(tool);
                            }
                        },
                    );
                }
                Some(Err(error)) => error_text(ui, error),
                None => {}
            }
        });
    }

    fn backends(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            title(ui, "Local Wiz backends");
            if ui
                .add_enabled(
                    self.status_check.is_none(),
                    Button::secondary(Icon::Refresh, "Refresh"),
                )
                .clicked()
            {
                self.refresh(ui.ctx());
            }
        });
        if self.status_check.is_some() {
            wiz_ui::activity_bar(ui);
            muted(ui, "Looking for Wiz executables on PATH…");
        } else if let Some(error) = &self.status_error {
            error_text(ui, error);
        } else {
            let found = Backend::ALL
                .iter()
                .filter(|&&backend| self.executables.get(backend).is_some())
                .count();
            muted(
                ui,
                &format!(
                    "{found} of {} executable paths found on this app’s PATH.",
                    Backend::ALL.len()
                ),
            );
        }
        ui.hyperlink_to("Install Wiz commands", STARTWIZ);
        ui.add_space(metrics::SECTION_GAP);
        for &backend in Backend::ALL {
            let executable = self.executables.get(backend);
            ui.push_id(backend.id(), |ui| {
                settings_card(ui, backend.name(), None, |ui| {
                    if let Some(path) = executable {
                        ui.label(fonts::weight(ui.ctx(), "Found", fonts::LABEL));
                        ui.monospace(path.display().to_string());
                    } else {
                        let label = if self.status_check.is_some() {
                            "Checking…"
                        } else {
                            "Missing from PATH"
                        };
                        ui.label(fonts::weight(ui.ctx(), label, fonts::LABEL));
                        muted(ui, &format!("Commands: {}", backend.aliases().join(", ")));
                    }
                    ui.hyperlink_to(
                        "Guide",
                        format!("https://batchrouter.github.io/DocWiz/{}/", backend.id()),
                    );
                });
            });
            ui.add_space(metrics::GAP);
        }
    }

    fn guides(&mut self, ui: &mut Ui) {
        title(ui, "Wiz guides");
        ui.add(
            wiz_ui::text_edit(ui, &mut self.query)
                .hint_text("Find a product or tool")
                .desired_width(360.0),
        );
        ui.add_space(metrics::CARD_PADDING);
        let query = self.query.trim().to_ascii_lowercase();
        let mut projects: Vec<_> = catalog(&self.executables)
            .filter(|project| {
                project.name.to_ascii_lowercase().contains(&query)
                    || project.summary.to_ascii_lowercase().contains(&query)
            })
            .collect();
        projects.sort_by_key(|project| project.name);
        if projects.is_empty() {
            muted(ui, "No guides match your search.");
        }
        for project in projects {
            settings_card(ui, project.name, None, |ui| {
                ui.label(project.summary);
                ui.horizontal(|ui| {
                    ui.hyperlink_to("Open guide", project.guide);
                    ui.hyperlink_to("Website", project.website);
                });
            });
            ui.add_space(metrics::GAP);
        }
    }

    fn settings(&mut self, root_ui: &mut Ui) {
        let Some(state) = &mut self.settings else {
            return;
        };
        let context = root_ui.ctx().clone();
        let mut open = true;
        let mut close = false;
        let typeahead = [SettingsPage {
            id: "appearance",
            title: "Appearance",
            keywords: &["palette", "colors", "theme"],
        }];
        egui::Window::new("Settings")
            .open(&mut open)
            .default_size([535.0, 270.0])
            .show(&context, |ui| {
                settings_view(ui, state, &typeahead, |ui, _| {
                    settings_card(ui, "Wiz palette", None, |ui| {
                        let current = wiz_ui::theme::selected(ui.ctx());
                        let mut selected = current;
                        egui::ComboBox::from_id_salt("mcpwiz-palette")
                            .selected_text(current.map_or("Product default", Product::name))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut selected, None, "Product default");
                                for product in Product::ALL {
                                    ui.selectable_value(
                                        &mut selected,
                                        Some(product),
                                        product.name(),
                                    );
                                }
                            });
                        if selected != current {
                            match wiz_ui::theme::write(selected) {
                                Ok(()) => {
                                    wiz_ui::theme::apply(ui.ctx(), PRODUCT, selected);
                                    self.settings_error = None;
                                }
                                Err(error) => {
                                    self.settings_error =
                                        Some(format!("Could not save your palette: {error}"))
                                }
                            }
                        }
                        muted(ui, "This palette is shared by Wiz desktop apps.");
                        if let Some(error) = &self.settings_error {
                            error_text(ui, error);
                        }
                    });
                    close = ui.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    });
                });
            });
        if !open || close {
            self.settings = None;
        }
    }
}

impl eframe::App for Desktop {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.receive_checks();
        if ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma)) {
            self.settings.get_or_insert_with(SettingsState::default);
        }

        ui.add_enabled_ui(self.settings.is_none(), |ui| {
            Header::new(PRODUCT).window().show_inside(ui, |header| {
                header.leading(|ui| {
                    for (view, icon, label) in [
                        (View::Setup, Icon::Link, "Setup"),
                        (View::Backends, Icon::Application, "Backends"),
                        (View::Guides, Icon::Document, "Guides"),
                    ] {
                        if ui
                            .add(Button::tab(self.view == view, icon, label))
                            .clicked()
                        {
                            self.view = view;
                        }
                    }
                });
                header.trailing(|ui| {
                    if ui.add(Button::icon(Icon::Settings, "Settings")).clicked() {
                        self.settings = Some(SettingsState::default());
                    }
                });
            });
            egui::CentralPanel::default().show_inside(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(self.view as u8)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::same(18))
                            .show(ui, |ui| match self.view {
                                View::Setup => self.setup(ui),
                                View::Backends => self.backends(ui),
                                View::Guides => self.guides(ui),
                            });
                    });
            });
        });
        self.settings(ui);
    }
}

fn background<T: Send + 'static>(
    ctx: &Context,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<Receiver<Result<T, String>>, String> {
    let context = ctx.clone();
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("mcpwiz-setup-check".into())
        .spawn(move || {
            let _ = sender.send(work());
            context.request_repaint();
        })
        .map_err(|error| format!("Could not start the local check: {error}"))?;
    Ok(receiver)
}

fn receive<T>(receiver: &Receiver<Result<T, String>>) -> Option<Result<T, String>> {
    match receiver.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Disconnected) => Some(Err("The local check stopped. Try again.".into())),
        Err(TryRecvError::Empty) => None,
    }
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(fonts::weight(ui.ctx(), text, fonts::HEADING).size(28.0));
}

fn muted(ui: &mut Ui, text: &str) {
    ui.colored_label(wiz_ui::palette(ui.ctx()).muted, text);
}

fn error_text(ui: &mut Ui, text: &str) {
    ui.colored_label(ui.visuals().error_fg_color, text);
}

#[cfg(test)]
mod tests {
    #[test]
    fn window_icon_is_rgba() {
        let icon = super::window_icon().unwrap();
        assert_eq!((icon.width, icon.height), (64, 64));
        assert_eq!(icon.rgba.len(), 64 * 64 * 4);
    }
}
