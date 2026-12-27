//! The notice of a new version (above the text), and "Lenpitsu updates" in Settings. How it is looked up is
//! in [`crate::update`].

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Stroke, Ui};
use pw_i18n::t;
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;
use super::strip::Strip;
use crate::claude_link::Opener;
use crate::settings::UpdatePrefs;
use crate::update::{DAY, Failed, Found, Get, News, Version, check};

pub(super) struct Updates {
    current: Option<Version>,
    pub(super) prefs: UpdatePrefs,
    /// The work of going online. Until it is handed over, nothing connects anywhere.
    get: Option<Arc<Get>>,
    open: Opener,
    /// Start the check at startup once the screen has appeared.
    due: bool,
    /// The notice after startup may be shown.
    tell: bool,
    running: Option<Receiver<Result<Found, Failed>>>,
    /// Whether it was started with "Check now" (a failure at startup is not shown anywhere).
    asked: bool,
    failed: Option<Failed>,
    /// The version whose download page was opened, and whether it could be opened.
    opened: Option<(Version, bool)>,
    /// The notice shown now.
    shown: Option<News>,
    /// The current time (seconds since 1970).
    clock: fn() -> u64,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            current: Version::current(),
            prefs: UpdatePrefs::default(),
            get: None,
            open: Box::new(|_| Err(std::io::ErrorKind::Unsupported.into())),
            due: false,
            tell: false,
            running: None,
            asked: false,
            failed: None,
            opened: None,
            shown: None,
            clock: || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        }
    }
}

impl Updates {
    fn news(&self) -> Option<News> {
        self.prefs.found.news(self.current?)
    }

    /// Whether a day has passed since `at`. If the clock went back, it counts as passed.
    fn day_passed(&self, at: u64) -> bool {
        let now = (self.clock)();
        now < at || now - at >= DAY
    }

    /// What to show above the text. A closed version is not shown. A version with a fix that protects
    /// documents is shown again the next day.
    fn notice(&self) -> Option<News> {
        let n = self.news().filter(|_| self.tell)?;
        let closed = self.prefs.closed.is_some_and(|(v, at)| v == n.version && !(n.guard && self.day_passed(at)));
        (!closed).then_some(n)
    }

    fn start(&mut self, ctx: &egui::Context, asked: bool) {
        let Some(get) = self.get.clone().filter(|_| self.running.is_none()) else { return };
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(check(&*get));
            ctx.request_repaint();
        });
        (self.running, self.asked, self.failed) = (Some(rx), asked, None);
    }
}

impl App {
    /// Hands over the work of going online to check for a new version and of opening a page (the app hands
    /// over the real ones at startup).
    pub fn set_updates(&mut self, get: Arc<Get>, open: Opener) {
        (self.updates.get, self.updates.open) = (Some(get), open);
    }

    /// Replaces the current version and the clock (for tests and screenshots).
    pub fn set_update_clock(&mut self, version: &str, clock: fn() -> u64) {
        (self.updates.current, self.updates.clock) = (Version::parse(version), clock);
    }

    /// After startup, tells about a new version if there is one. If the setting is on and a day has passed
    /// since the last check, it checks in the background after the screen has appeared.
    pub fn tell_updates(&mut self) {
        let u = &mut self.updates;
        u.tell = true;
        u.due = u.prefs.auto && u.prefs.checked.is_none_or(|at| u.day_passed(at));
    }

    /// Every frame: start the check, and receive one that has finished.
    pub(super) fn updates_frame(&mut self, ctx: &egui::Context) {
        // Start after showing the first screen
        if self.updates.due && ctx.cumulative_frame_nr() > 1 {
            self.updates.due = false;
            self.updates.start(ctx, false);
        }
        let Some(r) = self.updates.running.as_ref().map(Receiver::try_recv) else { return };
        let r = match r {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(Failed::Network),
            Ok(r) => r,
        };
        self.updates.running = None;
        match r {
            Ok(found) => {
                let now = (self.updates.clock)();
                self.keep_updates(|p| (p.found, p.checked) = (found, Some(now)));
            }
            Err(e) => self.updates.failed = self.updates.asked.then_some(e),
        }
    }

    /// Changes the update settings and keeps them.
    fn keep_updates(&mut self, change: impl Fn(&mut UpdatePrefs)) {
        change(&mut self.updates.prefs);
        if self.settings_path.is_some()
            && let Err(e) = self.update_settings(|s| change(&mut s.updates))
        {
            // A failure at startup must not stop someone who is writing
            eprintln!("lenpitsu: {e}");
        }
    }

    /// The notice of a new version shown above the text. During a composition and while a window is open, no
    /// new one appears.
    pub(super) fn update_notice(&mut self) -> Option<News> {
        let n = self.updates.notice();
        if n.is_none() || n == self.updates.shown || !(self.dialog_open() || self.popup_open() || self.is_composing()) {
            self.updates.shown = n;
        }
        self.updates.shown
    }

    pub(super) fn update_strip(&mut self, ui: &mut Ui, n: News) {
        let version = n.version.to_string();
        let opened = self.updates.opened.filter(|(v, _)| *v == n.version).map(|(_, ok)| ok);
        let (bold, text) = match opened {
            Some(true) => (String::new(), t!("update-opened")),
            Some(false) => (String::new(), t!("update-open-failed", url = n.version.page())),
            None if n.guard => (t!("update-notice-protects", version = version), t!("update-notice-protects-more")),
            None => (String::new(), t!("update-notice", version = version)),
        };
        let go = if opened.is_some() { t!("update-open-again") } else { t!("update-open") };
        let (open, close) = Strip { id: "pw-update-notice", urgent: n.guard, bold: &bold, text: &text, go: &go }.show(ui);
        if open {
            self.open_update_page(n.version);
        } else if close {
            let now = (self.updates.clock)();
            self.keep_updates(|p| p.closed = Some((n.version, now)));
            self.canvas.focus();
        }
    }

    fn open_update_page(&mut self, v: Version) {
        self.updates.opened = Some((v, (self.updates.open)(&v.page()).is_ok()));
    }

    /// "Lenpitsu updates" in Settings.
    pub(super) fn update_tab(&mut self, ui: &mut Ui) {
        let news = self.updates.news();
        let busy = self.updates.running.is_some();
        let u = &self.updates;
        let (icon, color, text) = if busy {
            (None, theme::INK_SOFT, t!("update-checking"))
        } else if let Some(f) = u.failed {
            (Some(Icon::Warn), theme::WARN_INK, if f == Failed::Busy { t!("update-busy") } else { t!("update-failed") })
        } else if let Some(n) = news {
            let version = n.version.to_string();
            match (u.opened, n.guard) {
                (Some((v, false)), _) if v == n.version => (Some(Icon::Warn), theme::WARN_INK, t!("update-open-failed", url = v.page())),
                (_, true) => (Some(Icon::Warn), theme::WARN_INK, t!("update-found-protects", version = version)),
                (_, false) => (Some(Icon::Info), theme::AI_BLUE, t!("update-found", version = version)),
            }
        } else if let Some(at) = u.prefs.checked {
            (Some(Icon::Check), theme::INSERT_GREEN, t!("update-none", when = super::history::Clock::now().when(at * 1000)))
        } else {
            (None, theme::INK_SOFT, t!("update-never"))
        };
        let current = u.current.map_or_else(String::new, |v| v.to_string());
        // Once one is found, go to the page instead of checking
        let page = news.filter(|_| !busy && u.failed.is_none());
        let (kind, go) = if page.is_some() { (ButtonKind::Primary, t!("update-open")) } else { (ButtonKind::Normal, t!("update-check")) };
        let mut pressed = false;
        framed(ui, |ui| {
            ui.horizontal(|ui| {
                let right = widgets::button_width(ui, kind, &go) + 12.0;
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - right).max(120.0));
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add(egui::Label::new(theme::heading(t!("update-current", version = current))).wrap());
                    let text = theme::note(text);
                    let r = match icon {
                        Some(i) => widgets::icon_text(ui, i, color, text),
                        None => ui.add(egui::Label::new(text.color(color)).wrap()),
                    };
                    ui.ctx().accesskit_node_builder(r.id, |n| n.set_live(egui::accesskit::Live::Polite));
                });
                pressed = widgets::button_enabled(ui, !busy, kind, &go).clicked();
            });
        });
        if pressed && let Some(n) = page {
            self.open_update_page(n.version);
        } else if pressed {
            self.updates.start(ui.ctx(), true);
        }
        ui.add_space(16.0);
        let auto = self.updates.prefs.auto;
        if widgets::checkbox(ui, auto, &t!("update-auto")).clicked() {
            self.updates.due = false;
            self.keep_updates(|p| p.auto = !auto);
        }
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            ui.add(egui::Label::new(theme::note(t!("update-auto-note"))).wrap());
        });
        ui.add_space(20.0);
        ui.label(theme::heading(t!("update-network")));
        ui.add_space(8.0);
        framed(ui, |ui| {
            let rows = [(t!("update-sent"), t!("update-sent-what")), (t!("update-not-sent"), t!("update-not-sent-what")), (t!("update-sent-to"), t!("update-sent-to-what"))];
            for (name, value) in &rows {
                super::about::fact(ui, name, value);
            }
        });
        ui.add_space(8.0);
        ui.add(egui::Label::new(theme::note(t!("update-ip"))).wrap());
        ui.add_space(12.0);
        ui.add(egui::Label::new(theme::note(t!("update-no-auto-install"))).wrap());
    }
}

fn framed(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new().stroke(Stroke::new(1.0, theme::RULE)).corner_radius(8).inner_margin(12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}
