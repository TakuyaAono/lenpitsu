//! The settings window: Connecting AI, AI for proofreading, the log of AI operations, the UI language, fonts,
//! and Lenpitsu updates.
//!
//! Changes take effect at once (there is no "OK"). Settings per document are in [`super::doc_settings`].

use std::path::PathBuf;
use std::time::{Duration, Instant};

use pw_i18n::t;
use pw_ui::dialog::{Dialog, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, NoticeKind};

use super::App;
use super::training::Guide;
use crate::clients::Training;
use crate::settings::Settings;

/// The list on the left of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Connect,
    /// The AI for proofreading.
    Proofread,
    Log,
    Language,
    /// Added fonts.
    Font,
    /// Lenpitsu updates.
    Update,
}

const TABS: [Tab; 6] = [Tab::Connect, Tab::Proofread, Tab::Log, Tab::Language, Tab::Font, Tab::Update];
/// Whether it can check for a new version (on an OS that has no way to go online yet, the item is not shown).
pub(super) const HAS_UPDATES: bool = cfg!(windows);

/// The open window.
pub(super) struct State {
    tab: Tab,
    /// "Set up another app by hand" is open.
    manual: bool,
    languages: Option<Languages>,
    /// Failure in the display language section.
    error: Option<String>,
}

/// What the display language section shows (it reads language files, so it is not built every frame).
struct Languages {
    read_at: Instant,
    /// The language chosen in the settings. `None` follows Windows.
    chosen: Option<String>,
    /// Name of the language used when following Windows.
    system: String,
    items: Vec<pw_i18n::Language>,
    problems: Vec<String>,
}

impl Languages {
    fn read(settings: Option<&std::path::Path>) -> Self {
        let catalog = crate::lang::catalog();
        let items = catalog.languages();
        let system = pw_i18n::system_language().unwrap_or_else(|| "en".into());
        let system = catalog.localizer(&system).tag().to_string();
        let mut problems: Vec<String> = catalog
            .syntax_errors()
            .into_iter()
            .filter_map(|(_, src, count)| match src {
                pw_i18n::Source::User(p) => {
                    Some(t!("language-file-syntax", path = p.display().to_string(), count = count))
                }
                pw_i18n::Source::Embedded => None,
            })
            .collect();
        problems.extend(catalog.problems.iter().map(|p| t!("language-file-unreadable", problem = p.as_str())));
        Self {
            read_at: Instant::now(),
            chosen: settings.map(Settings::load_from).unwrap_or_default().language,
            system: items.iter().find(|l| l.tag == system).map_or(system, |l| l.name.clone()),
            items,
            problems,
        }
    }
}

impl App {
    /// Opens the settings window.
    pub fn open_settings(&mut self, tab: Tab) {
        // Read the state of the AI apps again every time it opens
        self.clients.reload();
        self.settings = Some(State { tab, manual: false, languages: None, error: None });
    }

    /// Sets the location of the settings file (the application passes the usual location at startup; without
    /// it, settings are neither read nor kept). The remembered panel widths are read here too.
    pub fn set_settings_path(&mut self, path: Option<PathBuf>) {
        let s = path.as_deref().map(Settings::load_from).unwrap_or_default();
        self.panels = s.panels;
        self.font_classes = s.font_classes;
        self.page_prefs = s.pages;
        self.print_prefs = s.print;
        self.proof.prefs = s.proofread;
        self.updates.prefs = s.updates;
        self.embed_prefs = s.embed;
        self.fonts_offered = s.fonts_offered;
        self.settings_path = path;
    }

    /// Replaces the list of AI apps (for tests and screenshots; does not touch real settings). Call after
    /// opening the window.
    pub fn set_clients(&mut self, clients: crate::clients::Panel) {
        self.clients = clients;
    }

    /// Changes one setting and keeps it (the others stay as they are in the file).
    pub(super) fn update_settings(&self, change: impl FnOnce(&mut Settings)) -> std::io::Result<()> {
        let path = self.settings_path.as_deref().ok_or_else(|| std::io::Error::other(crate::settings::NO_PLACE))?;
        let mut s = Settings::load_from(path);
        change(&mut s);
        s.save_to(path)
    }

    /// Keeps the chosen font categories.
    pub(super) fn save_font_classes(&mut self) {
        self.doc_auto_fonts = None;
        let classes = self.font_classes.clone();
        if self.settings_path.is_some()
            && let Err(e) = self.update_settings(|s| s.font_classes = classes)
        {
            self.notify(t!("font-class-save-failed", error = e.to_string()));
        }
    }

    /// Keeps the dragged panel widths.
    pub(super) fn save_panel_widths(&mut self) {
        let panels = self.panels;
        if self.settings_path.is_some()
            && let Err(e) = self.update_settings(|s| s.panels = panels)
        {
            self.notify(t!("panel-width-save-failed", error = e.to_string()));
        }
    }

    /// Keeps the paper and placement for printing.
    pub(super) fn save_print_prefs(&mut self) {
        let print = self.print_prefs.clone();
        if self.settings_path.is_some()
            && let Err(e) = self.update_settings(|s| s.print = print)
        {
            self.notify(t!("print-save-failed", error = e.to_string()));
        }
    }

    /// Keeps the way of viewing "See as pages".
    pub(super) fn save_page_prefs(&mut self) {
        let pages = self.page_prefs;
        if self.settings_path.is_some()
            && let Err(e) = self.update_settings(|s| s.pages = pages)
        {
            self.notify(t!("page-view-save-failed", error = e.to_string()));
        }
    }

    /// Changes the UI language (`None` follows the display language of Windows). It is kept in the settings
    /// and takes effect from the next frame. If it cannot be kept in the settings, returns the reason (the
    /// language still changes).
    pub fn set_language(&mut self, tag: Option<String>) -> Result<(), String> {
        let saved = self.update_settings(|s| s.language = tag.clone());
        let wanted = tag.or_else(pw_i18n::system_language).unwrap_or_else(|| "en".into());
        crate::lang::set(&wanted);
        // Match the order of the UI fonts to the language too
        if let Some(ctx) = &self.ctx {
            pw_ui::fonts::install_ui_font(ctx);
        }
        self.title_changed = true;
        saved.map_err(|e| t!("language-save-failed", error = e.to_string()))
    }

    /// The settings window.
    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        let Some(mut state) = self.settings.take() else { return };
        let (title, close) = (t!("settings-title"), t!("dialog-close"));
        let d = Dialog {
            id: egui::Id::unique("pw-settings"),
            title: &title,
            header: Header::Closable(&close),
            width: 860.0,
            body: Some(543.0),
            note: "",
            left_button: None,
            buttons: &[],
            focus_button: None,
        };
        let out = show(ctx, &d, |ui, _| {
            let names = [t!("connect-title"), t!("settings-proof"), t!("ai-log-title"), t!("language-title"), t!("settings-font"), t!("settings-update")];
            let names: Vec<&str> = names.iter().map(String::as_str).take(if HAS_UPDATES { 6 } else { 5 }).collect();
            let at = TABS.iter().position(|t| *t == state.tab).unwrap_or(0);
            let (picked, ()) = widgets::with_nav(ui, at, &names, true, |ui| match state.tab {
                Tab::Connect => widgets::padded(ui, "pw-settings-connect", |ui| {
                    if connect_tab(ui, &mut self.ai, &mut self.clients, &mut state.manual) {
                        self.guide = Some(Guide::look(Training::Claude));
                    }
                    self.guide_asked_client();
                }),
                Tab::Proofread => widgets::padded(ui, "pw-settings-proof", |ui| self.proofread_tab(ui)),
                Tab::Log => widgets::padded(ui, "pw-settings-log", |ui| self.ai.log_view(ui)),
                Tab::Language => widgets::padded(ui, "pw-settings-language", |ui| self.language_tab(ui, &mut state)),
                Tab::Font => widgets::padded(ui, "pw-settings-font", |ui| self.font_tab(ui)),
                Tab::Update => widgets::padded(ui, "pw-settings-update", |ui| self.update_tab(ui)),
            });
            if let Some(i) = picked {
                state.tab = TABS[i];
            }
        });
        if !out.cancelled {
            self.settings = Some(state);
        }
    }

    fn language_tab(&mut self, ui: &mut egui::Ui, state: &mut State) {
        // Reload now and then, so that a file put into the language folder appears in the list on coming back
        let old = state.languages.as_ref().is_none_or(|l| l.read_at.elapsed() > Duration::from_secs(2));
        if old {
            state.languages = Some(Languages::read(self.settings_path.as_deref()));
        }
        let Some(l) = &state.languages else { return };
        ui.add(egui::Label::new(theme::body(t!("language-intro"))).wrap());
        ui.add_space(8.0);
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), egui::Stroke::new(1.0, theme::RULE));
        let mut pick = None;
        let now = t!("language-system-now", name = l.system.as_str());
        let follow = if cfg!(windows) { t!("language-follow-system") } else { t!("language-follow-system-os") };
        if widgets::radio_row(ui, l.chosen.is_none(), &follow, &now).clicked() {
            pick = Some(None);
        }
        for i in &l.items {
            let note = if i.from_user { t!("language-from-user") } else { String::new() };
            let on = l.chosen.as_deref() == Some(i.tag.as_str());
            if widgets::radio_row(ui, on, &i.name, &note).clicked() {
                pick = Some(Some(i.tag.clone()));
            }
        }
        ui.add_space(20.0);
        ui.label(theme::heading(t!("language-add")));
        ui.add_space(8.0);
        ui.add(egui::Label::new(theme::note(t!("language-files-note"))).wrap());
        ui.add_space(8.0);
        let open = widgets::button(ui, ButtonKind::Normal, &t!("language-open-folder")).clicked();
        // Errors in language files placed by the user (the broken parts are skipped and the rest is used)
        if !l.problems.is_empty() {
            ui.add_space(16.0);
            widgets::notice(ui, NoticeKind::Error, &format!("{}\n{}", t!("language-file-problems"), l.problems.join("\n")));
        }
        if let Some(e) = &state.error {
            ui.add_space(16.0);
            widgets::notice(ui, NoticeKind::Error, e);
        }
        if pick.as_ref().is_some_and(|p| *p != l.chosen) {
            state.error = self.set_language(pick.flatten()).err();
            state.languages = None;
        } else if open {
            state.error = open_language_folder().err().map(|e| t!("language-folder-failed", error = e.to_string()));
        }
    }
}

/// Creates the folder for language files if missing, and opens it in Explorer.
fn open_language_folder() -> std::io::Result<()> {
    let dir = pw_i18n::Catalog::default_user_dir().ok_or_else(|| std::io::Error::other(crate::settings::NO_PLACE))?;
    std::fs::create_dir_all(&dir)?;
    crate::folder::open(&dir)
}

/// True if "the setting that keeps your input out of training" was pressed.
fn connect_tab(ui: &mut egui::Ui, ai: &mut crate::ai::Ai, clients: &mut crate::clients::Panel, manual: &mut bool) -> bool {
    // If it is not listening, no app can connect
    if let Some(pw_mcp::ListenState::Failed(e)) = ai.listen_state() {
        widgets::notice(ui, NoticeKind::Error, &t!("connect-listen-failed", error = e.as_str()));
        ui.add_space(16.0);
    }
    clients.ui(ui);
    ui.add_space(8.0);
    let training = widgets::link(ui, &t!("training-title")).clicked();
    ui.add_space(12.0);
    if widgets::disclosure(ui, *manual, &t!("connect-manual")).clicked() {
        *manual = !*manual;
    }
    if *manual {
        ui.add_space(8.0);
        manual_view(ui, ai);
    }
    training
}

/// Settings the user writes by hand for AI apps not in the list.
fn manual_view(ui: &mut egui::Ui, ai: &mut crate::ai::Ai) {
    use pw_mcp::ListenState;
    let wrap = |ui: &mut egui::Ui, text: egui::RichText| ui.add(egui::Label::new(text).wrap());
    let relay = crate::clients::relay_path()
        .or_else(|| std::env::current_exe().ok()?.parent().map(|d| d.join(pw_mcp::location::RELAY_EXE)))
        .map_or_else(|| pw_mcp::location::RELAY_EXE.into(), |p| p.display().to_string());
    let json = format!(
        "{{\n  \"mcpServers\": {{\n    \"lenpitsu\": {{\n      \"command\": {}\n    }}\n  }}\n}}",
        json_string(&relay)
    );
    wrap(ui, theme::body(t!("connect-json-intro")));
    ui.add_space(8.0);
    let r = ui.add(
        egui::TextEdit::multiline(&mut json.as_str())
            .font(egui::FontId::monospace(13.0))
            .margin(egui::Margin::symmetric(10, 8))
            .desired_rows(1)
            .desired_width(f32::INFINITY),
    );
    ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(t!("connect-json-name")));
    ui.add_space(8.0);
    if widgets::button(ui, ButtonKind::Normal, &t!("connect-copy-json")).clicked() {
        ui.ctx().copy_text(json.clone());
    }
    ui.add_space(8.0);
    wrap(ui, theme::note(t!("connect-pipe-note")));

    // HTTP (for apps that connect by URL; off by default). Not shown on systems where a safe place for the
    // token has not been settled
    if !cfg!(windows) {
        return;
    }
    ui.add_space(20.0);
    ui.label(theme::heading(t!("connect-http-heading")));
    ui.add_space(4.0);
    let mut on = ai.http_on();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::new(1.2, theme::DISABLED);
        if ui.checkbox(&mut on, t!("connect-http-enable")).changed() {
            #[cfg(windows)]
            ai.set_http(on);
        }
        ui.add_space(16.0);
        ui.add_enabled_ui(!on, |ui| {
            let l = ui.label(theme::note(t!("connect-port")));
            let field = egui::DragValue::new(&mut ai.http_port).range(1024..=65535);
            ui.add_sized([72.0, theme::CONTROL_HEIGHT], field).labelled_by(l.id);
        });
    });
    ui.add_space(4.0);
    wrap(ui, theme::note(t!("connect-http-note")));
    match &ai.http_state {
        Some(ListenState::Failed(e)) => {
            ui.add_space(8.0);
            widgets::notice(ui, NoticeKind::Error, &t!("connect-listen-failed", error = e.as_str()));
        }
        Some(ListenState::Listening(url)) => {
            ui.add_space(8.0);
            widgets::notice(ui, NoticeKind::Done, &t!("connect-listening", address = url.as_str()));
        }
        None => {}
    }
    if let Some(cfg) = ai.http_config() {
        ui.add_space(8.0);
        wrap(ui, theme::body(t!("connect-http-intro")));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if widgets::button(ui, ButtonKind::Normal, &t!("connect-copy-http")).clicked() {
                ui.ctx().copy_text(cfg);
            }
            #[cfg(windows)]
            if widgets::button(ui, ButtonKind::Normal, &t!("connect-regenerate-token"))
                .on_hover_text(t!("connect-regenerate-token.tip"))
                .clicked()
                && let Err(e) = ai.regenerate_token()
            {
                ai.http_state = Some(ListenState::Failed(t!("connect-regenerate-failed", error = e)));
            }
        });
    }
}

/// Makes a JSON string (escapes \ and ").
fn json_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}
