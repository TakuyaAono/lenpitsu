//! The list of clients and the registration buttons ("Connecting AI" in "Settings").

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use pw_i18n::t;
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon, NoticeKind};

use super::def::{self, Definition};
use super::{Status, register, relay_path, status, unregister};

/// The registration change being run (client commands take seconds, so they run on another thread).
struct Busy {
    id: String,
    done: Receiver<Result<(), String>>,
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
    /// A sample list (does not read the real state again).
    fixed: bool,
}

impl Panel {
    /// Makes a sample list (for tests and screenshots). The `changing` app is shown as changing, and ends
    /// when a result is sent to the returned sender.
    pub fn sample(clients: Vec<(Definition, Status)>, changing: Option<&str>) -> (Self, Sender<Result<(), String>>) {
        let (tx, done) = channel();
        let busy = changing.map(|id| Busy { id: id.to_string(), done });
        let relay = Some(PathBuf::from("lenpitsu-mcp.exe"));
        (Self { loaded: true, fixed: true, relay, clients, busy, ..Self::default() }, tx)
    }

    /// Read the state again on the next draw (a change in progress continues).
    pub fn reload(&mut self) {
        self.loaded = false;
        self.result = None;
    }

    /// Reads the definition files and the registration states again.
    fn refresh(&mut self) {
        self.loaded = true;
        if self.fixed {
            return;
        }
        self.relay = relay_path();
        let relay = self.relay.clone().unwrap_or_default();
        let (defs, errors) = def::load(def::user_dir().as_deref());
        self.clients = defs
            .into_iter()
            .map(|d| {
                let s = status(&d, &relay);
                (d, s)
            })
            .collect();
        self.errors = errors;
    }

    fn poll(&mut self, ctx: &egui::Context) {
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
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(if add { register(&d, &relay) } else { unregister(&d, &relay) });
            ctx.request_repaint();
        });
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        if !self.loaded {
            self.refresh();
        }
        self.poll(ui.ctx());
        let wrap = |ui: &mut egui::Ui, text: egui::RichText| ui.add(egui::Label::new(text).wrap());
        let Some(relay) = self.relay.clone() else {
            widgets::notice(ui, NoticeKind::Error, &t!("client-relay-missing"));
            ui.add_space(8.0);
            return;
        };
        let found: Vec<&(Definition, Status)> = self.clients.iter().filter(|(_, s)| *s != Status::NotInstalled).collect();
        let mut act: Option<(Definition, bool)> = None;
        if found.is_empty() {
            wrap(ui, theme::body(t!("client-none")));
        } else {
            wrap(ui, theme::body(t!("client-intro")));
            ui.add_space(16.0);
            widgets::row_list(ui, |ui| {
                for (i, (d, s)) in found.into_iter().enumerate() {
                    if let Some(add) = self.row(ui, i == 0, d, s) {
                        act = Some((d.clone(), add));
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
        if let Some((d, add)) = act {
            let ctx = ui.ctx().clone();
            self.start(&ctx, d, add, relay);
        }
    }

    /// One row per app: name and state on the left, actions on the right. `Some(true)` to connect,
    /// `Some(false)` to remove.
    fn row(&self, ui: &mut egui::Ui, first: bool, d: &Definition, s: &Status) -> Option<bool> {
        let changing = self.busy.as_ref().is_some_and(|b| b.id == d.id);
        let idle = self.busy.is_none();
        let id = egui::Id::unique(("pw-client", d.id.as_str()));
        let left = |ui: &mut egui::Ui| {
            ui.label(theme::heading(&d.name));
            let soft = |ui: &mut egui::Ui, text: String| {
                ui.add(egui::Label::new(theme::note(text)).wrap());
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
                    widgets::icon_text(ui, Icon::Check, theme::INSERT_GREEN, theme::note(text.trim_end()));
                }
                Status::Elsewhere(path) => {
                    widgets::icon_text(ui, Icon::Warn, theme::WARN, theme::note(t!("client-elsewhere")))
                        .on_hover_text(path);
                }
                Status::Extension => {
                    widgets::icon_text(ui, Icon::Check, theme::INSERT_GREEN, theme::note(t!("client-extension")));
                }
                Status::Doubled => {
                    widgets::icon_text(ui, Icon::Warn, theme::WARN, theme::note(t!("client-doubled")));
                }
                Status::Unreadable(e) => {
                    let text = t!("client-unreadable", error = e.as_str());
                    widgets::icon_text(ui, Icon::Error, theme::DELETE_RED, theme::note(text));
                }
            }
            if let Some(Err(e)) = result {
                let text = t!("client-change-failed", error = e.as_str());
                widgets::icon_text(ui, Icon::Error, theme::DELETE_RED, theme::note(text));
            }
        };
        widgets::row(ui, id, first, theme::PAPER, left, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let mut act = None;
            let mut button = |ui: &mut egui::Ui, on: bool, kind: ButtonKind, text: String, add: bool| {
                let r = widgets::button_enabled(ui, on && idle, kind, &text);
                // There are several buttons with the same name, so tell screen readers which app each belongs
                // to
                let name = t!("client-button-name", client = d.name.as_str(), action = text);
                ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
                if r.clicked() {
                    act = Some(add);
                }
            };
            match s {
                Status::Registered | Status::Extension | Status::Doubled => {}
                Status::Elsewhere(_) => button(ui, true, ButtonKind::Accent, t!("client-reconnect"), true),
                Status::Unreadable(_) => button(ui, false, ButtonKind::Accent, t!("client-connect"), true),
                Status::NotRegistered | Status::NotInstalled => {
                    button(ui, true, ButtonKind::Accent, t!("client-connect"), true);
                }
            }
            if matches!(s, Status::Registered | Status::Elsewhere(_) | Status::Doubled) {
                button(ui, true, ButtonKind::Normal, t!("client-disconnect"), false);
            }
            act
        })
    }
}
