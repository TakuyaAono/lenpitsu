//! Tells screen readers (AccessKit) about the text.
//!
//! Uses the same form as the text boxes of egui. The canvas is a "multiline text input" node whose children
//! are one text node (`TextRun`) per line, and the positions of the caret and the selection are written on
//! the input node. One line break is added at the end of each paragraph. It is built only while a screen
//! reader is active (does nothing if egui is not using AccessKit).

use egui::{Id, Rect, Sense, Ui, UiBuilder, accesskit, vec2};
use pw_model::{Document, Position, text};

use super::Canvas;

/// Upper limit of characters in one text node (because `word_starts` of AccessKit is u8).
const MAX_RUN: usize = 255;
/// How many paragraphs to expose before and after the visible ones (so that a large document is not exposed
/// in full every frame).
const MARGIN_BLOCKS: usize = 30;

/// The range covered by one text node.
struct Run {
    block: usize,
    /// Grapheme position within the paragraph.
    start: usize,
    len: usize,
    id: Id,
}

impl Canvas {
    /// Outputs the canvas node and its child text nodes. `vp` is the visible range (content coordinates).
    pub(super) fn update_accesskit(&self, ui: &mut Ui, id: Id, doc: &Document, vp: Rect) {
        let ctx = ui.ctx().clone();
        let on = ctx
            .accesskit_node_builder(id, |b| {
                b.set_role(accesskit::Role::MultilineTextInput);
                b.set_label(pw_i18n::tr("canvas-name"));
            })
            .is_some();
        if on && self.sheets.on {
            return self.genko_accesskit(ui, id, doc, vp);
        }
        if !on || self.geom.is_empty() {
            return;
        }
        // Paragraphs to expose: those around the visible range, and those with the caret or the ends of the
        // selection
        let first = self
            .geom
            .iter()
            .position(|g| g.top + g.height >= vp.top())
            .unwrap_or(0);
        let last = self
            .geom
            .iter()
            .rposition(|g| g.top <= vp.bottom())
            .unwrap_or(first)
            .max(first);
        let lo = first.saturating_sub(MARGIN_BLOCKS);
        let hi = (last + MARGIN_BLOCKS).min(self.geom.len() - 1);
        let mut blocks: Vec<usize> = (lo..=hi).collect();
        for p in [&self.sel.anchor, &self.sel.focus] {
            if let Some(i) = doc.index_of(&p.block) {
                blocks.push(i);
            }
        }
        blocks.sort_unstable();
        blocks.dedup();

        let mut runs: Vec<Run> = Vec::new();
        let child = ui.new_child(
            UiBuilder::new()
                .id_salt("pw-canvas-a11y")
                .accessibility_parent(id),
        );
        for &bi in &blocks {
            let Some(g) = self.geom.get(bi) else { continue };
            let Some(c) = self.cache.get(&g.id) else { continue };
            let txt = self.shown_text(doc, &g.id);
            let graphemes = text::graphemes(txt);
            let rects = self.char_rects(doc, &g.id);
            let base = self.origin + vec2(g.x, g.top);
            let lines: Vec<_> = c.layout.lines().collect();
            let n_lines = lines.len().max(1);
            if let Some(b) = doc.blocks().get(bi).filter(|b| b.is_whole() && self.composition.block.as_ref() != Some(&g.id)) {
                // For a picture, the description is read aloud (a run is limited to 255 bytes, so it is
                // passed in parts). The lines of the table of contents are read separately as links
                let spoken = if let Some(p) = b.picture() {
                    if p.alt.is_empty() || p.decorative { pw_i18n::tr("picture-spoken-none") } else { pw_i18n::t!("picture-spoken", alt = p.alt.as_str()) }
                } else {
                    pw_i18n::tr("toc")
                };
                let mut lens: Vec<u8> = Vec::new();
                let mut rest = spoken.as_str();
                while !rest.is_empty() {
                    let n = rest.floor_char_boundary(255);
                    lens.push(n as u8);
                    rest = &rest[n..];
                }
                lens.push(1);
                let r = self.picture_rect(&g.id).or_else(|| self.toc_rect(&g.id)).unwrap_or(Rect::from_min_size(base, vec2(1.0, 1.0)));
                let run_id = id.with(("a11y", g.id.as_str(), "picture"));
                child.interact(r, run_id, Sense::hover());
                ctx.accesskit_node_builder(run_id, |b| {
                    b.set_role(accesskit::Role::TextRun);
                    b.set_text_direction(accesskit::TextDirection::LeftToRight);
                    b.set_bounds(accesskit::Rect { x0: r.min.x.into(), y0: r.min.y.into(), x1: r.max.x.into(), y1: r.max.y.into() });
                    b.set_value(format!("{spoken}\n"));
                    b.set_character_positions(vec![0.0; lens.len()]);
                    b.set_character_widths(vec![r.width(); lens.len()]);
                    b.set_character_lengths(lens);
                });
                runs.push(Run { block: bi, start: 0, len: 0, id: run_id });
                continue;
            }
            for li in 0..n_lines {
                let (start, end, line_rect) = match lines.get(li) {
                    Some(line) => {
                        let r = line.text_range();
                        let m = line.metrics();
                        let s = text::grapheme_index(txt, r.start.min(txt.len()));
                        let e = text::grapheme_index(txt, r.end.min(txt.len()));
                        let rect = Rect::from_min_max(
                            base + vec2(m.inline_min_coord, m.block_min_coord),
                            base + vec2(m.inline_max_coord.max(m.inline_min_coord + 1.0), m.block_max_coord),
                        );
                        (s, e, rect)
                    }
                    None => (0, 0, Rect::from_min_size(base, vec2(1.0, g.height.max(1.0)))),
                };
                let last_line = li + 1 == n_lines;
                // Split lines every MAX_RUN characters (the line break at the end of a paragraph counts as
                // one character)
                let total = end - start + usize::from(last_line);
                let chunks = total.div_ceil(MAX_RUN).max(1);
                let mut prev_id: Option<Id> = None;
                for ci in 0..chunks {
                    let cs = start + ci * MAX_RUN;
                    let ce = (cs + MAX_RUN).min(end);
                    let with_newline = last_line && ci + 1 == chunks;
                    let run_id = id.with(("a11y", g.id.as_str(), li, ci));
                    let mut value = String::new();
                    let mut lens: Vec<u8> = Vec::new();
                    let mut pos: Vec<f32> = Vec::new();
                    let mut widths: Vec<f32> = Vec::new();
                    let x0 = rects.get(cs).map(|r| r.left()).unwrap_or(line_rect.left());
                    for gi in cs..ce {
                        // For math, have the LaTeX read in place of the one character (a character can be up
                        // to 255 bytes long)
                        let math = c.key.marks.iter().find_map(|m| match &m.kind {
                            pw_model::MarkKind::Math { latex, .. } if m.range.contains(&gi) => Some(format!(" {latex} ")),
                            pw_model::MarkKind::Footnote(n) if m.range.contains(&gi) => {
                                // The order of the numbers does not change during composition either
                                let first: usize = n.parse().unwrap_or(1);
                                let text = doc.blocks()[bi].footnotes().get(first - 1 - doc.footnotes_before(bi)).map_or("", |f| f.1);
                                Some(format!(" {} ", pw_i18n::t!("footnote-a11y", n = first, text = text)))
                            }
                            _ => None,
                        });
                        let s = math.as_deref().unwrap_or(graphemes.get(gi).copied().unwrap_or(""));
                        let s = &s[..s.floor_char_boundary(255)];
                        value.push_str(s);
                        lens.push(s.len().min(255) as u8);
                        let r = rects.get(gi).copied().unwrap_or(line_rect);
                        pos.push(r.left() - x0);
                        widths.push(r.width());
                    }
                    let run_right = rects
                        .get(ce.saturating_sub(1))
                        .filter(|_| ce > cs)
                        .map(|r| r.right())
                        .unwrap_or(x0);
                    if with_newline {
                        value.push('\n');
                        lens.push(1);
                        pos.push(run_right - x0);
                        widths.push(0.0);
                    }
                    let rect = Rect::from_min_max(
                        egui::pos2(x0, line_rect.top()),
                        egui::pos2(run_right.max(x0 + 1.0), line_rect.bottom()),
                    );
                    child.interact(rect, run_id, Sense::hover());
                    ctx.accesskit_node_builder(run_id, |b| {
                        b.set_role(accesskit::Role::TextRun);
                        b.set_text_direction(accesskit::TextDirection::LeftToRight);
                        b.set_bounds(accesskit::Rect {
                            x0: rect.min.x.into(),
                            y0: rect.min.y.into(),
                            x1: rect.max.x.into(),
                            y1: rect.max.y.into(),
                        });
                        b.set_value(value);
                        b.set_character_lengths(lens);
                        b.set_character_positions(pos);
                        b.set_character_widths(widths);
                        if let Some(p) = prev_id {
                            b.set_previous_on_line(p.accesskit_id());
                        }
                    });
                    if let Some(p) = prev_id {
                        ctx.accesskit_node_builder(p, |b| b.set_next_on_line(run_id.accesskit_id()));
                    }
                    prev_id = Some(run_id);
                    runs.push(Run {
                        block: bi,
                        start: cs,
                        len: ce - cs,
                        id: run_id,
                    });
                }
            }
        }

        let to_pos = |p: &Position| -> Option<accesskit::TextPosition> {
            let bi = doc.index_of(&p.block)?;
            let mut mine = runs.iter().filter(|r| r.block == bi);
            // Treat a wrap position as the start of the next line. The end of a paragraph is the end of its
            // last line (before the line break)
            let r = mine
                .clone()
                .find(|r| p.offset < r.start + r.len)
                .or_else(|| mine.next_back())?;
            Some(accesskit::TextPosition {
                node: r.id.accesskit_id(),
                character_index: p.offset.saturating_sub(r.start).min(r.len),
            })
        };
        if let (Some(anchor), Some(focus)) = (to_pos(&self.sel.anchor), to_pos(&self.sel.focus)) {
            ctx.accesskit_node_builder(id, |b| {
                b.set_text_selection(accesskit::TextSelection { anchor, focus });
            });
        }
    }
}
