//! Editing on a selection (typing, deleting, splitting and joining paragraphs, marks, paragraph kinds).
//!
//! Independent of the UI. Every operation builds one pw-model transaction, passes it to [`Session::commit`],
//! and returns the selection after the operation.

use pw_model::{
    Block, BlockAttrs, BlockId, BlockKind, Coalesce, Document, Mark, MarkKind, MarkSet, ModelError, Op,
    Picture, Position, Selection, Session, Transaction, text,
};

use crate::picture;

/// Start and end of the selection (in document order).
pub fn ordered(doc: &Document, sel: &Selection) -> (Position, Position) {
    let key = |p: &Position| (doc.index_of(&p.block).unwrap_or(usize::MAX), p.offset);
    if key(&sel.anchor) <= key(&sel.focus) {
        (sel.anchor.clone(), sel.focus.clone())
    } else {
        (sel.focus.clone(), sel.anchor.clone())
    }
}

/// A record for correcting the selected range so that it points to the same text after the characters changed
/// from outside (an AI proposal was accepted and so on).
pub struct Held {
    sel: Selection,
    /// The start and end of the range.
    ends: (Position, Position),
    /// The characters of those paragraphs before the change.
    texts: (String, String),
}

impl Held {
    /// `None` if no characters are selected.
    pub fn new(doc: &Document, sel: &Selection) -> Option<Self> {
        let ends = (!sel.is_caret()).then(|| ordered(doc, sel))?;
        let text = |p: &Position| doc.block(&p.block).map(|b| b.text().to_string());
        Some(Self { sel: sel.clone(), texts: (text(&ends.0)?, text(&ends.1)?), ends })
    }

    /// The range after the change. If the change is inside, the ends move so that the characters outside them
    /// stay the same.
    pub fn now(&self, doc: &Document) -> Selection {
        let moved = |p: &Position, old: &str, is_end: bool| {
            let Some(b) = doc.block(&p.block).filter(|b| b.text() != old) else { return p.clone() };
            let (old, new) = (text::graphemes(old), text::graphemes(b.text()));
            let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
            let tail = old.iter().rev().zip(new.iter().rev()).take_while(|(a, b)| a == b).count();
            let (from_start, from_end) = (p.offset, old.len().saturating_sub(p.offset));
            // The start is counted from the characters before it, and the end from those after it. If those
            // changed, it is counted from the other side
            let at = match (from_start <= head, from_end <= tail) {
                (true, false) => from_start,
                (true, true) if !is_end => from_start,
                (_, true) => new.len().saturating_sub(from_end),
                (false, false) if is_end => new.len() - tail,
                (false, false) => head,
            };
            Position::new(p.block.clone(), at.min(new.len()))
        };
        let (a, z) = (moved(&self.ends.0, &self.texts.0, false), moved(&self.ends.1, &self.texts.1, true));
        if self.sel.anchor == self.ends.0 { Selection { anchor: a, focus: z } } else { Selection { anchor: z, focus: a } }
    }
}

/// Brings a position into the document (the start if there are no blocks, the end if it is past the number of
/// characters). Brings it to a position in the document. It is not put on a table of contents that manuscript
/// paper does not show, but on the paragraph right after it (or before it if there is none).
pub fn clamp(doc: &Document, p: &Position) -> Position {
    let hidden = doc.toc().map(|t| t.0).filter(|i| doc.mode == pw_model::Mode::Genko && doc.blocks()[*i].id == p.block);
    if let Some(i) = hidden {
        if let Some(n) = doc.blocks().get(i + 1) {
            return Position::new(n.id.clone(), 0);
        }
        if let Some(n) = i.checked_sub(1).map(|j| &doc.blocks()[j]) {
            return Position::new(n.id.clone(), n.len());
        }
    }
    match doc.block(&p.block) {
        Some(b) => Position::new(p.block.clone(), p.offset.min(b.len())),
        None => Position::new(doc.blocks()[0].id.clone(), 0),
    }
}

pub fn clamp_sel(doc: &Document, s: &Selection) -> Selection {
    Selection {
        anchor: clamp(doc, &s.anchor),
        focus: clamp(doc, &s.focus),
    }
}

/// Marks to apply to the next character typed at the caret (those of the preceding character; links, furigana
/// and math are not carried over).
pub fn marks_at(doc: &Document, p: &Position) -> Vec<MarkKind> {
    let Some(b) = doc.block(&p.block) else {
        return Vec::new();
    };
    let at = if p.offset > 0 {
        p.offset - 1
    } else if !b.is_empty() {
        0
    } else {
        return Vec::new();
    };
    b.marks()
        .kinds_at(at)
        .into_iter()
        .filter(MarkKind::is_inherited)
        .collect()
}

/// Number of selected characters (counted in the same way as for the document).
pub fn selected_len(doc: &Document, sel: &Selection) -> usize {
    let (s, e) = ordered(doc, sel);
    let (Some(i0), Some(i1)) = (doc.index_of(&s.block), doc.index_of(&e.block)) else {
        return 0;
    };
    let before = doc.blocks()[i0..i1].iter().map(|b| b.len()).sum::<usize>();
    (before + e.offset).saturating_sub(s.offset)
}

/// Text of the selection (line breaks between blocks, tabs between cells of the same row). Cells with line
/// breaks, tabs or quotes are quoted the way Excel does (so that pasting gives the same table back).
pub fn selected_text(doc: &Document, sel: &Selection) -> String {
    let (s, e) = ordered(doc, sel);
    let (Some(i0), Some(i1)) = (doc.index_of(&s.block), doc.index_of(&e.block)) else {
        return String::new();
    };
    let part = |i: usize| {
        let b = &doc.blocks()[i];
        if let Some(t) = b.kind().toc() {
            return if doc.is_hidden(i) { String::new() } else { crate::toc::plain(doc, t) };
        }
        // Pictures are given as text: the description, or else the file name
        if let Some(p) = b.picture() {
            return if p.alt.is_empty() { p.image.name().to_string() } else { p.alt.clone() };
        }
        let from = if i == i0 { s.offset } else { 0 };
        let to = if i == i1 { e.offset } else { b.len() };
        plain_part(b, from, to)
    };
    let cell = |i: usize| doc.blocks()[i].kind().cell();
    let one_cell = cell(i0).zip(cell(i1)).is_some_and(|(a, b)| a.same_cell(b));
    let mut out = String::new();
    let mut i = i0;
    while i <= i1 {
        // Gather the paragraphs of the same cell
        let end = match cell(i) {
            Some(c) => (i..=i1).take_while(|&j| cell(j).is_some_and(|d| d.same_cell(c))).last().unwrap_or(i),
            None => i,
        };
        let text = (i..=end).map(part).collect::<Vec<_>>().join("\n");
        // A table of contents that is not shown, or that has no lines, leaves no empty line either
        if text.is_empty() && doc.blocks()[i].kind().toc().is_some() {
            i = end + 1;
            continue;
        }
        if i > i0 {
            let same_row = matches!((cell(i - 1), cell(i)), (Some(a), Some(c)) if a.table == c.table && a.row == c.row);
            out.push(if same_row { '\t' } else { '\n' });
        }
        if cell(i).is_some() && !one_cell && text.contains(['\n', '\t', '"']) {
            out.push_str(&format!("\"{}\"", text.replace('"', "\"\"")));
        } else {
            out.push_str(&text);
        }
        i = end + 1;
    }
    out
}

/// Text of part of a block. Math is given as LaTeX text.
fn plain_part(b: &Block, from: usize, to: usize) -> String {
    let part = text::slice(b.text(), from..to).unwrap_or("");
    if !part.contains(pw_model::OBJECT) {
        return part.to_string();
    }
    let mut out = String::new();
    for (k, g) in text::graphemes(part).into_iter().enumerate() {
        match b.math_at(from + k) {
            Some((latex, true)) => out.push_str(&format!("$${latex}$$")),
            Some((latex, false)) => out.push_str(&format!("${latex}$")),
            // Text passed to other software does not include footnote numbers
            None if b.footnote_at(from + k).is_some() => {}
            None => out.push_str(g),
        }
    }
    out
}

/// A copy of the selection (including marks, math, furigana and pictures). If only part of a table is
/// selected, it becomes a small table of those rows and columns. Within a single cell, it is copied as
/// ordinary paragraphs.
/// Furigana cut at an end is removed, so that the reading does not stay on the remaining base characters.
pub fn copy_blocks(doc: &Document, sel: &Selection) -> Vec<Block> {
    let (s, e) = ordered(doc, sel);
    let (Some(i0), Some(i1)) = (doc.index_of(&s.block), doc.index_of(&e.block)) else {
        return Vec::new();
    };
    let blocks = &doc.blocks()[i0..=i1];
    let cell = |b: &Block| b.kind().cell();
    let one_cell = cell(&blocks[0]).zip(cell(&blocks[i1 - i0])).is_some_and(|(a, b)| a.same_cell(b));
    let part = |(i, b): (usize, &Block)| {
        let from = if i == 0 { s.offset } else { 0 };
        let to = if i0 + i == i1 { e.offset } else { b.len() };
        let marks = b.marks().iter().filter_map(|m| {
            let r = m.range.start.max(from)..m.range.end.min(to);
            let cut = matches!(m.kind, MarkKind::Ruby { .. } | MarkKind::Tcy(_)) && r != m.range;
            (r.start < r.end && !cut).then(|| Mark::new(m.kind.clone(), r.start - from..r.end - from))
        });
        let mut attrs = b.attrs.clone();
        // Before the first paragraph is outside the selected range
        attrs.break_before = i > 0 && doc.page_break_at(i0 + i);
        if one_cell {
            attrs.kind = BlockKind::Paragraph;
        }
        Block::new(b.id.clone(), attrs, text::slice(b.text(), from..to).unwrap_or("")).with_marks(marks)
    };
    let mut out: Vec<Block> = blocks.iter().enumerate().map(part).collect();
    if let Some((i, _)) = doc.toc().filter(|(i, _)| doc.is_hidden(*i) && (i0..=i1).contains(i)) {
        // Manuscript paper does not show it, so it is not copied (tables do not span the table of contents,
        // so it is removed later, to match the numbers below)
        let hidden = doc.blocks()[i].id.clone();
        return copy_tables(doc, i0, i1, one_cell, out).into_iter().filter(|b| b.id != hidden).collect();
    }
    out = copy_tables(doc, i0, i1, one_cell, out);
    out
}

/// Of the copied paragraphs `out` (`i0..=i1` of the document), turns a table of which only a part is selected
/// into a table of only those rows and columns.
fn copy_tables(doc: &Document, i0: usize, i1: usize, one_cell: bool, mut out: Vec<Block>) -> Vec<Block> {
    if !one_cell {
        // Start with the table at the end (changing the first one would shift the numbers)
        let ends = [i1, i0].map(|i| pw_model::table_range(doc.blocks(), i));
        let same = ends[0] == ends[1];
        for r in ends.into_iter().flatten().take(if same { 1 } else { 2 }) {
            if r.start < i0 || r.end > i1 + 1 {
                let at = r.start.max(i0) - i0..r.end.min(i1 + 1) - i0;
                let cells = small_table(&doc.blocks()[r], &out[at.clone()]);
                out.splice(at, cells);
            }
        }
    }
    out
}

/// Makes the cells `picked` of the table `whole` into a table of only those rows and columns. Cells that are
/// not selected become empty, and merged cells are kept within the range.
fn small_table(whole: &[Block], picked: &[Block]) -> Vec<Block> {
    let cells = || picked.iter().filter_map(|b| b.kind().cell());
    let rows = cells().map(|c| c.row).min().unwrap_or(0)..cells().map(|c| c.row).max().unwrap_or(0) + 1;
    let cols = cells().map(|c| c.col).min().unwrap_or(0)..cells().map(|c| c.col.saturating_add(c.cols)).max().unwrap_or(1);
    let mut out: Vec<Block> = Vec::new();
    for g in pw_model::Grid::of(whole).cells {
        let c = g.cell;
        let (top, left) = (c.row.max(rows.start), c.col.max(cols.start));
        let (bottom, right) = (c.row.saturating_add(c.rows).min(rows.end), c.col.saturating_add(c.cols).min(cols.end));
        if top >= bottom || left >= right {
            continue;
        }
        let kind = BlockKind::Cell(pw_model::Cell { row: top - rows.start, col: left - cols.start, rows: bottom - top, cols: right - left, ..c });
        let before = out.len();
        out.extend(picked.iter().filter(|b| b.kind().cell().is_some_and(|p| p.same_cell(c))).cloned());
        if out.len() == before {
            let b = &whole[g.blocks.start];
            out.push(Block::new(b.id.clone(), BlockAttrs::new(kind), ""));
        }
        out[before..].iter_mut().for_each(|b| b.attrs.kind = kind);
    }
    // Cells that continue from a row above are placed again as belonging to the first row of the range
    out.sort_by_key(|b| b.kind().cell().map(|c| (c.row, c.col)));
    out
}

fn is_cell(b: &Block) -> bool {
    b.kind().cell().is_some()
}

/// The lines used when putting only tables into a table cell or on manuscript paper. Cells of the same row
/// are joined with tabs (formatting and footnotes stay).
fn cell_lines(blocks: &[Block]) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut last: Option<pw_model::Cell> = None;
    for b in blocks {
        let c = b.kind().cell();
        let next_cell = last.zip(c).is_some_and(|(a, c)| a.row == c.row && a.table == c.table && !a.same_cell(c));
        if !next_cell {
            lines.push(Line::default());
        }
        let Some(l) = lines.last_mut() else { continue };
        if next_cell {
            l.text.push('\t');
        }
        let at = text::grapheme_len(&l.text);
        l.text.push_str(b.text());
        l.marks.extend(b.marks().iter().map(|m| Mark::new(m.kind.clone(), m.range.start + at..m.range.end + at)));
        last = c;
    }
    lines
}

/// Inserts what [`copy_blocks`] copied (replacing the selection). From the second paragraph on, the kind is
/// copied too.
///
/// A table becomes a new table. When only tables go into a table cell or on manuscript paper, they become
/// text separated by tabs (formatting and footnotes stay). When a table and other things go into a table
/// cell, they are placed after that table.
pub fn insert_blocks(session: &mut Session, sel: &Selection, blocks: &[Block], now_ms: u64) -> Result<Selection, ModelError> {
    let mut blocks = blocks.to_vec();
    // So that characters set side by side do not merge with their neighbors when the same thing is pasted
    // next to itself
    for b in blocks.iter_mut().filter(|b| b.marks().iter().any(is_tcy)) {
        let fresh = |m: &Mark| if is_tcy(m) { Mark::new(MarkKind::tcy(), m.range.clone()) } else { m.clone() };
        let marks: Vec<Mark> = b.marks().iter().map(fresh).collect();
        *b = b.clone().with_marks(marks);
    }
    if let Some(at) = blocks.iter().position(|b| b.kind().toc().is_some()) {
        let doc = session.doc();
        let (s, e) = ordered(doc, sel);
        let (i0, i1) = (doc.index_of(&s.block), doc.index_of(&e.block));
        // A table of contents that disappears with the selection is not counted
        let has = doc.toc().is_some_and(|(i, _)| sel.is_caret() || Some(i) < i0 || Some(i) > i1);
        // A document has only one table of contents. Manuscript paper does not show it, and it cannot be in a
        // table
        if has || doc.mode == pw_model::Mode::Genko || doc.block(&s.block).is_some_and(is_cell) {
            let on = blocks.remove(at).attrs.break_before;
            match blocks.get_mut(at) {
                Some(next) if on => next.attrs.break_before = true,
                None if at == 0 => return Ok(sel.clone()),
                _ => {}
            }
        }
    }
    if blocks.iter().any(is_cell) {
        let doc = session.doc();
        let genko = doc.mode == pw_model::Mode::Genko;
        if blocks.iter().all(is_cell) && (genko || doc.block(&ordered(doc, sel).0.block).is_some_and(is_cell)) {
            return insert_lines(session, sel, cell_lines(&blocks), Coalesce::Never, now_ms);
        }
        let next = doc.next_table();
        let mut tables: Vec<u32> = Vec::new();
        for b in &mut blocks {
            let Some(mut c) = b.kind().cell() else { continue };
            let k = tables.iter().position(|t| *t == c.table).unwrap_or_else(|| {
                tables.push(c.table);
                tables.len() - 1
            });
            c.table = next + k as u32;
            b.attrs.kind = if genko { BlockKind::Paragraph } else { BlockKind::Cell(c) };
        }
        let here = doc.index_of(&ordered(doc, sel).0.block);
        if let Some(r) = here.filter(|_| !genko).and_then(|i| pw_model::table_range(doc.blocks(), i)) {
            return insert_below(session, sel, r.end - 1, blocks, now_ms);
        }
    }
    let blocks = &blocks;
    let mut lines: Vec<Line> = blocks
        .iter()
        .enumerate()
        .map(|(i, b)| Line {
            text: b.text().to_string(),
            marks: b.marks().iter().cloned().collect(),
            kind: (i > 0 || is_cell(b) || b.kind().toc().is_some()).then_some(b.kind()),
            picture: b.picture().cloned(),
            page_break: b.attrs.break_before,
        })
        .collect();
    if blocks[0].kind().cell().is_some() {
        // Nor does a table go into the current paragraph
        lines.insert(0, Line::default());
    } else if blocks[0].kind().toc().is_some() {
        lines.insert(0, Line::default());
    }
    let doc = session.doc();
    let here = doc.block(&sel.focus.block);
    if lines.iter().any(|l| l.picture.is_some()) {
        // Pictures cannot go into table cells or manuscript paper
        let end = ordered(doc, sel).0;
        if doc.mode == pw_model::Mode::Genko || doc.block(&end.block).is_some_and(|b| b.kind().cell().is_some()) {
            // When dropping a picture with a page break, the page break goes to the next paragraph
            let mut carry = false;
            lines.retain_mut(|l| {
                let on = std::mem::take(&mut carry) || l.page_break;
                (l.page_break, carry) = (on, on && l.picture.is_some());
                l.picture.is_none()
            });
            if lines.is_empty() {
                return Ok(sel.clone());
            }
        } else if let [Line { picture: Some(p), .. }] = &lines[..]
            && sel.is_caret()
            && here.is_some_and(|b| sel.focus.offset == b.len())
        {
            // One picture at the end of a paragraph is the same as inserting from a file
            let p = p.clone();
            return picture::insert(session, sel, &picture::Place::Caret, vec![p], now_ms);
        } else if lines[0].picture.is_some() {
            // A picture does not go into the current paragraph
            lines.insert(0, Line::default());
        }
    }
    insert_lines(session, sel, lines, Coalesce::Never, now_ms)
}

/// Puts them after block number `at` as separate paragraphs.
fn insert_below(session: &mut Session, sel: &Selection, at: usize, blocks: Vec<Block>, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let mut prev = doc.blocks()[at].id.clone();
    let next_is_text = doc.blocks().get(at + 1).is_some_and(|b| !is_cell(b));
    let mut new: Vec<(BlockAttrs, String, Vec<Mark>)> =
        blocks.into_iter().map(|b| (b.attrs.clone(), b.text().to_string(), b.marks().iter().cloned().collect())).collect();
    // After a table, leave a paragraph to continue writing in
    if new.last().is_some_and(|b| b.0.kind.cell().is_some()) && !next_is_text {
        new.push((BlockAttrs::new(BlockKind::Paragraph), String::new(), Vec::new()));
    }
    let mut ops = Vec::new();
    let mut end = Position::new(prev.clone(), 0);
    for (mut attrs, text, marks) in new {
        attrs.protected = false;
        let b = session.doc_for_ops().new_block(attrs, &text).with_marks(marks);
        end = Position::new(b.id.clone(), b.len());
        let id = b.id.clone();
        ops.push(Op::InsertBlock { after: Some(std::mem::replace(&mut prev, id)), block: b });
    }
    commit(session, sel, ops, Selection::caret(end), Coalesce::Never, now_ms)
}

/// One paragraph to insert.
#[derive(Default)]
struct Line {
    text: String,
    marks: Vec<Mark>,
    /// Kind of the new paragraph (`None` follows the current paragraph).
    kind: Option<BlockKind>,
    /// Make it a picture paragraph.
    picture: Option<Picture>,
    /// Breaks the page before it (not looked at for the first paragraph).
    page_break: bool,
}

/// Ops that delete the selection (empty if there is no selection). Also returns the caret position after
/// deleting. Page breaks the range spans are deleted too. The one before the starting paragraph is kept.
pub(crate) fn delete_range_ops(doc: &Document, sel: &Selection) -> Result<(Vec<Op>, Position), ModelError> {
    let (mut ops, mut at) = range_ops(doc, sel, false)?;
    // When both sides of the deleted part join into one letter
    if let Err(e @ ModelError::GraphemeMerge(_)) = after_ops(doc, &ops, &at.block) {
        let (o, sel) = regrouped(doc, &ops, Selection::caret(at)).ok_or(e)?;
        (ops, at) = (o, sel.focus);
    }
    let (s, e) = ordered(doc, sel);
    let (Some(i0), Some(i1)) = (doc.index_of(&s.block), doc.index_of(&e.block)) else { return Ok((ops, at)) };
    if i0 == i1 {
        return Ok((ops, at));
    }
    let breaks: Vec<usize> = (i0 + 1..=i1).filter(|i| doc.page_break_at(*i)).collect();
    if !breaks.is_empty() {
        // A paragraph that remains may also have become an empty paragraph, so look at the document after the
        // deletion
        let mut now = doc.clone();
        now.apply(Transaction { ops: ops.clone(), ..Transaction::user() })?;
        for id in breaks.into_iter().map(|i| &doc.blocks()[i].id).filter(|id| now.block(id).is_some()) {
            ops.extend(now.set_page_break_op(id, false)?);
        }
    }
    doc.keep_page_breaks_in(i0..i0 + 1, &mut ops)?;
    Ok((ops, at))
}

/// `beyond` says whether the original selection extends outside this range (when a picture at the end was
/// removed first).
fn range_ops(doc: &Document, sel: &Selection, beyond: bool) -> Result<(Vec<Op>, Position), ModelError> {
    let (s, e) = ordered(doc, sel);
    let table = |p: &Position| doc.index_of(&p.block).and_then(|i| pw_model::table_range(doc.blocks(), i));
    let (first_table, last_table) = (table(&s), table(&e));
    // When the selection goes outside the table, a table at the end is deleted too if all of it is selected
    // (when only the table is selected, only its contents)
    let beyond = beyond || first_table != last_table;
    if s == e && !(beyond && first_table.is_some()) {
        return Ok((Vec::new(), s));
    }
    let mut ops = Vec::new();
    if beyond && (first_table.is_some() || last_table.is_some()) {
        let picture = |p: &Position| doc.block(&p.block).is_some_and(Block::is_whole);
        if let (Some(i0), Some(i1)) = (doc.index_of(&s.block), doc.index_of(&e.block))
            && !picture(&s)
            && !picture(&e)
        {
            return clear_range_ops(doc, &s, &e, i0..i1 + 1, true);
        }
    }
    if s.block == e.block {
        ops.extend(delete_ops(doc, &s.block, s.offset..e.offset)?);
        return Ok((ops, s));
    }
    let i0 = doc.index_of(&s.block).ok_or(ModelError::NoBlock(s.block.clone()))?;
    let i1 = doc.index_of(&e.block).ok_or(ModelError::NoBlock(e.block.clone()))?;
    let first = &doc.blocks()[i0];
    if first.is_whole() || doc.blocks()[i1].is_whole() {
        return picture_range_ops(doc, &s, &e, i0..i1 + 1);
    }
    if !joinable(first, &doc.blocks()[i1]) {
        return clear_range_ops(doc, &s, &e, i0..i1 + 1, false);
    }
    if s.offset < first.len() {
        ops.push(doc.delete_text_op(&s.block, s.offset..first.len())?);
    }
    // Deletes the blocks in between and the last block (after each deletion, the one before is the first
    // block or the table of contents that was kept)
    let mut after = s.block.clone();
    for (i, b) in doc.blocks().iter().enumerate().take(i1 + 1).skip(i0 + 1) {
        // A table of contents that is not visible is kept, so that it is not lost unnoticed
        if doc.is_hidden(i) {
            after = b.id.clone();
            continue;
        }
        ops.push(Op::DeleteBlock { after: Some(after.clone()), block: b.clone() });
    }
    // Move the rest of the last block (after the selection) to the first block
    let last = &doc.blocks()[i1];
    let tail = text::slice(last.text(), e.offset..last.len()).unwrap_or("");
    if !tail.is_empty() {
        ops.push(Op::InsertText {
            block: s.block.clone(),
            at: s.offset,
            text: tail.to_string(),
            marks: apart(first, s.offset, last.marks().slice(e.offset..last.len())),
        });
    }
    Ok((ops, s))
}

/// The Ops that delete a selection that has a picture or the table of contents at an end. What is at the ends
/// is deleted too. If nothing else is left, an empty paragraph stays in place of the first one. A table of
/// contents that is not visible is kept.
fn picture_range_ops(doc: &Document, s: &Position, e: &Position, blocks: std::ops::Range<usize>) -> Result<(Vec<Op>, Position), ModelError> {
    let is_picture = |i: usize| doc.blocks()[i].is_whole();
    let (mut a, mut z) = (blocks.start, blocks.end);
    while a < z && is_picture(a) {
        a += 1;
    }
    while a < z && is_picture(z - 1) {
        z -= 1;
    }
    let mut gone: Vec<usize> = (blocks.start..a).chain(z.max(a)..blocks.end).filter(|i| !doc.is_hidden(*i)).collect();
    let mut ops = Vec::new();
    let mut scratch = doc.clone();
    let mut push = |ops: &mut Vec<Op>, op: Op| -> Result<(), ModelError> {
        scratch.apply_op(&op)?;
        ops.push(op);
        Ok(())
    };
    let only = a == z;
    if only && gone.is_empty() {
        return Ok((ops, s.clone()));
    }
    let left = only.then(|| gone.remove(0));
    for i in gone {
        // The earlier Ops change the preceding paragraph, so compute the remaining preceding paragraph in the
        // order of deletion (from the front)
        let block = doc.blocks()[i].clone();
        let deleted = |id: &BlockId| ops.iter().any(|o: &Op| matches!(o, Op::DeleteBlock { block, .. } if block.id == *id));
        let after = doc.blocks()[..i].iter().rev().map(|b| b.id.clone()).find(|id| !deleted(id));
        push(&mut ops, Op::DeleteBlock { after, block })?;
    }
    if let Some(left) = left {
        let id = doc.blocks()[left].id.clone();
        push(&mut ops, picture::emptied(doc, &id)?)?;
        return Ok((ops, Position::new(id, 0)));
    }
    let (first, last) = (&doc.blocks()[a], &doc.blocks()[z - 1]);
    let from = if first.id == s.block { s.clone() } else { Position::new(first.id.clone(), 0) };
    let to = if last.id == e.block { e.clone() } else { Position::new(last.id.clone(), last.len()) };
    let (rest, at) = range_ops(&scratch, &Selection { anchor: from, focus: to }, true)?;
    ops.extend(rest);
    Ok((ops, at))
}

/// The selected picture or table of contents.
pub fn whole_at<'a>(doc: &'a Document, sel: &Selection) -> Option<&'a Block> {
    sel.is_caret().then(|| doc.block(&sel.focus.block)).flatten().filter(|b| b.is_whole())
}

fn is_tcy(m: &Mark) -> bool {
    matches!(m.kind, MarkKind::Tcy(_))
}

/// Whether the selected characters can be set side by side in one cell. True if they already are. If not
/// possible, the key of the text with the reason.
pub fn tcy_state(doc: &Document, sel: &Selection) -> Result<bool, &'static str> {
    const COUNT: &str = "tcy-select";
    let (s, e) = ordered(doc, sel);
    let b = doc.block(&s.block).filter(|_| s.block == e.block).ok_or(COUNT)?;
    let r = s.offset..e.offset;
    if b.tcy_ranges().contains(&r) {
        return Ok(true);
    }
    if b.can_tcy(&r) {
        return Ok(false);
    }
    // If the number of characters is right, it is in the middle of a furigana range
    let plain = Block::new(b.id.clone(), b.attrs.clone(), b.text());
    Err(if plain.can_tcy(&r) { "tcy-in-ruby" } else { COUNT })
}

/// Sets the selected characters side by side in one cell. If they already are, puts them back.
pub fn toggle_tcy(session: &mut Session, sel: &Selection, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let Ok(on) = tcy_state(doc, sel) else { return Ok(sel.clone()) };
    let (s, e) = ordered(doc, sel);
    let b = doc.block(&s.block).ok_or(ModelError::NoBlock(s.block.clone()))?;
    let set = |kind: &MarkKind, before: Vec<std::ops::Range<usize>>, after| Op::SetMarks { block: b.id.clone(), kind: kind.clone(), before, after };
    let mut kinds: Vec<&MarkKind> = b.marks().iter().filter(|m| is_tcy(m) && m.range.start < e.offset && s.offset < m.range.end).map(|m| &m.kind).collect();
    kinds.dedup();
    let mut ops: Vec<Op> = kinds
        .into_iter()
        .map(|k| {
            let before = b.marks().ranges_of(k);
            let after = before.iter().filter(|r| r.end <= s.offset || e.offset <= r.start).cloned().collect();
            set(k, before, after)
        })
        .collect();
    if !on {
        ops.push(set(&MarkKind::tcy(), Vec::new(), std::iter::once(s.offset..e.offset).collect()));
    }
    commit(session, sel, ops, sel.clone(), Coalesce::Never, now_ms)
}

fn is_ruby(m: &Mark) -> bool {
    matches!(m.kind, MarkKind::Ruby { .. })
}

/// The same furigana with its anti-merge flag flipped.
fn flipped(k: &MarkKind) -> MarkKind {
    match k {
        MarkKind::Ruby { text, alt } => MarkKind::Ruby { text: text.clone(), alt: !alt },
        k => k.clone(),
    }
}

/// Ops that flip the flag of the furigana starting at position `start`, and the flag after flipping.
/// If that makes it merge with the next furigana, flips the next one too.
fn flip_from(b: &Block, start: usize) -> (Vec<Op>, MarkSet) {
    let mut marks: Vec<Mark> = b.marks().iter().cloned().collect();
    let mut at = start;
    let mut touched: Option<MarkKind> = None;
    while let Some(m) = marks.iter_mut().find(|m| is_ruby(m) && m.range.start == at) {
        if touched.as_ref().is_some_and(|k| *k != m.kind) {
            break;
        }
        m.kind = flipped(&m.kind);
        touched = Some(m.kind.clone());
        at = m.range.end;
    }
    let set = MarkSet::from_marks(marks);
    let kinds = touched.map(|k| [flipped(&k), k]).into_iter().flatten();
    let op = |kind: MarkKind| Op::SetMarks {
        block: b.id.clone(),
        before: b.marks().ranges_of(&kind),
        after: set.ranges_of(&kind),
        kind,
    };
    (kinds.map(op).collect(), set)
}

/// Ops that delete a range within a paragraph. Furigana that become adjacent stay separate even if their
/// readings are equal.
fn delete_ops(doc: &Document, id: &BlockId, r: std::ops::Range<usize>) -> Result<Vec<Op>, ModelError> {
    let mut op = doc.delete_text_op(id, r.clone())?;
    let b = doc.block(id).ok_or(ModelError::NoBlock(id.clone()))?;
    let left = b.marks().iter().find(|m| is_ruby(m) && m.range.start < r.start && r.start <= m.range.end);
    let right = b.marks().iter().find(|m| is_ruby(m) && m.range.start <= r.end && r.end < m.range.end);
    let (Some(a), Some(z)) = (left, right) else { return Ok(vec![op]) };
    if a.range == z.range || a.kind != z.kind {
        return Ok(vec![op]);
    }
    let (mut ops, set) = flip_from(b, z.range.start);
    if let Op::DeleteText { marks, .. } = &mut op {
        *marks = set.slice(r);
    }
    ops.push(op);
    Ok(ops)
}

/// The mark to insert at position `at` of `b`. Keeps it from merging with the preceding furigana even if the
/// readings are equal.
fn apart(b: &Block, at: usize, marks: Vec<Mark>) -> Vec<Mark> {
    let ends = |m: &&Mark| is_ruby(m) && m.range.start < at && at <= m.range.end;
    apart_from(b.marks().iter().find(ends).map(|m| m.kind.clone()), marks)
}

/// Keeps the first furigana from merging with the preceding mark `last`.
fn apart_from(last: Option<MarkKind>, mut marks: Vec<Mark>) -> Vec<Mark> {
    let Some(mut last) = last else { return marks };
    let mut from = 0;
    while let Some(m) = marks.iter_mut().find(|m| is_ruby(m) && m.range.start == from && m.kind == last) {
        m.kind = flipped(&m.kind);
        last = m.kind.clone();
        from = m.range.end;
    }
    marks
}

/// Replaces the furigana of `range` with `readings` (ranges within the paragraph, and readings). If empty,
/// only removes them. Puts the cursor after the range.
pub fn set_ruby(
    session: &mut Session,
    sel: &Selection,
    id: &BlockId,
    range: std::ops::Range<usize>,
    readings: &[(std::ops::Range<usize>, String)],
    now_ms: u64,
) -> Result<Selection, ModelError> {
    let b = session.doc().block(id).ok_or(ModelError::NoBlock(id.clone()))?;
    let mut all: Vec<(std::ops::Range<usize>, String)> = readings.to_vec();
    for m in b.marks().iter() {
        match &m.kind {
            MarkKind::Ruby { text, .. } if m.range.end <= range.start || range.end <= m.range.start => all.push((m.range.clone(), text.clone())),
            _ => {}
        }
    }
    all.sort_by_key(|x| x.0.start);
    // Set the flags again so that equal adjacent readings do not merge
    let mut rubies: Vec<Mark> = Vec::new();
    for (r, t) in all {
        rubies.push(pw_model::ruby_mark(&rubies, r, &t));
    }
    let after = MarkSet::from_marks(rubies);
    let mut kinds: Vec<MarkKind> = b.marks().iter().chain(after.iter()).filter(|m| is_ruby(m)).map(|m| m.kind.clone()).collect();
    kinds.sort();
    kinds.dedup();
    let op = |kind: MarkKind| {
        let (before, after) = (b.marks().ranges_of(&kind), after.ranges_of(&kind));
        (before != after).then(|| Op::SetMarks { block: id.clone(), kind, before, after })
    };
    let ops: Vec<Op> = kinds.into_iter().filter_map(op).collect();
    let end = Selection::caret(Position::new(id.clone(), range.end));
    if ops.is_empty() {
        return Ok(end);
    }
    commit(session, sel, ops, end, Coalesce::Never, now_ms)
}

/// Marks from position `at` on (positions relative to `at`). When base characters are split partway, the
/// reading stays only with the first part.
fn without_cut_ruby(b: &Block, at: usize) -> Vec<Mark> {
    let cut = |m: &&Mark| is_ruby(m) && m.range.start < at && at < m.range.end;
    let gone = b.marks().iter().find(cut).map(|m| m.range.end - at);
    let keep = |m: &Mark| !(is_ruby(m) && m.range.start == 0 && gone == Some(m.range.end));
    b.marks().slice(at..b.len()).into_iter().filter(keep).collect()
}

/// Whether two may be joined into one paragraph (a table cell is not joined with the outside or with another
/// cell).
fn joinable(a: &Block, b: &Block) -> bool {
    if a.is_whole() || b.is_whole() {
        return false;
    }
    match (a.kind().cell(), b.kind().cell()) {
        (None, None) => true,
        (Some(a), Some(b)) => a.same_cell(b),
        _ => false,
    }
}

/// The Ops that delete a selection with an end in a table cell, and the position afterwards. The cells stay
/// and only their contents are deleted, and paragraphs are not joined. With `beyond` (the selection goes
/// outside the table), a table at the end is deleted whole if all of it is selected.
fn clear_range_ops(
    doc: &Document,
    s: &Position,
    e: &Position,
    blocks: std::ops::Range<usize>,
    beyond: bool,
) -> Result<(Vec<Op>, Position), ModelError> {
    let mut ops = Vec::new();
    // A table without either end inside is deleted whole
    let whole = |i: usize| {
        let at_end = doc.blocks()[blocks.end - 1].len() == e.offset;
        pw_model::table_range(doc.blocks(), i).is_some_and(|r| {
            (r.start > blocks.start || beyond && r.start == blocks.start && s.offset == 0)
                && (r.end < blocks.end || beyond && r.end == blocks.end && at_end)
        })
    };
    // When the paragraphs at both ends disappear, an empty paragraph is left where the selection started
    let (first_gone, last_gone) = (whole(blocks.start), whole(blocks.end - 1));
    let at = match (first_gone, last_gone) {
        (false, _) => s.clone(),
        (true, false) => Position::new(e.block.clone(), 0),
        (true, true) => Position::new(s.block.clone(), 0),
    };
    let mut prev = blocks.start.checked_sub(1).map(|j| &doc.blocks()[j]);
    for i in blocks.clone() {
        let b = &doc.blocks()[i];
        let ends = b.id == at.block || b.id == s.block && !first_gone || b.id == e.block && !last_gone;
        let extra = prev.is_some_and(|p| p.kind().cell().is_some() && joinable(p, b));
        if !ends && !doc.is_hidden(i) && (b.kind().cell().is_none() || whole(i) || extra) {
            ops.push(Op::DeleteBlock { after: prev.map(|p| p.id.clone()), block: b.clone() });
            continue;
        }
        let from = if b.id == s.block { s.offset } else { 0 };
        let to = if b.id == e.block { e.offset } else { b.len() };
        if from < to {
            ops.extend(delete_ops(doc, &b.id, from..to)?);
        }
        if first_gone && last_gone && !doc.is_hidden(i) {
            ops.push(picture::emptied(doc, &b.id)?);
        }
        prev = Some(b);
    }
    Ok((ops, at))
}

pub(crate) fn commit(
    session: &mut Session,
    before: &Selection,
    ops: Vec<Op>,
    after: Selection,
    coalesce: Coalesce,
    now_ms: u64,
) -> Result<Selection, ModelError> {
    if ops.is_empty() {
        return Ok(after);
    }
    let tx = Transaction {
        ops,
        ..Transaction::user()
    }
    .with_selection(Some(before.clone()), Some(after.clone()));
    match session.commit(tx.clone(), coalesce, now_ms) {
        Ok(_) => Ok(after),
        // The inserted letters, or both sides of the deleted part, join with a neighbor into one letter (such
        // as when an emoji with a skin tone arrives in two parts)
        Err(e @ ModelError::GraphemeMerge(_)) => {
            let Some((ops, after)) = regrouped(session.doc(), &tx.ops, after) else { return Err(e) };
            let tx = Transaction { ops, ..tx }.with_selection(Some(before.clone()), Some(after.clone()));
            session.commit(tx, Coalesce::Never, now_ms)?;
            Ok(after)
        }
        Err(e) => Err(e),
    }
}

/// Pairs of text and marks joined into one. The marks of a character that merged with its neighbour are those
/// of the part before.
fn joined(parts: &[(&str, Vec<Mark>)]) -> (String, Vec<Mark>) {
    let t: String = parts.iter().map(|p| p.0).collect();
    let mut marks = Vec::new();
    let mut start = 0;
    for (s, own) in parts {
        let place = |i: usize| text::grapheme_index(&t, start + text::byte_offset(s, i).unwrap_or(s.len()));
        marks.extend(own.iter().map(|m| Mark::new(m.kind.clone(), place(m.range.start)..place(m.range.end))).filter(|m| !m.range.is_empty()));
        start += s.len();
    }
    (t, marks)
}

/// Replaces the Ops that cannot be applied because letters join with Ops that replace all the letters of the
/// paragraph, and returns them with the adjusted caret.
fn regrouped(doc: &Document, ops: &[Op], mut after: Selection) -> Option<(Vec<Op>, Selection)> {
    let mut scratch = doc.clone();
    let mut out = Vec::new();
    for op in ops {
        match scratch.apply_op(op) {
            Ok(_) => {
                out.push(op.clone());
                continue;
            }
            Err(ModelError::GraphemeMerge(_)) => {}
            Err(_) => return None,
        }
        let (id, gone, add, marks) = match op {
            Op::InsertText { block, at, text, marks } => (block, *at..*at, text.as_str(), marks.clone()),
            Op::DeleteText { block, range, .. } => (block, range.clone(), "", Vec::new()),
            _ => return None,
        };
        let b = scratch.block(id)?.clone();
        let (head, tail) = (text::slice(b.text(), 0..gone.start)?, text::slice(b.text(), gone.end..b.len())?);
        let (t, marks) = joined(&[(head, b.marks().slice(0..gone.start)), (add, marks), (tail, b.marks().slice(gone.end..b.len()))]);
        let n = text::grapheme_len(add);
        for p in [&mut after.anchor, &mut after.focus] {
            if p.block == *id {
                let byte = |s: &str, i: usize| text::byte_offset(s, i).unwrap_or(s.len());
                let at = match p.offset {
                    o if o <= gone.start => byte(head, o),
                    o if o <= gone.start + n => head.len() + byte(add, o - gone.start),
                    o => head.len() + add.len() + byte(tail, o - gone.start - n),
                };
                p.offset = text::grapheme_index(&t, at);
            }
        }
        let swap = [
            Op::DeleteText { block: id.clone(), range: 0..b.len(), text: b.text().to_string(), marks: b.marks().slice(0..b.len()) },
            Op::InsertText { block: id.clone(), at: 0, text: t, marks },
        ];
        for op in swap {
            scratch.apply_op(&op).ok()?;
            out.push(op);
        }
    }
    Some((out, after))
}

/// Inserts a string (replacing the selection). Splits into paragraphs if it contains line breaks. `marks` are
/// the marks of the inserted characters.
pub fn insert_text(
    session: &mut Session,
    sel: &Selection,
    s: &str,
    marks: &[MarkKind],
    now_ms: u64,
) -> Result<Selection, ModelError> {
    // Line breaks inside a paragraph (Shift+Enter in word processors) and the like are also inserted as line
    // breaks. Dropping them would join the lines before and after
    let mut s = s.replace("\r\n", "\n").replace(['\r', '\u{B}', '\u{85}', '\u{2028}', '\u{2029}'], "\n");
    // Do not insert a U+FFFC without content (such as the trace of a picture from another app)
    if !marks.iter().any(MarkKind::is_object) {
        s.retain(|c| c != pw_model::OBJECT);
    }
    let lines: Vec<Line> = split_pages(&s)
        .into_iter()
        .map(|(l, page_break)| {
            // Decide the ranges of marks by the character count after removing characters that cannot go into
            // the text (control characters)
            let text: String = l.chars().filter(|c| *c == '\t' || !c.is_ascii_control()).collect();
            let n = text::grapheme_len(&text);
            Line { text, marks: marks.iter().map(|k| Mark::new(k.clone(), 0..n)).collect(), page_break, ..Line::default() }
        })
        .collect();
    let coalesce = if sel.is_caret() && lines.len() == 1 { Coalesce::Typing } else { Coalesce::Never };
    insert_lines(session, sel, lines, coalesce, now_ms)
}

/// Splits text into paragraphs. A paragraph after a page break character (U+000C, found in text copied from
/// word processors) is marked true. A line with only the page break character, or one at the start or end of
/// a line, does not add an empty paragraph (two in a row make a blank page).
fn split_pages(s: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let mut pending = false;
    let mut lines = s.split('\n').peekable();
    while let Some(l) = lines.next() {
        let mut parts = l.split('\u{C}').peekable();
        let mut first = true;
        while let Some(p) = parts.next() {
            let skip = p.is_empty()
                && if parts.peek().is_some() { first && !pending && !out.is_empty() } else { !first && pending && lines.peek().is_some() };
            if !skip {
                out.push((p, std::mem::take(&mut pending)));
            }
            pending |= parts.peek().is_some();
            first = false;
        }
    }
    out
}

/// Whether typing one character at `at` in overwrite replaces a character (at the end of a paragraph or
/// before math or a picture, it is added instead).
pub fn overwrites_at(doc: &Document, at: &Position) -> bool {
    doc.block(&at.block).is_some_and(|b| replaceable(b, at.offset, 1) > 0)
}

/// Number of characters after `at` that overwrite can replace (up to `n`. Stops before objects and line
/// breaks).
fn replaceable(b: &Block, at: usize, n: usize) -> usize {
    if b.is_whole() {
        return 0;
    }
    let rest = text::slice(b.text(), at..b.len()).unwrap_or("");
    text::graphemes(rest).iter().take(n).take_while(|g| !g.starts_with(pw_model::OBJECT) && !g.starts_with('\n')).count()
}

/// Types characters in overwrite. Replaces as many characters after it as were typed (does not go past the
/// end of the paragraph). With a selection or with line breaks, it is the same as [`insert_text`]. Deleting
/// and inserting are one transaction.
pub fn overwrite_text(session: &mut Session, sel: &Selection, s: &str, marks: &[MarkKind], now_ms: u64) -> Result<Selection, ModelError> {
    if !sel.is_caret() || s.contains(['\n', '\r']) {
        return insert_text(session, sel, s, marks, now_ms);
    }
    let s: String = s.chars().filter(|c| *c != pw_model::OBJECT && (*c == '\t' || !c.is_ascii_control())).collect();
    let at = sel.focus.offset;
    let b = session.doc().block(&sel.focus.block).ok_or_else(|| ModelError::NoBlock(sel.focus.block.clone()))?;
    let new = text::graphemes(&s);
    let k = replaceable(b, at, new.len());
    if k == 0 {
        // How it goes in is the same as in insert, for example into the paragraph below for a picture
        // paragraph. Continued typing is undone together
        let line = Line { marks: marks.iter().map(|m| Mark::new(m.clone(), 0..new.len())).collect(), text: s.clone(), ..Line::default() };
        return insert_lines(session, sel, vec![line], Coalesce::Overwrite, now_ms);
    }
    let gone = at..at + k;
    let old = text::graphemes(text::slice(b.text(), gone.clone()).unwrap_or(""));
    // Keeps the furigana of ranges whose characters do not change (including those that differ only in case
    // or in width).
    let same = |r: &std::ops::Range<usize>| (r.start.max(gone.start)..r.end.min(gone.end)).all(|i| crate::find::same_letter(old[i - at], new[i - at]));
    let mut put: Vec<Mark> = marks.iter().filter(|m| !m.is_object()).map(|m| Mark::new(m.clone(), 0..new.len())).collect();
    let mut ops = Vec::new();
    let mut scratch = b.marks().clone();
    for m in b.marks().iter().filter(|m| m.range.start < gone.end && gone.start < m.range.end) {
        let keep = match m.kind {
            MarkKind::Ruby { .. } if same(&m.range) => {
                put.push(Mark::new(m.kind.clone(), m.range.start.max(at) - at..m.range.end.min(gone.end) - at));
                continue;
            }
            MarkKind::Ruby { .. } => false,
            // Characters set side by side in vertical text stay so only if 2 or more remain
            MarkKind::Tcy(_) => {
                let left = at.saturating_sub(m.range.start).max(m.range.end.saturating_sub(gone.end));
                left >= 2
            }
            _ => continue,
        };
        if !keep {
            let before = scratch.ranges_of(&m.kind);
            let after: Vec<_> = before.iter().filter(|r| **r != m.range).cloned().collect();
            ops.push(Op::SetMarks { block: b.id.clone(), kind: m.kind.clone(), before, after });
            scratch = pw_model::MarkSet::from_marks(scratch.iter().filter(|x| *x != m).cloned().collect::<Vec<_>>());
        }
    }
    ops.push(Op::DeleteText { block: b.id.clone(), range: gone.clone(), text: old.concat(), marks: scratch.slice(gone) });
    ops.push(Op::InsertText { block: b.id.clone(), at, text: s.clone(), marks: put });
    let after = Selection::caret(Position::new(b.id.clone(), at + new.len()));
    match commit(session, sel, ops, after, Coalesce::Overwrite, now_ms) {
        // If deleting would join the characters on both sides into one, adds instead of replacing
        Err(ModelError::GraphemeMerge(_)) => insert_text(session, sel, &s, marks, now_ms),
        r => r,
    }
}

/// The paragraphs after `ops` are applied.
fn after_ops(doc: &Document, ops: &[Op], id: &BlockId) -> Result<Block, ModelError> {
    let missing = || ModelError::NoBlock(id.clone());
    if ops.is_empty() {
        return doc.block(id).cloned().ok_or_else(missing);
    }
    let mut scratch = doc.clone();
    scratch.apply(Transaction { ops: ops.to_vec(), ..Transaction::user() })?;
    scratch.block(id).cloned().ok_or_else(missing)
}

/// Inserts a sequence of paragraphs (the first into the current paragraph, the rest as new paragraphs).
fn insert_lines(session: &mut Session, sel: &Selection, lines: Vec<Line>, coalesce: Coalesce, now_ms: u64) -> Result<Selection, ModelError> {
    let (mut ops, mut at) = delete_range_ops(session.doc(), sel)?;
    // If a picture or the table of contents is selected, goes to the paragraph right below
    let on = whole_at(session.doc(), &Selection::caret(at.clone())).map(|b| b.id.clone());
    if let Some(id) = on.filter(|_| ops.is_empty()) {
        (ops, at, _) = picture::below(session, &id)?;
    }
    let doc = session.doc();
    // Compute the state of the block after the range is deleted
    let left = after_ops(doc, &ops, &at.block)?;
    // Characters inserted inside a furigana range belong to it (those inserted at its ends do not)
    let inside = |l: &Line| -> Vec<Mark> {
        let n = text::grapheme_len(&l.text);
        let ruby = |m: &&Mark| matches!(m.kind, MarkKind::Ruby { .. });
        let around = left.marks().iter().filter(ruby).find(|m| m.range.start < at.offset && at.offset < m.range.end);
        let own = l.marks.iter().filter(|m| around.is_none() || !ruby(m)).cloned();
        own.chain(around.map(|m| Mark::new(m.kind.clone(), 0..n))).collect()
    };
    if let [l] = &lines[..] {
        let n = text::grapheme_len(&l.text);
        if n > 0 {
            // When inserting in the middle of a furigana range, merging with that range is right
            let around = left.marks().iter().find(|m| is_ruby(m) && m.range.start < at.offset && at.offset < m.range.end);
            // Furigana cannot cover math or footnotes (on saving they would move out of the base characters).
            // The reading stays only on the side before
            let cut = around.filter(|_| l.marks.iter().any(|m| m.kind.is_object()));
            if let Some(m) = cut {
                let before = left.marks().ranges_of(&m.kind);
                let after = before.iter().map(|r| if *r == m.range { r.start..at.offset } else { r.clone() }).collect();
                ops.push(Op::SetMarks { block: at.block.clone(), kind: m.kind.clone(), before, after });
            }
            let within = around.is_some() && cut.is_none();
            let marks = if within { inside(l) } else if cut.is_some() { apart(&left, at.offset, l.marks.clone()) } else { apart(&left, at.offset, inside(l)) };
            // Keep the end of the inserted part from merging with the furigana right after it
            let next = left.marks().iter().find(|m| is_ruby(m) && m.range.start == at.offset);
            if marks.iter().any(|m| m.range.end == n && next.is_some_and(|x| x.kind == m.kind)) {
                ops.extend(flip_from(&left, at.offset).0);
            }
            ops.push(Op::InsertText { block: at.block.clone(), at: at.offset, text: l.text.clone(), marks });
        }
        let after = Selection::caret(Position::new(at.block.clone(), at.offset + n));
        return commit(session, sel, ops, after, coalesce, now_ms);
    }
    // Several paragraphs: what followed in the original block goes to the end of the last paragraph
    let tail_text = text::slice(left.text(), at.offset..left.len()).unwrap_or("").to_string();
    let tail_marks = left.marks().slice(at.offset..left.len());
    let kept_marks = without_cut_ruby(&left, at.offset);
    if !tail_text.is_empty() {
        ops.push(Op::DeleteText {
            block: at.block.clone(),
            range: at.offset..left.len(),
            text: tail_text.clone(),
            marks: tail_marks.clone(),
        });
    }
    let first = &lines[0];
    if !first.text.is_empty() {
        ops.push(Op::InsertText { block: at.block.clone(), at: at.offset, text: first.text.clone(), marks: apart(&left, at.offset, first.marks.clone()) });
    }
    let mut prev = at.block.clone();
    let mut caret = Position::new(at.block.clone(), 0);
    let mut lines = lines;
    // If it ends with a picture or a table, the following text becomes a separate paragraph. After a table,
    // leave a paragraph to continue writing in
    let is_toc = |l: &Line| l.kind.is_some_and(|k| k.toc().is_some());
    let on_picture = lines.last().is_some_and(|l| l.picture.is_some() || is_toc(l));
    let is_table = |l: &Line| l.kind.is_some_and(|k| k.cell().is_some());
    let next = session.doc().index_of(&at.block).and_then(|i| session.doc().blocks().get(i + 1));
    let on_table = lines.last().is_some_and(is_table) && next.is_none_or(is_cell);
    if (on_picture || lines.last().is_some_and(is_table)) && !tail_text.is_empty() || on_table {
        lines.push(Line::default());
    }
    let last = lines.len() - 1;
    let first_picture = lines[0].text.is_empty() && lines.get(1).is_some_and(|l| l.picture.is_some() || is_table(l) || is_toc(l));
    for (i, line) in lines.into_iter().enumerate().skip(1) {
        let whole = match (line.picture, line.kind) {
            (Some(p), _) => Some(BlockAttrs::picture(p)),
            (None, Some(k)) if k.toc().is_some() => Some(BlockAttrs::new(k)),
            _ => None,
        };
        if let Some(whole) = whole {
            let attrs = BlockAttrs { break_before: line.page_break, ..whole };
            let nb = session.doc_for_ops().new_block(attrs, "");
            let id = nb.id.clone();
            ops.push(Op::InsertBlock { after: Some(prev), block: nb });
            prev = id.clone();
            caret = Position::new(id, 0);
            continue;
        }
        let mut attrs = next_attrs(&left.attrs);
        // In a table cell, it stays a paragraph of the cell
        let in_cell = attrs.kind.cell().is_some();
        attrs.break_before = line.page_break && !in_cell;
        if let Some(k) = line.kind.filter(|_| !in_cell) {
            attrs.kind = k;
        }
        let mut n = text::grapheme_len(&line.text);
        let mut marks = line.marks;
        let mut t = line.text;
        if i == last {
            // Keep the furigana at the end of the inserted part from merging with that of the following
            // characters even if the readings are equal
            let end = marks.iter().find(|m| is_ruby(m) && m.range.end == n).map(|m| m.kind.clone());
            let kept = apart_from(end, kept_marks.clone());
            let len = t.len();
            (t, marks) = joined(&[(&t, marks), (&tail_text, kept)]);
            n = text::grapheme_index(&t, len);
        }
        let nb = session.doc_for_ops().new_block(attrs, &t).with_marks(marks);
        let id = nb.id.clone();
        ops.push(Op::InsertBlock { after: Some(prev), block: nb });
        prev = id.clone();
        if !(on_picture && i == last) {
            caret = Position::new(id, n);
        }
    }
    // If something starting with a picture is inserted into an empty paragraph, it replaces that paragraph
    if first_picture && left.is_blank() && left.kind() == BlockKind::Paragraph {
        let mut scratch = session.doc().clone();
        scratch.apply(Transaction { ops: ops.clone(), ..Transaction::user() })?;
        let mut gone = vec![scratch.delete_block_op(&left.id)?];
        scratch.keep_page_breaks(&mut gone)?;
        ops.extend(gone);
    }
    commit(session, sel, ops, Selection::caret(caret), Coalesce::Never, now_ms)
}

/// Inserts math (replacing the selection). With `display`, it is separated from the surrounding text into a
/// paragraph of its own.
pub fn insert_math(session: &mut Session, sel: &Selection, latex: &str, display: bool, now_ms: u64) -> Result<Selection, ModelError> {
    let (s, e) = ordered(session.doc(), sel);
    let after = session.doc().block(&e.block).is_some_and(|b| e.offset < b.len());
    let line = |text: String, marks| Line { text, marks, ..Line::default() };
    let math = line(pw_model::OBJECT.to_string(), vec![Mark::new(MarkKind::math(latex, display), 0..1)]);
    let mut lines = vec![math];
    if display && s.offset > 0 {
        lines.insert(0, line(String::new(), Vec::new()));
    }
    if display && after {
        lines.push(line(String::new(), Vec::new()));
    }
    insert_lines(session, sel, lines, Coalesce::Never, now_ms)
}

/// Where to add a footnote, or the footnote to edit (true to edit). Right after a number, or with only one
/// number selected, it is that footnote. Selected characters are not deleted, and the footnote goes after
/// them. In the middle of furigana or characters set side by side, it goes after that group. Footnotes cannot
/// be added to pictures or display math.
pub fn footnote_place(doc: &Document, sel: &Selection) -> Option<(Position, bool)> {
    let (s, e) = ordered(doc, sel);
    let b = doc.block(&e.block)?;
    if b.is_whole() || b.display_math().is_some() {
        return None;
    }
    if let Some(at) = e.offset.checked_sub(1)
        && b.footnote_at(at).is_some()
        && (sel.is_caret() || s == Position::new(b.id.clone(), at))
    {
        return Some((Position::new(b.id.clone(), at), true));
    }
    let tcy = b.tcy_ranges();
    let rubies = b.marks().iter().filter(|m| is_ruby(m)).map(|m| m.range.clone());
    let whole: Vec<_> = rubies.chain(tcy).collect();
    let mut at = e.offset;
    while let Some(r) = whole.iter().find(|r| r.start < at && at < r.end) {
        at = r.end;
    }
    Some((Position::new(b.id.clone(), at), false))
}

/// Adds a footnote. The caret is placed right after the number.
pub fn insert_footnote(session: &mut Session, sel: &Selection, at: &Position, text: &str, now_ms: u64) -> Result<Selection, ModelError> {
    let kind = MarkKind::footnote(text);
    if kind == MarkKind::Footnote(String::new()) {
        return Ok(sel.clone());
    }
    let op = Op::InsertText { block: at.block.clone(), at: at.offset, text: pw_model::OBJECT.to_string(), marks: vec![Mark::new(kind, 0..1)] };
    let after = Selection::caret(Position::new(at.block.clone(), at.offset + 1));
    commit(session, sel, vec![op], after, Coalesce::Never, now_ms)
}

/// Edits the text of a footnote (`None` removes it together with its number).
pub fn set_footnote(session: &mut Session, sel: &Selection, at: &Position, text: Option<&str>, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let Some(old) = doc.block(&at.block).and_then(|b| b.footnote_at(at.offset)) else { return Ok(sel.clone()) };
    let r = at.offset..at.offset + 1;
    let Some(text) = text else {
        let op = doc.delete_text_op(&at.block, r)?;
        return commit(session, sel, vec![op], Selection::caret(at.clone()), Coalesce::Never, now_ms);
    };
    let (old, new) = (MarkKind::Footnote(old.to_string()), MarkKind::footnote(text));
    let after = Selection::caret(Position::new(at.block.clone(), at.offset + 1));
    if new == MarkKind::Footnote(String::new()) || new == old {
        return Ok(after);
    }
    let ops = vec![doc.set_mark_op(&at.block, r.clone(), old, false)?, doc.set_mark_op(&at.block, r, new, true)?];
    commit(session, sel, ops, after, Coalesce::Never, now_ms)
}

/// Changes the font of the selected characters (`None` clears the per-character font).
pub fn set_font(session: &mut Session, sel: &Selection, font: Option<&str>, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let (s, e) = ordered(doc, sel);
    let mut ops = Vec::new();
    for id in selected_blocks(doc, sel) {
        let b = doc.block(&id).expect("選択範囲のブロック");
        let from = if id == s.block { s.offset } else { 0 };
        let to = if id == e.block { e.offset } else { b.len() };
        ops.extend(font_ops(doc, b, from..to, font)?);
    }
    commit(session, sel, ops, sel.clone(), Coalesce::Never, now_ms)
}

/// Applies prepared Ops together (undone in one step; the selection does not change).
pub fn apply_ops(session: &mut Session, sel: &Selection, ops: Vec<Op>, now_ms: u64) -> Result<Selection, ModelError> {
    commit(session, sel, ops, sel.clone(), Coalesce::Never, now_ms)
}

/// Ops that change the font of a range within a paragraph.
pub fn font_ops(doc: &Document, b: &Block, range: std::ops::Range<usize>, font: Option<&str>) -> Result<Vec<Op>, ModelError> {
    if range.is_empty() || font.is_some_and(|f| b.marks().covers(&MarkKind::Font(f.into()), range.clone())) {
        return Ok(Vec::new());
    }
    // A character has only one font, so remove the others first
    let mut old: Vec<MarkKind> = Vec::new();
    for m in b.marks().iter() {
        let other = matches!(&m.kind, MarkKind::Font(f) if Some(f.as_str()) != font);
        if other && m.range.start < range.end && range.start < m.range.end && !old.contains(&m.kind) {
            old.push(m.kind.clone());
        }
    }
    let mut ops = old.into_iter().map(|k| doc.set_mark_op(&b.id, range.clone(), k, false)).collect::<Result<Vec<_>, _>>()?;
    if let Some(f) = font {
        ops.push(doc.set_mark_op(&b.id, range, MarkKind::Font(f.into()), true)?);
    }
    Ok(ops)
}

/// Attributes of the second paragraph after a split (body text after a heading; lists continue).
fn next_attrs(a: &BlockAttrs) -> BlockAttrs {
    let mut n = a.clone();
    if matches!(a.kind, BlockKind::Heading(_)) {
        n.kind = BlockKind::Paragraph;
        n.style = None;
    }
    n.protected = false;
    n.break_before = false;
    n
}

/// Ops that remove a page break without effect left on the current first paragraph, before blocks are added
/// at the start of the document.
pub(crate) fn drop_stale_break(doc: &Document) -> Result<Option<Op>, ModelError> {
    doc.set_page_break_op(&doc.blocks()[0].id, false)
}

/// Enter: splits the paragraph. In an empty list item, leaves the list and makes it body text.
pub fn split(session: &mut Session, sel: &Selection, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    if let Some(b) = whole_at(doc, sel) {
        let after = Some(b.id.clone());
        let nb = session.doc_for_ops().new_block(BlockAttrs::new(BlockKind::Paragraph), "");
        let caret = Selection::caret(Position::new(nb.id.clone(), 0));
        return commit(session, sel, vec![Op::InsertBlock { after, block: nb }], caret, Coalesce::Never, now_ms);
    }
    let (mut ops, at) = delete_range_ops(doc, sel)?;
    let b = after_ops(doc, &ops, &at.block)?;
    if ops.is_empty() && b.is_empty() && matches!(b.kind(), BlockKind::ListItem { .. }) {
        let mut a = b.attrs.clone();
        a.kind = BlockKind::Paragraph;
        ops.push(doc.set_attrs_op(&b.id, a)?);
        return commit(session, sel, ops, Selection::caret(at), Coalesce::Never, now_ms);
    }
    // At the start of the first cell of a table at the top of the document: add a paragraph before the table
    // (there is no other way to add one)
    if ops.is_empty() && at.offset == 0 && b.kind().cell().is_some() && doc.blocks()[0].id == b.id {
        let nb = session.doc_for_ops().new_block(BlockAttrs::new(BlockKind::Paragraph), "");
        let caret = Selection::caret(Position::new(nb.id.clone(), 0));
        ops.extend(drop_stale_break(session.doc())?);
        ops.push(Op::InsertBlock { after: None, block: nb });
        return commit(session, sel, ops, caret, Coalesce::Never, now_ms);
    }
    split_at(session, sel, ops, at, b, false, now_ms)
}

/// Splits the paragraph `after_delete`, as it is after applying `ops`, at the position `at`. If `page_break`,
/// the page breaks before the later paragraph.
fn split_at(
    session: &mut Session,
    sel: &Selection,
    mut ops: Vec<Op>,
    at: Position,
    after_delete: Block,
    page_break: bool,
    now_ms: u64,
) -> Result<Selection, ModelError> {
    let len = after_delete.len();
    let tail = text::slice(after_delete.text(), at.offset..len)
        .unwrap_or("")
        .to_string();
    let tail_marks = after_delete.marks().slice(at.offset..len);
    let kept_marks = without_cut_ruby(&after_delete, at.offset);
    if !tail.is_empty() {
        ops.push(Op::DeleteText {
            block: at.block.clone(),
            range: at.offset..len,
            text: tail.clone(),
            marks: tail_marks.clone(),
        });
    }
    let attrs = BlockAttrs { break_before: page_break, ..next_attrs(&after_delete.attrs) };
    let nb = session
        .doc_for_ops()
        .new_block(attrs, &tail)
        .with_marks(kept_marks);
    let nid = nb.id.clone();
    ops.push(Op::InsertBlock {
        after: Some(at.block.clone()),
        block: nb,
    });
    commit(
        session,
        sel,
        ops,
        Selection::caret(Position::new(nid, 0)),
        Coalesce::Never,
        now_ms,
    )
}

/// Where the page break was put (when it is not in the middle of text).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrokeBefore {
    Table,
    Picture,
    Toc,
}

/// Adds a page break (Ctrl+Enter). Selected characters are deleted first, as with Enter. Tables and pictures
/// are not split; the page breaks before them. At the start of a paragraph that already has a page break, and
/// at the start of the document, adds an empty paragraph before it to make a blank page.
pub fn insert_page_break(session: &mut Session, sel: &Selection, now_ms: u64) -> Result<(Selection, Option<BrokeBefore>), ModelError> {
    let doc = session.doc();
    let start = ordered(doc, sel).0;
    let i = doc.index_of(&start.block).ok_or(ModelError::NoBlock(start.block.clone()))?;
    let whole = if doc.blocks()[i].kind().cell().is_some() {
        Some(BrokeBefore::Table)
    } else {
        whole_at(doc, sel).map(|b| if b.picture().is_some() { BrokeBefore::Picture } else { BrokeBefore::Toc })
    };
    if let Some(w) = whole {
        let i = doc.page_break_owner(i);
        if doc.page_break_at(i) {
            return Ok((sel.clone(), None));
        }
        let id = doc.blocks()[i].id.clone();
        let mut ops = Vec::from_iter(doc.set_page_break_op(&id, true)?);
        if i == 0 {
            let nb = session.doc_for_ops().new_block(BlockAttrs::new(BlockKind::Paragraph), "");
            ops.push(Op::InsertBlock { after: None, block: nb });
        }
        return Ok((commit(session, sel, ops, sel.clone(), Coalesce::Never, now_ms)?, Some(w)));
    }
    let (mut ops, at) = delete_range_ops(doc, sel)?;
    let mut now = doc.clone();
    now.apply(Transaction { ops: ops.clone(), ..Transaction::user() })?;
    let i = now.index_of(&at.block).ok_or(ModelError::NoBlock(at.block.clone()))?;
    if at.offset > 0 {
        return Ok((split_at(session, sel, ops, at, now.blocks()[i].clone(), true, now_ms)?, None));
    }
    if i == 0 || now.page_break_shown(i) {
        let attrs = BlockAttrs { break_before: i > 0, ..BlockAttrs::new(BlockKind::Paragraph) };
        let nb = session.doc_for_ops().new_block(attrs, "");
        ops.push(Op::InsertBlock { after: i.checked_sub(1).map(|j| now.blocks()[j].id.clone()), block: nb });
    }
    ops.extend(now.set_page_break_op(&at.block, true)?);
    Ok((commit(session, sel, ops, Selection::caret(at), Coalesce::Never, now_ms)?, None))
}

/// Removes the page break before a paragraph (the first paragraph for a table).
pub fn remove_page_break(session: &mut Session, sel: &Selection, id: &BlockId, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let mut ops = Vec::from_iter(doc.set_page_break_op(id, false)?);
    // A page break of a table of contents that is not visible is shown as belonging to this paragraph
    if let Some(p) = doc.index_of(id).and_then(|i| i.checked_sub(1)).filter(|p| doc.is_hidden(*p)) {
        ops.extend(doc.set_page_break_op(&doc.blocks()[p].id, false)?);
    }
    commit(session, sel, ops, sel.clone(), Coalesce::Never, now_ms)
}

/// BackSpace.
pub fn backspace(session: &mut Session, sel: &Selection, now_ms: u64) -> Result<Selection, ModelError> {
    if let Some(id) = whole_at(session.doc(), sel).map(|b| b.id.clone()) {
        return picture::delete(session, sel, &id, now_ms);
    }
    let doc = session.doc();
    if !sel.is_caret() {
        let (ops, at) = delete_range_ops(doc, sel)?;
        return commit(session, sel, ops, Selection::caret(at), Coalesce::Never, now_ms);
    }
    let p = clamp(doc, &sel.focus);
    if let Some(o) = p.offset.checked_sub(1) {
        let ops = delete_ops(doc, &p.block, o..p.offset)?;
        return commit(
            session,
            sel,
            ops,
            Selection::caret(Position::new(p.block.clone(), o)),
            Coalesce::Backspace,
            now_ms,
        );
    }
    // At the start of a block: a list item goes back to body text; otherwise join with the preceding block
    let i = doc.index_of(&p.block).ok_or(ModelError::NoBlock(p.block.clone()))?;
    let b = doc.blocks()[i].clone();
    if doc.page_break_shown(i) {
        return remove_page_break(session, sel, &b.id, now_ms);
    }
    if matches!(b.kind(), BlockKind::ListItem { .. }) {
        let mut a = b.attrs.clone();
        a.kind = BlockKind::Paragraph;
        let op = doc.set_attrs_op(&b.id, a)?;
        return commit(session, sel, vec![op], sel.clone(), Coalesce::Never, now_ms);
    }
    let Some(prev) = (0..i).rev().find(|j| !doc.is_hidden(*j)).map(|j| doc.blocks()[j].clone()) else {
        return Ok(sel.clone());
    };
    if !joinable(&prev, &b) {
        if b.kind().cell().is_some() {
            return Ok(sel.clone());
        }
        // At the start of the paragraph right after a table: delete it if empty (keep it at the end of the
        // document), and move the cursor to the end of the table
        let ops = if b.is_empty() && i + 1 < doc.blocks().len() { vec![doc.delete_block_op(&b.id)?] } else { Vec::new() };
        let at = Selection::caret(Position::new(prev.id.clone(), prev.len()));
        return commit(session, sel, ops, at, Coalesce::Never, now_ms);
    }
    let ops = merge_ops(doc, &prev, &b)?;
    commit(
        session,
        sel,
        ops,
        Selection::caret(Position::new(prev.id.clone(), prev.len())),
        Coalesce::Never,
        now_ms,
    )
}

/// Ops that delete `next` and join its text to the end of `prev`.
fn merge_ops(doc: &Document, prev: &Block, next: &Block) -> Result<Vec<Op>, ModelError> {
    let mut ops = vec![doc.delete_block_op(&next.id)?];
    if !next.is_empty() {
        ops.push(Op::InsertText {
            block: prev.id.clone(),
            at: prev.len(),
            text: next.text().to_string(),
            marks: apart(prev, prev.len(), next.marks().iter().cloned().collect()),
        });
    }
    Ok(ops)
}

/// Delete (deletes the following character).
pub fn delete_forward(
    session: &mut Session,
    sel: &Selection,
    now_ms: u64,
) -> Result<Selection, ModelError> {
    if let Some(id) = whole_at(session.doc(), sel).map(|b| b.id.clone()) {
        return picture::delete(session, sel, &id, now_ms);
    }
    let doc = session.doc();
    if !sel.is_caret() {
        let (ops, at) = delete_range_ops(doc, sel)?;
        return commit(session, sel, ops, Selection::caret(at), Coalesce::Never, now_ms);
    }
    let p = clamp(doc, &sel.focus);
    let i = doc.index_of(&p.block).ok_or(ModelError::NoBlock(p.block.clone()))?;
    let b = doc.blocks()[i].clone();
    if p.offset < b.len() {
        let ops = delete_ops(doc, &p.block, p.offset..p.offset + 1)?;
        return commit(session, sel, ops, Selection::caret(p), Coalesce::Never, now_ms);
    }
    let Some(j) = (i + 1..doc.blocks().len()).find(|j| !doc.is_hidden(*j)) else {
        return Ok(sel.clone());
    };
    let next = doc.blocks()[j].clone();
    if doc.page_break_shown(j) {
        return remove_page_break(session, sel, &next.id, now_ms);
    }
    if !joinable(&b, &next) {
        // If a picture or the table of contents is next, selects it before deleting
        if next.is_whole() && !b.is_empty() && b.kind().cell().is_none() {
            return Ok(Selection::caret(Position::new(next.id.clone(), 0)));
        }
        if b.kind().cell().is_some() || !b.is_empty() {
            return Ok(sel.clone());
        }
        // The empty paragraph just before a table can be deleted. Its page break is handed to the table
        let mut ops = vec![doc.delete_block_op(&b.id)?];
        doc.keep_page_breaks(&mut ops)?;
        return commit(session, sel, ops, Selection::caret(Position::new(next.id.clone(), 0)), Coalesce::Never, now_ms);
    }
    let ops = merge_ops(doc, &b, &next)?;
    commit(session, sel, ops, Selection::caret(p), Coalesce::Never, now_ms)
}

/// IDs of the blocks in the selection (from start to end).
pub fn selected_blocks(doc: &Document, sel: &Selection) -> Vec<BlockId> {
    selected(doc, sel).iter().map(|b| b.id.clone()).collect()
}

/// Blocks of the selection.
pub fn selected<'a>(doc: &'a Document, sel: &Selection) -> &'a [Block] {
    let (s, e) = ordered(doc, sel);
    let (Some(i0), Some(i1)) = (doc.index_of(&s.block), doc.index_of(&e.block)) else {
        return &[];
    };
    &doc.blocks()[i0..=i1]
}

/// Whether mark `kind` is on every character of the selection (on the preceding character if there is only a
/// caret).
pub fn has_mark(doc: &Document, sel: &Selection, kind: &MarkKind) -> bool {
    if sel.is_caret() {
        return marks_at(doc, &sel.focus).contains(kind);
    }
    let (s, e) = ordered(doc, sel);
    let mut any = false;
    for b in selected(doc, sel) {
        let from = if b.id == s.block { s.offset } else { 0 };
        let to = if b.id == e.block { e.offset } else { b.len() };
        if from < to {
            any = true;
            if !b.marks().covers(kind, from..to) {
                return false;
            }
        }
    }
    any
}

/// Toggles a mark on the selection (removes it if it is on everything, otherwise applies it).
/// Does nothing if there is only a caret (the caller holds the marks of the next typed characters).
pub fn toggle_mark(
    session: &mut Session,
    sel: &Selection,
    kind: MarkKind,
    now_ms: u64,
) -> Result<Selection, ModelError> {
    if sel.is_caret() {
        return Ok(sel.clone());
    }
    let doc = session.doc();
    let on = !has_mark(doc, sel, &kind);
    let (s, e) = ordered(doc, sel);
    let mut ops = Vec::new();
    for id in selected_blocks(doc, sel) {
        let b = doc.block(&id).expect("選択範囲のブロック");
        let from = if id == s.block { s.offset } else { 0 };
        let to = if id == e.block { e.offset } else { b.len() };
        if from < to {
            let op = doc.set_mark_op(&id, from..to, kind.clone(), on)?;
            if let Op::SetMarks { before, after, .. } = &op
                && before == after
            {
                continue;
            }
            ops.push(op);
        }
    }
    commit(session, sel, ops, sel.clone(), Coalesce::Never, now_ms)
}

/// Whether the paragraph may become a heading or a list item (table cells and pictures do not change).
fn restylable(b: &Block) -> bool {
    b.kind().cell().is_none() && !b.is_whole()
}

/// Changes the kind of the blocks in the selection (table cells and pictures do not change).
pub fn set_kind(
    session: &mut Session,
    sel: &Selection,
    kind: BlockKind,
    now_ms: u64,
) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let mut ops = Vec::new();
    for id in selected_blocks(doc, sel) {
        let b = doc.block(&id).expect("選択範囲のブロック");
        if b.kind() != kind && restylable(b) {
            let mut a = b.attrs.clone();
            a.kind = kind;
            ops.push(doc.set_attrs_op(&id, a)?);
        }
    }
    commit(session, sel, ops, sel.clone(), Coalesce::Never, now_ms)
}

/// Toggles protection from rewriting by the AI: removes it if all selected paragraphs are protected,
/// otherwise protects them all.
pub fn toggle_protect(
    session: &mut Session,
    sel: &Selection,
    now_ms: u64,
) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let blocks = selected_blocks(doc, sel);
    let all = blocks
        .iter()
        .all(|id| doc.block(id).is_some_and(|b| b.attrs.protected));
    let mut ops = Vec::new();
    for id in blocks {
        let b = doc.block(&id).expect("選択範囲のブロック");
        if b.attrs.protected == all {
            let mut a = b.attrs.clone();
            a.protected = !all;
            ops.push(doc.set_attrs_op(&id, a)?);
        }
    }
    commit(session, sel, ops, sel.clone(), Coalesce::Never, now_ms)
}

/// Toggles a list: back to body text if all are lists of the same kind, otherwise makes them a list.
pub fn toggle_list(
    session: &mut Session,
    sel: &Selection,
    ordered_list: bool,
    now_ms: u64,
) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let all = selected_blocks(doc, sel).iter().filter(|id| doc.block(id).is_some_and(restylable)).all(|id| {
        matches!(doc.block(id).map(|b| b.kind()), Some(BlockKind::ListItem { ordered, .. }) if ordered == ordered_list)
    });
    let doc = session.doc();
    let mut ops = Vec::new();
    for id in selected_blocks(doc, sel) {
        let b = doc.block(&id).expect("選択範囲のブロック");
        if !restylable(b) {
            continue;
        }
        let mut a = b.attrs.clone();
        a.kind = if all {
            BlockKind::Paragraph
        } else {
            let depth = match b.kind() {
                BlockKind::ListItem { depth, .. } => depth,
                _ => 0,
            };
            BlockKind::ListItem {
                ordered: ordered_list,
                depth,
            }
        };
        if a != b.attrs {
            ops.push(doc.set_attrs_op(&id, a)?);
        }
    }
    commit(session, sel, ops, sel.clone(), Coalesce::Never, now_ms)
}

/// Changes the depth of lists by `delta` levels (blocks that are not lists do not change).
pub fn indent(
    session: &mut Session,
    sel: &Selection,
    delta: i8,
    now_ms: u64,
) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let mut ops = Vec::new();
    for id in selected_blocks(doc, sel) {
        let b = doc.block(&id).expect("選択範囲のブロック");
        if let BlockKind::ListItem { ordered, depth } = b.kind() {
            let nd = (depth as i16 + delta as i16).clamp(0, 8) as u8;
            if nd != depth {
                let mut a = b.attrs.clone();
                a.kind = BlockKind::ListItem { ordered, depth: nd };
                ops.push(doc.set_attrs_op(&id, a)?);
            }
        }
    }
    commit(session, sel, ops, sel.clone(), Coalesce::Never, now_ms)
}

/// Selects the whole document.
pub fn select_all(doc: &Document) -> Selection {
    let first = &doc.blocks()[0];
    let last = doc.blocks().last().expect("ブロックは 1 つ以上");
    Selection {
        anchor: Position::new(first.id.clone(), 0),
        focus: Position::new(last.id.clone(), last.len()),
    }
}

/// Matches the text of block `id` to `new_text` (keeps the common parts at both ends and replaces only what
/// differs). Used to put text committed by the IME into the document. The inserted characters get `marks`.
/// `None` if there is no change.
pub fn sync_block_text(
    session: &mut Session,
    id: &BlockId,
    new_text: &str,
    marks: &[MarkKind],
    sel_before: &Selection,
    sel_after: impl FnOnce(&str) -> Selection,
    now_ms: u64,
) -> Result<Option<Selection>, ModelError> {
    let doc = session.doc();
    let b = doc.block(id).ok_or(ModelError::NoBlock(id.clone()))?;
    let new_text = new_text.replace(['\n', '\r'], "");
    if b.text() == new_text {
        return Ok(None);
    }
    let old_g = text::graphemes(b.text());
    let new_g = text::graphemes(&new_text);
    let pre = old_g.iter().zip(&new_g).take_while(|(a, b)| a == b).count();
    let max_suf = old_g.len().min(new_g.len()) - pre;
    let suf = old_g
        .iter()
        .rev()
        .zip(new_g.iter().rev())
        .take(max_suf)
        .take_while(|(a, b)| a == b)
        .count();
    let mut ops = Vec::new();
    if old_g.len() - suf > pre {
        let gone = pre..old_g.len() - suf;
        // When only deleting, keep the furigana on both sides from becoming one
        if new_g.len() - suf == pre {
            ops.extend(delete_ops(doc, id, gone)?);
        } else {
            ops.push(doc.delete_text_op(id, gone)?);
        }
    }
    let ins: String = new_g[pre..new_g.len() - suf].concat();
    let coalesce = if ops.is_empty() {
        Coalesce::Typing
    } else {
        Coalesce::Never
    };
    if !ins.is_empty() {
        let mut op = doc.insert_text_op(id, pre, &ins, marks);
        // When a reconversion spanned math, attach the math of the deleted range again in order
        if let Op::InsertText { marks, .. } = &mut op {
            let is = |g: &&str| g.starts_with(pw_model::OBJECT);
            let old = (pre..old_g.len() - suf).filter(|i| is(&old_g[*i]));
            let new = (0..new_g.len() - suf - pre).filter(|i| is(&new_g[pre + i]));
            for (o, n) in old.zip(new) {
                let kinds = b.marks().kinds_at(o).into_iter().filter(MarkKind::is_object);
                marks.extend(kinds.map(|k| Mark::new(k, n..n + 1)));
            }
        }
        ops.push(op);
    }
    let after = sel_after(&new_text);
    commit(session, sel_before, ops, after, coalesce, now_ms).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_model::IdGen;

    /// Check of overwrite. Types `keys` one by one from `at` in one paragraph with `marks`, and returns the
    /// text.
    fn over(text: &str, marks: Vec<Mark>, at: usize, keys: &[&str]) -> (Session, String) {
        let mut d = Document::with_id_gen(IdGen::fixed(1));
        let first = d.blocks()[0].id.clone();
        let b = d.new_block(BlockAttrs::new(BlockKind::Paragraph), text).with_marks(marks);
        let next = d.new_block(BlockAttrs::new(BlockKind::Paragraph), "次");
        let (id, del) = (b.id.clone(), d.delete_block_op(&first).unwrap());
        let ops = vec![Op::InsertBlock { after: Some(b.id.clone()), block: next }];
        d.apply(Transaction { ops: vec![del, Op::InsertBlock { after: None, block: b }], ..Transaction::user() }).unwrap();
        d.apply(Transaction { ops, ..Transaction::user() }).unwrap();
        let mut s = Session::new(d);
        let mut sel = Selection::caret(Position::new(id.clone(), at));
        for (i, k) in keys.iter().enumerate() {
            sel = overwrite_text(&mut s, &sel, k, &[], i as u64 * 10).unwrap();
        }
        let n: usize = keys.iter().map(|k| text::grapheme_len(k)).sum();
        assert_eq!(sel, Selection::caret(Position::new(id.clone(), at + n)));
        let t = s.doc().block(&id).unwrap().text().to_string();
        assert_eq!(s.doc().blocks()[1].text(), "次", "次の段落は減らない");
        (s, t)
    }

    fn yomi(t: &str, r: std::ops::Range<usize>) -> Mark {
        Mark::new(MarkKind::Ruby { text: t.into(), alt: false }, r)
    }

    #[test]
    fn overwrite_replaces_as_many_as_typed_and_undoes_together() {
        let (mut s, t) = over("図鑑と冒険の本", vec![], 3, &["探", "検"]);
        assert_eq!(t, "図鑑と探検の本");
        assert!(s.undo().is_some());
        assert_eq!(s.doc().blocks()[0].text(), "図鑑と冒険の本");
        assert!(!s.can_undo(), "続けて打った分は 1 回で戻る");
        s.redo();
        assert_eq!(s.doc().blocks()[0].text(), "図鑑と探検の本");
        // Full width, half width, emoji and combining characters each count as one character
        assert_eq!(over("あいう", vec![], 0, &["a"]).1, "aいう");
        assert_eq!(over("👨‍👩‍👧か\u{3099}う", vec![], 0, &["あ", "い"]).1, "あいう");
        assert_eq!(over("あいう", vec![], 0, &["👨‍👩‍👧か\u{3099}"]).1, "👨‍👩‍👧か\u{3099}う");
        // What goes past the end of the paragraph is added
        let (mut s, t) = over("あい", vec![], 1, &["か", "き", "く"]);
        assert_eq!(t, "あかきく");
        s.undo();
        assert_eq!(s.doc().blocks()[0].text(), "あい", "足した分も一緒に戻る");
        assert_eq!(over("あい", vec![], 1, &["かきく"]).1, "あかきく");
    }

    #[test]
    fn overwrite_with_a_selection_replaces_only_the_selection() {
        let (mut s, _) = over("あいうえ", vec![], 0, &[]);
        let id = s.doc().blocks()[0].id.clone();
        let sel = Selection { anchor: Position::new(id.clone(), 1), focus: Position::new(id.clone(), 2) };
        overwrite_text(&mut s, &sel, "かき", &[], 0).unwrap();
        assert_eq!(s.doc().blocks()[0].text(), "あかきうえ");
        // Text with line breaks is the same as in insert
        overwrite_text(&mut s, &Selection::caret(Position::new(id, 1)), "x\ny", &[], 0).unwrap();
        assert_eq!(s.doc().blocks().iter().map(|b| b.text().to_string()).collect::<Vec<_>>(), ["あx", "yかきうえ", "次"]);
    }

    #[test]
    fn overwrite_stops_before_math() {
        let math = || vec![Mark::new(MarkKind::math("x", false), 2..3)];
        let (s, t) = over("あい\u{FFFC}う", math(), 1, &["か", "き"]);
        assert_eq!(t, "あかき\u{FFFC}う");
        assert!(s.doc().blocks()[0].marks().iter().any(|m| m.kind.is_object() && m.range == (3..4)));
        assert_eq!(over("あい\u{FFFC}う", math(), 1, &["かき"]).1, "あかき\u{FFFC}う");
        let id = s.doc().blocks()[0].id.clone();
        assert!(overwrites_at(s.doc(), &Position::new(id.clone(), 2)));
        assert!(!overwrites_at(s.doc(), &Position::new(id.clone(), 3)), "数式の手前");
        assert!(!overwrites_at(s.doc(), &Position::new(id, 5)), "段落の終わり");
    }

    #[test]
    fn overwrite_drops_readings_of_changed_letters() {
        let marks = |s: &Session| {
            let mut v: Vec<_> = s.doc().blocks()[0].marks().iter().cloned().collect();
            v.sort_by_key(|m| m.range.start);
            v
        };
        let two = || vec![yomi("としょ", 0..2), yomi("かん", 2..3)];
        // When one character in the middle changes, its reading is removed. Readings of unchanged characters
        // remain
        assert_eq!(marks(&over("図書館", two(), 1, &["鑑"]).0), [yomi("かん", 2..3)]);
        assert_eq!(marks(&over("図書館", two(), 0, &["図", "書", "室"]).0), [yomi("としょ", 0..2)]);
        assert_eq!(marks(&over("図書館", two(), 0, &["図書館"]).0), two());
        // If only the case or the width differs, the reading fits
        assert_eq!(marks(&over("ai", vec![yomi("エーアイ", 0..2)], 0, &["ＡＩ"]).0), [yomi("エーアイ", 0..2)]);
        // Undo brings the reading back too
        let (mut s, _) = over("図書館", two(), 1, &["鑑", "屋"]);
        assert_eq!(marks(&s), []);
        s.undo();
        assert_eq!(marks(&s), two());
        // Replacing the characters between does not merge the same readings on both sides
        let sides = || vec![yomi("はは", 0..1), yomi("はは", 2..3)];
        assert_eq!(marks(&over("母と母", sides(), 1, &["や"]).0), sides());
    }

    #[test]
    fn overwrite_in_letters_side_by_side() {
        let tcy = |r| Mark::new(MarkKind::Tcy(1), r);
        let ranges = |s: &Session| s.doc().blocks()[0].tcy_ranges().into_iter().map(|r| (r.start, r.end)).collect::<Vec<_>>();
        let marks = |s: &Session| s.doc().blocks()[0].marks().iter().count();
        // When only one character remains, the mark is removed
        let (mut s, t) = over("第12回", vec![tcy(1..3)], 1, &["3"]);
        assert_eq!((t.as_str(), marks(&s)), ("第32回", 0));
        s.undo();
        assert_eq!(ranges(&s), [(1, 3)]);
        let (s, _) = over("第123回", vec![tcy(1..4)], 1, &["9"]);
        assert_eq!(ranges(&s), [(2, 4)], "2 字残れば続ける");
        let (s, _) = over("第123回", vec![tcy(1..4)], 2, &["9"]);
        assert_eq!(marks(&s), 0);
    }

    fn session(texts: &[&str]) -> Session {
        let mut d = Document::with_id_gen(IdGen::fixed(1));
        let first = d.blocks()[0].id.clone();
        let mut tx = Transaction::user();
        tx.push(d.insert_text_op(&first, 0, texts[0], &[]));
        let mut after = first;
        for t in &texts[1..] {
            let b = d.new_block(BlockAttrs::new(BlockKind::Paragraph), t);
            let id = b.id.clone();
            tx.push(Op::InsertBlock {
                after: Some(after),
                block: b,
            });
            after = id;
        }
        d.apply(tx).unwrap();
        Session::new(d)
    }

    fn pos(s: &Session, i: usize, o: usize) -> Position {
        Position::new(s.doc().blocks()[i].id.clone(), o)
    }

    /// A document of one paragraph with `$…$` and furigana.
    fn rich(src: &str) -> Session {
        let mut s = session(&[""]);
        let (t, marks) = pw_model::read_source(src);
        let id = s.doc().blocks()[0].id.clone();
        s.commit(Transaction { ops: vec![Op::InsertText { block: id, at: 0, text: t, marks }], ..Transaction::user() }, Coalesce::Never, 0).unwrap();
        s
    }

    /// Deleting the characters between leaves two furigana with the same reading separate. Undo restores
    /// everything.
    #[test]
    fn readings_stay_apart_and_split_once() {
        let yama = "<ruby>山<rt>やま</rt></ruby>";
        let two = "<ruby>山<rt>やま</rt>山<rt>やま</rt></ruby>";
        let src = format!("{yama}と{yama}と{yama}");
        for back in [true, false] {
            let mut s = rich(&src);
            let before = s.doc().clone();
            for i in 0..2 {
                let at = if back { 2 + i } else { 1 + i };
                let c = Selection::caret(pos(&s, 0, at));
                if back { backspace(&mut s, &c, 0) } else { delete_forward(&mut s, &c, 0) }.unwrap();
            }
            assert_eq!(s.doc().blocks()[0].source(), "<ruby>山<rt>やま</rt>山<rt>やま</rt>山<rt>やま</rt></ruby>");
            while s.undo().is_some() && s.doc().blocks()[0].len() < before.blocks()[0].len() {}
            assert_eq!(s.doc().blocks()[0].marks(), before.blocks()[0].marks());
        }
        // When joining paragraphs, and when pasting
        let mut s = rich(&format!("{yama}{yama}"));
        assert_eq!(s.doc().blocks()[0].source(), two);
        let c = Selection::caret(pos(&s, 0, 1));
        let c = split(&mut s, &c, 0).unwrap();
        backspace(&mut s, &c, 0).unwrap();
        assert_eq!(s.doc().blocks()[0].source(), two);
        let one = copy_blocks(s.doc(), &Selection { anchor: pos(&s, 0, 0), focus: pos(&s, 0, 1) });
        let c = Selection::caret(pos(&s, 0, 1));
        insert_blocks(&mut s, &c, &one, 0).unwrap();
        assert_eq!(s.doc().blocks()[0].marks().iter().count(), 3);
        // Splitting in the middle of base characters leaves the reading only with the first part
        let mut s = rich("<ruby>図書館<rt>としょかん</rt></ruby>へ");
        let c = Selection::caret(pos(&s, 0, 1));
        split(&mut s, &c, 0).unwrap();
        assert_eq!(s.doc().blocks()[0].source(), "<ruby>図<rt>としょかん</rt></ruby>");
        assert_eq!(s.doc().blocks()[1].source(), "書館へ");
        s.undo().unwrap();
        assert_eq!(s.doc().blocks()[0].source(), "<ruby>図書館<rt>としょかん</rt></ruby>へ");
    }

    #[test]
    fn copies_and_pastes_formulas_and_readings() {
        let mut s = rich("<ruby>漢字<rt>かんじ</rt></ruby>と$x^2$です");
        let all = Selection { anchor: pos(&s, 0, 0), focus: pos(&s, 0, 6) };
        assert_eq!(selected_text(s.doc(), &all), "漢字と$x^2$です");
        let copied = copy_blocks(s.doc(), &all);
        // Furigana cut partway is not copied
        let part = copy_blocks(s.doc(), &Selection { anchor: pos(&s, 0, 1), focus: pos(&s, 0, 4) });
        assert_eq!(part[0].source(), "字と$x^2$");
        let end = Selection::caret(pos(&s, 0, 6));
        let after = insert_blocks(&mut s, &end, &copied, 0).unwrap();
        assert_eq!(after.focus.offset, 12);
        let one = "<ruby>漢字<rt>かんじ</rt></ruby>と$x^2$です";
        assert_eq!(s.doc().blocks()[0].source(), format!("{one}{one}"));
        // It survives both splitting and joining
        let at = Selection::caret(pos(&s, 0, 6));
        let sel = split(&mut s, &at, 0).unwrap();
        assert_eq!(s.doc().blocks()[1].source(), one);
        backspace(&mut s, &sel, 0).unwrap();
        assert_eq!(s.doc().blocks()[0].source(), format!("{one}{one}"));
    }

    /// If a whole table is included, it is copied as it is, with pictures, headings and furigana.
    #[test]
    fn whole_tables_are_copied_with_everything_around_them() {
        let png = Picture { image: pw_model::ImageData::new("a.png", "image/png", vec![1], None), alt: String::new(), decorative: false, width: 500 };
        let mut s = rich("<ruby>漢字<rt>かんじ</rt></ruby>");
        let end = Selection::caret(pos(&s, 0, 2));
        crate::table::insert_table(&mut s, &end, &[vec!["甲".into(), "乙".into()], vec!["丙".into(), "丁".into()]], true, 0).unwrap();
        let last = s.doc().blocks().len() - 1;
        let end = Selection::caret(pos(&s, last, 0));
        insert_text(&mut s, &end, "終", &[], 0).unwrap();
        let end = picture::insert(&mut s, &end, &picture::Place::Caret, vec![png], 0).unwrap();
        let look = |b: &Block| match b.kind() {
            BlockKind::Cell(c) => format!("[{}{}{}]{}", c.row, c.col, if c.header { "見" } else { "" }, b.source()),
            BlockKind::Picture => "#".into(),
            _ => b.source().to_string(),
        };
        let shown = |s: &Session| s.doc().blocks().iter().map(look).collect::<Vec<_>>().join("/");
        let before = shown(&s);
        assert!(before.starts_with("<ruby>漢字<rt>かんじ</rt></ruby>/[00見]甲/[01見]乙/[10]丙/[11]丁/"), "{before}");
        assert!(before.contains('#'), "{before}");
        // Cutting everything and pasting gives it back
        let all = select_all(s.doc());
        let copied = copy_blocks(s.doc(), &all);
        let empty = backspace(&mut s, &all, 0).unwrap();
        insert_blocks(&mut s, &empty, &copied, 0).unwrap();
        assert_eq!(shown(&s).trim_end_matches('/'), before.trim_end_matches('/'));
        // Pasting later in the same document makes a separate table
        let i = s.doc().blocks().len() - 1;
        let at = Selection::caret(clamp(s.doc(), &pos(&s, i, usize::MAX)));
        insert_blocks(&mut s, &at, &copied, 0).unwrap();
        let mut tables: Vec<u32> = s.doc().blocks().iter().filter_map(|b| b.kind().cell()).map(|c| c.table).collect();
        assert_eq!(tables.len(), 8);
        tables.dedup();
        assert_eq!(tables.len(), 2);
        assert_ne!(tables[0], tables[1]);
        let _ = end;
        // Pasting into a cell puts it after the table. One undo
        let before = shown(&s);
        let cell = Selection::caret(pos(&s, 1, 0));
        insert_blocks(&mut s, &cell, &copied, 0).unwrap();
        assert!(shown(&s).starts_with("<ruby>漢字<rt>かんじ</rt></ruby>/[00見]甲/[01見]乙/[10]丙/[11]丁/<ruby>漢字<rt>かんじ</rt></ruby>/[00見]甲"), "{}", shown(&s));
        s.undo().unwrap();
        assert_eq!(shown(&s), before);
        // Selecting up to the middle of a table gives a table of only those rows
        let part = Selection { anchor: pos(&s, 0, 0), focus: pos(&s, 1, 1) };
        let part: Vec<String> = copy_blocks(s.doc(), &part).iter().map(look).collect();
        assert_eq!(part, ["<ruby>漢字<rt>かんじ</rt></ruby>", "[00見]甲"]);
    }

    /// Even if inserting between the halves of flags shifts the borders between letters, undo restores it
    /// (before, the whole undo history was lost).
    #[test]
    fn letters_that_regroup_can_be_undone() {
        let mut s = session(&["🇯🇯あ"]);
        let sel = Selection::caret(pos(&s, 0, 0));
        insert_text(&mut s, &sel, "🇯", &[], 0).unwrap();
        assert_eq!(s.doc().blocks()[0].text(), "🇯🇯🇯あ");
        assert!(s.undo().is_some());
        assert_eq!(s.doc().blocks()[0].text(), "🇯🇯あ");
    }

    /// Pasting text with footnotes or math into the middle of base characters does not put the reading over
    /// them (if it did, the place of the footnote would change on saving).
    #[test]
    fn readings_never_cover_notes_and_formulas() {
        for object in ["<footnote>注</footnote>", "$x$"] {
            let mut s = rich("<ruby>図書館<rt>としょかん</rt></ruby>へ");
            let copied = rich(&format!("あ{object}い"));
            let sel = Selection::caret(pos(&s, 0, 1));
            insert_blocks(&mut s, &sel, copied.doc().blocks(), 0).unwrap();
            assert_eq!(s.doc().blocks()[0].source(), format!("<ruby>図<rt>としょかん</rt></ruby>あ{object}い書館へ"));
            s.undo();
            assert_eq!(s.doc().blocks()[0].source(), "<ruby>図書館<rt>としょかん</rt></ruby>へ");
        }
    }

    /// Even if one letter arrives in parts (such as an emoji that a tool sent piece by piece), it is not
    /// dropped but joined with the letter before. Undo also restores it.
    #[test]
    fn a_letter_that_arrives_in_pieces_is_kept() {
        let family = "👨\u{200d}👩\u{200d}👧";
        for whole in ["👍🏽", family, "か\u{3099}", "葛\u{e0100}", "🇯🇵"] {
            let mut s = rich("<ruby>前<rt>まえ</rt></ruby>と後<footnote>注</footnote>");
            let first = s.doc().blocks().to_vec();
            s = Session::new(s.doc().clone());
            let mut sel = Selection::caret(pos(&s, 0, 2));
            for (i, c) in whole.chars().enumerate() {
                sel = insert_text(&mut s, &sel, &c.to_string(), &[], i as u64).unwrap();
            }
            sel = insert_text(&mut s, &sel, "。", &[], 10).unwrap();
            assert_eq!(s.doc().blocks()[0].source(), format!("<ruby>前<rt>まえ</rt></ruby>と{whole}。後<footnote>注</footnote>"));
            assert_eq!(sel, Selection::caret(pos(&s, 0, 4)));
            while s.undo().is_some() {}
            assert_eq!(s.doc().blocks(), &first[..]);
        }
    }

    /// Pasting line breaks inside a paragraph of a word processor, or other line break characters, does not
    /// join the lines.
    #[test]
    fn every_kind_of_line_break_is_pasted_as_a_break() {
        for c in ["\n", "\r\n", "\r", "\u{B}", "\u{85}", "\u{2028}", "\u{2029}"] {
            let mut s = rich("");
            let at = Selection::caret(pos(&s, 0, 0));
            insert_text(&mut s, &at, &format!("一{c}二"), &[], 0).unwrap();
            assert_eq!(s.doc().plain_text(), "一\n二", "{c:?}");
        }
    }

    /// Copying part of a table does not lose formatting, furigana or footnotes.
    #[test]
    fn parts_of_tables_keep_everything() {
        let mut s = rich("前");
        let end = Selection::caret(pos(&s, 0, 1));
        let row = |v: &[&str]| v.iter().map(|c| c.to_string()).collect::<Vec<_>>();
        crate::table::insert_table(&mut s, &end, &[row(&["a", "b", "c"]), row(&["d", "e", "f"]), row(&["g", "h", "i"])], true, 0).unwrap();
        // A footnote on e, furigana on f
        let at = pos(&s, 5, 1);
        insert_footnote(&mut s, &Selection::caret(at.clone()), &at, "注", 0).unwrap();
        let (t, m) = pw_model::read_source("<ruby>漢<rt>かん</rt></ruby>");
        let at = Selection::caret(pos(&s, 6, 1));
        insert_lines(&mut s, &at, vec![Line { text: t, marks: m, ..Line::default() }], Coalesce::Never, 0).unwrap();
        let look = |b: &Block| b.kind().cell().map_or(b.source(), |c| format!("[{}{}]{}", c.row, c.col, b.source()));
        let shown = |b: &[Block]| b.iter().map(look).collect::<Vec<_>>().join("/");
        let copied = copy_blocks(s.doc(), &Selection { anchor: pos(&s, 5, 0), focus: pos(&s, 7, 1) });
        assert_eq!(shown(&copied), "[00]/[01]e<footnote>注</footnote>/[02]f<ruby>漢<rt>かん</rt></ruby>/[10]g/[11]/[12]");
        // Within one row, only the selected columns
        let copied = copy_blocks(s.doc(), &Selection { anchor: pos(&s, 5, 0), focus: pos(&s, 6, 2) });
        assert_eq!(shown(&copied), "[00]e<footnote>注</footnote>/[01]f<ruby>漢<rt>かん</rt></ruby>");
        // Outside a table it goes in as a table, inside a cell as text separated by tabs
        let out = Selection::caret(pos(&s, 0, 1));
        insert_blocks(&mut s, &out, &copied, 0).unwrap();
        assert!(shown(s.doc().blocks()).starts_with("前/[00]e<footnote>注</footnote>/[01]f<ruby>漢<rt>かん</rt></ruby>/"), "{}", shown(s.doc().blocks()));
        s.undo().unwrap();
        let cell = Selection::caret(pos(&s, 1, 1));
        insert_blocks(&mut s, &cell, &copied, 0).unwrap();
        assert_eq!(s.doc().blocks()[1].source(), "ae<footnote>注</footnote>\tf<ruby>漢<rt>かん</rt></ruby>");
    }

    /// Copying from the middle of merged cells does not break the shape of the table.
    #[test]
    fn parts_of_merged_tables_stay_whole() {
        let cell = |row, col, rows, cols| BlockKind::Cell(pw_model::Cell { table: 1, row, col, rows, cols, header: false });
        let mut m = Document::new();
        let mut b = |k, t: &str| m.new_block(BlockAttrs::new(k), t);
        // 「縦」 spans 3 rows, and 「横」 2 columns
        let v = vec![b(cell(0, 0, 3, 1), "縦"), b(cell(0, 1, 1, 2), "横"), b(cell(1, 1, 1, 1), "い"), b(cell(1, 2, 1, 1), "う"), b(cell(2, 1, 1, 1), "え"), b(cell(2, 2, 1, 1), "お")];
        let d = Document::from_blocks(v, pw_model::IdGen::fixed(1)).unwrap();
        let at = |i: usize, o| Position::new(d.blocks()[i].id.clone(), o);
        for (a, z) in [(1, 2), (2, 4), (3, 5), (0, 3), (2, 3), (4, 5)] {
            let v = copy_blocks(&d, &Selection { anchor: at(a, 0), focus: at(z, 1) });
            let g = pw_model::Grid::of(&v);
            for (r, c) in (0..g.rows).flat_map(|r| (0..g.cols).map(move |c| (r, c))) {
                assert_eq!(g.cells.iter().filter(|x| x.cell.covers(r, c)).count(), 1, "{a}-{z} の {r},{c}");
            }
            let texts: String = v.iter().map(|b| b.text()).collect();
            let want: String = d.blocks()[a..=z].iter().map(|b| b.text()).collect();
            assert_eq!(texts, want);
        }
    }

    /// Deleting a selection that goes outside the table deletes the table at the end as well. With only the
    /// table, or part of it, the cells stay.
    #[test]
    fn tables_at_the_ends_of_a_selection_are_deleted_whole() {
        let png = || Picture { image: pw_model::ImageData::new("a.png", "image/png", vec![1], None), alt: String::new(), decorative: false, width: 500 };
        let table = |s: &mut Session, i: usize, cells: &[&str]| {
            let end = Selection::caret(pos(s, i, s.doc().blocks()[i].len()));
            let row = cells.iter().map(|c| c.to_string()).collect();
            crate::table::insert_table(s, &end, &[row], false, 0).unwrap();
        };
        let shown = |s: &Session| {
            let look = |b: &Block| match b.kind() {
                BlockKind::Cell(_) => format!("[{}]", b.text()),
                BlockKind::Picture => "#".into(),
                _ => b.text().to_string(),
            };
            s.doc().blocks().iter().map(look).collect::<Vec<_>>().join("/")
        };
        let check = |s: &mut Session, a: (usize, usize), z: (usize, usize), want: &str, caret: usize| {
            let before = shown(s);
            let sel = Selection { anchor: pos(s, a.0, a.1), focus: pos(s, z.0, z.1) };
            let after = backspace(s, &sel, 0).unwrap();
            assert_eq!(shown(s), want, "{before} の {a:?} から {z:?}");
            assert_eq!(s.doc().index_of(&after.focus.block), Some(caret));
            s.undo().unwrap();
            assert_eq!(shown(s), before);
        };
        let mut s = session(&["前文", "後文"]);
        table(&mut s, 0, &["甲", "乙"]);
        assert_eq!(shown(&s), "前文/[甲]/[乙]/後文");
        check(&mut s, (0, 1), (2, 1), "前/後文", 0);
        check(&mut s, (1, 0), (3, 1), "前文/文", 1);
        check(&mut s, (0, 0), (3, 2), "", 0);
        // Only the table, and part of a table
        check(&mut s, (1, 0), (2, 1), "前文/[]/[]/後文", 1);
        check(&mut s, (0, 1), (1, 1), "前/[]/[乙]/後文", 0);
        // Two tables. When both disappear, an empty paragraph is left
        table(&mut s, 3, &["丙"]);
        assert_eq!(shown(&s).trim_end_matches('/'), "前文/[甲]/[乙]/後文/[丙]");
        let rest = &shown(&s)["前文/[甲]/[乙]/後文/[丙]".len()..].to_string();
        check(&mut s, (1, 0), (4, 1), &format!("前文/{rest}"), 1);
        // A picture at the end
        let mut s = session(&["前", "後"]);
        let end = Selection::caret(pos(&s, 0, 1));
        picture::insert(&mut s, &end, &picture::Place::Caret, vec![png()], 0).unwrap();
        table(&mut s, 0, &["一"]);
        assert_eq!(shown(&s), "前/[一]/#/後");
        check(&mut s, (1, 0), (2, 1), "前//後", 1);
        check(&mut s, (0, 1), (2, 1), "前/後", 0);
    }

    /// Pasting a table alone in the middle of a paragraph splits the paragraph.
    #[test]
    fn a_table_pasted_in_a_paragraph_splits_it() {
        let mut s = session(&["前後"]);
        let end = Selection::caret(pos(&s, 0, 2));
        crate::table::insert_table(&mut s, &end, &[vec!["甲".into(), "乙".into()]], false, 0).unwrap();
        let table = copy_blocks(s.doc(), &Selection { anchor: pos(&s, 1, 0), focus: pos(&s, 2, 1) });
        assert_eq!(table.len(), 2);
        let at = Selection::caret(pos(&s, 0, 1));
        insert_blocks(&mut s, &at, &table, 0).unwrap();
        let texts: Vec<&str> = s.doc().blocks().iter().map(|b| b.text()).collect();
        assert_eq!(texts[..6], ["前", "甲", "乙", "後", "甲", "乙"]);
        s.undo().unwrap();
        assert_eq!(s.doc().blocks()[0].text(), "前後");
    }

    /// Even when 2 or more paragraphs are pasted, they do not join with neighboring furigana of the same
    /// reading.
    #[test]
    fn readings_stay_apart_when_pasting_paragraphs() {
        let (sun, fire) = ("<ruby>日<rt>ひ</rt></ruby>", "<ruby>火<rt>ひ</rt></ruby>");
        let mut from = rich(&format!("{fire}{fire}"));
        let mid = Selection::caret(pos(&from, 0, 1));
        split(&mut from, &mid, 0).unwrap();
        let copied = copy_blocks(from.doc(), &select_all(from.doc()));
        let mut s = rich(&format!("{sun}{sun}"));
        let at = Selection::caret(pos(&s, 0, 1));
        insert_blocks(&mut s, &at, &copied, 0).unwrap();
        for (i, want) in [(0, "日火"), (1, "火日")] {
            let b = &s.doc().blocks()[i];
            assert_eq!(b.text(), want);
            let ranges: Vec<_> = b.marks().iter().map(|m| m.range.clone()).collect();
            assert_eq!(ranges.len(), 2, "{:?}", b.marks());
        }
    }

    #[test]
    fn typing_next_to_a_formula_or_a_reading_does_not_extend_it() {
        let mut s = rich("<ruby>漢字<rt>かんじ</rt></ruby>$x$");
        for at in [3, 2] {
            let sel = Selection::caret(pos(&s, 0, at));
            let marks = marks_at(s.doc(), &sel.focus);
            insert_text(&mut s, &sel, "あ", &marks, 0).unwrap();
        }
        assert_eq!(s.doc().blocks()[0].source(), "<ruby>漢字<rt>かんじ</rt></ruby>あ$x$あ");
        // U+FFFC and control characters from outside are not inserted
        let sel = Selection::caret(pos(&s, 0, 5));
        let after = insert_text(&mut s, &sel, "い\u{FFFC}\u{1}う", &[MarkKind::Bold], 0).unwrap();
        assert_eq!(after.focus.offset, 7);
        assert_eq!(s.doc().blocks()[0].text(), "漢字あ\u{FFFC}あいう");
    }

    #[test]
    fn converting_again_over_a_formula_keeps_it() {
        let mut s = rich("あ$x$い");
        let id = s.doc().blocks()[0].id.clone();
        let sel = Selection::caret(pos(&s, 0, 3));
        let end = sel.clone();
        sync_block_text(&mut s, &id, "亜\u{FFFC}胃", &[], &sel, |_| end, 0).unwrap();
        assert_eq!(s.doc().blocks()[0].source(), "亜$x$胃");
    }

    #[test]
    fn enter_splits_and_backspace_joins() {
        let mut s = session(&["吾輩は猫である"]);
        let sel = Selection::caret(pos(&s, 0, 3));
        let sel = split(&mut s, &sel, 0).unwrap();
        assert_eq!(s.doc().plain_text(), "吾輩は\n猫である");
        assert_eq!(sel.focus.offset, 0);
        let sel = backspace(&mut s, &sel, 10).unwrap();
        assert_eq!(s.doc().plain_text(), "吾輩は猫である");
        assert_eq!(sel.focus, pos(&s, 0, 3));
    }

    #[test]
    fn delete_across_blocks() {
        let mut s = session(&["一行目", "二行目", "三行目"]);
        let sel = Selection {
            anchor: pos(&s, 0, 2),
            focus: pos(&s, 2, 1),
        };
        assert_eq!(selected_text(s.doc(), &sel), "目\n二行目\n三");
        let sel = backspace(&mut s, &sel, 0).unwrap();
        assert_eq!(s.doc().plain_text(), "一行行目");
        assert_eq!(sel.focus, pos(&s, 0, 2));
        s.undo().unwrap();
        assert_eq!(s.doc().plain_text(), "一行目\n二行目\n三行目");
    }

    #[test]
    fn paste_multiline_keeps_tail() {
        let mut s = session(&["前後"]);
        let sel = Selection::caret(pos(&s, 0, 1));
        let sel = insert_text(&mut s, &sel, "あ\nい\nう", &[], 0).unwrap();
        assert_eq!(s.doc().plain_text(), "前あ\nい\nう後");
        assert_eq!(sel.focus, pos(&s, 2, 1));
        s.undo().unwrap();
        assert_eq!(s.doc().plain_text(), "前後");
    }

    #[test]
    fn typing_inherits_marks() {
        let mut s = session(&["太字"]);
        let all = select_all(s.doc());
        toggle_mark(&mut s, &all, MarkKind::Bold, 0).unwrap();
        let caret = Selection::caret(pos(&s, 0, 2));
        let m = marks_at(s.doc(), &caret.focus);
        insert_text(&mut s, &caret, "だ", &m, 1000).unwrap();
        let b = &s.doc().blocks()[0];
        assert_eq!(b.marks().ranges_of(&MarkKind::Bold), vec![0..3]);
        // Removes it if everything is bold
        let all = select_all(s.doc());
        assert!(has_mark(s.doc(), &all, &MarkKind::Bold));
        toggle_mark(&mut s, &all, MarkKind::Bold, 2000).unwrap();
        assert!(s.doc().blocks()[0].marks().is_empty());
    }

    #[test]
    fn list_behaviour() {
        let mut s = session(&["項目"]);
        let sel = Selection::caret(pos(&s, 0, 2));
        toggle_list(&mut s, &sel, false, 0).unwrap();
        let sel = split(&mut s, &sel, 0).unwrap();
        assert!(matches!(
            s.doc().blocks()[1].kind(),
            BlockKind::ListItem { ordered: false, depth: 0 }
        ));
        // Enter in an empty item → back to body text
        split(&mut s, &sel, 0).unwrap();
        assert_eq!(s.doc().blocks().len(), 2);
        assert_eq!(s.doc().blocks()[1].kind(), BlockKind::Paragraph);
    }

    #[test]
    fn heading_enter_makes_paragraph() {
        let mut s = session(&["見出し"]);
        let sel = Selection::caret(pos(&s, 0, 3));
        set_kind(&mut s, &sel, BlockKind::Heading(1), 0).unwrap();
        split(&mut s, &sel, 0).unwrap();
        assert_eq!(s.doc().blocks()[1].kind(), BlockKind::Paragraph);
    }

    #[test]
    fn sync_from_ime() {
        let mut s = session(&["今日は"]);
        let id = s.doc().blocks()[0].id.clone();
        let sel = Selection::caret(pos(&s, 0, 2));
        let r = sync_block_text(&mut s, &id, "今日の天気は", &[], &sel, |_| sel.clone(), 0)
            .unwrap();
        assert!(r.is_some());
        assert_eq!(s.doc().plain_text(), "今日の天気は");
        s.undo().unwrap();
        assert_eq!(s.doc().plain_text(), "今日は");
    }
}
