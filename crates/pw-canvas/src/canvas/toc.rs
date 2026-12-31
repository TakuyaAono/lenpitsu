//! The table of contents in the writing view: the title and the texts of the headings on a pale background.
//! Page numbers are not shown (this view is not divided into pages).
//!
//! Pressing a line moves to its heading, and pressing anywhere else selects the table of contents (as with a
//! picture, the cursor is in its paragraph).

use std::collections::HashMap;

use egui::{Align2, Color32, CursorIcon, FontId, Mesh, Painter, Rect, Sense, Stroke, StrokeKind, Ui, accesskit, pos2, vec2};
use parley::PositionedLayoutItem;
use pw_model::{Block, BlockId, BlockKind, Document, Position, Selection, Toc};

use super::picture::INDIGO;
use super::{Cached, Canvas, INK, LayoutKey, Reveal, SELECTION, inline, quant};

const GROUND: Color32 = Color32::from_rgb(0xFB, 0xFA, 0xF7);
const EDGE: Color32 = Color32::from_rgb(0x8E, 0x8A, 0x80);
const SOFT: Color32 = Color32::from_rgb(0x5C, 0x58, 0x50);
const TINT: Color32 = Color32::from_rgb(0xE6, 0xEB, 0xFA);
const DEEP: Color32 = Color32::from_rgb(0x1F, 0x2A, 0x5C);
/// The space around the text in the background of the table of contents (at 100 %). Left and right it goes
/// outside the width of the text, so that the starts of the lines are aligned with the text.
const PAD: f32 = 14.0;

fn bounds(r: Rect) -> accesskit::Rect {
    accesskit::Rect { x0: r.left().into(), y0: r.top().into(), x1: r.right().into(), y1: r.bottom().into() }
}

/// One row.
struct Row {
    /// The heading (`None` for the title and for the line "There are no headings").
    to: Option<BlockId>,
    text: String,
    made: Cached,
    /// The top left of the text (in the coordinates of the document).
    at: egui::Pos2,
}

impl Row {
    /// Where the text is (in the coordinates of the document).
    fn rect(&self) -> Rect {
        Rect::from_min_size(self.at, vec2(self.made.layout.width().max(8.0), self.made.layout.height()))
    }
}

/// The table of contents that was laid out.
#[derive(Default)]
pub(super) struct TocView {
    id: Option<BlockId>,
    rect: Option<Rect>,
    rows: Vec<Row>,
    /// The height from the last layout, and its width and size.
    was: Option<(BlockId, f32, (u32, u32))>,
    /// The line selected with the keys.
    row: Option<usize>,
}

impl TocView {
    /// Treats the table of contents as not placed.
    pub(super) fn clear(&mut self) {
        self.rect = None;
    }

    /// Drops the lines that were laid out (when the font or the language changed).
    pub(super) fn forget(&mut self) {
        self.rows.clear();
    }

    /// The rectangle of the table of contents (in the coordinates of the document).
    pub(super) fn rect_of(&self, id: &BlockId) -> Option<Rect> {
        self.rect.filter(|_| self.id.as_ref() == Some(id))
    }
}

impl Canvas {
    /// The selected table of contents.
    pub fn selected_toc(&self, doc: &Document) -> Option<(BlockId, Toc)> {
        crate::toc::toc_at(doc, &self.sel)
    }

    /// The rectangle of the table of contents (in screen coordinates).
    pub fn toc_rect(&self, id: &BlockId) -> Option<Rect> {
        self.toc.rect_of(id).map(|r| r.translate(self.origin.to_vec2()))
    }

    /// Lays out and places the table of contents. `left` and `top` are its top left, and `width` is the width
    /// of the text. Returns the rectangle it takes.
    pub(super) fn place_toc(&mut self, doc: &Document, b: &Block, t: Toc, left: f32, top: f32, width: f32) -> Rect {
        let z = self.zoom;
        let pad = PAD * z;
        let inner = width;
        let lines = doc.toc_lines(t.depth);
        let mut want: Vec<(Option<BlockId>, BlockKind, String)> = Vec::new();
        if t.title {
            want.push((None, BlockKind::Toc(Toc { depth: 0, title: true }), doc.toc_title().to_string()));
        }
        if lines.is_empty() {
            want.push((None, BlockKind::Paragraph, pw_i18n::tr("outline-none")));
        }
        let row = |l: pw_model::TocLine| (Some(doc.blocks()[l.block].id.clone()), BlockKind::Toc(Toc { depth: l.level, title: false }), l.text);
        want.extend(lines.into_iter().map(row));

        // When a line in the middle is added or removed, the other lines are not laid out again
        let mut old: HashMap<_, _> = std::mem::take(&mut self.toc.rows).into_iter().map(|o| ((o.to, o.made.key.kind), o.made)).collect();
        let mut rows = Vec::with_capacity(want.len());
        let mut y = top + pad;
        for (to, kind, text) in want {
            let key = LayoutKey { text, marks: Vec::new(), kind, width: quant(inner), zoom: quant(z) };
            let made = match old.remove(&(to.clone(), kind)) {
                Some(o) if o.key == key => o,
                _ => {
                    let made = self.build_layout(&key, inner);
                    Cached::new(key, made)
                }
            };
            let st = self.style(made.key.kind);
            let at = pos2(left + st.indent * z, y);
            y += made.layout.height() + st.space_after * z;
            rows.push(Row { to, text: made.key.text.clone(), made, at });
        }
        let rect = Rect::from_min_max(pos2(left - pad, top), pos2(left + width + pad, y + pad));
        self.toc.rows = rows;
        self.toc.id = Some(b.id.clone());
        self.toc.rect = Some(rect);
        rect
    }

    /// How much the height of the table of contents changed (when the cursor is after it). Scrolling by this
    /// much keeps the line being written from moving.
    pub(super) fn toc_growth(&mut self, doc: &Document, text_w: f32) -> f32 {
        let now = self.toc.id.clone().zip(self.toc.rect).map(|(id, r)| (id, r.height(), (quant(text_w), quant(self.zoom))));
        let was = std::mem::replace(&mut self.toc.was, now.clone());
        let (Some(was), Some(now)) = (was, now) else { return 0.0 };
        let below = doc.index_of(&now.0) < doc.index_of(&self.sel.focus.block);
        if was.0 == now.0 && was.2 == now.2 && below { now.1 - was.1 } else { 0.0 }
    }

    /// Selects a line in the selected table of contents (Tab, Shift+Tab). After either end, goes back to the
    /// whole table of contents.
    pub(super) fn next_toc_row(&mut self, back: bool) {
        let rows: Vec<usize> = (0..self.toc.rows.len()).filter(|i| self.toc.rows[*i].to.is_some()).collect();
        let at = self.toc.row.and_then(|r| rows.iter().position(|x| *x == r));
        let to = match (at, back) {
            (None, false) => Some(0),
            (None, true) => rows.len().checked_sub(1),
            (Some(i), false) => Some(i + 1),
            (Some(i), true) => i.checked_sub(1),
        };
        self.toc.row = to.and_then(|i| rows.get(i).copied());
    }

    /// The heading of the line selected with the keys.
    pub(super) fn picked_toc_row(&self) -> Option<BlockId> {
        self.toc.rows.get(self.toc.row?)?.to.clone()
    }

    /// Moves to a heading.
    pub(super) fn go_to_heading(&mut self, id: BlockId) {
        let p = Position::new(id, 0);
        self.sel = Selection::caret(p.clone());
        self.toc.row = None;
        self.picked_break = None;
        self.pending_marks = None;
        self.preferred_x = None;
        self.request_focus = true;
        self.reveal(Reveal::Top(p));
    }

    /// Draws the table of contents and makes its lines pressable.
    pub(super) fn paint_toc(&mut self, ui: &mut Ui, doc: &Document, origin: egui::Vec2, vp: Rect) {
        let Some((id, rect)) = self.toc.id.clone().zip(self.toc.rect) else { return };
        let picked = self.selected_toc(doc).is_some() && self.composition.block.is_none();
        if !picked {
            self.toc.row = None;
        }
        if rect.bottom() < vp.top() || rect.top() > vp.bottom() {
            return;
        }
        let painter = ui.painter_at(ui.clip_rect());
        let z = self.zoom;
        let r = rect.translate(origin);
        if !picked {
            painter.rect_filled(r, 6.0, GROUND);
        }
        let name = pw_i18n::tr("toc");
        let node = ui.scope_id().with(("pw-toc", id.as_str()));
        let whole = ui.interact(r, node, Sense::hover());
        ui.ctx().accesskit_node_builder(node, |n| {
            n.set_role(accesskit::Role::Group);
            n.set_label(name.clone());
            n.set_bounds(bounds(r));
        });
        if whole.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Default);
        }
        let mut go = None;
        let mut lines: Vec<(Rect, f32)> = Vec::new();
        for (i, row) in self.toc.rows.iter().enumerate() {
            let at = row.rect().translate(origin);
            let Some(to) = &row.to else { continue };
            if at.bottom() < ui.clip_rect().top() || at.top() > ui.clip_rect().bottom() {
                continue;
            }
            let link = node.with(to.as_str());
            let resp = ui.interact(at, link, Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand);
            ui.ctx().accesskit_node_builder(link, |n| {
                n.set_role(accesskit::Role::Link);
                n.set_label(row.text.clone());
                n.set_bounds(bounds(at));
            });
            let by_key = self.toc.row == Some(i);
            if resp.hovered() || by_key {
                lines.push((at, z.max(1.0)));
            }
            if by_key {
                painter.rect_stroke(at.expand2(vec2(4.0, 0.0)), 3.0, Stroke::new(2.0, INDIGO), StrokeKind::Outside);
            }
            if resp.clicked() {
                go = Some(to.clone());
            }
            resp.on_hover_text(pw_i18n::tr("toc-go"));
        }
        self.paint_toc_text(ui, &painter, origin, &lines);
        // The label at the top right
        let ink = if picked { DEEP } else { SOFT };
        let label = painter.layout_no_wrap(name, FontId::proportional(12.0 * z), ink);
        let pill = Align2::RIGHT_TOP.anchor_size(r.right_top() + vec2(-8.0, 6.0) * z, label.size() + vec2(16.0, 6.0));
        if picked {
            painter.rect_filled(pill, 4.0, TINT);
        } else {
            let c = [pill.left_top(), pill.right_top(), pill.right_bottom(), pill.left_bottom(), pill.left_top()];
            painter.extend(egui::Shape::dashed_line(&c, Stroke::new(1.0, EDGE), 3.0, 2.0));
        }
        painter.galley(pill.min + vec2(8.0, 3.0), label, ink);

        let (s, e) = crate::edit::ordered(doc, &self.sel);
        let at = doc.index_of(&id);
        if !self.sel.is_caret() && at >= doc.index_of(&s.block) && at <= doc.index_of(&e.block) {
            painter.rect_filled(r, 6.0, SELECTION.gamma_multiply(0.5));
        }
        if picked {
            painter.rect_stroke(r, 6.0, Stroke::new(2.0, INDIGO), StrokeKind::Inside);
        }
        if let Some(to) = go {
            self.go_to_heading(to);
            ui.ctx().request_repaint();
        }
    }

    fn paint_toc_text(&mut self, ui: &Ui, painter: &Painter, origin: egui::Vec2, underlined: &[(Rect, f32)]) {
        let ppp = ui.ctx().pixels_per_point();
        let mut atlas = std::mem::take(&mut self.atlas);
        let mut mesh = Mesh::default();
        if let Some(t) = atlas.texture_id() {
            mesh.texture_id = t;
        }
        for row in &self.toc.rows {
            let rect = row.rect().translate(origin);
            if !rect.intersects(ui.clip_rect()) {
                continue;
            }
            let base = rect.min;
            // "Headings will be listed here" is told apart from the characters of the text
            if row.made.key.kind == BlockKind::Paragraph {
                painter.text(rect.left_center(), Align2::LEFT_CENTER, &row.text, FontId::proportional(14.0 * self.zoom), SOFT);
                continue;
            }
            let mut pen = inline::Pen { atlas: &mut atlas, mesh: &mut mesh, painter, ppp };
            pen.text(&row.made.layout, base, 0.0);
            if let Some((_, w)) = underlined.iter().find(|u| u.0 == rect) {
                for run in row.made.layout.lines().flat_map(|l| l.items()).filter_map(|i| if let PositionedLayoutItem::GlyphRun(r) = i { Some(r) } else { None }) {
                    let y = base.y + run.baseline() + run.run().font_size() * 0.14;
                    let x = base.x + run.offset();
                    painter.line_segment([pos2(x, y), pos2(x + run.advance(), y)], Stroke::new(*w, INK));
                }
            }
        }
        painter.add(egui::Shape::mesh(mesh));
        self.atlas = atlas;
    }
}
