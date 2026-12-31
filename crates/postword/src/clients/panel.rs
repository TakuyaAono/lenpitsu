//! The list of clients and the registration buttons ("Connecting AI" in "Settings").

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use pw_i18n::t;
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon, NoticeKind};

use super::{Definition, EXTENSION_FILE, Status, app, extension_file, relay_path, told};

/// The registration change being run (client commands take seconds, so they run on another thread).
struct Busy {
    id: String,
    done: Receiver<Result<(), String>>,
}

/// How a sample list is read.
type Sample = Box<dyn Fn() -> Vec<(Definition, Status)>>;

/// Contents of the extension instructions.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Guide {
    Install,
    /// It is registered through "Connect", so have the user remove that first.
    Switch,
    Reinstall,
    /// Updates an extension of an earlier version.
    Update,
}

/// What was pressed in a row.
enum Act {
    Connect,
    /// Switches one connected to Lenpitsu in another place to this one.
    Reconnect,
    Disconnect,
    /// Opens and closes the extension instructions.
    Toggle,
    OpenFolder,
    /// Passes the new extension file to the AI app.
    Update,
}

#[derive(Default)]
pub struct Panel {
    loaded: bool,
    relay: Option<PathBuf>,
    clients: Vec<(Definition, Status)>,
    /// Definition files that could not be read (file name and reason).
    errors: Vec<(String, String)>,
    busy: Option<Busy>,
    /// Result of the last operation (ID of the app, and the reason if it failed).
    result: Option<(String, Result<(), String>)>,
    /// The app whose extension instructions are open.
    open: BTreeSet<String>,
    /// The extension file. `None` if not found.
    file: Option<PathBuf>,
    /// Why the folder could not be opened (ID of the app and reason).
    folder_error: Option<(String, String)>,
    /// Whether the Lenpitsu window was in front at the previous draw.
    focused: bool,
    /// "Connect" was pressed, but the guidance on the training setting is to be shown first.
    asked: Option<Definition>,
    /// Apps whose extension became new while the guidance was open (shows guidance to open the app again).
    updated: BTreeSet<String>,
    /// A sample list (does not read the real state, and does not register).
    sample: Option<Sample>,
    /// Those for which "Connect" has finished in the sample.
    connected: BTreeSet<String>,
}

impl Panel {
    /// Makes a sample list (for tests and screenshots). The `changing` app is shown as changing, and ends
    /// when a result is sent to the returned sender.
    pub fn sample(clients: Vec<(Definition, Status)>, changing: Option<&str>) -> (Self, Sender<Result<(), String>>) {
        Self::sample_from(move || clients.clone(), changing)
    }

    /// A sample that calls `read` every time it is read again.
    pub fn sample_from(
        read: impl Fn() -> Vec<(Definition, Status)> + 'static,
        changing: Option<&str>,
    ) -> (Self, Sender<Result<(), String>>) {
        let (tx, done) = channel();
        let busy = changing.map(|id| Busy { id: id.to_string(), done });
        let relay = Some(PathBuf::from("lenpitsu-mcp.exe"));
        let file = Some(PathBuf::from(EXTENSION_FILE));
        (Self { loaded: true, clients: read(), sample: Some(Box::new(read)), relay, busy, file, ..Self::default() }, tx)
    }

    /// Sets the extension file of the sample (`None` gives the "not found" look).
    pub fn set_extension_file(&mut self, file: Option<PathBuf>) {
        self.file = file;
    }

    /// Keeps the extension instructions open.
    pub fn open_guide(&mut self, id: &str) {
        self.open.insert(id.to_string());
    }

    /// When the settings window opens. The state is read again on the next draw, and instructions start out
    /// closed (a change in progress continues).
    pub fn reload(&mut self) {
        self.loaded = false;
        self.result = None;
        self.open.clear();
        self.updated.clear();
        self.folder_error = None;
    }

    /// Reads the definition files and the registration states again.
    fn refresh(&mut self) {
        self.loaded = true;
        if let Some(read) = &self.sample {
            let mut clients = read();
            for (_, s) in clients.iter_mut().filter(|(d, _)| self.connected.contains(&d.id)) {
                *s = Status::Registered;
            }
            self.replace(clients);
            return;
        }
        self.file = extension_file();
        self.relay = relay_path();
        let app = app(self.relay.clone());
        let (defs, errors) = app.definitions();
        let clients = defs
            .into_iter()
            .map(|d| {
                let s = app.status(&d);
                (d, s)
            })
            .collect();
        self.replace(clients);
        self.errors = errors;
    }

    /// Replaces the list. For apps where the extension got installed, closes the instructions and clears the
    /// previous result.
    fn replace(&mut self, clients: Vec<(Definition, Status)>) {
        for (d, _) in clients.iter().filter(|(_, s)| *s == Status::Extension) {
            let before = self.clients.iter().find(|(old, _)| old.id == d.id).map(|(_, s)| s);
            if before == Some(&Status::ExtensionOld) {
                self.updated.insert(d.id.clone());
            }
            if before.is_some_and(|s| *s != Status::Extension) {
                self.open.remove(&d.id);
                self.result.take_if(|(id, _)| *id == d.id);
            }
        }
        self.clients = clients;
    }

    /// While the guidance is open (`shown` means while giving the notice outside the settings), reads the
    /// state again when returning to the Lenpitsu window (the text of the previous result stays).
    pub fn watch_focus(&mut self, ctx: &egui::Context, shown: bool) {
        let focused = ctx.input(|i| i.focused);
        if focused && !self.focused && (shown || !self.open.is_empty()) && self.busy.is_none() {
            self.refresh();
        }
        self.focused = focused;
    }

    /// The definition and state of one app.
    pub fn get(&mut self, id: &str) -> Option<&(Definition, Status)> {
        if !self.loaded {
            self.refresh();
        }
        self.clients.iter().find(|(d, _)| d.id == id)
    }

    /// The name of an app connected to Lenpitsu in another place (the first one).
    pub fn elsewhere(&mut self) -> Option<&str> {
        if !self.loaded {
            self.refresh();
        }
        self.clients.iter().find(|(_, s)| matches!(s, Status::Elsewhere(_))).map(|(d, _)| d.name.as_str())
    }

    /// Whether the registration of one app is being changed. If finished, the result.
    pub fn change(&self, id: &str) -> (bool, Option<&Result<(), String>>) {
        (self.busy.as_ref().is_some_and(|b| b.id == id), self.result.as_ref().filter(|(i, _)| i == id).map(|(_, r)| r))
    }

    /// The app for which "Connect" was pressed (show the guidance on the training setting, then call
    /// [`Self::connect`]).
    pub fn take_asked(&mut self) -> Option<Definition> {
        self.asked.take()
    }

    /// Registers.
    pub fn connect(&mut self, ctx: &egui::Context, d: Definition) {
        if let Some(relay) = self.relay.clone().filter(|_| self.busy.is_none()) {
            self.start(ctx, d, true, relay);
        }
    }

    /// Checks whether changing the registration has finished. Called every frame in windows that do not show
    /// the list.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(b) = &self.busy else { return };
        match b.done.try_recv() {
            Ok(r) => {
                self.result = Some((b.id.clone(), r));
                self.busy = None;
                self.refresh();
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            Err(TryRecvError::Disconnected) => self.busy = None,
        }
    }

    fn start(&mut self, ctx: &egui::Context, d: Definition, add: bool, relay: PathBuf) {
        let (tx, done) = channel();
        self.busy = Some(Busy { id: d.id.clone(), done });
        self.result = None;
        if self.sample.is_some() {
            if add {
                self.connected.insert(d.id);
            }
            let _ = tx.send(Ok(()));
            return;
        }
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let app = app(Some(relay));
            let done = if add { app.connect(&d) } else { app.disconnect(&d) };
            let _ = tx.send(done.map_err(|e| told(&e)));
            ctx.request_repaint();
        });
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        if !self.loaded {
            self.refresh();
        }
        self.poll(ui.ctx());
        self.watch_focus(ui.ctx(), false);
        let wrap = |ui: &mut egui::Ui, text: egui::RichText| ui.add(egui::Label::new(text).wrap());
        let Some(relay) = self.relay.clone() else {
            widgets::notice(ui, NoticeKind::Error, &t!("client-relay-missing"));
            ui.add_space(8.0);
            return;
        };
        let found: Vec<&(Definition, Status)> = self.clients.iter().filter(|(_, s)| *s != Status::NotInstalled).collect();
        let mut act: Option<(Definition, Act)> = None;
        if found.is_empty() {
            wrap(ui, theme::body(t!("client-none")));
        } else {
            wrap(ui, theme::body(t!("client-intro")));
            ui.add_space(16.0);
            widgets::row_list(ui, |ui| {
                for (i, (d, s)) in found.into_iter().enumerate() {
                    if let Some(a) = self.row(ui, i == 0, d, s) {
                        act = Some((d.clone(), a));
                    }
                }
            });
        }
        ui.add_space(16.0);
        let missing: Vec<&str> =
            self.clients.iter().filter(|(_, s)| *s == Status::NotInstalled).map(|(d, _)| d.name.as_str()).collect();
        if !missing.is_empty() {
            wrap(ui, theme::note(t!("client-others", clients = missing.join(&t!("list-separator")))));
        }
        for (file, e) in &self.errors {
            ui.add_space(8.0);
            let text = t!("client-definition-bad", file = file.as_str(), error = e.as_str());
            widgets::notice(ui, NoticeKind::Error, &text);
        }
        let ctx = ui.ctx().clone();
        match act {
            Some((d, Act::Connect)) if d.training.is_some() => self.asked = Some(d),
            Some((d, Act::Connect | Act::Reconnect)) => self.start(&ctx, d, true, relay),
            Some((d, Act::Disconnect)) => self.start(&ctx, d, false, relay),
            Some((d, Act::Update)) => {
                let file = self.file.clone().unwrap_or_else(|| EXTENSION_FILE.into());
                let r = if self.sample.is_some() { Ok(()) } else { offer_extension(&d, &file) };
                // Whether it was passed can be seen on screen. If not, shows the reason and the steps
                self.result = r.err().map(|e| (d.id.clone(), Err(e)));
                self.open.insert(d.id);
            }
            Some((d, Act::Toggle)) => {
                self.folder_error = None;
                if !self.open.remove(&d.id) {
                    self.open.insert(d.id);
                }
            }
            Some((d, Act::OpenFolder)) => {
                let opened = crate::folder::show(self.file.as_deref().unwrap_or(Path::new(EXTENSION_FILE)));
                self.folder_error = opened.err().map(|e| (d.id, e.to_string()));
            }
            None => {}
        }
    }

    /// The extension instructions. `None` when not shown.
    fn guide(&self, d: &Definition, s: &Status) -> Option<Guide> {
        // The extension file is only bundled on Windows. Do not offer what is not there
        let no_file = !cfg!(windows) && self.file.is_none() && self.sample.is_none();
        if d.extension.is_none() || no_file || self.busy.as_ref().is_some_and(|b| b.id == d.id) {
            return None;
        }
        match s {
            Status::NotRegistered => Some(Guide::Install),
            Status::Registered | Status::Elsewhere(_) => Some(Guide::Switch),
            Status::Extension => Some(Guide::Reinstall),
            Status::ExtensionOld => Some(Guide::Update),
            Status::NotInstalled | Status::ExtensionOff | Status::Doubled | Status::Unreadable(_) => None,
        }
    }

    /// The box with the extension instructions. `true` if "Open folder" was pressed.
    fn guide_box(&self, ui: &mut egui::Ui, d: &Definition, guide: Guide) -> bool {
        let client = d.name.as_str();
        let mut open = false;
        let missing = |ui: &mut egui::Ui| {
            let text = theme::body(t!("client-extension-missing", file = EXTENSION_FILE));
            widgets::icon_text(ui, Icon::Error, theme::DELETE_RED, text);
        };
        let frame = egui::Frame::new().fill(theme::KINARI).corner_radius(8).inner_margin(16);
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 12.0;
            match guide {
                Guide::Switch => {
                    widgets::marked_text(ui, Icon::Warn, theme::WARN, theme::body(t!("client-extension-disconnect-first")));
                }
                Guide::Install if self.file.is_none() => missing(ui),
                Guide::Install => {
                    ui.add(egui::Label::new(theme::note(t!("client-extension-optional"))).wrap());
                    step(ui, 1, |ui| {
                        text(ui, t!("client-extension-find"));
                        open = file_box(ui, client);
                    });
                    step(ui, 2, |ui| text(ui, t!("client-extension-drag", client = client)));
                    step(ui, 3, |ui| text(ui, t!("client-extension-confirm", client = client)));
                    ui.add(egui::Label::new(theme::note(t!("client-extension-after"))).wrap());
                }
                Guide::Update if self.file.is_none() => missing(ui),
                Guide::Update => {
                    step(ui, 1, |ui| text(ui, t!("client-extension-update-confirm", client = client)));
                    step(ui, 2, |ui| text(ui, t!("client-extension-update-restart", client = client)));
                    ui.add(egui::Label::new(theme::note(t!("client-extension-update-manual", client = client))).wrap());
                    open = file_box(ui, client);
                }
                Guide::Reinstall => {
                    step(ui, 1, |ui| text(ui, t!("client-extension-remove", client = client)));
                    step(ui, 2, |ui| text(ui, t!("client-extension-quit", client = client)));
                    step(ui, 3, |ui| {
                        if self.file.is_none() {
                            missing(ui);
                        } else {
                            text(ui, t!("client-extension-drag-again", client = client));
                            open = file_box(ui, client);
                        }
                    });
                }
            }
        });
        if let Some((_, e)) = self.folder_error.as_ref().filter(|(id, _)| *id == d.id) {
            ui.add_space(8.0);
            let text = t!("client-folder-failed", error = e.as_str());
            widgets::icon_text(ui, Icon::Error, theme::DELETE_RED, theme::note(text));
        }
        open
    }

    /// One row per app: name and state on the left, actions on the right, extension instructions below.
    fn row(&self, ui: &mut egui::Ui, first: bool, d: &Definition, s: &Status) -> Option<Act> {
        let changing = self.busy.as_ref().is_some_and(|b| b.id == d.id);
        let idle = self.busy.is_none();
        let id = egui::Id::unique(("pw-client", d.id.as_str()));
        let guide = self.guide(d, s);
        let opened = guide.filter(|_| self.open.contains(&d.id));
        let mut toggled = false;
        let folder = std::cell::Cell::new(false);
        // There are several widgets with the same name, so tell screen readers which app each belongs to
        let name = |ui: &egui::Ui, r: &egui::Response, text: &str| {
            let name = t!("client-button-name", client = d.name.as_str(), action = text);
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
        };
        let left = |ui: &mut egui::Ui| {
            ui.label(theme::heading(&d.name));
            // Tell screen readers too when the state changes
            let live = |ui: &egui::Ui, r: &egui::Response| {
                ui.ctx().accesskit_node_builder(r.id, |n| n.set_live(egui::accesskit::Live::Polite));
            };
            let soft = |ui: &mut egui::Ui, text: String| {
                let r = ui.add(egui::Label::new(theme::note(text)).wrap());
                live(ui, &r);
            };
            let mark = |ui: &mut egui::Ui, icon: Icon, color, text: String| {
                let r = widgets::icon_text(ui, icon, color, theme::note(text));
                live(ui, &r);
                r
            };
            if changing {
                soft(ui, t!("client-changing"));
                return;
            }
            let result = self.result.as_ref().filter(|(id, _)| *id == d.id).map(|(_, r)| r);
            match s {
                Status::NotRegistered if matches!(result, Some(Ok(()))) => {
                    soft(ui, t!("client-disconnected", client = d.name.as_str()));
                }
                Status::NotInstalled | Status::NotRegistered => soft(ui, t!("client-not-registered")),
                Status::Registered => {
                    let note = d.note(&pw_i18n::language()).unwrap_or_default();
                    let text = t!("client-registered", note = note);
                    mark(ui, Icon::Check, theme::INSERT_GREEN, text.trim_end().to_string());
                }
                Status::Elsewhere(path) => {
                    mark(ui, Icon::Warn, theme::WARN, t!("client-elsewhere")).on_hover_text(match path.as_str() {
                        "" => t!("client-no-command"),
                        path => path.to_string(),
                    });
                }
                Status::Extension => {
                    mark(ui, Icon::Check, theme::INSERT_GREEN, t!("client-extension"));
                    if self.updated.contains(&d.id) {
                        mark(ui, Icon::Warn, theme::WARN, t!("client-extension-updated", client = d.name.as_str()));
                    }
                }
                Status::ExtensionOld => {
                    mark(ui, Icon::Warn, theme::WARN, t!("client-extension-old"));
                }
                Status::ExtensionOff => {
                    mark(ui, Icon::Warn, theme::WARN, t!("client-extension-off", client = d.name.as_str()));
                }
                Status::Doubled => {
                    mark(ui, Icon::Warn, theme::WARN, t!("client-doubled"));
                }
                Status::Unreadable(e) => {
                    mark(ui, Icon::Error, theme::DELETE_RED, t!("client-unreadable", error = e.as_str()));
                }
            }
            if let Some(Err(e)) = result {
                mark(ui, Icon::Error, theme::DELETE_RED, t!("client-change-failed", error = e.as_str()));
            }
            if let Some(g) = guide {
                let text = match g {
                    Guide::Install => t!("client-extension-install"),
                    Guide::Switch => t!("client-extension-switch"),
                    Guide::Reinstall => t!("client-extension-reinstall"),
                    Guide::Update => t!("client-extension-how-to-update"),
                };
                let r = widgets::small_disclosure(ui, opened.is_some(), &text);
                name(ui, &r, &text);
                toggled = r.clicked();
            }
        };
        let below = opened.map(|g| {
            let folder = &folder;
            move |ui: &mut egui::Ui| folder.set(self.guide_box(ui, d, g))
        });
        let right = |ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let mut act = None;
            let mut button = |ui: &mut egui::Ui, on: bool, kind: ButtonKind, text: String, on_click: Act| {
                let r = widgets::button_enabled(ui, on && idle, kind, &text);
                name(ui, &r, &text);
                if r.clicked() {
                    act = Some(on_click);
                }
            };
            match s {
                Status::Registered | Status::Extension | Status::ExtensionOff | Status::Doubled => {}
                Status::ExtensionOld => button(ui, self.file.is_some(), ButtonKind::Accent, t!("client-extension-update"), Act::Update),
                Status::Elsewhere(_) => button(ui, true, ButtonKind::Accent, t!("client-reconnect"), Act::Reconnect),
                Status::Unreadable(_) => button(ui, false, ButtonKind::Accent, t!("client-connect"), Act::Connect),
                Status::NotRegistered | Status::NotInstalled => {
                    button(ui, true, ButtonKind::Accent, t!("client-connect"), Act::Connect);
                }
            }
            if matches!(s, Status::Registered | Status::Elsewhere(_) | Status::Doubled) {
                button(ui, true, ButtonKind::Normal, t!("client-disconnect"), Act::Disconnect);
            }
            act
        };
        let act = widgets::row_with(ui, id, first, theme::PAPER, left, right, below);
        if toggled {
            return Some(Act::Toggle);
        }
        if folder.get() { Some(Act::OpenFolder) } else { act }
    }
}

fn text(ui: &mut egui::Ui, text: String) {
    ui.add(egui::Label::new(theme::body(text)).wrap());
}

/// A numbered step.
pub(crate) fn step(ui: &mut egui::Ui, n: usize, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(22.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 11.0, theme::AI_TINT);
        let n = egui::RichText::new(n.to_string()).font(theme::bold(13.0)).color(theme::AI_DEEP);
        ui.put(rect, egui::Label::new(n));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.set_width(ui.available_width());
            add(ui);
        });
    });
}

/// The name of the extension file and "Open folder". `true` if pressed.
fn file_box(ui: &mut egui::Ui, client: &str) -> bool {
    let frame = egui::Frame::new()
        .fill(theme::PAPER)
        .stroke(egui::Stroke::new(1.0, theme::RULE))
        .corner_radius(theme::RADIUS)
        .inner_margin(egui::Margin { left: 12, right: 8, top: 7, bottom: 7 });
    let row = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(Icon::File.size(), egui::Sense::hover());
        Icon::File.paint(ui.painter(), rect.min, theme::INK);
        ui.label(theme::body(EXTENSION_FILE));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let text = t!("client-open-folder");
            let r = widgets::button(ui, ButtonKind::Normal, &text);
            let name = t!("client-button-name", client = client, action = text);
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
            r.clicked()
        })
        .inner
    };
    frame.show(ui, |ui| ui.horizontal(row).inner).inner
}

/// Hands the extension file to the client. If there is nothing to hand it to, opens the folder with the file
/// selected.
fn offer_extension(d: &Definition, file: &Path) -> Result<(), String> {
    match app(None).offer_extension(d, file) {
        Ok(true) => Ok(()),
        Ok(false) => crate::folder::show(file).map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    }
}
