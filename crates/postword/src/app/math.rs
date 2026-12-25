//! The window for inserting and editing math.
//!
//! What goes into the document is always LaTeX. The "simple notation" is only for typing and display.

mod palette;

use egui::text::{CCursor, CCursorRange, LayoutJob};
use egui::{Color32, FontId, Id, Key, Modifiers, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use pw_canvas::{MathView, OpenObject, edit};
use pw_i18n::t;
use pw_model::{Document, Position, Selection, text};
use pw_ui::dialog::{self, Dialog, FooterButton, Header};
use pw_ui::{theme, widgets};
use suushiki::{ErrorKind, Node, ParseError};

use super::App;
use palette::{GROUPS, Symbol};

/// Seconds from when typing stops until an error is shown.
const ERROR_DELAY: f64 = 0.5;
const PREVIEW_H: f32 = 120.0;
/// Height of the contents (including one line for errors and the like).
const BODY_H: f32 = 500.0;
const PREVIEW_SIZE: f32 = 24.0;

/// The open window.
pub(super) struct MathWindow {
    /// Where to insert. When editing, the one character of the original math.
    target: Selection,
    /// When editing, the original LaTeX and display style.
    original: Option<(String, bool)>,
    /// Text shown before and after when placed inline.
    around: (String, String),
    display: bool,
    preview_h: f32,
    /// Whether it is written in LaTeX (if false, in the simple notation).
    latex: bool,
    text: String,
    read: Read,
    /// The last form that parsed correctly.
    good: Vec<Node>,
    changed_at: Option<f64>,
    group: usize,
    /// Selection in the formula box (character numbers).
    cursor: (usize, usize),
    /// The selection to set next.
    move_to: Option<(usize, usize)>,
}

/// Result of parsing the current formula.
#[derive(Default)]
struct Read {
    nodes: Vec<Node>,
    error: Option<ParseError>,
    /// A run of letters read as single-letter variables.
    letters: Vec<String>,
    holes: bool,
    /// The formula in the other notation (`None` if it cannot be converted).
    other: Option<String>,
}

impl Read {
    fn new(src: &str, latex: bool) -> Self {
        if src.trim().is_empty() {
            return Self { other: Some(String::new()), ..Self::default() };
        }
        let r = if latex {
            suushiki::parse(src).map(|n| (n, Vec::new()))
        } else {
            suushiki::parse_simple(src).map(|m| (m.nodes, m.letters))
        };
        match r {
            Ok((nodes, letters)) => {
                let other = if latex { suushiki::latex_to_simple(src) } else { Some(suushiki::to_latex(&nodes)) };
                Self { holes: suushiki::has_holes(&nodes), nodes, letters, other, error: None }
            }
            Err(e) => Self { error: Some(e), ..Self::default() },
        }
    }
}

impl MathWindow {
    fn new(target: Selection, around: (String, String), original: Option<(String, bool)>, display: bool) -> Self {
        // Open in the simple notation only when the same formula can be written in it
        let (text, latex) = match &original {
            None => (String::new(), false),
            Some((l, _)) => suushiki::latex_to_simple(l).map_or_else(|| (l.clone(), true), |s| (s, false)),
        };
        let read = Read::new(&text, latex);
        let end = text.chars().count();
        Self {
            target,
            original,
            around,
            display,
            preview_h: PREVIEW_H,
            latex,
            good: read.nodes.clone(),
            read,
            text,
            changed_at: None,
            group: 0,
            cursor: (end, end),
            move_to: Some((end, end)),
        }
    }

    fn update(&mut self, now: f64) {
        self.read = Read::new(&self.text, self.latex);
        if self.read.error.is_none() {
            self.good = self.read.nodes.clone();
        }
        self.changed_at = Some(now);
    }

    /// Partly written, or different from the original.
    pub(super) fn changed(&self) -> bool {
        match &self.original {
            None => !self.text.trim().is_empty(),
            Some((l, d)) => self.read.error.is_some() || *d != self.display || self.result() != *l,
        }
    }

    fn ready(&self) -> bool {
        !self.read.nodes.is_empty() && self.read.error.is_none() && !self.read.holes
    }

    /// The LaTeX to put into the document. If the formula itself has not changed, keeps the original
    /// notation.
    fn result(&self) -> String {
        let same = |l: &str| {
            suushiki::parse(l).is_ok_and(|n| suushiki::normalize(&n) == suushiki::normalize(&self.read.nodes))
        };
        match &self.original {
            Some((l, _)) if same(l) => l.clone(),
            _ if self.latex => self.text.trim().to_string(),
            _ => suushiki::to_latex(&self.read.nodes),
        }
    }

    fn switch(&mut self, latex: bool, now: f64) {
        let Some(other) = self.read.other.clone().filter(|_| latex != self.latex) else { return };
        self.text = other;
        self.latex = latex;
        self.update(now);
        self.changed_at = None;
        let end = self.text.chars().count();
        self.move_to = Some((end, end));
    }

    /// Inserts a symbol template at the selection.
    fn insert(&mut self, s: &Symbol, now: f64) {
        let cs: Vec<char> = self.text.chars().collect();
        let (a, b) = (self.cursor.0.min(self.cursor.1).min(cs.len()), self.cursor.0.max(self.cursor.1).min(cs.len()));
        let template = if self.latex { s.latex } else { s.simple };
        // A symbol without a slot goes after the selected text instead of replacing it
        let a = if template.contains(palette::HOLE) { a } else { b };
        let picked: String = cs[a..b].iter().collect();
        let mut t = template.to_string();
        // A superscript or subscript with nothing before it to attach to is attached to x
        if t.starts_with(['^', '_']) {
            let base = cs[..a].iter().rev().find(|c| !c.is_whitespace());
            if !picked.is_empty() {
                t.insert(0, palette::HOLE);
            } else if base.is_none_or(|c| "([{,/^_=+-<>&\\".contains(*c)) {
                t.insert(0, 'x');
            }
        }
        // Keep names from sticking to the letters typed next
        let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphabetic());
        if !self.latex && word(t.chars().next()) && a > 0 && word(Some(cs[a - 1])) {
            t.insert(0, ' ');
        }
        if word(t.chars().last()) {
            t.push(' ');
        }
        let mut put: Vec<char> = Vec::new();
        let mut holes = Vec::new();
        for c in t.chars() {
            if c != palette::HOLE {
                put.push(c);
            } else if holes.is_empty() && !picked.is_empty() {
                put.extend(picked.chars());
                holes.push(None);
            } else {
                holes.push(Some(put.len()));
            }
        }
        let at = a + holes.into_iter().flatten().next().unwrap_or(put.len());
        self.text = cs[..a].iter().chain(&put).chain(&cs[b..]).collect();
        self.update(now);
        self.move_to = Some((at, at));
    }

    /// The next slot, or the first one if there is none.
    fn next_hole(&self) -> Option<usize> {
        let all = holes(&self.text, self.latex);
        let at = self.cursor.0.max(self.cursor.1);
        all.iter().find(|h| **h > at).or_else(|| all.iter().find(|h| **h != at)).copied()
    }
}

/// Empty places (character numbers). `()` and empty matrix cells in the simple notation, `{}` in LaTeX.
fn holes(src: &str, latex: bool) -> Vec<usize> {
    let cs: Vec<char> = src.chars().collect();
    let (open, close) = if latex { ("{", "}") } else { ("([,", ")],") };
    let escaped = |i: usize| latex && i > 0 && cs[i - 1] == '\\';
    let pair = |i: &usize| {
        open.contains(cs[i - 1]) && close.contains(cs[*i]) && !escaped(i - 1)
    };
    (1..cs.len()).filter(pair).collect()
}

impl App {
    /// Opens math in the text (double-click or Enter).
    pub(super) fn open_object(&mut self, o: OpenObject) {
        let (block, at) = match o {
            OpenObject::Math(block, at) => (block, at),
            OpenObject::Footnote(block, at) => return self.open_footnote(Position::new(block, at), true),
            OpenObject::Picture(id) => return self.open_picture_note(id),
            OpenObject::Ruby(block, range) => {
                // For readings attached one character at a time, edit the following ones together
                let p = Selection::caret(Position::new(block, range.start));
                if let Ok(t) = super::ruby::target(self.session.doc(), &p) {
                    self.open_ruby(t);
                }
                return;
            }
        };
        let doc = self.session.doc();
        let Some((latex, display)) = doc.block(&block).and_then(|b| b.math_at(at)).map(|(l, d)| (l.to_string(), d)) else { return };
        let target = Selection { anchor: Position::new(block.clone(), at), focus: Position::new(block, at + 1) };
        self.math = Some(MathWindow::new(target.clone(), around(doc, &target), Some((latex, display)), display));
    }

    /// "Insert math". If math is selected, edits it.
    pub(super) fn open_math(&mut self) {
        let doc = self.session.doc();
        if let Some((b, at)) = self.canvas.selected_math(doc) {
            return self.open_object(OpenObject::Math(b, at));
        }
        // Do not delete the selected text; insert after it
        let (_, e) = edit::ordered(doc, self.canvas.selection());
        let empty = doc.block(&e.block).is_none_or(|b| b.is_empty());
        let target = Selection::caret(e);
        self.math = Some(MathWindow::new(target.clone(), around(doc, &target), None, empty));
    }

    pub(super) fn math_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.math.take() else { return };
        let title = if w.original.is_some() { t!("math-edit-title") } else { t!("math-insert-title") };
        let (note, ok, cancel, close) = (t!("math-ctrl-enter"), t!("math-ok"), t!("confirm-cancel"), t!("dialog-close"));
        // Take the key before the box does, so that no line break goes in
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let ready = w.ready();
        let buttons = [
            FooterButton { kind: widgets::ButtonKind::Primary, text: &ok, enabled: ready },
            FooterButton { kind: widgets::ButtonKind::Normal, text: &cancel, enabled: true },
        ];
        let d = Dialog {
            id: Id::unique("pw-math"),
            title: &title,
            header: Header::Closable(&close),
            width: 720.0,
            body: None,
            note: &note,
            left_button: None,
            buttons: &buttons,
            focus_button: None,
        };
        let name = self.session.doc().fonts.math.clone().unwrap_or_else(|| "Cambria Math".into());
        let view = &mut self.math_view;
        let out = dialog::show(ctx, &d, |ui, _| {
            let room = ctx.content_rect().height() - 32.0 - 56.0 - 60.0 - 40.0;
            // On short screens, shrink the preview first and scroll the rest
            w.preview_h = (PREVIEW_H - (BODY_H - room)).clamp(56.0, PREVIEW_H);
            // Do not use a scroll frame on screens where it fits (with one, the position takes many frames to
            // settle after opening)
            if room >= BODY_H + 60.0 {
                return body(ui, &mut w, view, &name);
            }
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            ScrollArea::vertical().max_height(room).show(ui, |ui| body(ui, &mut w, view, &name)).inner
        });
        if out.cancelled || out.button == Some(1) {
            self.canvas.focus();
        } else if ready && (enter || out.button == Some(0)) {
            self.put_math(&w);
            self.canvas.focus();
        } else {
            self.math = Some(w);
        }
    }

    fn put_math(&mut self, w: &MathWindow) {
        let latex = w.result();
        if w.original.as_ref().is_some_and(|(l, d)| *l == latex && *d == w.display) {
            return;
        }
        let doc = self.session.doc();
        let mut sel = edit::clamp_sel(doc, &w.target);
        if let Some((old, _)) = &w.original {
            // If an AI change moved the place while the window was open, look for it in the same paragraph.
            // If it is gone, insert anew
            let block = &w.target.anchor.block;
            let b = doc.block(block);
            let is = |i: &usize| b.and_then(|b| b.math_at(*i)).is_some_and(|m| m.0 == old);
            let at = Some(w.target.anchor.offset).filter(is).or_else(|| (0..b.map_or(0, |b| b.len())).find(is));
            sel = match at {
                Some(i) => Selection { anchor: Position::new(block.clone(), i), focus: Position::new(block.clone(), i + 1) },
                None => Selection::caret(edit::ordered(doc, &sel).1),
            };
        }
        let now = self.now_ms();
        match edit::insert_math(&mut self.session, &sel, &latex, w.display, now) {
            Ok(s) => self.canvas.set_selection(self.session.doc(), s),
            Err(e) => self.notify(t!("math-failed", error = e.to_string())),
        }
    }
}

/// A little of the text around `sel` (up to the nearest math).
fn around(doc: &Document, sel: &Selection) -> (String, String) {
    const N: usize = 24;
    let (s, e) = edit::ordered(doc, sel);
    let Some(b) = doc.block(&s.block) else { return Default::default() };
    let g = text::graphemes(b.text());
    let object = |x: &&&str| !x.contains(pw_model::OBJECT);
    let (s, e) = (s.offset.min(g.len()), e.offset.min(g.len()));
    let mut before: Vec<&str> = g[..s].iter().rev().take(N).take_while(object).copied().collect();
    let mut after: Vec<&str> = g[e..].iter().take(N).take_while(object).copied().collect();
    // Do not cut in the middle of an English word
    let word = |x: &str| x.chars().all(|c| c.is_ascii_alphanumeric());
    let trim = |v: &mut Vec<&str>, next: Option<&&str>| {
        if next.is_some_and(|n| word(n)) {
            let keep = v.iter().rposition(|x| !word(x)).map_or(v.len(), |i| i + 1);
            v.truncate(keep);
        }
    };
    let more = s.checked_sub(before.len() + 1).map(|i| &g[i]);
    trim(&mut before, more);
    let more = g.get(e + after.len());
    trim(&mut after, more);
    (before.into_iter().rev().collect(), after.concat())
}

fn body(ui: &mut Ui, w: &mut MathWindow, view: &mut MathView, font_name: &str) {
    let now = ui.input(|i| i.time);
    ui.spacing_mut().item_spacing.y = 0.0;
    // Show errors only after typing stops
    let wait = w.changed_at.map_or(0.0, |t| (ERROR_DELAY - (now - t)).max(0.0));
    if w.read.error.is_some() && wait > 0.0 {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
    }
    let shown = w.read.error.clone().filter(|_| wait <= 0.0);

    let (own, inline) = (t!("math-own-line"), t!("math-in-text"));
    if let Some(i) = head(ui, &t!("math-result"), usize::from(!w.display), [&own, &inline], |_| true) {
        w.display = i == 0;
    }
    ui.add_space(16.0);
    preview(ui, w, view, shown.is_some());
    if !view.has_font() {
        ui.add_space(8.0);
        widgets::notice(ui, widgets::NoticeKind::Warn, &t!("math-no-font", font = font_name));
    }
    ui.add_space(16.0);

    let (simple, latex) = (t!("math-simple"), "LaTeX".to_string());
    let can = w.read.other.is_some();
    if let Some(i) = head(ui, &t!("math-source"), usize::from(w.latex), [&simple, &latex], |i| can || (i == 1) == w.latex) {
        w.switch(i == 1, now);
    }
    ui.add_space(8.0);
    field(ui, w, shown.as_ref(), now);
    if let Some(e) = &shown {
        ui.add_space(8.0);
        let red = theme::DELETE_RED;
        widgets::icon_text(ui, widgets::Icon::Error, red, theme::note(reason(&e.kind)).color(red));
    } else if w.latex && w.read.error.is_none() && !can && !w.read.holes {
        ui.add_space(8.0);
        ui.add(egui::Label::new(theme::note(t!("math-latex-only"))).wrap());
    }
    for word in w.read.letters.iter().take(1) {
        ui.add_space(8.0);
        ui.add(egui::Label::new(theme::note(t!("math-letters", word = word.as_str()))).wrap());
    }
    if !w.latex {
        ui.add_space(8.0);
        examples(ui);
    }
    ui.add_space(16.0);

    let names: Vec<String> = GROUPS.iter().map(|g| pw_i18n::tr(g.name)).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    if let Some(i) = widgets::pills(ui, w.group, &names) {
        w.group = i;
    }
    ui.add_space(10.0);
    if let Some(s) = symbols(ui, w.group, w.latex, view) {
        w.insert(s, now);
        ui.ctx().request_repaint();
    }
}

/// Heading, and the switch on the right.
fn head(ui: &mut Ui, name: &str, selected: usize, items: [&str; 2], enabled: impl Fn(usize) -> bool) -> Option<usize> {
    ui.horizontal(|ui| {
        ui.label(theme::heading(name));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let width = widgets::segmented_width(ui, &items);
            widgets::segmented_enabled(ui, width, selected, &items.map(|t| (None, t)), enabled)
        })
        .inner
    })
    .inner
}

fn preview(ui: &mut Ui, w: &MathWindow, view: &mut MathView, stale: bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), w.preview_h), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, t!("math-result")));
    ui.painter().rect_filled(rect, 8.0, theme::KINARI);
    if w.text.trim().is_empty() || w.good.is_empty() {
        let font = FontId::proportional(13.0);
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, t!("math-empty"), font, theme::INK_SOFT);
        return;
    }
    let ink = if stale { theme::INK.gamma_multiply(0.4) } else { theme::INK };
    let area = rect.shrink2(vec2(24.0, 10.0));
    if w.display || (w.around.0.is_empty() && w.around.1.is_empty()) {
        return view.show(ui, area, &w.good, PREVIEW_SIZE, w.display, ink, theme::ICON_RULE);
    }
    // How it looks placed inline
    let size = 20.0;
    let Some(b) = view.layout(&w.good, size, false) else { return };
    let side = |t: &str| ui.painter().layout_no_wrap(t.to_string(), FontId::new(size, pw_ui::fonts::serif_family()), ink);
    let (before, after) = (side(&w.around.0), side(&w.around.1));
    if before.size().x + b.width + after.size().x > area.width() || b.ascent + b.descent > area.height() {
        return view.show(ui, area, &w.good, size, false, ink, theme::ICON_RULE);
    }
    let left = area.center().x - (before.size().x + b.width + after.size().x) / 2.0;
    let row = |g: &egui::Galley| g.rows.first().and_then(|r| r.glyphs.first()).map(|g| g.pos.y);
    let base = area.center().y + (b.ascent - b.descent) / 2.0;
    let x = left + before.size().x;
    let end = x + b.width;
    for (g, x) in [(before, left), (after, end)] {
        let up = row(&g).unwrap_or(0.0) + size * pw_ui::fonts::SERIF_DROP;
        ui.painter().galley(pos2(x, base - up), g, ink);
    }
    view.paint(ui, area, b, pos2(x, base), ink, theme::ICON_RULE);
}

fn field(ui: &mut Ui, w: &mut MathWindow, error: Option<&ParseError>, now: f64) {
    let id = Id::unique("pw-math-source");
    let ctx = ui.ctx().clone();
    // Characters before normalization by the box (full-width digits and so on) are read the same as
    // half-width ones
    let next = w.next_hole();
    if ctx.memory(|m| m.has_focus(id))
        && let Some(h) = next
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab))
    {
        w.move_to = Some((h, h));
    }
    if let Some((a, b)) = w.move_to {
        let mut st = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
        st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
        st.store(&ctx, id);
        w.cursor = (a, b);
        // Right after opening, keep passing the focus until the box takes it (when the screen updates slowly,
        // the first attempt can be dropped)
        if ctx.memory(|m| m.has_focus(id)) {
            w.move_to = None;
        }
        ctx.memory_mut(|m| m.request_focus(id));
    }
    let font = FontId::monospace(15.0);
    let mut layout = |ui: &Ui, s: &dyn egui::TextBuffer, width: f32| {
        ui.painter().layout_job(LayoutJob::simple(s.as_str().to_string(), FontId::monospace(15.0), theme::INK, width))
    };
    let bad = error.is_some();
    let edge = if bad { theme::DELETE_RED } else { theme::RULE_STRONG };
    let out = ui
        .scope(|ui| {
            let v = &mut ui.visuals_mut().widgets;
            for x in [&mut v.inactive, &mut v.hovered, &mut v.active] {
                x.bg_stroke = Stroke::new(1.0, edge);
            }
            ui.visuals_mut().selection.stroke = Stroke::new(2.0, if bad { theme::DELETE_RED } else { theme::AI_BLUE });
            egui::TextEdit::multiline(&mut w.text)
                .id(id)
                .font(font.clone())
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .min_size(vec2(0.0, 64.0))
                .margin(egui::Margin::symmetric(12, 10))
                .background_color(theme::PAPER)
                .hint_text(egui::RichText::new(if w.latex { t!("math-hint-latex") } else { t!("math-hint") }).font(font).color(theme::DISABLED))
                // While slots remain, Tab moves to the next slot
                .lock_focus(next.is_some())
                .layouter(&mut layout)
                .show(ui)
        })
        .inner;
    ctx.accesskit_node_builder(id, |n| n.set_label(t!("math-source")));
    if let Some(r) = &out.cursor_range {
        w.cursor = (r.secondary.index.0, r.primary.index.0);
    }
    if out.response.response.changed() {
        w.update(now);
    } else if let Some(e) = error {
        let (a, b) = error_range(&w.text, e);
        let r = |i: usize| out.galley.pos_from_cursor(CCursor::new(i)).translate(out.galley_pos.to_vec2());
        let (from, to) = (r(a), r(b));
        // If it spans lines, up to the end of that line
        let right = if to.min.y > from.min.y { out.response.response.rect.right() - 12.0 } else { to.min.x };
        wave(ui, from.min.x, right.max(from.min.x + 6.0), from.max.y - 1.0);
    }
}

/// Red wavy line.
fn wave(ui: &Ui, from: f32, to: f32, y: f32) {
    let n = ((to - from) / 2.0).ceil() as usize;
    let pts = (0..=n).map(|i| pos2((from + i as f32 * 2.0).min(to), y + if i % 2 == 0 { 1.0 } else { -1.0 })).collect();
    ui.painter().line(pts, Stroke::new(1.2, theme::DELETE_RED));
}

/// Where the error is (character numbers). For a LaTeX command, up to the end of the command.
fn error_range(src: &str, e: &ParseError) -> (usize, usize) {
    let n = src.chars().count();
    let at = src.char_indices().take_while(|(i, _)| *i < e.at).count();
    // If something is missing at the end, mark the last character
    let at = if at >= n { src.trim_end().chars().count().saturating_sub(1) } else { at };
    let mut rest = src.chars().skip(at);
    let len = match rest.next() {
        Some('\\') => 1 + rest.take_while(char::is_ascii_alphabetic).count().max(1),
        _ => match &e.kind {
            ErrorKind::UnclosedBracket(b) | ErrorKind::ExtraBracket(b) => b.chars().count(),
            _ => 1,
        },
    };
    (at, (at + len).min(n))
}

/// Why it is an error, and how to fix it.
fn reason(k: &ErrorKind) -> String {
    use ErrorKind::*;
    match k {
        UnknownCommand(c) => t!("math-err-command", name = format!("\\{c}")),
        UnknownEnvironment(e) => t!("math-err-command", name = format!("\\begin{{{e}}}")),
        MissingCommandName => t!("math-err-command-name"),
        MissingOpenBrace => t!("math-err-needs", what = "{"),
        MissingCloseBrace => t!("math-err-unclosed", open = "{", close = "}"),
        ExtraCloseBrace => t!("math-err-extra", close = "}"),
        MissingCloseSquare => t!("math-err-unclosed", open = "[", close = "]"),
        MissingArgument => t!("math-err-argument"),
        MissingDenominator => t!("math-err-denominator"),
        MissingBase(c) => t!("math-err-base", what = c.to_string()),
        MissingScript(c) => t!("math-err-script", what = c.to_string()),
        DoubleScript => t!("math-err-double"),
        BadDelimiter => t!("math-err-delimiter"),
        MissingRight => t!("math-err-unclosed", open = "\\left", close = "\\right"),
        ExtraRight => t!("math-err-extra", close = "\\right"),
        MissingEnd(e) => t!("math-err-needs", what = format!("\\end{{{e}}}")),
        OutsideMatrix => t!("math-err-matrix"),
        UnclosedBracket(b) => t!("math-err-unclosed", open = b.as_str(), close = closing(b)),
        ExtraBracket(b) => t!("math-err-extra", close = b.as_str()),
        UnclosedQuote => t!("math-err-unclosed", open = "\"", close = "\""),
        TooDeep => t!("math-err-deep"),
        Unexpected => t!("math-err-unexpected"),
    }
}

fn closing(open: &str) -> &'static str {
    match open {
        "[" | "［" => "]",
        "{" | "｛" => "}",
        "{:" => ":}",
        "(:" => ":)",
        "<<" => ">>",
        "|__" => "__|",
        "|~" => "~|",
        "⟨" => "⟩",
        "⌊" => "⌋",
        "⌈" => "⌉",
        _ => ")",
    }
}

/// Examples of notation.
fn examples(ui: &mut Ui) {
    let list = [
        ("a/b", t!("math-eg-frac")),
        ("x^2", t!("math-eg-sup")),
        ("x_1", t!("math-eg-sub")),
        ("sqrt(x)", t!("math-eg-sqrt")),
        ("alpha", "α".to_string()),
    ];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(24.0, 4.0);
        for (code, name) in list {
            let mut job = LayoutJob::default();
            job.append(code, 0.0, egui::TextFormat::simple(FontId::monospace(13.0), theme::INK));
            job.append(&name, 6.0, egui::TextFormat::simple(FontId::proportional(13.0), theme::INK_SOFT));
            ui.add(egui::Label::new(job).extend());
        }
    });
}

/// The list of symbols. Returns the one pressed.
fn symbols(ui: &mut Ui, group: usize, latex: bool, view: &mut MathView) -> Option<&'static Symbol> {
    let g = &GROUPS[group];
    let mut hit = None;
    let gap = if g.columns > 9 { 4.0 } else { 6.0 };
    let n = g.columns as f32;
    let size = vec2(((ui.available_width() - gap * (n - 1.0)) / n).floor(), 44.0);
    // Always reserve two rows, so that the window height does not change when the group is switched
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0 * 2.0 + 6.0), Sense::hover());
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
    ui.spacing_mut().item_spacing = vec2(gap, 6.0);
    for row in g.symbols.chunks(g.columns) {
        ui.horizontal(|ui| {
            for s in row {
                let name = pw_i18n::tr(s.name);
                let r = widgets::tile(ui, size, &name);
                if let Ok(nodes) = suushiki::parse(s.icon) {
                    let area: Rect = r.rect.shrink2(vec2(4.0, 5.0));
                    let tall = s.icon.contains("matrix") || s.icon.contains("cases");
                    view.show(ui, area, &nodes, if tall { 12.0 } else { 16.0 }, false, theme::INK, HOLE_INK);
                }
                let how = if latex { s.latex_eg } else { s.simple_eg };
                let r = r.on_hover_text(t!("math-symbol-tip", name = name.as_str(), how = how));
                if r.clicked() {
                    hit = Some(s);
                }
            }
        });
    }
    hit
}

const HOLE_INK: Color32 = theme::ICON_RULE;

#[cfg(test)]
mod tests;
