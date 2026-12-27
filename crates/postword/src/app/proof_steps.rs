//! The window "Proofreading instructions": the list of presets and their contents, rewriting, and exchange as
//! files.
//!
//! The screen shows the translations, and the AI gets English ([`pw_core::proofread::guide`]). Only rewritten
//! lines are passed as they were written.

use std::cell::RefCell;
use std::io::Read;
use std::path::Path;

use egui::text::{CCursor, CCursorRange};
use egui::{Id, Key, Modifiers, Rect, Stroke, Ui, UiBuilder, pos2, vec2};
use pw_core::AiPolicy;
use pw_core::proofread::{CHECKS, HOWS, Line, Sample, Steps, guide};
use pw_i18n::{t, tr};
use pw_model::text;
use pw_ui::dialog::{Dialog, FooterButton, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;
use super::files::{file_stem_for, write_atomic};
use super::popup::frame;
use crate::proof_kinds::{BadFile, Incoming, Kind, Kinds, MAX_FILE, NAME_CHARS, Own, Removed, from_file, tidy_name, to_file};

/// Width of the list on the left.
const LIST: f32 = 208.0;
/// If the window is narrower than this, a field to choose from replaces the list on the left.
const NARROW: f32 = 760.0;

/// A preset being written (one item per line).
struct Draft {
    /// The preset to rewrite. A copy is not remembered yet.
    own: Own,
    copy: bool,
    name: String,
    checks: String,
    hows: String,
    /// Contents when opened.
    first: [String; 3],
    /// Fields cut because they exceeded the limit (what to look at, how to correct).
    cut: [bool; 2],
    /// Showing "Discard your edits?".
    leaving: bool,
}

/// A preset being checked before it is imported.
struct Coming {
    file: String,
    name: String,
    /// When a number was added because the same name exists, that name.
    numbered: Option<String>,
    what: Incoming,
    /// Seen to the end.
    seen: bool,
    /// In the frame before (the lower edge in view, the height of the contents).
    last: (f32, f32),
    /// "See more" was pressed.
    more: bool,
}

/// What "Undo" brings back.
enum Undo {
    Removed(Removed),
    Reset(Own),
}

/// The notice under the buttons.
enum Told {
    Done(String),
    Bad(String),
    /// It could not be exported (another place can be chosen).
    NotExported,
}

/// The action that was pressed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    Pick(Kind),
    Use,
    Default,
    Copy,
    Edit,
    Export,
    Reset,
    Delete,
    Import,
    Undo,
}

/// State of the window.
pub(super) struct Window {
    /// The preset being looked at. Not always the one in use.
    picked: Kind,
    /// Looking at "the text given to the AI".
    raw: bool,
    draft: Option<Draft>,
    coming: Option<Coming>,
    /// The notice that something was deleted or restored. It stays until the window is closed, or the next
    /// time something is deleted or restored.
    undo: Option<(String, Undo)>,
    told: Option<Told>,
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
    fn new(own: Own, copy: bool, name: String) -> Self {
        let (checks, hows) = (joined(&own.steps.checks, "proof-check"), joined(&own.steps.hows, "proof-how"));
        Self { first: [name.clone(), checks.clone(), hows.clone()], own, copy, name, checks, hows, cut: [false; 2], leaving: false }
    }

    fn changed(&self) -> bool {
        [&self.name, &self.checks, &self.hows] != self.first.each_ref()
    }

    fn steps(&self) -> Option<Steps> {
        Steps { checks: read(&self.checks, "proof-check", CHECKS.len()), hows: read(&self.hows, "proof-how", HOWS.len()) }.tidy()
    }

    /// The preset to save. If the name of a preset without a name was not changed, it stays empty (shown in
    /// the language of the screen).
    fn done(&self, steps: Steps) -> Own {
        let name = if self.own.name.is_empty() && !self.copy && self.name == self.first[0] { String::new() } else { tidy_name(&self.name) };
        Own { name, steps, ..self.own.clone() }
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
            ui.spacing_mut().interact_size.y = 0.0;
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

/// The field for the name. If the name cannot be used, shows why below it. `note` is the text next to the
/// heading.
fn name_field(ui: &mut Ui, name: &mut String, note: &str, bad: Option<String>) -> egui::Response {
    let title = t!("proof-kind-name");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(theme::heading(&title));
        ui.label(theme::note(note));
    });
    ui.add_space(8.0);
    let r = widgets::text_field(ui, 320.0_f32.min(ui.available_width()), name, "", &title, bad.is_some());
    if let Some(s) = text::slice(name, 0..NAME_CHARS) {
        name.truncate(s.len());
    }
    // Keeps the numbers of the fields below unchanged when lines are added
    ui.scope(|ui| {
        if let Some(bad) = bad {
            ui.add_space(4.0);
            let r = ui.add(egui::Label::new(theme::note(bad).color(theme::DELETE_RED)).wrap());
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_live(egui::accesskit::Live::Polite));
        }
    });
    ui.add_space(16.0);
    r
}

/// Why the name cannot be used.
fn bad_name(kinds: &Kinds, name: &str, except: Option<u64>) -> Option<String> {
    let name = tidy_name(name);
    if name.is_empty() {
        return Some(t!("proof-kind-name-empty"));
    }
    kinds.used(&name, except).then(|| t!("proof-kind-name-used"))
}

/// The field to choose a preset. In the order of built-in presets, a line, and the user's presets.
pub(super) fn kind_select(ui: &mut Ui, id: &str, width: f32, kinds: &Kinds, now: Kind) -> Option<Kind> {
    let all = kinds.all();
    let label = |k: Kind| if k == kinds.usual() { t!("proof-kind-usual", name = kinds.name(k)) } else { kinds.name(k) };
    let items: Vec<(bool, String)> = all.iter().map(|k| (*k == now, label(*k))).collect();
    let width = width.min(ui.available_width());
    widgets::select_grouped(ui, id, width, &label(now), &t!("proof-kind"), &items, Sample::ALL.len()).map(|i| all[i])
}

/// The list on the left.
fn kind_list(ui: &mut Ui, kinds: &Kinds, now: Kind, opened: bool) -> Option<Act> {
    let mut act = None;
    let area = ui.max_rect();
    let (list, foot) = area.split_top_bottom_at_y(area.bottom() - 32.0);
    let mut top = ui.new_child(UiBuilder::new().max_rect(list));
    egui::ScrollArea::vertical().id_salt("pw-proof-kinds").auto_shrink(false).show(&mut top, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut rows = Vec::new();
        for (i, k) in kinds.all().into_iter().enumerate() {
            if i == 0 || i == Sample::ALL.len() {
                ui.add_space(if i == 0 { 0.0 } else { 8.0 });
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(theme::note(if i == 0 { t!("proof-kind-samples") } else { t!("proof-kind-own") }));
                });
                ui.add_space(4.0);
            }
            let tail = if k == kinds.usual() { t!("proof-kind-default") } else { String::new() };
            let r = ui.push_id(("pw-proof-kind", k), |ui| widgets::nav_item_with(ui, k == now, &kinds.name(k), &tail)).inner;
            if r.clicked() {
                act = Some(Act::Pick(k));
            }
            if r.gained_focus() || (opened && k == now) {
                r.scroll_to_me(None);
            }
            rows.push((k, r.id));
        }
        // Choose with the up and down arrows
        let focused = ui.memory(|m| m.focused());
        if let Some(at) = rows.iter().position(|(_, id)| Some(*id) == focused) {
            let filter = egui::EventFilter { vertical_arrows: true, ..Default::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(rows[at].1, filter));
            let (up, down) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown)));
            let to = (at + usize::from(down)).saturating_sub(usize::from(up)).min(rows.len() - 1);
            if to != at {
                ui.memory_mut(|m| m.request_focus(rows[to].1));
                act = Some(Act::Pick(rows[to].0));
            }
        }
    });
    let mut foot = ui.new_child(UiBuilder::new().max_rect(foot.shrink2(vec2(12.0, 8.0))));
    if widgets::link(&mut foot, &t!("proof-kind-import")).clicked() {
        act = Some(Act::Import);
    }
    act
}

/// The sign that it applies.
fn mark(ui: &mut Ui, text: String) {
    let g = ui.painter().layout_no_wrap(text.clone(), egui::FontId::proportional(13.0), theme::AI_DEEP);
    let (rect, r) = ui.allocate_exact_size(g.size() + vec2(16.0, 4.0), egui::Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text.as_str()));
    ui.painter().rect_filled(rect, 4.0, theme::AI_TINT);
    ui.painter().galley(rect.min + vec2(8.0, 2.0), g, theme::AI_DEEP);
}

/// One line under the buttons. `go` is a link (blue) or a button (yellow); true when pressed.
fn told_line(ui: &mut Ui, warn: bool, text: &str, go: Option<String>) -> bool {
    let (fill, icon, color, ink) = if warn { (theme::WARN_TINT, Icon::Warn, theme::WARN, theme::WARN_INK) } else { (theme::AI_TINT, Icon::Info, theme::AI_BLUE, theme::AI_DEEP) };
    let mut hit = false;
    egui::Frame::new().fill(fill).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().interact_size.y = 0.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let right = go.as_ref().map_or(0.0, |g| 12.0 + if warn { widgets::small_button_width(ui, g) } else { widgets::link_width(ui, g) });
            let room = (ui.available_width() - right).max(80.0);
            ui.vertical(|ui| {
                ui.set_width(room);
                if warn && go.is_some() {
                    // Lines up the middle of its height with the button on the right
                    ui.add_space((theme::CONTROL_HEIGHT - 18.0) / 2.0);
                }
                let r = widgets::marked_text(ui, icon, color, theme::note(text).color(ink));
                ui.ctx().accesskit_node_builder(r.id, |n| n.set_live(egui::accesskit::Live::Polite));
            });
            if let Some(g) = &go {
                hit = if warn { widgets::small_button(ui, g).clicked() } else { widgets::link(ui, g).clicked() };
            }
        });
    });
    hit
}

/// What the window shows about the preset being looked at.
struct Shown<'a> {
    kinds: &'a Kinds,
    steps: &'a Steps,
    /// The preset used for this document.
    used: Kind,
    readability: bool,
    raw_text: &'a str,
}

impl Window {
    fn new(picked: Kind) -> Self {
        Self { picked, raw: false, draft: None, coming: None, undo: None, told: None }
    }

    /// The name, the buttons and the notice.
    fn head(&self, ui: &mut Ui, s: &Shown, wide: bool) -> Option<Act> {
        let mut act = None;
        let (k, usual) = (self.picked, s.kinds.usual());
        let marks = |ui: &mut Ui| {
            if k == s.used {
                mark(ui, t!("proof-kind-in-use"));
            }
            if k == usual {
                mark(ui, t!("proof-kind-default"));
            }
        };
        let own = if let Kind::Own(id) = k { s.kinds.find(id) } else { None };
        ui.spacing_mut().item_spacing.y = 0.0;
        if wide {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                ui.label(egui::RichText::new(s.kinds.name(k)).font(theme::bold(16.0)).color(theme::INK));
                marks(ui);
            });
            ui.add_space(4.0);
            wrapped(ui, theme::note(match own {
                Some(o) => t!("proof-kind-copy-of", name = s.kinds.name(Kind::Sample(o.base))),
                None => t!("proof-kind-sample-note"),
            }));
        } else {
            let link = t!("proof-kind-import");
            let row = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
                let mut act = kind_select(ui, "pw-proof-steps-kind", 260.0, s.kinds, k).map(Act::Pick);
                if widgets::link(ui, &link).clicked() {
                    act = Some(Act::Import);
                }
                act
            };
            let one = 260.0 + 12.0 + widgets::link_width(ui, &link) <= ui.available_width();
            act = if one { ui.horizontal(row).inner } else { ui.vertical(row).inner };
            if k == s.used || k == usual {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    marks(ui);
                });
            }
        }
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let mut press = |ui: &mut Ui, text: String, a: Act| {
                if widgets::button(ui, ButtonKind::Normal, &text).clicked() {
                    act = Some(a);
                }
            };
            if k != s.used {
                press(ui, t!("proof-kind-use"), Act::Use);
            }
            if k != usual && wide {
                press(ui, t!("proof-kind-make-default"), Act::Default);
            }
            // The items of the menu (`None` is a divider): the action, the text, and whether it can be
            // pressed
            let mut items: Vec<Option<(Act, String, bool)>> = Vec::new();
            if k != usual && !wide {
                items.push(Some((Act::Default, t!("proof-kind-make-default"), true)));
            }
            let export = (Act::Export, t!("proof-kind-export"), true);
            match own {
                None => {
                    press(ui, t!("proof-kind-copy"), Act::Copy);
                    if wide {
                        press(ui, export.1, Act::Export);
                        return;
                    }
                    items.push(Some(export));
                }
                Some(o) => {
                    press(ui, t!("proof-steps-edit"), Act::Edit);
                    let base = s.kinds.name(Kind::Sample(o.base));
                    items.push(Some((Act::Copy, t!("proof-kind-copy"), true)));
                    items.push(Some(export));
                    items.push(Some((Act::Reset, t!("proof-kind-reset", name = base), o.steps != o.base.steps())));
                    items.push(None);
                    items.push(Some((Act::Delete, t!("proof-kind-delete"), true)));
                }
            }
            let window = ui.layer_id();
            let more = widgets::menu_button(ui, &t!("proof-kind-more"));
            egui::Popup::menu(&more).frame(frame(6.0, 8)).show(|ui| {
                widgets::keep_above(ui.ctx(), window, ui.layer_id());
                theme::apply_dialog(ui.style_mut());
                let widest = items.iter().flatten().map(|(_, text, _)| widgets::button_width(ui, ButtonKind::Normal, text)).fold(180.0, f32::max);
                ui.set_width(widest);
                ui.spacing_mut().item_spacing.y = 0.0;
                for item in &items {
                    let Some((a, text, on)) = item else {
                        widgets::menu_rule(ui);
                        continue;
                    };
                    if widgets::menu_item(ui, *on, *a == Act::Delete, text, "") {
                        act = Some(*a);
                        ui.close();
                    }
                }
            });
        });
        ui.add_space(12.0);
        // Keeps the numbers of the parts below unchanged whether or not there is a notice
        ui.scope(|ui| {
            if let Some((text, _)) = &self.undo {
                if told_line(ui, false, text, Some(t!("proof-steps-reset-undo"))) {
                    act = Some(Act::Undo);
                }
                ui.add_space(if self.told.is_some() { 8.0 } else { 12.0 });
            }
            let hit = match &self.told {
                Some(Told::Done(text)) => told_line(ui, false, text, None),
                Some(Told::Bad(text)) => told_line(ui, true, text, None),
                Some(Told::NotExported) => told_line(ui, true, &t!("proof-kind-export-failed"), Some(t!("proof-kind-export-again"))),
                None => return,
            };
            if hit {
                act = Some(Act::Export);
            }
            ui.add_space(12.0);
        });
        act
    }

    /// The contents of a preset.
    fn content(&mut self, ui: &mut Ui, s: &Shown) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let names = [t!("proof-steps-view"), t!("proof-steps-raw")];
        if let Some(i) = widgets::segmented_fit(ui, usize::from(self.raw), &names.each_ref().map(String::as_str)) {
            self.raw = i == 1;
        }
        ui.add_space(12.0);
        if self.raw {
            let mut all = s.raw_text;
            let edit = egui::TextEdit::multiline(&mut all).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(12, 10));
            let r = ui.add(edit);
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(t!("proof-steps-raw")));
            ui.add_space(8.0);
            wrapped(ui, theme::note(t!("proof-steps-raw-note")));
            return;
        }
        let style = s.readability.then(|| t!("proof-how-style"));
        lines(ui, s.steps, style);
        fixed(ui, t!("proof-steps-fixed-note"));
        ui.add_space(12.0);
        let edited = s.steps.checks.iter().chain(&s.steps.hows).any(|l| matches!(l, Line::Text(_)));
        wrapped(ui, theme::note(if edited { t!("proof-steps-translated-edited") } else { t!("proof-steps-translated") }));
    }
}

/// What to look for and how to correct.
fn lines(ui: &mut Ui, steps: &Steps, more: Option<String>) {
    ui.label(theme::heading(t!("proof-steps-checks")));
    ui.add_space(8.0);
    ui.scope(|ui| bullets(ui, steps.checks.iter().map(|l| shown(l, "proof-check"))));
    ui.add_space(16.0);
    ui.label(theme::heading(t!("proof-steps-how")));
    ui.add_space(8.0);
    ui.scope(|ui| bullets(ui, steps.hows.iter().map(|l| shown(l, "proof-how")).chain(more)));
    ui.add_space(16.0);
}

fn button(kind: ButtonKind, text: &str, enabled: bool) -> FooterButton<'_> {
    FooterButton { kind, text, enabled }
}

impl App {
    pub(super) fn open_proof_steps(&mut self) {
        // Also shows presets added in another Lenpitsu window
        if let Some(path) = &self.settings_path {
            let kinds = crate::settings::Settings::load_from(path).proofread.kinds;
            if !kinds.own.is_empty() || self.proof.prefs.kinds.own.is_empty() {
                self.proof.prefs.kinds = kinds;
            }
        }
        self.proof.steps = Some(Window::new(self.proof_kind()));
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
        let mut act = None;
        if let Some(d) = w.draft.take() {
            w.draft = self.draft_window(ctx, &mut w, d);
        } else if let Some(c) = w.coming.take() {
            w.coming = self.coming_window(ctx, &mut w, c);
        } else {
            let (hit, close) = self.kinds_window(ctx, &mut w);
            if close {
                return;
            }
            act = hit;
        }
        self.proof.steps = Some(w);
        if let Some(act) = act {
            self.kind_act(act);
        }
    }

    /// The window with the list and the contents. Returns the action that was pressed, and whether to close.
    fn kinds_window(&mut self, ctx: &egui::Context, w: &mut Window) -> (Option<Act>, bool) {
        let kinds = self.proof.prefs.kinds.clone();
        w.picked = kinds.known(w.picked).unwrap_or_else(|| self.proof_kind());
        let steps = kinds.steps(w.picked);
        let raw = if w.raw { self.proof_steps_raw(&steps) } else { String::new() };
        let s = Shown { kinds: &kinds, steps: &steps, used: self.proof_kind(), readability: self.proof.prefs.readability, raw_text: &raw };
        let (title, close) = (t!("proof-steps-title"), t!("dialog-close"));
        let d = Dialog {
            id: Id::unique("pw-proof-steps"),
            title: &title,
            header: Header::Closable(&close),
            width: 840.0,
            body: Some(560.0),
            note: "",
            left_button: None,
            buttons: &[button(ButtonKind::Primary, &close, true)],
            focus_button: Some(0),
        };
        let out = show(ctx, &d, |ui, opened| {
            let full = ui.max_rect();
            let wide = full.width() >= NARROW;
            let mut act = None;
            let mut right = full;
            if wide {
                let (left, rest) = full.split_left_right_at_x(full.left() + LIST);
                right = rest;
                ui.painter().rect_filled(left, 0.0, theme::KINARI);
                ui.painter().vline(left.right(), left.y_range(), Stroke::new(1.0, theme::RULE));
                let mut nav = ui.new_child(UiBuilder::new().max_rect(left.shrink2(vec2(8.0, 12.0))));
                act = kind_list(&mut nav, &kinds, w.picked, opened);
            }
            let top = if wide { 20.0 } else { 12.0 };
            let area = Rect::from_min_max(pos2(right.left() + 24.0, right.top() + top), pos2(right.right() - 24.0, right.bottom()));
            // In a low window, the name and the buttons scroll together with the rest
            let low = area.height() < 200.0;
            let mut head = ui.new_child(UiBuilder::new().max_rect(area));
            if !low {
                act = act.or(w.head(&mut head, &s, wide));
            }
            let from = if low { area.top() } else { head.min_rect().bottom() };
            // Show the scroll bar in the right margin, not over the contents
            let rest = Rect::from_min_max(pos2(area.left(), from), pos2(area.right() + 18.0, area.bottom()));
            let mut body = ui.new_child(UiBuilder::new().max_rect(rest));
            egui::ScrollArea::vertical().id_salt(("pw-proof-steps", w.picked, w.raw)).auto_shrink(false).show(&mut body, |ui| {
                ui.set_max_width(area.width());
                ui.set_clip_rect(ui.clip_rect().expand2(vec2(8.0, 0.0)));
                if low {
                    act = act.or(w.head(ui, &s, wide));
                } else {
                    // Keeps the frame of the selected part from being cut at the top
                    ui.add_space(4.0);
                }
                w.content(ui, &s);
                ui.add_space(20.0);
            });
            act
        });
        (out.inner, out.button.is_some() || out.cancelled)
    }

    /// The actions of the window with the list.
    fn kind_act(&mut self, act: Act) {
        let kinds = self.proof.prefs.kinds.clone();
        let Some(w) = &mut self.proof.steps else { return };
        w.told = None;
        let k = w.picked;
        let own = if let Kind::Own(id) = k { kinds.find(id).cloned() } else { None };
        if matches!(act, Act::Copy | Act::Import) && kinds.full() {
            w.told = Some(Told::Bad(t!("proof-kind-full", max = Kinds::MAX)));
            return;
        }
        match act {
            Act::Pick(k) => w.picked = k,
            Act::Use => {
                let id = self.document_key();
                self.update_proofread(|p| p.kinds.choose(&id, k));
                if let Some(o) = &mut self.proof.options {
                    o.kind = k;
                }
            }
            Act::Default => self.update_proofread(|p| p.kinds.usual = k),
            Act::Copy => {
                let name = kinds.free_name(&t!("proof-kind-copy-name", name = kinds.name(k)));
                let base = match k {
                    Kind::Sample(s) => s,
                    Kind::Own(_) => own.map(|o| o.base).unwrap_or_default(),
                };
                w.draft = Some(Draft::new(Own { id: kinds.new_id(), name: String::new(), base, steps: kinds.steps(k) }, true, name));
            }
            Act::Edit => {
                if let Some(o) = own {
                    w.draft = Some(Draft::new(o, false, kinds.name(k)));
                }
            }
            Act::Export => {
                let name = kinds.name(k).replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
                let d = self.file_dialog_for(t!("file-filter-proof-steps"), &["toml"]).set_file_name(format!("{}.toml", file_stem_for(&name)));
                if let Some(path) = d.save_file() {
                    self.export_proof_steps(&path);
                }
            }
            Act::Import => {
                if let Some(path) = self.file_dialog_for(t!("file-filter-proof-steps"), &["toml"]).pick_file() {
                    self.import_proof_steps(&path);
                }
            }
            Act::Reset => {
                let Some(o) = own else { return };
                let text = t!("proof-kind-reset-done", name = kinds.name(Kind::Sample(o.base)));
                let first = Own { steps: o.base.steps(), ..o.clone() };
                w.undo = Some((text, Undo::Reset(o)));
                self.put_kind(&first);
            }
            Act::Delete => {
                let Some(o) = own else { return };
                let all = kinds.all();
                let at = all.iter().position(|x| *x == k).unwrap_or(0);
                w.picked = *all.get(at + 1).unwrap_or(&all[at.saturating_sub(1)]);
                let name = kinds.name(k);
                // Remembers what was deleted from the settings file, so that the documents that chose it in
                // other windows can be restored too
                let gone = RefCell::new(None);
                self.update_proofread(|p| {
                    if let Some(r) = p.kinds.remove(o.id) {
                        *gone.borrow_mut() = Some(r);
                    }
                });
                let usual = self.proof.prefs.kinds.usual();
                let text = if kinds.usual() == k { t!("proof-kind-deleted-default", name = name, default = kinds.name(usual)) } else { t!("proof-kind-deleted", name = name) };
                if let Some(w) = &mut self.proof.steps {
                    w.undo = gone.into_inner().map(|r| (text, Undo::Removed(r)));
                }
            }
            Act::Undo => {
                let Some((_, undo)) = w.undo.take() else { return };
                match undo {
                    Undo::Reset(o) => {
                        w.picked = Kind::Own(o.id);
                        self.put_kind(&o);
                    }
                    Undo::Removed(r) => {
                        if kinds.full() {
                            w.told = Some(Told::Bad(t!("proof-kind-full", max = Kinds::MAX)));
                            return;
                        }
                        w.picked = r.kind();
                        self.update_proofread(|p| {
                            p.kinds.restore(&r);
                        });
                    }
                }
            }
        }
    }

    /// Remembers a preset. False if it is full and could not be added.
    fn put_kind(&mut self, o: &Own) -> bool {
        self.update_proofread(|p| {
            p.kinds.put(o.clone());
        });
        self.proof.prefs.kinds.find(o.id).is_some()
    }

    /// The window for rewriting. Returns what is being written if it goes on.
    fn draft_window(&mut self, ctx: &egui::Context, w: &mut Window, mut d: Draft) -> Option<Draft> {
        let steps = d.steps();
        let except = (!d.copy).then_some(d.own.id);
        let bad = bad_name(&self.proof.prefs.kinds, &d.name, except);
        let ready = steps.is_some() && bad.is_none();
        let leaving = d.leaving;
        let title = t!("proof-steps-edit-title");
        let close = t!("dialog-close");
        let (ok, no) = if leaving { (t!("proof-steps-discard-yes"), t!("proof-steps-discard-no")) } else { (t!("proof-steps-save"), t!("confirm-cancel")) };
        let note = if leaving {
            t!("proof-steps-discard")
        } else if steps.is_none() {
            t!("proof-steps-empty")
        } else if bad.is_some() {
            String::new()
        } else if d.copy {
            t!("proof-kind-copy-save-note")
        } else {
            t!("proof-steps-save-note")
        };
        let main = if leaving { button(ButtonKind::Danger, &ok, true) } else { button(ButtonKind::Primary, &ok, ready) };
        // Enter in a field is a line break, so saving is Ctrl+Enter
        let ctrl_enter = !leaving && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Enter));
        let window = Dialog {
            id: Id::unique(("pw-proof-steps-edit", leaving)),
            title: &title,
            header: Header::Closable(&close),
            width: 640.0,
            body: None,
            note: &note,
            left_button: None,
            buttons: &[main, button(ButtonKind::Normal, &no, true)],
            focus_button: leaving.then_some(1),
        };
        let out = show(ctx, &window, |ui, opened| {
            widgets::fitted(ui, "pw-proof-steps-edit", |ui| {
                ui.add_enabled_ui(!leaving, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let opened = opened && !leaving;
                    let r = name_field(ui, &mut d.name, &t!("proof-kind-name-note"), bad);
                    if opened && d.copy {
                        r.request_focus();
                        let mut state = egui::TextEdit::load_state(ui.ctx(), r.id).unwrap_or_default();
                        let end = CCursor::new(d.name.chars().count());
                        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), end)));
                        state.store(ui.ctx(), r.id);
                    }
                    let r = field(ui, t!("proof-steps-checks"), 8, &mut d.checks, &mut d.cut[0]);
                    if opened && !d.copy {
                        r.request_focus();
                    }
                    field(ui, t!("proof-steps-how"), 4, &mut d.hows, &mut d.cut[1]);
                });
                fixed(ui, t!("proof-steps-fixed-locked"));
            });
        });
        match out.button {
            Some(0) if leaving => return None,
            Some(_) if leaving => d.leaving = false,
            None if leaving && out.cancelled => d.leaving = false,
            b if ctrl_enter || b == Some(0) => {
                if let Some(s) = steps.filter(|_| ready) {
                    let o = d.done(s);
                    // Pressing "Undo" after rewriting would lose this rewriting
                    w.undo.take_if(|(_, u)| matches!(u, Undo::Reset(x) if x.id == o.id));
                    if self.put_kind(&o) {
                        w.picked = Kind::Own(o.id);
                    } else {
                        w.told = Some(Told::Bad(t!("proof-kind-full", max = Kinds::MAX)));
                        return Some(d);
                    }
                    return None;
                }
            }
            b if b.is_some() || out.cancelled => {
                if !d.changed() {
                    return None;
                }
                d.leaving = true;
            }
            _ => {}
        }
        Some(d)
    }

    /// Exports the preset being looked at to a file.
    pub fn export_proof_steps(&mut self, path: &Path) {
        let Some(k) = self.proof.steps.as_ref().map(|w| w.picked) else { return };
        let kinds = &self.proof.prefs.kinds;
        let base = match k {
            Kind::Sample(s) => s,
            Kind::Own(id) => kinds.find(id).map(|o| o.base).unwrap_or_default(),
        };
        let file = to_file(&kinds.name(k), base, &kinds.steps(k), shown);
        let told = match write_atomic(path, file.as_bytes()) {
            Ok(()) => Told::Done(t!("proof-kind-exported", file = file_name(path))),
            Err(e) => {
                eprintln!("{}: {e}", path.display());
                Told::NotExported
            }
        };
        if let Some(w) = &mut self.proof.steps {
            w.told = Some(told);
        }
    }

    /// Reads the preset in a file and shows the window for checking. Nothing goes in yet.
    pub fn import_proof_steps(&mut self, path: &Path) {
        let file = file_name(path);
        let mut bytes = Vec::new();
        let read = std::fs::File::open(path).and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes));
        let what = match read {
            Err(_) => Err(t!("proof-kind-unreadable", file = file.as_str())),
            Ok(n) if n as u64 > MAX_FILE => Err(t!("proof-kind-not-steps", file = file.as_str())),
            Ok(_) => from_file(&bytes).map_err(|e| match e {
                BadFile::NotSteps => t!("proof-kind-not-steps", file = file.as_str()),
                BadFile::Newer => t!("proof-kind-newer", file = file.as_str()),
            }),
        };
        let kinds = &self.proof.prefs.kinds;
        let Some(w) = &mut self.proof.steps else { return };
        match what {
            Err(text) => w.told = Some(Told::Bad(text)),
            Ok(what) => {
                let wanted = if what.name.is_empty() { t!("proof-kind-unnamed") } else { what.name.clone() };
                let name = kinds.free_name(&wanted);
                let numbered = (name != wanted).then(|| name.clone());
                w.coming = Some(Coming { file, name, numbered, what, seen: false, last: (0.0, 0.0), more: false });
            }
        }
    }

    /// The window for checking before importing. Returns the preset being checked if it goes on.
    fn coming_window(&mut self, ctx: &egui::Context, w: &mut Window, mut c: Coming) -> Option<Coming> {
        let bad = bad_name(&self.proof.prefs.kinds, &c.name, None);
        let (title, close, no) = (t!("proof-kind-import-title"), t!("dialog-close"), t!("confirm-cancel"));
        let (ok, note) = if c.seen { (t!("proof-kind-import-ok"), t!("proof-kind-import-ok-note")) } else { (t!("proof-kind-import-more"), t!("proof-kind-import-more-note")) };
        let window = Dialog {
            id: Id::unique("pw-proof-steps-import"),
            title: &title,
            header: Header::Closable(&close),
            width: 640.0,
            body: None,
            note: &note,
            left_button: None,
            buttons: &[button(ButtonKind::Primary, &ok, !c.seen || bad.is_none()), button(ButtonKind::Normal, &no, true)],
            focus_button: Some(1),
        };
        let (more, was_seen) = (std::mem::take(&mut c.more), c.seen);
        let out = show(ctx, &window, |ui, _| {
            widgets::fitted_seen(ui, "pw-proof-steps-import", |ui| {
                if more {
                    // Scrolls with a little overlap, so that no line is missed
                    ui.scroll_with_delta(vec2(0.0, 24.0 - ui.clip_rect().height()));
                }
                told_line(ui, true, &t!("proof-kind-import-warn"), None);
                ui.add_space(12.0);
                if c.what.cut {
                    told_line(ui, true, &t!("proof-kind-import-cut"), None);
                    ui.add_space(12.0);
                }
                let steps = &c.what.steps;
                wrapped(ui, theme::note(t!("proof-kind-import-from", file = c.file.as_str(), checks = steps.checks.len(), hows = steps.hows.len())));
                ui.add_space(12.0);
                let same = c.numbered.as_ref() == Some(&c.name);
                name_field(ui, &mut c.name, &if same { t!("proof-kind-import-renamed") } else { t!("proof-kind-name-note") }, bad);
                lines(ui, steps, None);
                fixed(ui, t!("proof-kind-import-fixed"));
            })
        });
        // Checks whether the end was seen after the size has settled
        let (bottom, height) = out.inner;
        if !c.seen {
            if (bottom, height) == c.last && bottom + 2.0 >= height {
                c.seen = true;
            }
            if (bottom, height) != c.last {
                ctx.request_repaint();
            }
            c.last = (bottom, height);
        }
        match out.button {
            Some(0) if !was_seen => c.more = true,
            Some(0) => {
                let o = Own { id: self.proof.prefs.kinds.new_id(), name: tidy_name(&c.name), base: c.what.base, steps: c.what.steps.clone() };
                w.told = Some(if self.put_kind(&o) {
                    w.picked = Kind::Own(o.id);
                    Told::Done(t!("proof-kind-imported", name = o.name))
                } else {
                    Told::Bad(t!("proof-kind-full", max = Kinds::MAX))
                });
                return None;
            }
            b if b.is_some() || out.cancelled => return None,
            _ => {}
        }
        Some(c)
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
