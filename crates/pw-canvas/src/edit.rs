//! Editing on a selection (typing, deleting, splitting and joining paragraphs, marks, paragraph kinds).
//!
//! Independent of the UI. Every operation builds one pw-model transaction, passes it to [`Session::commit`],
//! and returns the selection after the operation.

use pw_model::{
    Block, BlockAttrs, BlockId, BlockKind, Coalesce, Document, Mark, MarkKind, ModelError, Op,
    Position, Selection, Session, Transaction, text,
};

/// Start and end of the selection (in document order).
pub fn ordered(doc: &Document, sel: &Selection) -> (Position, Position) {
    let key = |p: &Position| (doc.index_of(&p.block).unwrap_or(usize::MAX), p.offset);
    if key(&sel.anchor) <= key(&sel.focus) {
        (sel.anchor.clone(), sel.focus.clone())
    } else {
        (sel.focus.clone(), sel.anchor.clone())
    }
}

/// Brings a position inside the document (the start if the block is missing, the end if beyond the character
/// count).
pub fn clamp(doc: &Document, p: &Position) -> Position {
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

/// Marks to apply to the next character typed at the caret (those of the preceding character; links are not
/// carried over).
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
        .filter(|k| !matches!(k, MarkKind::Link(_)))
        .collect()
}

/// Text of the selection (line breaks between blocks, tabs between cells of the same row).
pub fn selected_text(doc: &Document, sel: &Selection) -> String {
    let (s, e) = ordered(doc, sel);
    let (Some(i0), Some(i1)) = (doc.index_of(&s.block), doc.index_of(&e.block)) else {
        return String::new();
    };
    let mut out = String::new();
    for i in i0..=i1 {
        let b = &doc.blocks()[i];
        let from = if i == i0 { s.offset } else { 0 };
        let to = if i == i1 { e.offset } else { b.len() };
        if i > i0 {
            let cells = (doc.blocks()[i - 1].kind().cell(), b.kind().cell());
            let same_row = matches!(cells, (Some(a), Some(c)) if a.table == c.table && a.row == c.row && a.col != c.col);
            out.push(if same_row { '\t' } else { '\n' });
        }
        out.push_str(text::slice(b.text(), from..to).unwrap_or(""));
    }
    out
}

/// Ops that delete the selection (empty if nothing is selected). Also returns the caret position after
/// deleting.
fn delete_range_ops(doc: &Document, sel: &Selection) -> Result<(Vec<Op>, Position), ModelError> {
    let (s, e) = ordered(doc, sel);
    if s == e {
        return Ok((Vec::new(), s));
    }
    let mut ops = Vec::new();
    if s.block == e.block {
        ops.push(doc.delete_text_op(&s.block, s.offset..e.offset)?);
        return Ok((ops, s));
    }
    let i0 = doc.index_of(&s.block).ok_or(ModelError::NoBlock(s.block.clone()))?;
    let i1 = doc.index_of(&e.block).ok_or(ModelError::NoBlock(e.block.clone()))?;
    let first = &doc.blocks()[i0];
    if !joinable(first, &doc.blocks()[i1]) {
        return Ok((clear_range_ops(doc, &s, &e, i0..i1 + 1)?, s));
    }
    if s.offset < first.len() {
        ops.push(doc.delete_text_op(&s.block, s.offset..first.len())?);
    }
    // Delete the blocks between and the last block (after each deletion the preceding one is the first block)
    for b in &doc.blocks()[i0 + 1..=i1] {
        ops.push(Op::DeleteBlock {
            after: Some(s.block.clone()),
            block: b.clone(),
        });
    }
    // Move the rest of the last block (after the selection) to the first block
    let last = &doc.blocks()[i1];
    let tail = text::slice(last.text(), e.offset..last.len()).unwrap_or("");
    if !tail.is_empty() {
        ops.push(Op::InsertText {
            block: s.block.clone(),
            at: s.offset,
            text: tail.to_string(),
            marks: last.marks().slice(e.offset..last.len()),
        });
    }
    Ok((ops, s))
}

/// Whether two may be joined into one paragraph (a table cell is not joined with the outside or with another
/// cell).
fn joinable(a: &Block, b: &Block) -> bool {
    match (a.kind().cell(), b.kind().cell()) {
        (None, None) => true,
        (Some(a), Some(b)) => a.same_cell(b),
        _ => false,
    }
}

/// Ops that delete a selection with an end in a table cell. Cells remain and only their contents are deleted;
/// paragraphs are not joined.
fn clear_range_ops(
    doc: &Document,
    s: &Position,
    e: &Position,
    blocks: std::ops::Range<usize>,
) -> Result<Vec<Op>, ModelError> {
    let mut ops = Vec::new();
    // A table without either end inside is deleted whole
    let whole = |i: usize| {
        pw_model::table_range(doc.blocks(), i).is_some_and(|r| r.start > blocks.start && r.end < blocks.end)
    };
    let mut prev = blocks.start.checked_sub(1).map(|j| &doc.blocks()[j]);
    for i in blocks.clone() {
        let b = &doc.blocks()[i];
        let ends = b.id == s.block || b.id == e.block;
        let extra = prev.is_some_and(|p| p.kind().cell().is_some() && joinable(p, b));
        if !ends && (b.kind().cell().is_none() || whole(i) || extra) {
            ops.push(Op::DeleteBlock { after: prev.map(|p| p.id.clone()), block: b.clone() });
            continue;
        }
        let from = if b.id == s.block { s.offset } else { 0 };
        let to = if b.id == e.block { e.offset } else { b.len() };
        if from < to {
            ops.push(doc.delete_text_op(&b.id, from..to)?);
        }
        prev = Some(b);
    }
    Ok(ops)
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
    session.commit(tx, coalesce, now_ms)?;
    Ok(after)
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
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    let doc = session.doc();
    let (mut ops, at) = delete_range_ops(doc, sel)?;
    let lines: Vec<&str> = s.split('\n').collect();
    let coalesce = if ops.is_empty() && lines.len() == 1 {
        Coalesce::Typing
    } else {
        Coalesce::Never
    };
    if lines.len() == 1 {
        let n = text::grapheme_len(&s);
        ops.push(doc.insert_text_op(&at.block, at.offset, &s, marks));
        let after = Selection::caret(Position::new(at.block.clone(), at.offset + n));
        return commit(session, sel, ops, after, coalesce, now_ms);
    }
    // Several lines: the first goes into the current block, the rest into new paragraphs. What followed in
    // the original block goes to the end of the last paragraph
    let (block_after_delete, tail_text, tail_marks) = {
        // Compute the state of the block after the range is deleted
        let mut scratch = session.doc().clone();
        let mut tx = Transaction::user();
        tx.ops = ops.clone();
        scratch.apply(tx)?;
        let b = scratch
            .block(&at.block)
            .ok_or(ModelError::NoBlock(at.block.clone()))?
            .clone();
        let tail = text::slice(b.text(), at.offset..b.len()).unwrap_or("").to_string();
        let tm = b.marks().slice(at.offset..b.len());
        (b, tail, tm)
    };
    if !tail_text.is_empty() {
        ops.push(Op::DeleteText {
            block: at.block.clone(),
            range: at.offset..block_after_delete.len(),
            text: tail_text.clone(),
            marks: tail_marks.clone(),
        });
    }
    let doc = session.doc();
    ops.push(doc.insert_text_op(&at.block, at.offset, lines[0], marks));
    let mut prev = at.block.clone();
    let mut caret = Position::new(at.block.clone(), 0);
    let n_lines = lines.len();
    for (i, line) in lines.iter().enumerate().skip(1) {
        let attrs = next_attrs(&block_after_delete.attrs);
        let n = text::grapheme_len(line);
        let mut nb = session.doc_for_ops().new_block(attrs, line);
        let mut ms: Vec<Mark> = marks.iter().map(|k| Mark::new(k.clone(), 0..n)).collect();
        if i == n_lines - 1 && !tail_text.is_empty() {
            nb = Block::new(nb.id.clone(), nb.attrs.clone(), &format!("{line}{tail_text}"));
            ms.extend(
                tail_marks
                    .iter()
                    .map(|m| Mark::new(m.kind.clone(), m.range.start + n..m.range.end + n)),
            );
        }
        let nb = nb.with_marks(ms);
        let id = nb.id.clone();
        ops.push(Op::InsertBlock {
            after: Some(prev),
            block: nb,
        });
        prev = id.clone();
        caret = Position::new(id, n);
    }
    commit(
        session,
        sel,
        ops,
        Selection::caret(caret),
        Coalesce::Never,
        now_ms,
    )
}

/// Attributes of the second paragraph after a split (body text after a heading; lists continue).
fn next_attrs(a: &BlockAttrs) -> BlockAttrs {
    let mut n = a.clone();
    if matches!(a.kind, BlockKind::Heading(_)) {
        n.kind = BlockKind::Paragraph;
        n.style = None;
    }
    n.protected = false;
    n
}

/// Enter: splits the paragraph. In an empty list item, leaves the list and makes it body text.
pub fn split(session: &mut Session, sel: &Selection, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let (mut ops, at) = delete_range_ops(doc, sel)?;
    let b = doc
        .block(&at.block)
        .ok_or(ModelError::NoBlock(at.block.clone()))?
        .clone();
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
        ops.push(Op::InsertBlock { after: None, block: nb });
        return commit(session, sel, ops, caret, Coalesce::Never, now_ms);
    }
    // The block after the range is deleted
    let after_delete = if ops.is_empty() {
        b
    } else {
        let mut scratch = doc.clone();
        let mut tx = Transaction::user();
        tx.ops = ops.clone();
        scratch.apply(tx)?;
        scratch
            .block(&at.block)
            .ok_or(ModelError::NoBlock(at.block.clone()))?
            .clone()
    };
    let len = after_delete.len();
    let tail = text::slice(after_delete.text(), at.offset..len)
        .unwrap_or("")
        .to_string();
    let tail_marks = after_delete.marks().slice(at.offset..len);
    if !tail.is_empty() {
        ops.push(Op::DeleteText {
            block: at.block.clone(),
            range: at.offset..len,
            text: tail.clone(),
            marks: tail_marks.clone(),
        });
    }
    let attrs = next_attrs(&after_delete.attrs);
    let nb = session
        .doc_for_ops()
        .new_block(attrs, &tail)
        .with_marks(tail_marks);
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

/// BackSpace.
pub fn backspace(session: &mut Session, sel: &Selection, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    if !sel.is_caret() {
        let (ops, at) = delete_range_ops(doc, sel)?;
        return commit(session, sel, ops, Selection::caret(at), Coalesce::Never, now_ms);
    }
    let p = clamp(doc, &sel.focus);
    if let Some(o) = p.offset.checked_sub(1) {
        let op = doc.delete_text_op(&p.block, o..p.offset)?;
        return commit(
            session,
            sel,
            vec![op],
            Selection::caret(Position::new(p.block.clone(), o)),
            Coalesce::Backspace,
            now_ms,
        );
    }
    // At the start of a block: a list item goes back to body text; otherwise join with the preceding block
    let i = doc.index_of(&p.block).ok_or(ModelError::NoBlock(p.block.clone()))?;
    let b = doc.blocks()[i].clone();
    if matches!(b.kind(), BlockKind::ListItem { .. }) {
        let mut a = b.attrs.clone();
        a.kind = BlockKind::Paragraph;
        let op = doc.set_attrs_op(&b.id, a)?;
        return commit(session, sel, vec![op], sel.clone(), Coalesce::Never, now_ms);
    }
    if i == 0 {
        return Ok(sel.clone());
    }
    let prev = doc.blocks()[i - 1].clone();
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
            marks: next.marks().iter().cloned().collect(),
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
    let doc = session.doc();
    if !sel.is_caret() {
        let (ops, at) = delete_range_ops(doc, sel)?;
        return commit(session, sel, ops, Selection::caret(at), Coalesce::Never, now_ms);
    }
    let p = clamp(doc, &sel.focus);
    let i = doc.index_of(&p.block).ok_or(ModelError::NoBlock(p.block.clone()))?;
    let b = doc.blocks()[i].clone();
    if p.offset < b.len() {
        let op = doc.delete_text_op(&p.block, p.offset..p.offset + 1)?;
        return commit(session, sel, vec![op], Selection::caret(p), Coalesce::Never, now_ms);
    }
    let Some(next) = doc.blocks().get(i + 1).cloned() else {
        return Ok(sel.clone());
    };
    if !joinable(&b, &next) {
        if b.kind().cell().is_some() || !b.is_empty() {
            return Ok(sel.clone());
        }
        // An empty paragraph right before a table can be deleted
        let ops = vec![doc.delete_block_op(&b.id)?];
        return commit(session, sel, ops, Selection::caret(Position::new(next.id.clone(), 0)), Coalesce::Never, now_ms);
    }
    let ops = merge_ops(doc, &b, &next)?;
    commit(session, sel, ops, Selection::caret(p), Coalesce::Never, now_ms)
}

/// IDs of the blocks in the selection (from start to end).
pub fn selected_blocks(doc: &Document, sel: &Selection) -> Vec<BlockId> {
    let (s, e) = ordered(doc, sel);
    let (Some(i0), Some(i1)) = (doc.index_of(&s.block), doc.index_of(&e.block)) else {
        return Vec::new();
    };
    doc.blocks()[i0..=i1].iter().map(|b| b.id.clone()).collect()
}

/// Whether mark `kind` is on every character of the selection (on the preceding character if there is only a
/// caret).
pub fn has_mark(doc: &Document, sel: &Selection, kind: &MarkKind) -> bool {
    if sel.is_caret() {
        return marks_at(doc, &sel.focus).contains(kind);
    }
    let (s, e) = ordered(doc, sel);
    let mut any = false;
    for id in selected_blocks(doc, sel) {
        let b = doc.block(&id).expect("選択範囲のブロック");
        let from = if id == s.block { s.offset } else { 0 };
        let to = if id == e.block { e.offset } else { b.len() };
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

/// Changes the kind of the blocks in the selection (table cells do not change).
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
        if b.kind() != kind && b.kind().cell().is_none() {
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
    let all = selected_blocks(doc, sel).iter().filter(|id| doc.block(id).is_some_and(|b| b.kind().cell().is_none())).all(|id| {
        matches!(doc.block(id).map(|b| b.kind()), Some(BlockKind::ListItem { ordered, .. }) if ordered == ordered_list)
    });
    let doc = session.doc();
    let mut ops = Vec::new();
    for id in selected_blocks(doc, sel) {
        let b = doc.block(&id).expect("選択範囲のブロック");
        if b.kind().cell().is_some() {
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
        ops.push(doc.delete_text_op(id, pre..old_g.len() - suf)?);
    }
    let ins: String = new_g[pre..new_g.len() - suf].concat();
    let coalesce = if ops.is_empty() {
        Coalesce::Typing
    } else {
        Coalesce::Never
    };
    if !ins.is_empty() {
        ops.push(doc.insert_text_op(id, pre, &ins, marks));
    }
    let after = sel_after(&new_text);
    commit(session, sel_before, ops, after, coalesce, now_ms).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_model::IdGen;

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
