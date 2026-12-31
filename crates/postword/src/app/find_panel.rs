//! "Find" and "Replace". A list on the right rather than a window, because it is used while looking at the
//! text.

use std::collections::HashSet;

use egui::{Align, Key, Modifiers, Rect, Sense, Stroke, Ui, pos2, vec2};
use pw_canvas::Reveal;
use pw_canvas::find::{self, Finder, Hit, Options};
use pw_i18n::t;
use pw_model::{BlockId, BlockKind, Document, Position, Selection, text};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;

/// Seconds from the end of typing to the start of the search.
const WAIT: f64 = 0.15;
/// Seconds to show that the search went back to the start.
const NOTE: f64 = 3.0;
/// Upper limit of selected characters put into the box when it opens.
const LONGEST: usize = 100;
/// Heights of the headings and rows of the list.
const HEAD: f32 = 28.0;
const ROW: f32 = 34.0;
/// Upper limit of the characters shown before and after in a row.
const AROUND: usize = 60;

/// One row of the list.
enum Row {
    /// A heading, and the number found under it.
    Head(String, usize),
    /// Number of the place.
    Hit(usize),
}

/// State of "Find". The words and the way of searching are remembered after closing.
#[derive(Default)]
pub(super) struct Find {
    open: bool,
    word: String,
    with: String,
    options: Options,
    options_open: bool,
    replace_open: bool,
    finder: Finder,
    /// The words, way of searching and document version of the results shown now.
    found: Option<(String, Options, u64)>,
    hits: Vec<Hit>,
    at: usize,
    rows: Vec<Row>,
    /// Tops of the rows (the last is the whole height).
    tops: Vec<f32>,
    /// Which check mark "turn off … to find" is about (0 is upper and lower case, 1 is full and half width),
    /// and the count.
    hint: Option<(usize, usize)>,
    /// When the words in the box changed.
    typed: Option<f64>,
    /// During Japanese conversion.
    composing: bool,
    /// While typing, the nearest place after here is shown.
    from: Option<Position>,
    /// Top of the view when the list was opened. If finding moved the view, it is put back on closing.
    top: Option<Position>,
    peeked: bool,
    /// The current place was settled with Enter or a button.
    moved: bool,
    /// That it wrapped at an end (true if it went back to the start), and when.
    turned: Option<(bool, f64)>,
    /// Move to the "Find this" box next.
    focus: bool,
    /// Scroll the list so that the current place is visible.
    follow: bool,
    word_id: Option<egui::Id>,
    with_id: Option<egui::Id>,
    /// In the previous frame, the focus was inside this list.
    inside: bool,
    /// Height in the previous frame of the part above the list.
    head: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Close,
    Step(bool),
    Go(usize),
    ToggleReplace,
    One,
    All,
}

impl Find {
    pub(super) fn replacing(&self) -> bool {
        self.open && self.replace_open
    }

    /// The document was changed for another. Only the words are kept.
    pub(super) fn next_document(&mut self) {
        *self = Self { word: std::mem::take(&mut self.word), with: std::mem::take(&mut self.with), options: self.options, ..Self::default() };
    }

    fn places(&self) -> Vec<(BlockId, std::ops::Range<usize>)> {
        self.hits.iter().map(|h| (h.block.clone(), h.range.clone())).collect()
    }

    /// Rebuilds the rows of the list.
    fn arrange(&mut self, doc: &Document) {
        self.rows.clear();
        let mut hits = self.hits.iter().enumerate().peekable();
        let mut title = None;
        let mut head: Option<usize> = None;
        for b in doc.blocks() {
            if let BlockKind::Heading(_) = b.kind() {
                let label = b.label();
                title = Some(if label.trim().is_empty() { t!("outline-empty-heading") } else { label });
                head = None;
            }
            while let Some((i, _)) = hits.next_if(|(_, h)| h.block == b.id) {
                let at = *head.get_or_insert_with(|| {
                    self.rows.push(Row::Head(title.clone().unwrap_or_else(|| t!("find-start")), 0));
                    self.rows.len() - 1
                });
                if let Row::Head(_, n) = &mut self.rows[at] {
                    *n += 1;
                }
                self.rows.push(Row::Hit(i));
            }
            if hits.peek().is_none() {
                break;
            }
        }
        self.tops.clear();
        let mut y = 0.0;
        for r in &self.rows {
            self.tops.push(y);
            y += if matches!(r, Row::Head(..)) { HEAD } else { ROW };
        }
        self.tops.push(y);
    }
}

/// The place at `at`, or the first one after it.
fn first_from(doc: &Document, hits: &[Hit], block: &BlockId, order: (usize, usize)) -> Option<usize> {
    let index: std::collections::HashMap<&BlockId, usize> = doc.blocks().iter().enumerate().map(|(i, b)| (&b.id, i)).collect();
    let key = (*index.get(block)?, order);
    let i = hits.partition_point(|h| index.get(&h.block).is_some_and(|i| (*i, h.order()) < key));
    (i < hits.len()).then_some(i)
}

impl App {
    pub(super) fn find_shown(&self) -> bool {
        self.find.open
    }

    /// Shows "Find" (or "Replace" if `replace`). If it is already shown, changes only what is folded.
    pub(super) fn open_find(&mut self, replace: bool) {
        if !self.find.open {
            self.show_fonts(false);
            self.show_history(false);
            self.show_proposals = false;
            let doc = self.session.doc();
            let sel = self.canvas.selection().clone();
            let (a, z) = pw_canvas::edit::ordered(doc, &sel);
            if a.block == z.block
                && a.offset < z.offset
                && z.offset - a.offset <= LONGEST
                && let Some(s) = doc.block(&a.block).and_then(|b| text::slice(b.text(), a.offset..z.offset))
                && !s.contains(pw_model::OBJECT)
            {
                self.find.word = s.to_string();
            }
            let f = &mut self.find;
            f.open = true;
            f.found = None;
            f.moved = false;
            f.peeked = false;
            f.turned = None;
            f.from = Some(a);
            f.top = Some(self.canvas.top_in_view(doc));
            f.options_open = false;
        }
        self.find.focus = true;
        self.set_replacing(replace);
    }

    fn set_replacing(&mut self, on: bool) {
        self.find.replace_open = on;
        // Text cannot be rewritten on the pages
        if on && self.page_view.is_some() {
            self.search(false);
            let at = self.find.hits.get(self.find.at).map(|h| Position::new(h.block.clone(), h.range.start));
            self.find.moved |= at.is_some();
            self.close_page_view(at);
        }
    }

    /// Closes. If `back`, returns to the text (false when only switching to another list).
    pub(super) fn close_find(&mut self, back: bool) {
        if !self.find.open {
            return;
        }
        self.find.open = false;
        self.canvas.set_spots(Vec::new(), None);
        if let Some(v) = &mut self.page_view {
            v.set_marks(Vec::new(), None);
        }
        if back {
            if self.find.moved {
                if let Some(h) = self.find.hits.get(self.find.at) {
                    let at = |o| Position::new(h.block.clone(), o);
                    let sel = Selection { anchor: at(h.range.start), focus: at(h.range.end) };
                    self.canvas.set_selection(self.session.doc(), sel);
                }
            } else if self.find.peeked
                && let Some(p) = self.find.top.take()
            {
                match &mut self.page_view {
                    Some(v) => v.go_to_place(p),
                    None => self.canvas.reveal(Reveal::Top(p)),
                }
            }
            // So that proposals that arrive while it is open are not missed
            self.show_proposals = self.ai.queue.wants_attention();
            self.canvas.focus();
        }
        self.find.hits = Vec::new();
        self.find.rows = Vec::new();
        self.find.found = None;
    }

    /// Searches again if the words or the document changed. `typed` is for a search caused by typing (shows
    /// the nearest place).
    fn search(&mut self, typed: bool) {
        let doc = self.session.doc();
        let f = &mut self.find;
        let now = (f.word.clone(), f.options, doc.rev());
        if f.found.as_ref() == Some(&now) {
            return;
        }
        let same_word = f.found.as_ref().is_some_and(|o| o.0 == now.0 && o.1 == now.1);
        let old = f.hits.get(f.at).map(|h| (h.block.clone(), h.order()));
        f.hits = f.finder.find(doc, &f.word, f.options);
        f.hint = None;
        if f.hits.is_empty() && !f.word.is_empty() {
            let without = [Options { case: false, ..f.options }, Options { width: false, ..f.options }];
            let counts = without.iter().enumerate().filter(|(_, o)| **o != f.options);
            let found = counts.map(|(i, o)| (i, Finder::default().find(doc, &f.word, *o).len()));
            f.hint = found.filter(|h| h.1 > 0).max_by_key(|h| h.1);
        }
        let from = match (same_word, old) {
            (true, Some((b, o))) => first_from(doc, &f.hits, &b, o).or(f.hits.len().checked_sub(1)),
            _ => f.from.as_ref().and_then(|p| first_from(doc, &f.hits, &p.block, (p.offset, 0))),
        };
        f.at = from.unwrap_or(0);
        f.arrange(doc);
        f.follow = true;
        f.found = Some(now);
        f.typed = None;
        if !same_word {
            f.turned = None;
        }
        self.show_marks();
        if typed && !same_word && !self.find.hits.is_empty() {
            self.find.peeked = true;
            self.look_at_hit();
        }
    }

    /// Colors the places found, in the text or on the pages.
    pub(super) fn show_marks(&mut self) {
        let f = &self.find;
        let now = (!f.hits.is_empty()).then_some(f.at);
        if let Some(v) = &mut self.page_view {
            v.set_marks(f.places(), now);
        }
        self.canvas.set_spots(f.places(), now);
    }

    /// Shows the current place.
    fn look_at_hit(&mut self) {
        let Some(h) = self.find.hits.get(self.find.at) else { return };
        let p = Position::new(h.block.clone(), h.range.start);
        match &mut self.page_view {
            Some(v) => v.show_place(p),
            None => self.canvas.reveal(Reveal::Near(p)),
        }
    }

    /// Makes number `i` the "current place".
    fn go_to_hit(&mut self, i: usize) {
        let Some(h) = self.find.hits.get(i) else { return };
        let p = Position::new(h.block.clone(), h.range.start);
        self.find.at = i;
        self.find.moved = true;
        self.find.follow = true;
        self.find.from = Some(p.clone());
        self.canvas.set_selection(self.session.doc(), Selection::caret(p));
        self.show_marks();
        self.look_at_hit();
    }

    /// To the next (`on`) or the previous one. Wraps at the ends.
    pub(super) fn step_find(&mut self, on: bool) {
        self.search(false);
        let n = self.find.hits.len();
        if n == 0 {
            return;
        }
        let at = self.find.at;
        let to = if on { (at + 1) % n } else { (at + n - 1) % n };
        let turned = if on { to <= at } else { to >= at };
        self.find.turned = turned.then(|| (on, self.start.elapsed().as_secs_f64()));
        self.go_to_hit(to);
    }

    /// Paragraphs with a rewrite or a deletion waiting for approval (a proposal that only adds after the
    /// paragraph can be used even if the text changes).
    fn blocked(&self) -> HashSet<BlockId> {
        use pw_core::{EditKind, EditState};
        let edits = self.ai.queue.proposals().iter().flat_map(|p| &p.edits);
        edits
            .filter(|e| e.state == EditState::Pending && matches!(e.edit.kind, EditKind::Replace | EditKind::Delete))
            .filter_map(|e| e.edit.target.clone())
            .collect()
    }

    /// Replaces the current place and goes on to the next.
    fn replace_one(&mut self) {
        // Put in the characters being converted first (putting them in after the search would shift the
        // places)
        self.commit_ime();
        self.search(false);
        let Some(h) = self.find.hits.get(self.find.at).cloned() else { return };
        let (sel, now, with) = (self.canvas.selection().clone(), self.now_ms(), self.find.with.clone());
        let done = match find::replace(&mut self.session, &sel, std::slice::from_ref(&h), &with, &HashSet::new(), now) {
            Ok(d) => d,
            Err(e) => return self.warn(e.to_string()),
        };
        if done.refused > 0 {
            return self.warn(t!("find-refused"));
        }
        if done.rubies > 0 {
            self.notify(t!("find-replaced-ruby", count = done.count, ruby = done.rubies));
        }
        // Looks for the next one after the characters that were put in
        let n = text::grapheme_len(&with);
        let after = match &h.reading {
            Some((_, part)) => (h.range.start, part.start + n + 1),
            None => (h.range.start + n, 0),
        };
        self.search(false);
        let next = first_from(self.session.doc(), &self.find.hits, &h.block, after);
        self.find.turned = (next.is_none() && !self.find.hits.is_empty()).then(|| (true, self.start.elapsed().as_secs_f64()));
        self.find.moved = true;
        if self.find.hits.is_empty() {
            self.show_marks();
        } else {
            self.go_to_hit(next.unwrap_or(0));
        }
    }

    /// Replaces every place found (paragraphs with proposals waiting for approval are left).
    pub(super) fn replace_all(&mut self) {
        self.commit_ime();
        self.search(false);
        let skip = self.blocked();
        let left = self.find.hits.iter().filter(|h| skip.contains(&h.block)).count();
        let (sel, now) = (self.canvas.selection().clone(), self.now_ms());
        let done = match find::replace(&mut self.session, &sel, &self.find.hits, &self.find.with, &skip, now) {
            Ok(d) => d,
            Err(e) => return self.warn(e.to_string()),
        };
        self.canvas.set_selection(self.session.doc(), sel);
        if done.count == 0 && done.refused > 0 {
            self.warn(t!("find-refused"));
        } else {
            self.notify(match (left, done.rubies) {
                (0, 0) => t!("find-replaced", count = done.count),
                (_, 0) => t!("find-replaced-left", count = done.count, left = left),
                (0, r) => t!("find-replaced-ruby", count = done.count, ruby = r),
                (_, r) => t!("find-replaced-left-ruby", count = done.count, left = left, ruby = r),
            });
        }
        // So that Ctrl+Z can undo it right away
        self.canvas.focus();
    }

    /// The focus is on a button or a row in the list (not counting text boxes).
    pub(super) fn on_find_button(&self, ctx: &egui::Context) -> bool {
        self.find.open && self.find.inside && !ctx.text_edit_focused()
    }

    pub(super) fn find_panel_body(&mut self, ui: &mut Ui) {
        let clock = self.start.elapsed().as_secs_f64();
        let panel = ui.max_rect().expand(10.0);
        theme::apply_dialog(ui.style_mut());
        let mut act = None;

        // Does not search for words being converted. Enter and Esc during conversion belong to the conversion
        let in_field = ui.ctx().text_edit_focused() && self.find.inside;
        let ime = ui.input(|i| {
            i.events.iter().filter_map(|e| if let egui::Event::Ime(e) = e { Some(e.clone()) } else { None }).collect::<Vec<_>>()
        });
        let was = self.find.composing;
        for e in &ime {
            self.find.composing = matches!(e, egui::ImeEvent::Preedit { text, .. } if !text.is_empty());
        }
        self.find.composing &= in_field;
        let busy = was || self.find.composing;
        if self.find.inside && !busy {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                act = Some(Act::Close);
            }
            let focused = ui.memory(|m| m.focused());
            if focused.is_some() && focused == self.find.word_id {
                for (m, on) in [(Modifiers::SHIFT, false), (Modifiers::NONE, true)] {
                    if ui.input_mut(|i| i.consume_key(m, Key::Enter)) {
                        act = Some(Act::Step(on));
                    }
                }
            } else if focused.is_some() && focused == self.find.with_id && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                act = Some(Act::One);
            }
        } else if self.find.inside {
            // Passing it to the box would take the focus away in the middle of conversion
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        }

        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(theme::heading(t!("find-title")));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, Icon::Close, &t!("dialog-close")).clicked() {
                    act = Some(Act::Close);
                }
            });
        });
        ui.add_space(4.0);
        // Searches at once if it was just opened, or if the document or the way of searching changed and the
        // words did not
        let settled = self.find.found.as_ref().is_none_or(|o| o.0 == self.find.word);
        if settled && !self.find.composing {
            self.search(self.find.found.is_none());
        }
        let blocked = self.blocked();
        let full = ui.available_height();
        // When not even 2 rows of the list fit, the whole panel scrolls
        let low = full - self.find.head < HEAD + ROW * 2.0 && self.find.head > 0.0;
        // Stays in the box when it changes to the scrolling form (the widget ids are the same wherever it is
        // placed)
        let cards = |s: &mut Self, ui: &mut Ui, act: &mut Option<Act>| {
            let fixed = egui::UiBuilder::new().scope_id(egui::Id::unique("pw-find-cards"));
            ui.scope_builder(fixed, |ui| s.find_cards(ui, &blocked, act));
        };
        let list = |s: &mut Self, ui: &mut Ui, act: &mut Option<Act>| {
            if !s.find.hits.is_empty() {
                s.find_list(ui, &blocked, act);
            }
        };
        if low {
            // Scrolling to the row of the current place would hide the box being typed in
            self.find.follow = false;
            egui::ScrollArea::vertical().id_salt("pw-find-all").auto_shrink([false, true]).show(ui, |ui| {
                cards(self, ui, &mut act);
                list(self, ui, &mut act);
            });
        } else {
            cards(self, ui, &mut act);
            let rule = egui::Frame::new().fill(theme::PAPER).corner_radius(8);
            if !self.find.hits.is_empty() {
                let r = rule.show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("pw-find-list").auto_shrink([false, true]).show(ui, |ui| list(self, ui, &mut act));
                });
                ui.painter().rect_stroke(r.response.rect, 8, Stroke::new(1.0, theme::RULE), egui::StrokeKind::Inside);
            }
        }

        // Searches a little after typing ends
        let changed = self.find.found.as_ref().is_some_and(|o| o.0 != self.find.word);
        if changed && !self.find.composing {
            let left = WAIT - (clock - self.find.typed.unwrap_or(clock));
            if left <= 0.0 {
                self.search(true);
                ui.ctx().request_repaint();
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
            }
        }
        if let Some((_, at)) = self.find.turned {
            let left = NOTE - (clock - at);
            if left <= 0.0 {
                self.find.turned = None;
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left.max(0.0)));
        }
        let focused = ui.memory(|m| m.focused());
        self.find.inside = focused.and_then(|id| ui.ctx().read_response(id)).is_some_and(|r| panel.contains(r.rect.center()));
        match act {
            Some(Act::Close) => self.close_find(true),
            Some(Act::Step(on)) => {
                // Enter right after typing first searches for those words
                if changed {
                    self.search(true);
                    self.go_to_hit(self.find.at);
                } else {
                    self.step_find(on);
                }
            }
            Some(Act::Go(i)) => {
                self.find.turned = None;
                self.go_to_hit(i);
            }
            Some(Act::ToggleReplace) => {
                self.set_replacing(!self.find.replace_open);
                self.canvas.yield_focus();
            }
            Some(Act::One) => self.replace_one(),
            Some(Act::All) => self.replace_all(),
            None => {}
        }
        if act.is_some() {
            ui.ctx().request_repaint();
        }
    }

    /// The "Find this" and "Replace with" boxes.
    fn find_cards(&mut self, ui: &mut Ui, blocked: &HashSet<BlockId>, act: &mut Option<Act>) {
        let top = ui.cursor().top();
        let clock = self.start.elapsed().as_secs_f64();
        let card = egui::Frame::new()
            .fill(theme::PAPER)
            .corner_radius(8)
            .stroke(Stroke::new(1.0, theme::RULE))
            .inner_margin(egui::Margin::symmetric(13, 11));
        let f = &mut self.find;
        card.show(ui, |ui| {
            let w = ui.available_width();
            let hint = t!("find-word");
            let r = widgets::text_field(ui, w, &mut f.word, &hint, &hint, false);
            f.word_id = Some(r.id);
            if r.changed() {
                f.typed = Some(clock);
            }
            if std::mem::take(&mut f.focus) {
                r.request_focus();
                super::page_view::select_all(ui.ctx(), r.id, &f.word);
                self.canvas.yield_focus();
            }
            // If there is no room for the count, it goes on the next line
            let mut below = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let any = !f.hits.is_empty();
                if widgets::step_button(ui, any, Icon::Up, &t!("find-prev")).clicked() {
                    *act = Some(Act::Step(false));
                }
                if widgets::step_button(ui, any, Icon::Down, &t!("find-next")).clicked() {
                    *act = Some(Act::Step(true));
                }
                let searched = f.found.as_ref().is_some_and(|o| !o.0.is_empty());
                let count = match f.turned {
                    Some((true, _)) => t!("find-back-to-start"),
                    Some((false, _)) => t!("find-moved-to-end"),
                    None if any => t!("find-count", count = f.hits.len(), at = f.at + 1),
                    None if searched => t!("find-none"),
                    None => String::new(),
                };
                let name = t!("find-options");
                let left = ui.available_width() - widgets::trailing_disclosure_width(ui, &name) - 8.0;
                let (r, _) = ui.allocate_exact_size(vec2(left.max(0.0), theme::CONTROL_HEIGHT), Sense::hover());
                let need = ui.painter().layout_no_wrap(count.clone(), egui::FontId::proportional(13.0), theme::INK).size().x;
                if need > left {
                    below = Some(count);
                } else {
                    let mut at = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(Align::Center)));
                    at.label(theme::note(count));
                }
                if widgets::trailing_disclosure(ui, f.options_open, &name).clicked() {
                    f.options_open = !f.options_open;
                }
            });
            if let Some(count) = below {
                ui.add(egui::Label::new(theme::note(count)).wrap());
            }
            if f.options_open {
                ui.spacing_mut().item_spacing.y = 0.0;
                let o = &mut f.options;
                for (on, name) in [(&mut o.case, t!("find-case")), (&mut o.width, t!("find-width")), (&mut o.reading, t!("find-reading"))] {
                    if widgets::checkbox(ui, *on, &name).clicked() {
                        *on = !*on;
                        ui.ctx().request_repaint();
                    }
                }
            }
            if let Some((i, n)) = f.hint {
                ui.add_space(4.0);
                let name = if i == 0 { t!("find-case") } else { t!("find-width") };
                widgets::marked_text(ui, Icon::Info, theme::AI_BLUE, theme::note(t!("find-turn-off", option = name, count = n)));
            }
        });
        ui.add_space(4.0);
        card.show(ui, |ui| {
            let w = ui.available_width();
            ui.set_width(w);
            ui.horizontal(|ui| {
                if widgets::trailing_disclosure(ui, f.replace_open, &t!("find-replace")).clicked() {
                    *act = Some(Act::ToggleReplace);
                }
            });
            if !f.replace_open {
                return;
            }
            let hint = t!("find-with");
            f.with_id = Some(widgets::text_field(ui, w, &mut f.with, &hint, &hint, false).id);
            let here = f.hits.get(f.at);
            if here.is_some_and(|h| blocked.contains(&h.block)) {
                widgets::icon_text(ui, Icon::Warn, theme::WARN, theme::note(t!("find-suggestion-warn")).color(theme::WARN_INK));
            }
            let empty = f.with.is_empty();
            let one = if empty { t!("find-delete") } else { t!("find-replace") };
            let all = if empty { t!("find-delete-all") } else { t!("find-replace-all") };
            let can_all = f.hits.iter().any(|h| !blocked.contains(&h.block));
            let need = widgets::button_width(ui, ButtonKind::Primary, &one) + widgets::button_width(ui, ButtonKind::Normal, &all) + 8.0;
            let mut buttons = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if widgets::button_enabled(ui, here.is_some(), ButtonKind::Primary, &one).clicked() {
                    *act = Some(Act::One);
                }
                if widgets::button_enabled(ui, can_all, ButtonKind::Normal, &all).clicked() {
                    *act = Some(Act::All);
                }
            };
            if need <= w {
                ui.horizontal(|ui| {
                    ui.add_space(w - need);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    buttons(ui);
                });
            } else {
                ui.vertical(buttons);
            }
        });
        self.find.head = ui.cursor().top() - top;
    }

    /// The list of places found. Draws only the visible rows.
    fn find_list(&mut self, ui: &mut Ui, blocked: &HashSet<BlockId>, act: &mut Option<Act>) {
        let f = &mut self.find;
        let doc = self.session.doc();
        let total = f.tops.last().copied().unwrap_or(0.0);
        let (all, back) = ui.allocate_exact_size(vec2(ui.available_width(), total), Sense::hover());
        ui.ctx().accesskit_node_builder(back.id, |n| {
            n.set_role(egui::accesskit::Role::List);
            n.set_label(t!("find-list"));
        });
        if std::mem::take(&mut f.follow)
            && let Some(i) = f.rows.iter().position(|r| matches!(r, Row::Hit(i) if *i == f.at))
        {
            // If it is right under a heading, shows the heading too
            let first = if matches!(f.rows[i - 1], Row::Head(..)) { i - 1 } else { i };
            let r = Rect::from_min_max(pos2(all.left(), all.top() + f.tops[first]), pos2(all.right(), all.top() + f.tops[i + 1]));
            ui.scroll_to_rect_animation(r, None, egui::style::ScrollAnimation::none());
        }
        let seen = ui.clip_rect().intersect(all);
        let from = f.tops.partition_point(|y| all.top() + y <= seen.top()).saturating_sub(1);
        let p = ui.painter().clone();
        let small = egui::FontId::proportional(12.0);
        for (i, row) in f.rows.iter().enumerate().skip(from) {
            let r = Rect::from_min_max(pos2(all.left(), all.top() + f.tops[i]), pos2(all.right(), all.top() + f.tops[i + 1]));
            if r.top() >= seen.bottom() {
                break;
            }
            let hit = match row {
                Row::Head(title, n) => {
                    p.rect_filled(r.shrink2(vec2(1.0, 0.0)), 0, theme::FOOTER);
                    if i > 0 {
                        p.hline(r.x_range(), r.top(), Stroke::new(1.0, theme::RULE));
                    }
                    let n = p.layout_no_wrap(n.to_string(), small.clone(), theme::INK_SOFT);
                    let mut job = egui::text::LayoutJob::simple_singleline(title.clone(), small.clone(), theme::INK_SOFT);
                    job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - 40.0 - n.size().x).max(20.0));
                    let g = p.layout_job(job);
                    p.galley(pos2(r.right() - 14.0 - n.size().x, r.center().y - n.size().y / 2.0), n, theme::INK_SOFT);
                    p.galley(pos2(r.left() + 14.0, r.center().y - g.size().y / 2.0), g, theme::INK_SOFT);
                    continue;
                }
                Row::Hit(n) => *n,
            };
            let h = &f.hits[hit];
            let Some(b) = doc.block(&h.block) else { continue };
            let resp = ui.interact(r, ui.scope_id().with(("find-row", hit)), Sense::click());
            let here = hit == f.at;
            if here || resp.hovered() {
                p.rect_filled(r.shrink2(vec2(1.0, 0.0)), 0, if here { theme::AI_TINT } else { theme::KINARI });
            }
            if here {
                p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0, theme::AI_BLUE);
            }
            // The mark on the right
            let mut tags = Vec::new();
            if let Some((t, _)) = &h.reading {
                tags.push(t.clone());
            }
            if b.kind().cell().is_some() {
                tags.push(t!("find-table"));
            }
            if blocked.contains(&b.id) {
                tags.push(t!("find-suggestion"));
            }
            let mut right = r.right() - 12.0;
            for t in tags.iter().rev() {
                let mut job = egui::text::LayoutJob::simple_singleline(t.clone(), egui::FontId::proportional(11.0), theme::INK_SOFT);
                job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() * 0.35);
                let g = p.layout_job(job);
                let tag = Rect::from_min_max(pos2(right - g.size().x - 12.0, r.center().y - 10.0), pos2(right, r.center().y + 10.0));
                p.rect(tag, 4, theme::PAPER, Stroke::new(1.0, theme::RULE), egui::StrokeKind::Inside);
                p.galley(tag.center() - g.size() / 2.0, g, theme::INK_SOFT);
                right = tag.left() - 6.0;
            }
            let left = r.left() + 14.0;
            let line = around(b, &h.range);
            let g = fit(&p, &line, (right - left).max(40.0));
            p.galley(pos2(left, r.center().y - g.size().y / 2.0), g, theme::INK);
            let mut name = line.concat();
            for t in &tags {
                name = format!("{name} {t}");
            }
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, here, &name));
            if resp.has_focus() {
                widgets::focus_ring(ui, r.shrink(2.0));
            }
            if resp.clicked() {
                *act = Some(Act::Go(hit));
            }
        }
    }
}

/// The place found, and the characters before and after it.
fn around(b: &pw_model::Block, r: &std::ops::Range<usize>) -> [String; 3] {
    let all = text::graphemes(b.text());
    let show = |from: usize, to: usize| -> String { (from..to.min(all.len())).map(|i| b.shown_at(i, all[i])).collect() };
    let from = r.start.saturating_sub(AROUND);
    let before = show(from, r.start);
    let cut = if from > 0 { "…" } else { "" };
    [format!("{cut}{before}"), show(r.start, r.end), show(r.end, r.end + AROUND)]
}

/// Fits it in one line. The text before is shortened first, so that the words found are always visible.
fn fit(p: &egui::Painter, line: &[String; 3], width: f32) -> std::sync::Arc<egui::Galley> {
    let plain = egui::FontId::proportional(14.0);
    let long = |s: &str, f: &egui::FontId| p.layout_no_wrap(s.to_string(), f.clone(), theme::INK).size().x;
    let [before, word, after] = line;
    let room = width - long(word, &theme::bold(14.0));
    // At least 30% is left for the text after, too
    let most = (room - long(after, &plain).min(room * 0.3)).max(0.0);
    let mut shown = before.clone();
    if long(&shown, &plain) > most {
        let all = text::graphemes(before);
        let (mut lo, mut hi) = (0, all.len());
        // Keeps the longest that fits
        while lo < hi {
            let mid = (lo + hi) / 2;
            if long(&format!("…{}", all[mid..].concat()), &plain) <= most { hi = mid } else { lo = mid + 1 }
        }
        shown = format!("…{}", all[lo..].concat());
    }
    let mut job = egui::text::LayoutJob::default();
    let mut add = |s: &str, f: egui::FontId, ink| job.append(s, 0.0, egui::TextFormat::simple(f, ink));
    add(&shown, plain.clone(), theme::INK);
    add(word, theme::bold(14.0), theme::AI_DEEP);
    add(after, plain, theme::INK);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    p.layout_job(job)
}
