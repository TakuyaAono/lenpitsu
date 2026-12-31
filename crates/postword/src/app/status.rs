//! The bar at the bottom: characters, paragraphs, writing direction, insert or overwrite, CapsLock, notices,
//! AI connection, waiting for approval, whether there are changes, and zoom.
//!
//! When there is not enough width, hides the direction, then the paragraphs (lines and sheets), then the
//! characters. If there is little room for a notice, it covers the left side only while it is shown.

use std::time::Instant;

use egui::{Rect, Sense, Ui, UiBuilder, vec2};
use pw_core::command::{CommandId, ids};
use pw_i18n::t;
use pw_mcp::ListenState;
use pw_ui::theme;
use pw_ui::widgets::{self, Icon, StatusLook};

use super::{App, ImeStatus, SettingsTab, files::Pending};

/// Seconds to show a notice.
const MESSAGE_SECS: f64 = 6.0;
/// If the room for a notice is narrower than this, it is shown over the left side.
const MESSAGE_MIN: f32 = 200.0;
/// Upper limit of the length at which the name of an AI app is shown (it is the name the other end gave, so
/// it can be long).
const APP_NAME_MAX: usize = 24;
/// Number of characters at which saving is likely to take more than 1 second (an estimate for when nothing
/// has been saved yet).
const SLOW_CHARS: usize = 150_000;

/// What to do when pressed.
#[derive(Clone, Copy)]
enum Act {
    Overwrite,
    Save,
    Connect,
    /// Shows the card of the proofreading.
    Proofreading,
    Proposals,
}

struct Item {
    icon: Option<Icon>,
    text: String,
    look: StatusLook,
    tip: Option<String>,
    act: Option<Act>,
}

impl Item {
    fn new(text: String) -> Self {
        Self { icon: None, text, look: StatusLook::Plain, tip: None, act: None }
    }

    fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }

    fn look(mut self, l: StatusLook) -> Self {
        self.look = l;
        self
    }

    fn tip(mut self, s: String) -> Self {
        self.tip = Some(s);
        self
    }

    fn act(mut self, a: Act) -> Self {
        self.act = Some(a);
        self
    }

    fn width(&self, ui: &Ui) -> f32 {
        widgets::status_item_width(ui, self.icon, &self.text, self.look)
    }

    fn show(&self, ui: &mut Ui) -> Option<Act> {
        let mut r = widgets::status_item(ui, self.icon, &self.text, self.look, self.act.is_some());
        if let Some(t) = &self.tip {
            r = r.on_hover_text(t);
        }
        self.act.filter(|_| r.clicked())
    }
}

/// Width when placed side by side (including the lines between).
fn total<'a>(ui: &Ui, items: impl IntoIterator<Item = &'a Item>) -> f32 {
    let (n, w) = items.into_iter().fold((0u16, 0.0), |(n, w), i| (n + 1, w + i.width(ui)));
    w + f32::from(n.saturating_sub(1)) * widgets::STATUS_GAP
}

fn row(ui: &mut Ui, items: &[Item]) -> Option<Act> {
    let mut act = None;
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            widgets::status_rule(ui);
        }
        act = item.show(ui).or(act);
    }
    act
}

/// A save that is not done at once, but starts after showing "Saving".
pub(super) struct Saving {
    pub path: std::path::PathBuf,
    pub reflow_only: bool,
    pub then: Option<Pending>,
    /// Overwrites, discarding what Lenpitsu cannot handle in the original file.
    pub drop_losses: bool,
    /// What to tell when saving again after getting fonts is done.
    pub got: Option<super::font_warn::Got>,
    /// "Saving" has been shown on screen.
    pub shown: bool,
}

/// Character count (footnote numbers are not counted).
pub(super) fn count_chars(doc: &pw_model::Document) -> usize {
    doc.blocks().iter().map(|b| b.len() - b.footnotes().len()).sum()
}

impl App {
    /// The bar at the bottom. Returns the command that was pressed.
    pub(super) fn status_bar(&mut self, ui: &mut Ui) -> Option<CommandId> {
        let now = self.start.elapsed().as_secs_f64();
        let msg = self.message.as_ref().filter(|(_, t, _)| now - t < MESSAGE_SECS).map(|(m, _, warn)| (m.clone(), *warn));
        let mut act = None;
        egui::Panel::bottom("pw-status")
            .frame(egui::Frame::new().fill(theme::KINARI).inner_margin(egui::Margin::symmetric(4, 1)))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), widgets::STATUS_HEIGHT), Sense::hover());
                let right = self.status_right();
                let right_w = total(ui, &right);
                let mut left = self.status_left();
                let room = area.width() - right_w - widgets::STATUS_GAP;
                // Hides the direction, then the paragraphs (lines and sheets), then the characters
                for hide in [2, 1, 0] {
                    if total(ui, left.iter().map(|l| &l.1)) <= room {
                        break;
                    }
                    left.retain(|(rank, _)| *rank != Some(hide));
                }
                let left: Vec<Item> = left.into_iter().map(|l| l.1).collect();
                let left_w = total(ui, &left);
                let inner = |ui: &mut Ui, rect: Rect, add: &mut dyn FnMut(&mut Ui)| {
                    let layout = egui::Layout::left_to_right(egui::Align::Center);
                    add(&mut ui.new_child(UiBuilder::new().max_rect(rect).layout(layout)));
                };
                let mut hide_left = false;
                if let Some((text, warn)) = msg {
                    let beside = room - left_w - widgets::STATUS_GAP;
                    hide_left = beside < MESSAGE_MIN;
                    let from = if hide_left { area.left() } else { area.left() + left_w };
                    let rect = Rect::from_x_y_ranges(from..=(area.left() + room).max(from), area.y_range());
                    inner(ui, rect, &mut |ui| {
                        if !hide_left {
                            widgets::status_rule(ui);
                        }
                        ui.add_space(6.0);
                        if warn {
                            let i = Icon::Warn;
                            let (r, _) = ui.allocate_exact_size(i.size(), Sense::hover());
                            i.paint(ui.painter(), r.min, theme::WARN);
                            ui.add_space(5.0);
                        }
                        let ink = if warn { theme::WARN_INK } else { theme::AI_BLUE };
                        // If it is long, ends it with "…" so that it does not cover the items on the right
                        ui.add(egui::Label::new(egui::RichText::new(&text).size(12.0).color(ink)).truncate());
                    });
                }
                if !hide_left {
                    inner(ui, Rect::from_min_size(area.min, vec2(left_w, area.height())), &mut |ui| act = row(ui, &left).or(act));
                }
                let from = (area.right() - right_w).max(area.left());
                inner(ui, Rect::from_x_y_ranges(from..=area.right(), area.y_range()), &mut |ui| act = row(ui, &right).or(act));
            });
        if let Some(wait) = self.ai.next_expiry(Instant::now()) {
            ui.ctx().request_repaint_after(wait);
        }
        if let Some(s) = &mut self.saving {
            s.shown = true;
            ui.ctx().request_repaint();
        }
        match act? {
            Act::Overwrite => {
                self.set_overwrite(!self.canvas.overwrite());
                self.canvas.focus();
                None
            }
            Act::Save => Some(ids::SAVE),
            Act::Connect => {
                self.commit_ime();
                self.open_settings(SettingsTab::Connect);
                None
            }
            Act::Proofreading => {
                self.show_proposal_list(true);
                None
            }
            Act::Proposals => {
                // The command of the proposal list shows and hides it, so it is opened from the closed state
                // (if it is open, it stays open)
                self.show_proposals = false;
                Some(ids::VIEW_PROPOSALS)
            }
        }
    }

    /// The left side. The numbers are the order of hiding when narrow (larger ones first. `None` is never
    /// hidden).
    fn status_left(&self) -> Vec<(Option<u8>, Item)> {
        let doc = self.session.doc();
        let writing = self.page_view.is_none();
        let chars = count_chars(doc);
        let sheets = self.canvas.sheet_counts(doc).filter(|_| writing);
        let selected = sheets.map_or(0, |_| pw_canvas::edit::selected_len(doc, self.canvas.selection()));
        let count = if selected > 0 { t!("status-selected", selected = selected, count = chars) } else { t!("status-chars", count = chars) };
        let mut v = vec![(Some(0), Item::new(count))];
        match sheets {
            Some((lines, total, page)) => {
                v.push((Some(1), Item::new(t!("status-lines", count = lines))));
                v.push((Some(1), Item::new(t!("status-sheet", total = total, page = page))));
            }
            None => v.push((Some(1), Item::new(t!("status-paragraphs", count = doc.blocks().len() - usize::from(doc.toc().is_some()))))),
        }
        let mode = match (writing, doc.mode) {
            (true, pw_model::Mode::Yokogaki) => t!("status-mode-yokogaki"),
            (true, pw_model::Mode::Genko) => t!("status-mode-genko"),
            (false, pw_model::Mode::Yokogaki) => t!("status-mode-pages"),
            (false, pw_model::Mode::Genko) => t!("status-mode-pages-genko"),
        };
        v.push((Some(2), Item::new(mode)));
        if writing {
            let i = if self.canvas.overwrite() {
                Item::new(t!("status-overwrite")).look(StatusLook::On).tip(t!("status-overwrite-tip"))
            } else {
                Item::new(t!("status-insert")).tip(t!("status-insert-tip"))
            };
            v.push((None, i.act(Act::Overwrite)));
        }
        if self.caps {
            v.push((None, Item::new(t!("status-caps")).look(StatusLook::Tinted).tip(t!("status-caps-tip"))));
        }
        if matches!(self.ime_status, ImeStatus::TsfFailed(_)) {
            v.push((None, Item::new(t!("status-no-ime")).icon(Icon::Warn).look(StatusLook::Warn).tip(self.ime_status.text())));
        }
        v
    }

    fn status_right(&self) -> Vec<Item> {
        let mut v = vec![self.status_ai()];
        if let Some((done, total)) = self.proof.progress() {
            v.push(Item::new(t!("proof-status", done = done, total = total)).look(StatusLook::Blue).act(Act::Proofreading));
        }
        let pending = self.ai.queue.pending_count();
        if pending > 0 {
            v.push(Item::new(t!("status-pending", count = pending)).look(StatusLook::Blue).act(Act::Proposals));
        }
        v.push(self.status_saved());
        let zoom = self.page_view.as_ref().map_or(self.canvas.zoom(), |v| v.zoom());
        v.push(Item::new(format!("{:.0}%", zoom * 100.0)));
        v
    }

    fn status_ai(&self) -> Item {
        if let Some(ListenState::Failed(_)) = self.ai.listen_state() {
            return Item::new(t!("status-ai-failed")).icon(Icon::Warn).look(StatusLook::Warn).tip(t!("status-ai-failed-tip")).act(Act::Connect);
        }
        let apps = self.ai.apps(Instant::now());
        let policy = self.ai.policy.label();
        let text = match &apps[..] {
            [] => {
                return Item::new(t!("status-ai-none")).icon(Icon::DotOff).tip(t!("status-ai-none-tip")).act(Act::Connect);
            }
            [a] => t!("status-ai-one", app = short(&a.0), policy = policy),
            _ => t!("status-ai-many", count = apps.len(), policy = policy),
        };
        Item::new(text).icon(Icon::DotOn).tip(connected_tip(&apps)).act(Act::Connect)
    }

    fn status_saved(&self) -> Item {
        let file = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string());
        if self.saving.is_some() {
            return Item::new(t!("status-saving"));
        }
        match (file, self.is_dirty()) {
            (Some(f), false) => Item::new(t!("status-saved")).icon(Icon::Saved).tip(t!("status-saved-tip", file = f)),
            (Some(f), true) => {
                Item::new(t!("status-changed")).icon(Icon::Pencil).look(StatusLook::On).tip(t!("status-changed-tip", file = f)).act(Act::Save)
            }
            (None, true) => {
                Item::new(t!("status-changed")).icon(Icon::Pencil).look(StatusLook::On).tip(t!("status-changed-new-tip")).act(Act::Save)
            }
            (None, false) => Item::new(t!("status-never-saved")).icon(Icon::NoFile).tip(t!("status-never-saved-tip")).act(Act::Save),
        }
    }

    /// Switches to overwrite, or back to insert.
    pub fn set_overwrite(&mut self, on: bool) {
        self.canvas.set_overwrite(on);
        // After switching back, removes the notice that it was switched to overwrite
        if !on && self.message.as_ref().is_some_and(|m| m.0 == t!("status-overwrite-on")) {
            self.message = None;
        }
    }

    /// Switched with the Insert key. Tells only when it became overwrite (so that characters are not lost by
    /// pressing it unnoticed).
    pub(super) fn overwrite_key(&mut self) {
        let on = self.canvas.overwrite();
        self.set_overwrite(on);
        if on {
            self.notify(t!("status-overwrite-on"));
        }
    }

    /// Whether CapsLock is on (for tests and screenshots. With a window, it is checked every frame).
    pub fn set_caps_lock(&mut self, on: bool) {
        self.caps = on;
    }

    /// Checks CapsLock while the window is in front.
    pub(super) fn watch_caps_lock(&mut self, ctx: &egui::Context) {
        #[cfg(windows)]
        if self.hwnd.is_some() && ctx.input(|i| i.focused) {
            use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL};
            // SAFETY: the only argument is the number of a key, and nothing is written
            self.caps = unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) } & 1 != 0;
        }
        #[cfg(not(windows))]
        let _ = ctx;
    }

    /// Sets the seconds the previous save took (for tests).
    pub fn set_last_save_secs(&mut self, secs: f32) {
        self.save_secs = Some(secs);
    }

    /// Whether saving is likely to take more than 1 second (by the length of the previous save. If there is
    /// none yet, estimated from the number of characters).
    pub(super) fn saves_slowly(&self) -> bool {
        match self.save_secs {
            Some(s) => s > 1.0,
            None => self.session.doc().blocks().iter().map(|b| b.len()).sum::<usize>() > SLOW_CHARS,
        }
    }
}

fn short(name: &str) -> String {
    if name.chars().count() <= APP_NAME_MAX {
        return name.to_string();
    }
    name.chars().take(APP_NAME_MAX - 1).chain(['…']).collect()
}

/// Description of the connected AI apps.
fn connected_tip(apps: &[(String, Option<Instant>)]) -> String {
    let last = apps.iter().filter_map(|a| Some((&a.0, a.1?))).max_by_key(|a| a.1);
    let when = |t: Instant| crate::ai::ago(t.elapsed().as_secs());
    let (names, one) = match apps {
        [a] => (a.0.clone(), true),
        [head @ .., b] => {
            let a = head.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(&t!("status-ai-list"));
            (t!("status-ai-and", a = a, b = b.0.as_str()), false)
        }
        [] => return String::new(),
    };
    match last {
        None if one => t!("status-ai-one-tip", app = names),
        None => t!("status-ai-many-tip", apps = names),
        Some((_, t)) if one => t!("status-ai-one-used-tip", app = names, when = when(t)),
        Some((a, t)) => t!("status-ai-many-used-tip", apps = names, app = a.as_str(), when = when(t)),
    }
}
