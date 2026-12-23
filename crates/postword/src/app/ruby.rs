//! The small "Add reading aid" window. The boxes and the characters below them are themselves a preview of
//! the result.

use std::ops::Range;

use egui::{Id, Key, Modifiers, Rect, Sense, pos2, vec2};
use pw_canvas::edit;
use pw_i18n::t;
use pw_model::{BlockId, Document, MarkKind, OBJECT, Position, Selection, text};
use pw_ui::widgets::{self, ButtonKind, Icon};
use pw_ui::{fonts, theme};

use super::App;
use super::table::frame;

/// Number of base characters that can be selected at once.
const MAX: usize = 20;
const WIDTH: f32 = 360.0;
const FIELD: f32 = 72.0;
const BASE_SIZE: f32 = 32.0;

/// Where to attach (paragraph, range), and whether there is one already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub block: BlockId,
    pub range: Range<usize>,
    pub had: bool,
}

/// Decides where to attach from the selection or the cursor. If it cannot be attached, returns the key of the
/// reason.
pub(super) fn target(doc: &Document, sel: &Selection) -> Result<Target, &'static str> {
    const NONE: &str = "ruby-select-text";
    const LONG: &str = "ruby-select-shorter";
    let (s, e) = edit::ordered(doc, sel);
    let b = doc.block(&s.block).ok_or(NONE)?;
    let rubies: Vec<&Range<usize>> = b.marks().iter().filter(|m| matches!(m.kind, MarkKind::Ruby { .. })).map(|m| &m.range).collect();
    let g = text::graphemes(b.text());
    if s != e {
        if s.block != e.block {
            return Err(LONG);
        }
        // For existing furigana, take all of its base characters
        let mut r = s.offset..e.offset;
        let hit: Vec<_> = rubies.iter().filter(|x| x.start < e.offset && s.offset < x.end).collect();
        for x in &hit {
            r = r.start.min(x.start)..r.end.max(x.end);
        }
        let part = g.get(r.clone()).ok_or(NONE)?;
        if part.iter().any(|c| c.starts_with(OBJECT)) || part.iter().all(|c| c.trim().is_empty()) {
            return Err(NONE);
        }
        if r.len() > MAX {
            return Err(LONG);
        }
        return Ok(Target { block: s.block, range: r, had: !hit.is_empty() });
    }
    let at = s.offset;
    let hit = rubies.iter().find(|r| r.contains(&at)).or_else(|| rubies.iter().find(|r| r.end == at));
    if let Some(&hit) = hit {
        let mut r = hit.clone();
        // For readings attached one character at a time, edit the following ones together
        if r.len() == 1 {
            while let Some(x) = rubies.iter().find(|x| x.len() == 1 && x.end == r.start) {
                r.start = x.start;
            }
            while let Some(x) = rubies.iter().find(|x| x.len() == 1 && x.start == r.end) {
                r.end = x.end;
            }
        }
        return Ok(Target { block: s.block, range: r, had: true });
    }
    // The run of kanji that contains or touches the cursor (stopping before places that have furigana)
    let free = |i: usize| g.get(i).is_some_and(|c| is_kanji(c)) && !rubies.iter().any(|r| r.contains(&i));
    let (mut a, mut z) = (at, at);
    while a > 0 && free(a - 1) {
        a -= 1;
    }
    while free(z) {
        z += 1;
    }
    match z - a {
        0 => Err(NONE),
        n if n > MAX => Err(LONG),
        _ => Ok(Target { block: s.block, range: a..z, had: false }),
    }
}

fn is_kanji(g: &str) -> bool {
    g.chars().next().is_some_and(|c| {
        matches!(c, '々' | '〆' | '〇' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3FFFF}')
    })
}

fn is_kana(g: &str) -> bool {
    g.chars().next().is_some_and(|c| matches!(c, '\u{3041}'..='\u{309F}' | '\u{30A1}'..='\u{30FF}'))
}

/// The open window.
pub(super) struct RubyWindow {
    target: Target,
    /// The selection before opening (restored on cancel).
    before: Selection,
    /// The sequence of base characters. Normally one each; a place that already has one reading over 2 or
    /// more characters is one unit.
    chars: Vec<String>,
    /// Attach one character at a time.
    each: bool,
    /// The reading as a whole.
    whole: String,
    /// Readings per character (one per base character; `None` for characters without a box).
    per: Vec<Option<String>>,
    /// The joined reading, when switched from per-character to whole.
    joined: Option<String>,
    /// Contents when opened.
    start: (bool, String, Vec<Option<String>>),
    /// Just opened, or the box to move the focus to next.
    opened: bool,
    focus: Option<usize>,
    height: f32,
    /// Place of the ribbon button (pressing it again closes the window from the button side).
    button: Option<Rect>,
}

impl RubyWindow {
    fn new(doc: &Document, target: Target, before: Selection) -> Option<Self> {
        let b = doc.block(&target.block)?;
        let all = text::graphemes(b.text());
        let letters = all.get(target.range.clone())?;
        let marks: Vec<(Range<usize>, &str)> = b
            .marks()
            .iter()
            .filter_map(|m| match &m.kind {
                MarkKind::Ruby { text, .. } if m.range.start >= target.range.start && m.range.end <= target.range.end => {
                    Some((m.range.start - target.range.start..m.range.end - target.range.start, text.as_str()))
                }
                _ => None,
            })
            .collect();
        let one = marks.len() == 1 && marks[0].0.len() == letters.len();
        let (mut chars, mut per) = (Vec::new(), Vec::new());
        let mut i = 0;
        while i < letters.len() {
            let mark = marks.iter().find(|m| !one && m.0.start == i);
            let n = mark.map_or(1, |m| m.0.len().max(1));
            chars.push(letters[i..i + n].concat());
            per.push(mark.map(|m| m.1.to_string()).or_else(|| is_kanji(letters[i]).then(String::new)));
            i += n;
        }
        let kana_after = chars.iter().skip(1).any(|c| is_kana(c));
        let can_each = chars.len() > 1 && per.iter().any(Option::is_some);
        let each = can_each && if marks.is_empty() { kana_after } else { !one };
        let whole = if one { marks[0].1.to_string() } else { String::new() };
        Some(Self { target, before, start: (each, whole.clone(), per.clone()), chars, each, whole, per, joined: None, opened: true, focus: Some(0), height: 220.0, button: None })
    }

    fn can_switch(&self) -> bool {
        self.chars.len() > 1 && self.per.iter().any(Option::is_some)
    }

    /// Whether something is partly typed (different from when opened). Merely switching does not count.
    pub(super) fn typed(&self) -> bool {
        let (each, whole, per) = &self.start;
        if self.each == *each { self.whole != *whole && !self.each || self.each && self.per != *per } else { self.joined.as_ref().is_none_or(|j| *j != self.whole) && self.ready() }
    }

    fn switch(&mut self, each: bool) {
        if each == self.each {
            return;
        }
        if each {
            // If it is still the joined reading, go back to the original per-character readings
            if self.joined.as_ref() != Some(&self.whole) {
                let read = text::graphemes(self.whole.trim());
                let slots = self.per.iter().flatten().count();
                let mut parts = if read.len() == slots {
                    read.iter().map(|c| c.to_string()).collect::<Vec<_>>()
                } else {
                    vec![self.whole.trim().to_string()]
                }
                .into_iter();
                for p in self.per.iter_mut().flatten() {
                    *p = parts.next().unwrap_or_default();
                }
            }
        } else if self.per.iter().flatten().any(|p| !p.trim().is_empty()) {
            // Kana are part of the reading, so join them as they are
            let part = |(c, p): (&String, &Option<String>)| match p {
                Some(p) => p.trim().to_string(),
                None if is_kana(c) => c.clone(),
                None => String::new(),
            };
            self.whole = self.chars.iter().zip(&self.per).map(part).collect();
        } else {
            self.whole.clear();
        }
        self.joined = (!each).then(|| self.whole.clone());
        self.each = each;
        self.focus = Some(0);
    }

    /// The readings to attach (range in the paragraph, and reading).
    fn readings(&self) -> Vec<(Range<usize>, String)> {
        let r = &self.target.range;
        let all: Vec<(Range<usize>, &str)> = if self.each {
            let mut at = r.start;
            let unit = |(c, p): (&String, &'_ Option<String>)| {
                let from = at;
                at += text::grapheme_len(c);
                p.is_some().then_some(from..at)
            };
            let ranges: Vec<_> = self.chars.iter().zip(&self.per).filter_map(unit).collect();
            ranges.into_iter().zip(self.per.iter().flatten().map(String::as_str)).collect()
        } else {
            vec![(r.clone(), self.whole.as_str())]
        };
        all.into_iter().map(|(r, t)| (r, t.trim().to_string())).filter(|x| !x.1.is_empty()).collect()
    }

    fn ready(&self) -> bool {
        !self.readings().is_empty()
    }
}

enum Done {
    Set,
    Remove,
    Cancel,
}

impl App {
    pub fn ruby_open(&self) -> bool {
        self.ruby.is_some()
    }

    /// "Add reading aid". Pressing again closes it.
    pub(super) fn toggle_ruby(&mut self, ctx: &egui::Context) {
        let button = pw_ui::ribbon::take_clicked_rect(ctx);
        if let Some(w) = self.ruby.take() {
            self.canvas.set_selection(self.session.doc(), w.before);
            return;
        }
        if let Ok(t) = target(self.session.doc(), self.canvas.selection()) {
            self.open_ruby(t);
        }
        if let Some(w) = &mut self.ruby {
            w.button = button;
        }
    }

    pub(super) fn open_ruby(&mut self, t: Target) {
        let before = self.canvas.selection().clone();
        let sel = Selection { anchor: Position::new(t.block.clone(), t.range.start), focus: Position::new(t.block.clone(), t.range.end) };
        self.ruby = RubyWindow::new(self.session.doc(), t, before);
        if self.ruby.is_some() {
            // Show the target characters in the selection color
            self.canvas.set_selection(self.session.doc(), sel);
        }
    }

    pub(super) fn ruby_window(&mut self, ctx: &egui::Context, view: Rect) {
        let Some(mut w) = self.ruby.take() else { return };
        // Close if the target characters changed while open, for example through an AI change
        let now_chars = self.session.doc().block(&w.target.block).and_then(|b| text::slice(b.text(), w.target.range.clone()).map(str::to_string));
        if now_chars.is_none_or(|t| t != w.chars.concat()) {
            self.canvas.focus();
            return;
        }
        let opened = std::mem::take(&mut w.opened);
        let base = self.canvas.range_rect(self.session.doc(), &w.target.block, w.target.range.clone());
        let at = place_near(base.unwrap_or(Rect::from_min_size(view.min + vec2(40.0, 40.0), vec2(1.0, 20.0))), view, vec2(WIDTH, w.height));
        let whole = w.chars.concat();
        let short = text::slice(&whole, 0..8).filter(|s| s.len() < whole.len()).map_or(whole.clone(), |s| format!("{s}…"));
        let title = if w.target.had { t!("ruby-edit-title", text = short) } else { t!("ruby-title", text = short) };
        let mut done = None;
        let area = egui::Area::new(Id::unique("pw-ruby"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .constrain(true)
            .show(ctx, |ui| {
                theme::apply_dialog(ui.style_mut());
                frame(16.0, theme::DIALOG_RADIUS).show(ui, |ui| {
                    ui.set_width(WIDTH - 32.0);
                    ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
                    ui.horizontal(|ui| {
                        ui.set_height(28.0);
                        ui.label(theme::heading(&title));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::icon_button(ui, Icon::Close, &t!("dialog-close")).clicked() {
                                done = Some(Done::Cancel);
                            }
                        });
                    });
                    if w.can_switch() {
                        let (a, b) = (t!("ruby-whole"), t!("ruby-each"));
                        let width = widgets::segmented_width(ui, &[&a, &b]).min(ui.available_width());
                        if let Some(i) = widgets::segmented(ui, width, usize::from(w.each), &[(None, &a), (None, &b)]) {
                            w.switch(i == 1);
                        }
                    }
                    let enter = fields(ui, &mut w);
                    let ready = w.ready();
                    if enter && ready {
                        done = Some(Done::Set);
                    }
                    ui.horizontal(|ui| {
                        let (ok, cancel, remove) = (t!("ruby-ok"), t!("confirm-cancel"), t!("ruby-remove"));
                        if w.target.had && widgets::button(ui, ButtonKind::Danger, &remove).clicked() {
                            done = Some(Done::Remove);
                        }
                        let need = widgets::button_width(ui, ButtonKind::Primary, &ok) + widgets::button_width(ui, ButtonKind::Normal, &cancel) + 8.0;
                        ui.add_space((ui.available_width() - need).max(0.0));
                        if widgets::button_enabled(ui, ready, ButtonKind::Primary, &ok).clicked() {
                            done = Some(Done::Set);
                        }
                        if widgets::button(ui, ButtonKind::Normal, &cancel).clicked() {
                            done = Some(Done::Cancel);
                        }
                    });
                });
            });
        let rect = area.response.rect;
        ctx.accesskit_node_builder(area.response.id, |n| {
            n.set_role(egui::accesskit::Role::Dialog);
            n.set_label(title.as_str());
        });
        if (rect.height() - w.height).abs() > 0.5 {
            w.height = rect.height();
            ctx.request_repaint();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            done = Some(Done::Cancel);
        }
        let outside = !opened && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q)));
        // If something is partly typed, clicking outside does not close it
        if outside && !w.typed() && done.is_none() {
            let on_button = w.button.is_some_and(|r| ctx.input(|i| i.pointer.interact_pos().is_some_and(|q| r.contains(q))));
            if !on_button {
                done = Some(Done::Cancel);
            }
        }
        let Some(done) = done else {
            self.ruby = Some(w);
            return;
        };
        let readings = match done {
            Done::Cancel => {
                self.canvas.set_selection(self.session.doc(), w.before.clone());
                self.canvas.focus();
                ctx.request_repaint();
                return;
            }
            Done::Set => w.readings(),
            Done::Remove => Vec::new(),
        };
        let now = self.now_ms();
        let sel = self.canvas.selection().clone();
        if let Ok(s) = edit::set_ruby(&mut self.session, &sel, &w.target.block, w.target.range.clone(), &readings, now) {
            self.canvas.set_selection(self.session.doc(), s);
        }
        self.canvas.focus();
        ctx.request_repaint();
    }
}

/// Where to put the small window: right below the selected text, above it if that does not fit (leaving room
/// for the furigana), or else beside it. If the window is too small for any of these, below (it may cover the
/// text).
pub(super) fn place_near(base: Rect, view: Rect, size: egui::Vec2) -> egui::Pos2 {
    let (width, height) = (size.x, size.y);
    let x = (base.left() - 64.0).clamp(view.left() + 4.0, (view.right() - width - 4.0).max(view.left() + 4.0));
    let below = base.bottom() + 8.0;
    let above = base.top() - 16.0 - height;
    if below + height <= view.bottom() {
        pos2(x, below)
    } else if above >= 0.0 {
        pos2(x, above)
    } else if base.right() + 12.0 + width <= view.right() {
        pos2(base.right() + 12.0, below)
    } else if base.left() - 12.0 - width >= 0.0 {
        pos2(base.left() - 12.0 - width, below)
    } else {
        pos2(x, below)
    }
}

/// The boxes and the large characters below them. True if Enter was pressed in a box.
fn fields(ui: &mut egui::Ui, w: &mut RubyWindow) -> bool {
    let mut enter = false;
    let size = fit_size(ui, &w.chars.concat());
    let serif = |s: f32| egui::FontId::new(s, fonts::serif_family());
    egui::Frame::new().fill(theme::KINARI).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(8, 14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        let mut field = |ui: &mut egui::Ui, i: usize, width: f32, name: &str, t: &mut String| {
            let r = widgets::center_field(ui, width, t, name);
            if w.focus == Some(i) {
                if r.has_focus() {
                    w.focus = None;
                } else {
                    r.request_focus();
                    ui.ctx().request_repaint();
                }
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                enter = true;
                // When "OK" is not possible, let typing continue
                r.request_focus();
            }
        };
        if !w.each {
            ui.vertical_centered(|ui| {
                field(ui, 0, 200.0, &t!("ruby-field", text = w.chars.concat()), &mut w.whole);
                ui.label(egui::RichText::new(w.chars.concat()).font(serif(size)).color(theme::INK));
            });
            return;
        }
        // Lay out as many as fit per row, centered
        let plain = |ui: &egui::Ui, c: &str| ui.painter().layout_no_wrap(c.to_string(), serif(fit_size(ui, c)), theme::INK).size().x.max(20.0);
        let widths: Vec<f32> = w.chars.iter().zip(&w.per).map(|(c, p)| if p.is_some() { FIELD.max(plain(ui, c)) } else { plain(ui, c) }).collect();
        let mut slot = 0;
        for line in lines(&widths, ui.available_width(), 8.0) {
            let total = widths[line.clone()].iter().sum::<f32>() + 8.0 * (line.len() - 1) as f32;
            ui.horizontal_top(|ui| {
                ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
                for i in line {
                    let c = w.chars[i].clone();
                    let size = vec2(widths[i], theme::CONTROL_HEIGHT + 6.0 + BASE_SIZE * 1.4);
                    ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Center), |ui| {
                        ui.set_min_size(size);
                        let ink = match &mut w.per[i] {
                            Some(p) => {
                                field(ui, slot, widths[i], &t!("ruby-field", text = c.as_str()), p);
                                slot += 1;
                                theme::INK
                            }
                            None => {
                                ui.allocate_exact_size(vec2(1.0, theme::CONTROL_HEIGHT), Sense::hover());
                                theme::INK_SOFT
                            }
                        };
                        ui.label(egui::RichText::new(&c).font(serif(fit_size(ui, &c))).color(ink));
                    });
                }
            });
        }
    });
    enter
}

/// Size of the large characters. For long base text, shrink until it fits in one row.
fn fit_size(ui: &egui::Ui, t: &str) -> f32 {
    let w = ui.painter().layout_no_wrap(t.to_string(), egui::FontId::new(BASE_SIZE, fonts::serif_family()), theme::INK).size().x;
    (BASE_SIZE * ((WIDTH - 52.0) / w.max(1.0)).min(1.0)).max(12.0)
}

/// Splits into parts that fit the width `width`.
fn lines(widths: &[f32], width: f32, gap: f32) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut x = 0.0;
    for (i, w) in widths.iter().enumerate() {
        match out.last_mut() {
            Some(l) if x + gap + w <= width => {
                l.end = i + 1;
                x += gap + w;
            }
            _ => {
                out.push(i..i + 1);
                x = *w;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_model::{Coalesce, Op, Session, Transaction};

    fn doc(src: &str) -> Document {
        let mut s = Session::new(Document::new());
        let (text, marks) = pw_model::read_source(src);
        let block = s.doc().blocks()[0].id.clone();
        s.commit(Transaction { ops: vec![Op::InsertText { block, at: 0, text, marks }], ..Transaction::user() }, Coalesce::Never, 0).unwrap();
        s.doc().clone()
    }

    fn at(d: &Document, a: usize, z: usize) -> Result<(Range<usize>, bool), &'static str> {
        let p = |o| Position::new(d.blocks()[0].id.clone(), o);
        target(d, &Selection { anchor: p(a), focus: p(z) }).map(|t| (t.range, t.had))
    }

    #[test]
    fn target_is_the_word_or_the_existing_reading() {
        let d = doc("この図書館は<ruby>朝<rt>あさ</rt></ruby>と<ruby>昼<rt>ひる</rt>夜<rt>よる</rt></ruby>$x$");
        assert_eq!(at(&d, 3, 3), Ok((2..5, false)));
        assert_eq!(at(&d, 5, 5), Ok((2..5, false)), "隣でもよい");
        assert_eq!(at(&d, 1, 1), Err("ruby-select-text"));
        assert_eq!(at(&d, 6, 6), Ok((6..7, true)));
        assert_eq!(at(&d, 9, 9), Ok((8..10, true)), "1 字ずつは続きも");
        assert_eq!(at(&d, 5, 9), Ok((5..9, true)));
        assert_eq!(at(&d, 9, 11), Err("ruby-select-text"), "数式");
        assert_eq!(at(&doc(&"漢".repeat(21)), 0, 21), Err("ruby-select-shorter"));
    }

    #[test]
    fn switching_hands_out_readings() {
        let open = |src: &str| {
            let d = doc(src);
            let p = |o| Position::new(d.blocks()[0].id.clone(), o);
            let sel = Selection { anchor: p(0), focus: p(d.blocks()[0].len()) };
            RubyWindow::new(&d, target(&d, &sel).unwrap(), sel).unwrap()
        };
        let mut w = open("図書館");
        assert!(!w.each && !w.typed());
        w.whole = "としょかん".into();
        w.switch(true);
        assert_eq!(w.per, [Some("としょかん".into()), Some(String::new()), Some(String::new())]);
        w.per = vec![Some("と".into()), Some("しょ".into()), Some("かん".into())];
        w.switch(false);
        assert_eq!(w.whole, "としょかん");
        w.switch(true);
        assert_eq!(w.per[1].as_deref(), Some("しょ"), "つなげただけなら元に戻る");
        w.switch(false);
        w.whole = "あいう".into();
        w.switch(true);
        assert_eq!(w.readings().len(), 3);
        let mut w = open("貸し出し");
        assert!(w.each);
        assert_eq!(w.per.iter().map(Option::is_some).collect::<Vec<_>>(), [true, false, true, false]);
        w.per[0] = Some("か".into());
        assert_eq!(w.readings(), [(0..1, "か".to_string())]);
        w.per[2] = Some("だ".into());
        w.switch(false);
        assert_eq!(w.whole, "かしだし");
        assert!(!open("冊").can_switch());
        assert!(!open("ABC").can_switch());
    }
}
