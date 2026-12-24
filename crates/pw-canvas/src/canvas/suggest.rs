//! AI proposals drawn over the text (a display like the diff review of VS Code).
//!
//! - Deleted parts: a red strikethrough and a light red background on those characters in the text
//! - Added parts and proposed text: a frame inserted below the target paragraph (additions in green), with
//!   "Accept" and "Reject" buttons
//!
//! The text itself does not change (until accepted, the document stays as before the proposal). The frame
//! cannot be edited, and the caret does not enter it.

use std::ops::Range;
use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Color32, FontId, Galley, Rect, Stroke, TextFormat, Ui, pos2, vec2};
use parley::{Affinity, Cursor};
use pw_model::{BlockId, Document, text};

use super::Canvas;

pub(super) const DELETE_RED: Color32 = Color32::from_rgb(0x9B, 0x2A, 0x22);
pub(super) const INSERT_GREEN: Color32 = Color32::from_rgb(0x1F, 0x6B, 0x45);
const GHOST_FILL: Color32 = Color32::from_rgb(0xF2, 0xF8, 0xF4);
const GHOST_RULE: Color32 = Color32::from_rgb(0xB9, 0xD9, 0xC6);
pub(super) const AI_BLUE: Color32 = Color32::from_rgb(0x2F, 0x43, 0xA3);
/// Padding of the frame, and the heights of its heading row and button row.
const PAD: f32 = 8.0;
const HEAD_H: f32 = 18.0;
const BUTTONS_H: f32 = 26.0;
/// Space below the frame.
pub(super) const GAP: f32 = 8.0;

/// One proposal drawn over the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    /// Proposal ID, and the number of the change in it.
    pub key: (String, usize),
    /// The target paragraph.
    pub block: BlockId,
    /// Ranges to delete in the paragraph (grapheme positions).
    pub strike: Vec<Range<usize>>,
    /// Place to add without deleting (a grapheme position). On manuscript paper a line is shown between the
    /// characters.
    pub insert: Vec<usize>,
    /// Heading of the frame inserted below the paragraph (for example 「AI の提案 #1 置き換え」).
    pub label: String,
    /// The page break before a paragraph: true for a proposal to add it, false for one to remove it. The text
    /// does not change.
    pub page_break: Option<bool>,
    /// The proposed text shown in the frame, as a sequence of `(string, whether it was added)`. Line breaks
    /// separate paragraphs.
    pub after: Vec<(String, bool)>,
}

/// Button pressed in a proposal frame in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuggestionAction {
    Accept((String, usize)),
    Reject((String, usize)),
}

/// A frame laid out in one frame of the UI.
pub(super) struct Ghost {
    pub index: usize,
    pub galley: Arc<Galley>,
    /// The frame in content coordinates (decided by place).
    pub rect: Rect,
}

/// Leaves space between lines when text with a background and an underline continues over several lines. egui
/// draws lines from top to bottom, so without the space the background of the next line paints over the
/// underline of the previous one (the line would survive only where it extends right of the next line, and on
/// the last line).
pub fn keep_underlines(ui: &Ui, job: &mut LayoutJob) {
    // The amount the background extends upwards (1, from `TextFormat::expand_bg`) plus the line width, plus
    // an allowance for blurring
    const GAP: f32 = 3.0;
    for s in &mut job.sections {
        s.format.line_height = Some(ui.fonts_mut(|f| f.row_height(&s.format.font_id)) + GAP);
    }
}

impl Suggestion {
    /// Lays out the proposed text to the width `width`.
    pub fn layout(&self, ui: &Ui, width: f32, zoom: f32) -> Arc<Galley> {
        let font = FontId::proportional(14.0 * zoom);
        let mut job = LayoutJob::default();
        job.wrap.max_width = width;
        for (t, added) in &self.after {
            let f = if *added {
                TextFormat {
                    font_id: font.clone(),
                    color: INSERT_GREEN,
                    underline: Stroke::new(1.0, INSERT_GREEN),
                    background: Color32::from_rgb(0xDD, 0xF0, 0xE3),
                    ..Default::default()
                }
            } else {
                TextFormat { font_id: font.clone(), color: Color32::from_rgb(0x3B, 0x39, 0x34), ..Default::default() }
            };
            job.append(t, 0.0, f);
        }
        if let Some(add) = self.page_break {
            let color = if add { INSERT_GREEN } else { DELETE_RED };
            let f = TextFormat { font_id: font, color, ..Default::default() };
            job.append(&pw_i18n::tr(if add { "page-break-add" } else { "page-break-drop" }), 0.0, f);
        } else if self.after.is_empty() {
            let f = TextFormat { font_id: FontId::proportional(12.0 * zoom), color: DELETE_RED, ..Default::default() };
            job.append(&pw_i18n::tr("suggest-delete-paragraph"), 0.0, f);
        }
        keep_underlines(ui, &mut job);
        ui.fonts_mut(|f| f.layout_job(job))
    }
}

impl Ghost {
    pub fn height(&self) -> f32 {
        PAD * 2.0 + HEAD_H + self.galley.size().y + BUTTONS_H
    }
}

impl Canvas {
    /// Sets the proposals drawn over the text (call when the proposals or the document change, not
    /// necessarily every frame).
    pub fn set_suggestions(&mut self, s: Vec<Suggestion>) {
        if s != self.suggestions {
            self.suggestions = s;
        }
    }

    pub fn suggestions(&self) -> &[Suggestion] {
        &self.suggestions
    }

    /// Lays out the contents of the frame (width `width`).
    pub(super) fn build_ghosts(&mut self, ui: &Ui, width: f32) {
        let z = self.zoom;
        self.ghosts = self
            .suggestions
            .iter()
            .enumerate()
            .map(|(index, s)| {
                let galley = s.layout(ui, (width - PAD * 2.0).max(40.0), z);
                Ghost {
                    index,
                    galley,
                    rect: Rect::NOTHING,
                }
            })
            .collect();
    }

    /// The strikethrough on deleted ranges (drawn over the characters of the text), the frames and the
    /// buttons. Returns the button pressed.
    pub(super) fn paint_suggestions(&mut self, ui: &mut Ui, doc: &Document, origin: egui::Vec2, vp: Rect) -> Option<SuggestionAction> {
        let painter = ui.painter_at(ui.clip_rect());
        // Strikethrough
        for s in &self.suggestions {
            let Some(g) = self.geom.iter().find(|g| g.id == s.block) else {
                continue;
            };
            if g.top + g.height < vp.top() || g.top > vp.bottom() {
                continue;
            }
            let Some(c) = self.cache.get(&s.block) else {
                continue;
            };
            let txt = self.shown_text(doc, &s.block);
            let base = pos2(g.x, g.top) + origin;
            for r in &s.strike {
                let fb = text::byte_offset(txt, r.start).unwrap_or(txt.len());
                let tb = text::byte_offset(txt, r.end).unwrap_or(txt.len());
                let sel = parley::Selection::new(
                    Cursor::from_byte_index(&c.layout, fb, Affinity::Downstream),
                    Cursor::from_byte_index(&c.layout, tb, Affinity::Upstream),
                );
                for (bb, _) in sel.geometry(&c.layout) {
                    let rr = Rect::from_min_max(
                        base + vec2(bb.x0 as f32, bb.y0 as f32),
                        base + vec2(bb.x1 as f32, bb.y1 as f32),
                    );
                    painter.rect_filled(rr, 0.0, Color32::from_rgba_unmultiplied(0x9B, 0x2A, 0x22, 30));
                    painter.hline(rr.x_range(), rr.center().y, Stroke::new(1.3, DELETE_RED));
                }
            }
        }
        // Frame
        let mut out = None;
        let ghosts = std::mem::take(&mut self.ghosts);
        for gh in &ghosts {
            let r = gh.rect.translate(origin);
            if r.bottom() < vp.top() + origin.y - 50.0 || r.top() > vp.bottom() + origin.y + 50.0 {
                continue;
            }
            let s = &self.suggestions[gh.index];
            painter.rect(r, 6.0, GHOST_FILL, Stroke::new(1.0, GHOST_RULE), egui::StrokeKind::Inside);
            painter.text(
                r.min + vec2(PAD, PAD),
                egui::Align2::LEFT_TOP,
                &s.label,
                FontId::proportional(12.0),
                AI_BLUE,
            );
            painter.galley(r.min + vec2(PAD, PAD + HEAD_H), gh.galley.clone(), Color32::BLACK);
            let by = r.bottom() - PAD - BUTTONS_H + 2.0;
            let accept = Rect::from_min_size(pos2(r.left() + PAD, by), vec2(64.0, BUTTONS_H - 4.0));
            let reject = Rect::from_min_size(pos2(accept.right() + 6.0, by), vec2(64.0, BUTTONS_H - 4.0));
            if ui.put(accept, egui::Button::new(pw_i18n::tr("accept"))).on_hover_text(pw_i18n::tr("suggest-accept-tip")).clicked() {
                out = Some(SuggestionAction::Accept(s.key.clone()));
            }
            if ui.put(reject, egui::Button::new(pw_i18n::tr("reject"))).on_hover_text(pw_i18n::tr("suggest-reject-tip")).clicked() {
                out = Some(SuggestionAction::Reject(s.key.clone()));
            }
        }
        self.ghosts = ghosts;
        out
    }
}
