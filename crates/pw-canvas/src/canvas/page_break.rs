//! How page breaks are shown: a band before the paragraph in horizontal writing, and a tag above the first
//! line of the sheet on manuscript paper.
//!
//! Pressing it selects it, and "Remove" appears. Being selected is a state of the screen only, not part of
//! the selection in the text.

use std::sync::Arc;

use egui::{Align2, Button, Color32, CursorIcon, FontId, Galley, Rect, Response, Sense, Shape, Stroke, TextFormat, Ui, accesskit, pos2, text::LayoutJob, vec2};
use pw_model::{BlockId, Document};

use super::suggest::{AI_BLUE, DELETE_RED, INSERT_GREEN};
use super::{Canvas, PAPER, SELECTION};

/// Height of the band (at 100 %).
pub(super) const BAND: f32 = 32.0;
const RULE: Color32 = Color32::from_rgb(0x8E, 0x8A, 0x80);
/// The "Remove" box.
const EDGE: Color32 = Color32::from_rgb(0xC9, 0xC5, 0xBB);
const SOFT: Color32 = Color32::from_rgb(0x5C, 0x58, 0x50);
const TINT: Color32 = Color32::from_rgb(0xE6, 0xEB, 0xFA);
const INSERT_TINT: Color32 = Color32::from_rgb(0xDD, 0xF0, 0xE3);
const DELETE_TINT: Color32 = Color32::from_rgb(0xFB, 0xE6, 0xE3);

/// How a page break looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    Plain,
    Picked,
    /// Proposals by the AI to add or remove one.
    Add,
    Remove,
}

impl Look {
    fn ink(self) -> Color32 {
        match self {
            Self::Plain => SOFT,
            Self::Picked => AI_BLUE,
            Self::Add => INSERT_GREEN,
            Self::Remove => DELETE_RED,
        }
    }

    fn fill(self) -> Option<Color32> {
        match self {
            Self::Plain => None,
            Self::Picked => Some(TINT),
            Self::Add => Some(INSERT_TINT),
            Self::Remove => Some(DELETE_TINT),
        }
    }

    fn line(self) -> Stroke {
        match self {
            Self::Plain => Stroke::new(1.5, RULE),
            Self::Picked => Stroke::new(2.0, AI_BLUE),
            _ => Stroke::new(1.5, self.ink()),
        }
    }

    fn label(self, ui: &Ui, size: f32) -> Arc<Galley> {
        let mut f = TextFormat { font_id: FontId::proportional(size), color: self.ink(), ..Default::default() };
        match self {
            Self::Picked => {
                // Used if the UI has registered a bold font
                let bold = egui::FontFamily::Name("pw-bold".into());
                if ui.fonts(|x| x.definitions().families.contains_key(&bold)) {
                    f.font_id.family = bold;
                }
            }
            Self::Remove => f.strikethrough = Stroke::new(1.0, DELETE_RED),
            _ => {}
        }
        let mut job = LayoutJob::default();
        job.append(&pw_i18n::tr("page-break"), 0.0, f);
        ui.fonts_mut(|f| f.layout_job(job))
    }
}

impl Canvas {
    /// The selected page break (as the paragraph after it).
    pub fn picked_break(&self) -> Option<&BlockId> {
        self.picked_break.as_ref()
    }

    /// How the page break before paragraph `i` looks. `None` if nothing is shown.
    pub(super) fn break_look(&self, doc: &Document, i: usize) -> Option<Look> {
        let id = &doc.blocks()[i].id;
        let proposed = self.suggestions.iter().filter(|s| s.block == *id).find_map(|s| s.page_break);
        match (doc.page_break_shown(i), proposed) {
            (true, _) if self.picked_break.as_ref() == Some(id) => Some(Look::Picked),
            (true, Some(false)) => Some(Look::Remove),
            (true, _) => Some(Look::Plain),
            (false, Some(true)) => Some(Look::Add),
            (false, _) => None,
        }
    }

    /// Checks whether the selected page break still exists.
    pub(super) fn check_picked_break(&mut self, doc: &Document) {
        let there = |id: &BlockId| doc.index_of(id).is_some_and(|i| doc.page_break_shown(i));
        if self.composition.block.is_some() || !self.picked_break.as_ref().is_some_and(there) {
            self.picked_break = None;
        }
    }

    /// Makes the band or tag a "separator" that can be pressed. Pressing it selects it.
    fn break_part(&mut self, ui: &Ui, id: &BlockId, at: Rect, look: Look) -> Response {
        let node = ui.scope_id().with(("pw-page-break", id.as_str()));
        let resp = ui.interact(at, node, if look == Look::Add { Sense::hover() } else { Sense::click() });
        ui.ctx().accesskit_node_builder(node, |n| {
            n.set_role(accesskit::Role::Splitter);
            n.set_label(pw_i18n::tr("page-break"));
            // Labels that cannot be clicked (proposals) report their place too
            n.set_bounds(accesskit::Rect { x0: at.left().into(), y0: at.top().into(), x1: at.right().into(), y1: at.bottom().into() });
        });
        if resp.clicked() {
            self.picked_break = Some(id.clone());
            self.request_focus = true;
            ui.ctx().request_repaint();
        }
        resp.on_hover_cursor(CursorIcon::Default)
    }

    /// "Remove". `at` is the middle of the left side.
    fn remove_button(&mut self, ui: &mut Ui, id: &BlockId, at: Rect) {
        let b = Button::new(egui::RichText::new(pw_i18n::tr("page-break-remove")).size(12.0)).fill(PAPER).stroke(Stroke::new(1.0, EDGE)).corner_radius(4.0);
        if ui.put(at, b).clicked() {
            self.drop_break = Some(id.clone());
            self.request_focus = true;
        }
    }

    fn remove_width(ui: &Ui) -> f32 {
        let f = FontId::proportional(12.0);
        ui.fonts_mut(|x| x.layout_no_wrap(pw_i18n::tr("page-break-remove"), f, SOFT)).size().x + 20.0
    }

    /// Draws the band of horizontal writing.
    pub(super) fn paint_bands(&mut self, ui: &mut Ui, doc: &Document, origin: egui::Vec2, vp: Rect) {
        let painter = ui.painter_at(ui.clip_rect());
        for (id, rect) in std::mem::take(&mut self.bands) {
            self.bands.push((id.clone(), rect));
            if rect.bottom() < vp.top() || rect.top() > vp.bottom() {
                continue;
            }
            let Some(look) = doc.index_of(&id).and_then(|i| self.break_look(doc, i)) else { continue };
            let r = rect.translate(origin);
            self.break_part(ui, &id, r, look);
            let label = look.label(ui, 12.0 * self.zoom);
            let pill = Rect::from_center_size(r.center(), label.size() + vec2(16.0, 6.0));
            let mut right = pill.right();
            if let Some(c) = look.fill() {
                painter.rect_filled(pill, 3.0, c);
            }
            painter.galley(pill.min + vec2(8.0, 3.0), label, look.ink());
            if look == Look::Picked {
                let at = Rect::from_min_size(pos2(pill.right() + 8.0, r.center().y - 13.0), vec2(Self::remove_width(ui), 26.0));
                self.remove_button(ui, &id, at);
                right = at.right();
            }
            for x in [r.left()..=pill.left() - 8.0, right + 8.0..=r.right()] {
                let (a, b) = (pos2(*x.start(), r.center().y), pos2(*x.end(), r.center().y));
                if a.x >= b.x {
                    continue;
                }
                if look == Look::Picked {
                    painter.line_segment([a, b], look.line());
                } else {
                    painter.extend(Shape::dashed_line(&[a, b], look.line(), 4.0, 3.0));
                }
            }
        }
    }

    /// Background of the band when it is selected as part of a range.
    pub(super) fn paint_band_selection(&self, painter: &egui::Painter, doc: &Document, origin: egui::Vec2, blocks: std::ops::RangeInclusive<usize>) {
        for (id, rect) in &self.bands {
            if doc.index_of(id).is_some_and(|i| i > *blocks.start() && i <= *blocks.end()) {
                painter.rect_filled(rect.translate(origin), 0.0, SELECTION);
            }
        }
    }

    /// A label on manuscript paper. `square` is the topmost square of the first line; `beside` is true when
    /// there is another label (place it to the right of that one). `taken` is where labels already are (if
    /// they would overlap, this one is moved right or up). Screen coordinates.
    pub(super) fn paint_break_tag(&mut self, ui: &mut Ui, id: &BlockId, square: Rect, beside: bool, look: Look, taken: &mut Vec<Rect>) {
        let painter = ui.painter_at(ui.clip_rect());
        let label = look.label(ui, 11.0);
        let size = label.size() + vec2(8.0, 3.0);
        let mut bottom = square.top() - 3.0;
        let mut left = if beside { square.right() + square.width() / 4.0 } else { square.center().x - size.x / 2.0 };
        let place = |left: f32, bottom: f32| Rect::from_min_size(pos2(left, bottom - size.y), size);
        // To the right if it only slightly covers the label on the left, otherwise up
        if let Some(t) = taken.iter().find(|t| t.intersects(place(left, bottom)) && t.right() + 3.0 - left < size.x / 2.0) {
            left = t.right() + 3.0;
        }
        while let Some(t) = taken.iter().find(|t| t.intersects(place(left, bottom))) {
            bottom = t.top() - 3.0;
        }
        let at = place(left, bottom);
        taken.push(at);
        self.break_part(ui, id, at.expand(2.0), look);
        painter.rect_filled(at, 3.0, look.fill().unwrap_or(PAPER));
        let line = Stroke::new(1.0, look.line().color);
        if look == Look::Picked {
            painter.rect_stroke(at, 3.0, line, egui::StrokeKind::Inside);
        } else {
            let (a, b, c, d) = (at.left_top(), at.right_top(), at.right_bottom(), at.left_bottom());
            painter.extend(Shape::dashed_line(&[a, b, c, d, a], line, 3.0, 2.0));
        }
        painter.galley(Align2::CENTER_CENTER.anchor_size(at.center(), label.size()).min, label, look.ink());
        if look == Look::Picked {
            let w = Self::remove_width(ui);
            // If it does not fit on the right, goes on the left
            let x = if at.right() + 6.0 + w <= ui.clip_rect().right() { at.right() + 6.0 } else { at.left() - 6.0 - w };
            self.remove_button(ui, id, Rect::from_min_size(pos2(x, bottom - 26.0), vec2(w, 26.0)));
        }
    }
}
