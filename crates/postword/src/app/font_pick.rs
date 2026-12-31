//! The font box of the "Home" tab.

use egui::{Rect, pos2, vec2};
use pw_canvas::{Canvas, edit};
use pw_export::typeset::Typeset;
use pw_i18n::t;
use pw_model::{BlockKind, Document, MarkKind};
use pw_ui::ribbon::FontField;

use super::App;
use super::font_list::{self, FontList, Outcome, Row, Section};

/// The font of the selected text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Picked {
    /// No per-character font (whether heading or body).
    Base { heading: bool },
    Named(String),
    Mixed,
    /// Only math.
    Math,
}

pub(super) fn picked(doc: &Document, canvas: &Canvas) -> Picked {
    let sel = canvas.selection();
    let heading = |b: &pw_model::Block| matches!(b.kind(), BlockKind::Heading(_));
    let head = doc.block(&sel.focus.block).is_some_and(heading);
    if sel.is_caret() {
        let named = canvas.typing_marks(doc).into_iter().find_map(|k| match k {
            MarkKind::Font(f) => Some(f),
            _ => None,
        });
        return named.map_or(Picked::Base { heading: head }, Picked::Named);
    }
    let (s, e) = edit::ordered(doc, sel);
    let mut all: Vec<Picked> = Vec::new();
    let mut math = false;
    for b in edit::selected(doc, sel) {
        let from = if b.id == s.block { s.offset } else { 0 };
        let to = if b.id == e.block { e.offset } else { b.len() };
        // Math does not count as text
        let objects: Vec<usize> = b.marks().iter().filter(|m| m.kind.is_object()).flat_map(|m| m.range.clone()).collect();
        let count = |r: std::ops::Range<usize>| r.len() - objects.iter().filter(|o| r.contains(o)).count();
        let mut plain = count(from..to);
        math |= (from..to).any(|i| b.math_at(i).is_some());
        for m in b.marks().iter() {
            let MarkKind::Font(f) = &m.kind else { continue };
            let n = count(m.range.start.max(from)..m.range.end.min(to).max(m.range.start.max(from)));
            if n > 0 {
                plain -= n;
                push(&mut all, Picked::Named(f.clone()));
            }
        }
        if plain > 0 {
            push(&mut all, Picked::Base { heading: heading(b) });
        }
        if all.len() > 1 {
            return Picked::Mixed;
        }
    }
    all.pop().unwrap_or(if math { Picked::Math } else { Picked::Base { heading: head } })
}

fn push(all: &mut Vec<Picked>, p: Picked) {
    if !all.contains(&p) {
        all.push(p);
    }
}

impl App {
    /// The name, as shown on screen, of the font actually used as the base font.
    pub(super) fn base_font_name(&self, heading: bool) -> String {
        let book = pw_export::fonts::book();
        let (base, t) = (&self.session.doc().fonts, Typeset::of_doc(self.session.doc()));
        let f = if heading { book.heading_of(t, self.session.doc(), 700) } else { book.body(t, base, 400) };
        f.map(|f| font_list::shown_name(&f.0.font.family)).unwrap_or_default()
    }

    /// What the box on the ribbon shows.
    pub(super) fn font_field(&self) -> FontField {
        let role = |h: bool| if h { t!("font-role-heading") } else { t!("font-role-body") };
        let base = |h: bool| FontField { text: self.base_font_name(h), note: role(h), enabled: true, ..Default::default() };
        let mut f = match picked(self.session.doc(), &self.canvas) {
            Picked::Base { heading } => base(heading),
            Picked::Mixed => FontField { text: t!("font-mixed"), enabled: true, ..Default::default() },
            Picked::Math => {
                let m = pw_export::fonts::book().math(&self.session.doc().fonts);
                let text = m.map(|m| font_list::shown_name(&m.font.family)).unwrap_or_default();
                FontField { text, note: t!("font-role-math"), tip: t!("font-math-tip"), ..Default::default() }
            }
            Picked::Named(n) => {
                let missing = pw_export::fonts::book().get(&n, 400).is_none();
                let tip = if missing { t!("font-missing-tip", name = n.as_str(), used = self.base_font_name(false)) } else { String::new() };
                FontField { text: font_list::shown_name(&n), missing, tip, enabled: true, ..Default::default() }
            }
        };
        f.open = self.font_picker.is_some();
        f
    }

    /// Opens the list of the box. Pressing again closes it.
    pub(super) fn toggle_font_picker(&mut self) {
        self.font_picker = match self.font_picker {
            Some(_) => None,
            None if picked(self.session.doc(), &self.canvas) == Picked::Math => None,
            None => Some(FontList::default()),
        };
    }

    pub(super) fn font_picker_window(&mut self, ctx: &egui::Context) {
        let Some(mut list) = self.font_picker.take() else { return };
        let now = picked(self.session.doc(), &self.canvas);
        let heading = matches!(now, Picked::Base { heading: true })
            || self.session.doc().block(&self.canvas.selection().focus.block).is_some_and(|b| matches!(b.kind(), BlockKind::Heading(_)));
        let on = if let Picked::Named(n) = &now { Some(n.as_str()) } else { None };
        let mut all = vec![
            Section {
                title: String::new(),
                rows: vec![Row {
                    text: if heading { t!("font-follow-heading") } else { t!("font-follow-body") },
                    note: self.base_font_name(heading),
                    on: matches!(now, Picked::Base { .. }),
                    value: None,
                    keys: Vec::new(),
                }],
            },
            Section { title: t!("font-section-used"), rows: self.used_font_rows(on) },
        ];
        let t = Typeset::of_doc(self.session.doc());
        // Symbol fonts with no Japanese, Chinese or alphanumeric characters are not shown
        all.extend(font_list::sections(on, |f| !f.languages.is_empty() || f.latin, |f| font_list::note(f, t)));
        let anchor = self.ribbon.font_field_rect().unwrap_or(Rect::from_min_size(pos2(10.0, 146.0), vec2(1.0, 1.0)));
        match list.popup(ctx, "pw-font-picker", egui::LayerId::background(), anchor, &all, Some(&t!("font-add"))) {
            None => {
                self.font_picker = Some(list);
                return;
            }
            Some(Outcome::Pick(font)) => self.set_selected_font(font.as_deref()),
            Some(Outcome::Footer) => {
                self.open_font_get();
                return;
            }
            Some(Outcome::Close) => {}
        }
        // Closing returns to the text, and typing can continue with the same selection
        self.canvas.focus();
        ctx.request_repaint();
    }

    /// Fonts specified per character in this document.
    fn used_font_rows(&self, on: Option<&str>) -> Vec<Row> {
        let mut names: Vec<&str> = Vec::new();
        for b in self.session.doc().blocks() {
            for m in b.marks().iter() {
                if let MarkKind::Font(f) = &m.kind
                    && !names.contains(&f.as_str())
                {
                    names.push(f);
                }
            }
        }
        let row = |n: &str| Row {
            text: font_list::shown_name(n),
            note: String::new(),
            on: on == Some(n),
            value: Some(n.to_string()),
            keys: vec![n.to_string(), font_list::shown_name(n)],
        };
        names.into_iter().map(row).collect()
    }

    fn set_selected_font(&mut self, font: Option<&str>) {
        let sel = self.canvas.selection().clone();
        if sel.is_caret() {
            self.canvas.set_pending_font(self.session.doc(), font);
            return;
        }
        let now = self.now_ms();
        if let Ok(s) = edit::set_font(&mut self.session, &sel, font, now) {
            self.canvas.set_selection(self.session.doc(), s);
        }
    }
}
