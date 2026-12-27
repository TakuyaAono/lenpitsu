//! The "Proofreading instructions" window: see the instructions given to the AI, edit them, and restore the
//! original.
//!
//! The screen shows a translation, and the AI is given English ([`pw_core::proofread::guide`]). Only edited
//! lines are given as written.

use egui::{Id, Key, Modifiers, Ui, vec2};
use pw_core::AiPolicy;
use pw_core::proofread::{CHECKS, HOWS, Line, Sample, Steps, guide};
use pw_i18n::{t, tr};
use pw_model::text;
use pw_ui::dialog::{Dialog, FooterButton, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;
use crate::proof_kinds::{Kind, Own};

/// The fields being edited (one item per line).
struct Draft {
    checks: String,
    hows: String,
    /// Contents when opened.
    first: (String, String),
    /// Fields cut because they exceeded the limit (what to look at, how to correct).
    cut: [bool; 2],
    /// Showing "Discard your edits?".
    leaving: bool,
}

/// State of the window.
#[derive(Default)]
pub(super) struct Window {
    /// Looking at "the text given to the AI".
    raw: bool,
    draft: Option<Draft>,
    /// The instructions before restoring the original ("Undo").
    before_reset: Option<Own>,
}

fn shown(l: &Line, key: &str) -> String {
    match l {
        Line::Own(n) => tr(&format!("{key}-{n}")),
        Line::Text(t) => t.clone(),
    }
}

fn joined(lines: &[Line], key: &str) -> String {
    lines.iter().map(|l| shown(l, key)).collect::<Vec<_>>().join("\n")
}

/// The lines of a field. A line that is still the translation of an original line is remembered by its number
/// (even if the UI language changes, it is shown in that language and given in English).
fn read(text: &str, key: &str, own: usize) -> Vec<Line> {
    let one = |l: &str| (1..=own).find(|n| tr(&format!("{key}-{n}")) == l).map_or_else(|| Line::Text(l.into()), Line::Own);
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(one).collect()
}

/// Cuts what exceeds the limit. True if something was cut.
fn limit(s: &mut String) -> bool {
    let lines: Vec<&str> = s.split('\n').collect();
    fn long(l: &str) -> Option<&str> {
        text::slice(l, 0..Steps::MAX_CHARS).filter(|c| c.len() < l.len())
    }
    if lines.len() <= Steps::MAX_LINES && lines.iter().all(|l| long(l).is_none()) {
        return false;
    }
    let cut: Vec<&str> = lines.iter().take(Steps::MAX_LINES).map(|l| long(l).unwrap_or(l)).collect();
    *s = cut.join("\n");
    true
}

impl Draft {
    fn new(s: &Steps) -> Self {
        let (checks, hows) = (joined(&s.checks, "proof-check"), joined(&s.hows, "proof-how"));
        Self { first: (checks.clone(), hows.clone()), checks, hows, cut: [false; 2], leaving: false }
    }

    fn changed(&self) -> bool {
        (&self.checks, &self.hows) != (&self.first.0, &self.first.1)
    }

    fn steps(&self) -> Option<Steps> {
        Steps { checks: read(&self.checks, "proof-check", CHECKS.len()), hows: read(&self.hows, "proof-how", HOWS.len()) }.tidy()
    }
}

fn wrapped(ui: &mut Ui, text: egui::RichText) {
    ui.add(egui::Label::new(text).wrap());
}

fn bullets(ui: &mut Ui, lines: impl IntoIterator<Item = String>) {
    ui.spacing_mut().item_spacing.y = 4.0;
    for l in lines {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(4.0);
            ui.label(theme::body("•"));
            wrapped(ui, theme::body(l));
        });
    }
}

/// The rules that cannot be edited.
fn fixed(ui: &mut Ui, note: String) {
    egui::Frame::new().fill(theme::KINARI).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            widgets::icon_text(ui, Icon::Lock, theme::INK_SOFT, theme::heading(t!("proof-steps-fixed")));
            ui.label(theme::note(note));
        });
        ui.add_space(8.0);
        bullets(ui, (1..=5).map(|n| tr(&format!("proof-fixed-{n}"))));
    });
}

/// One field.
fn field(ui: &mut Ui, title: String, rows: usize, text: &mut String, cut: &mut bool) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(theme::heading(&title));
        ui.label(theme::note(t!("proof-steps-per-line")));
    });
    ui.add_space(8.0);
    let r = widgets::lines_area(ui, ui.available_width(), rows, text, &title);
    if r.changed() {
        *cut = limit(text);
    }
    if *cut {
        ui.add_space(4.0);
        widgets::icon_text(ui, Icon::Warn, theme::WARN, theme::note(t!("proof-steps-too-long")));
    }
    ui.add_space(16.0);
    r
}

impl App {
    /// The link that opens the instructions window. With a mark if they were edited. True if pressed.
    pub(super) fn proof_steps_link(&self, ui: &mut Ui) -> bool {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let hit = widgets::link(ui, &t!("proof-steps-link")).clicked();
            if matches!(self.proof_kind(), Kind::Own(_)) {
                edited_mark(ui);
            }
            hit
        })
        .inner
    }

    pub(super) fn open_proof_steps(&mut self) {
        self.proof.steps = Some(Window::default());
    }

    /// The full text of the instructions given to the AI. For a document the AI can only read, the text for
    /// "Check before adding".
    fn proof_steps_raw(&self, steps: &Steps) -> String {
        guide(steps, self.proof.prefs.readability, self.ai.policy == AiPolicy::Auto)
    }

    pub(super) fn proof_steps_window(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        let Some(mut w) = self.proof.steps.take() else { return };
        let kind = self.proof_kind();
        let steps = self.proof.prefs.kinds.steps(kind);
        let close = t!("dialog-close");
        let (save, cancel, yes, no) = (t!("proof-steps-save"), t!("confirm-cancel"), t!("proof-steps-discard-yes"), t!("proof-steps-discard-no"));
        let button = |kind, text, enabled| FooterButton { kind, text, enabled };
        let ready = w.draft.as_ref().and_then(Draft::steps);
        let leaving = w.draft.as_ref().is_some_and(|d| d.leaving);
        let buttons = match &w.draft {
            Some(_) if leaving => vec![button(ButtonKind::Danger, yes.as_str(), true), button(ButtonKind::Normal, no.as_str(), true)],
            Some(_) => vec![button(ButtonKind::Primary, save.as_str(), ready.is_some()), button(ButtonKind::Normal, cancel.as_str(), true)],
            None => vec![button(ButtonKind::Primary, close.as_str(), true)],
        };
        let (title, note) = match &w.draft {
            Some(_) if leaving => (t!("proof-steps-edit-title"), t!("proof-steps-discard")),
            Some(_) if ready.is_none() => (t!("proof-steps-edit-title"), t!("proof-steps-empty")),
            Some(_) => (t!("proof-steps-edit-title"), t!("proof-steps-save-note")),
            None => (t!("proof-steps-title"), String::new()),
        };
        let editing = w.draft.is_some();
        // Enter in a field is a line break, so saving is Ctrl+Enter
        let ctrl_enter = editing && !leaving && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Enter));
        let d = Dialog {
            id: Id::unique(("pw-proof-steps", editing, leaving)),
            title: &title,
            header: Header::Closable(&close),
            width: 640.0,
            body: None,
            note: &note,
            left_button: None,
            buttons: &buttons,
            focus_button: if leaving { Some(1) } else { (!editing).then_some(0) },
        };
        let (mut edit, mut reset, mut undo) = (false, false, false);
        let out = show(ctx, &d, |ui, opened| {
            widgets::fitted(ui, "pw-proof-steps", |ui| match &mut w.draft {
                Some(d) => {
                    ui.add_enabled_ui(!leaving, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let r = field(ui, t!("proof-steps-checks"), 8, &mut d.checks, &mut d.cut[0]);
                        if opened && !leaving {
                            r.request_focus();
                        }
                        field(ui, t!("proof-steps-how"), 4, &mut d.hows, &mut d.cut[1]);
                    });
                    fixed(ui, t!("proof-steps-fixed-locked"));
                }
                None => {
                    wrapped(ui, theme::body(t!("proof-steps-lead")));
                    ui.add_space(12.0);
                    let edited = matches!(kind, Kind::Own(_));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        let names = [t!("proof-steps-view"), t!("proof-steps-raw")];
                        if let Some(i) = widgets::segmented_fit(ui, usize::from(w.raw), &names.each_ref().map(String::as_str)) {
                            w.raw = i == 1;
                        }
                        if !w.raw {
                            edit = widgets::button(ui, ButtonKind::Normal, &t!("proof-steps-edit")).clicked();
                            reset = edited && widgets::button(ui, ButtonKind::Normal, &t!("proof-steps-reset")).clicked();
                        }
                    });
                    ui.add_space(12.0);
                    if w.before_reset.is_some() {
                        egui::Frame::new().fill(theme::AI_TINT).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                ui.label(theme::body(t!("proof-steps-reset-done")));
                                undo = widgets::link(ui, &t!("proof-steps-reset-undo")).clicked();
                            });
                        });
                        ui.add_space(12.0);
                    } else if edited {
                        edited_mark(ui);
                        ui.add_space(12.0);
                    }
                    if w.raw {
                        let raw = self.proof_steps_raw(&steps);
                        let mut all = raw.as_str();
                        let edit = egui::TextEdit::multiline(&mut all).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(12, 10));
                        let r = ui.add(edit);
                        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(t!("proof-steps-raw")));
                        ui.add_space(8.0);
                        wrapped(ui, theme::note(t!("proof-steps-raw-note")));
                        return;
                    }
                    ui.label(theme::heading(t!("proof-steps-checks")));
                    ui.add_space(8.0);
                    ui.scope(|ui| bullets(ui, steps.checks.iter().map(|l| shown(l, "proof-check"))));
                    ui.add_space(16.0);
                    ui.label(theme::heading(t!("proof-steps-how")));
                    ui.add_space(8.0);
                    let style = self.proof.prefs.readability.then(|| t!("proof-how-style"));
                    ui.scope(|ui| bullets(ui, steps.hows.iter().map(|l| shown(l, "proof-how")).chain(style)));
                    ui.add_space(16.0);
                    fixed(ui, t!("proof-steps-fixed-note"));
                    ui.add_space(12.0);
                    wrapped(ui, theme::note(if edited { t!("proof-steps-translated-edited") } else { t!("proof-steps-translated") }));
                }
            });
        });
        // Until there is a screen with the list of presets, what was rewritten is one preset without a name,
        // and the default
        let put = |app: &mut Self, o: Own| {
            app.update_proofread(|p| {
                if p.kinds.put(o.clone()) {
                    p.kinds.usual = Kind::Own(o.id);
                }
            });
        };
        let remove = |app: &mut Self, o: &Own| {
            app.update_proofread(|p| {
                p.kinds.own.retain(|x| x.id != o.id);
                p.kinds.usual = Kind::Sample(o.base);
            });
        };
        let own = match kind {
            Kind::Own(id) => self.proof.prefs.kinds.find(id).cloned(),
            Kind::Sample(_) => None,
        };
        if let Some(d) = &mut w.draft {
            match out.button {
                Some(0) if leaving => w.draft = None,
                Some(1) if leaving => d.leaving = false,
                _ if leaving && out.cancelled => d.leaving = false,
                b if ctrl_enter || b == Some(0) => {
                    if let Some(s) = ready {
                        let base = match (&own, kind) {
                            (Some(o), _) => o.base,
                            (None, Kind::Sample(s)) => s,
                            (None, Kind::Own(_)) => Sample::Standard,
                        };
                        let o = own.unwrap_or_else(|| Own { id: self.proof.prefs.kinds.new_id(), name: String::new(), base, steps: base.steps() });
                        match s == base.steps() {
                            true => remove(self, &o),
                            false => put(self, Own { steps: s, ..o }),
                        }
                        (w.draft, w.before_reset) = (None, None);
                    }
                }
                b if b.is_some() || out.cancelled => {
                    if d.changed() {
                        d.leaving = true;
                    } else {
                        w.draft = None;
                    }
                }
                _ => {}
            }
            self.proof.steps = Some(w);
            return;
        }
        if edit {
            w.draft = Some(Draft::new(&steps));
        } else if reset {
            if let Some(o) = own {
                remove(self, &o);
                w.before_reset = Some(o);
            }
        } else if undo && let Some(o) = w.before_reset.take() {
            put(self, o);
        }
        if out.button.is_none() && !out.cancelled {
            self.proof.steps = Some(w);
        }
    }
}

/// The mark "Edited".
fn edited_mark(ui: &mut Ui) {
    egui::Frame::new().fill(theme::AI_TINT).corner_radius(4).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
        ui.label(theme::note(t!("proof-steps-edited")).color(theme::AI_DEEP));
    });
}
