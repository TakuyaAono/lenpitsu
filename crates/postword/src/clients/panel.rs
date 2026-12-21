//! The list of clients and the registration buttons (upper part of the "Connecting AI" window).

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::RichText;
use pw_i18n::t;
use pw_ui::theme;

use super::def::{self, Definition};
use super::{Status, register, relay_path, status, unregister};

/// The registration change being run (client commands take seconds, so they run on another thread).
struct Busy {
    id: String,
    name: String,
    add: bool,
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
    message: Option<(String, bool)>,
}

impl Panel {
    /// Reads the definition files and the registration states again.
    pub fn refresh(&mut self) {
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
        self.loaded = true;
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(b) = &self.busy else { return };
        match b.done.try_recv() {
            Ok(r) => {
                let name = b.name.as_str();
                self.message = Some(match r {
                    Ok(()) if b.add => (t!("client-connected", client = name), false),
                    Ok(()) => (t!("client-disconnected", client = name), false),
                    Err(e) => (t!("client-change-failed", client = name, error = e), true),
                });
                self.busy = None;
                self.refresh();
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            Err(TryRecvError::Disconnected) => self.busy = None,
        }
    }

    fn start(&mut self, ctx: &egui::Context, d: Definition, add: bool, relay: PathBuf) {
        let (tx, done) = channel();
        self.busy = Some(Busy { id: d.id.clone(), name: d.name.clone(), add, done });
        self.message = None;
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
        let Some(relay) = self.relay.clone() else {
            ui.colored_label(theme::DELETE_RED, t!("client-relay-missing"));
            return;
        };
        ui.label(RichText::new(t!("client-intro")).strong());

        let lang = pw_i18n::language();
        let busy = self.busy.as_ref().map(|b| b.id.clone());
        let mut act: Option<(Definition, bool)> = None;
        egui::ScrollArea::vertical().id_salt("pw-clients").max_height(320.0).show(ui, |ui| {
            for (d, s) in self.clients.iter().filter(|(_, s)| *s != Status::NotInstalled) {
                let changing = busy.as_deref() == Some(d.id.as_str());
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&d.name).strong());
                        let state = if changing { t!("client-changing") } else { s.label() };
                        ui.label(RichText::new(state).color(theme::INK_SOFT));
                    });
                    ui.add_enabled_ui(busy.is_none(), |ui| {
                        ui.horizontal(|ui| {
                            let connect = egui::Button::new(t!("client-connect", client = d.name.as_str()));
                            let can = !matches!(s, Status::Unreadable(_));
                            if *s != Status::Registered && ui.add_enabled(can, connect).clicked() {
                                act = Some((d.clone(), true));
                            }
                            if matches!(s, Status::Registered | Status::Elsewhere(_))
                                && ui.button(t!("client-disconnect", client = d.name.as_str())).clicked()
                            {
                                act = Some((d.clone(), false));
                            }
                        });
                    });
                    if *s == Status::Registered
                        && let Some(note) = d.note(&lang)
                    {
                        ui.label(RichText::new(note).size(12.0).color(theme::INK_SOFT));
                    }
                });
            }
        });
        let missing: Vec<&str> =
            self.clients.iter().filter(|(_, s)| *s == Status::NotInstalled).map(|(d, _)| d.name.as_str()).collect();
        if !missing.is_empty() {
            let text = t!("client-others", clients = missing.join(", "));
            ui.label(RichText::new(text).size(12.0).color(theme::INK_SOFT));
        }
        for (file, e) in &self.errors {
            let text = t!("client-definition-bad", file = file.as_str(), error = e.as_str());
            ui.label(RichText::new(text).size(12.0).color(theme::DELETE_RED));
        }

        if let Some((d, add)) = act {
            let ctx = ui.ctx().clone();
            self.start(&ctx, d, add, relay);
        }
        if let Some((m, err)) = &self.message {
            let c = if *err { theme::DELETE_RED } else { theme::INK };
            ui.label(RichText::new(m).size(12.0).color(c));
        }
    }
}
