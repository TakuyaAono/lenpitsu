//! Editing the paragraph of the table of contents (inserting, changing its settings). Does not depend on the
//! screen. Deleting is the same as for a picture, [`crate::picture::delete`].

use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Coalesce, Document, Mode, ModelError, Op, Position, Selection, Session, Toc, table_range};

use crate::edit::{commit, drop_stale_break, ordered, whole_at};

/// The selected table of contents.
pub fn toc_at(doc: &Document, sel: &Selection) -> Option<(BlockId, Toc)> {
    let b = whole_at(doc, sel)?;
    Some((b.id.clone(), b.kind().toc()?))
}

/// A text-only copy (the texts of the headings as an indented list).
pub fn plain(doc: &Document, t: Toc) -> String {
    let lines = doc.toc_lines(t.depth);
    let title = (t.title && !lines.is_empty()).then(|| doc.toc_title().to_string());
    let rows = lines.iter().map(|l| format!("{}- {}", "  ".repeat(usize::from(l.level) - 1), l.text));
    title.into_iter().chain(rows).collect::<Vec<_>>().join("\n")
}

/// Inserts a table of contents and selects it. If there is one already, only selects it (returns true). Does
/// nothing on manuscript paper.
pub fn insert(session: &mut Session, sel: &Selection, now_ms: u64) -> Result<(Selection, bool), ModelError> {
    let doc = session.doc();
    if doc.mode == Mode::Genko {
        return Ok((sel.clone(), false));
    }
    let on = |id: &BlockId| Selection::caret(Position::new(id.clone(), 0));
    if let Some((i, _)) = doc.toc() {
        return Ok((on(&doc.blocks()[i].id), true));
    }
    let at = ordered(doc, sel).0;
    let i = doc.index_of(&at.block).ok_or(ModelError::NoBlock(at.block.clone()))?;
    let here = &doc.blocks()[i];
    let table = table_range(doc.blocks(), i);
    let replace = table.is_none() && here.is_blank() && here.kind() == BlockKind::Paragraph;
    let before = replace || table.is_some() || here.is_whole() || at.offset == 0;
    // The number where the table of contents goes
    let to = if before { table.map_or(i, |r| r.start) } else { i + 1 };
    let mut ops = Vec::new();
    let mut attrs = BlockAttrs::new(BlockKind::Toc(Toc::default()));
    if before {
        // A page break before it now belongs to the table of contents
        attrs.break_before = doc.page_break_at(to);
        if to == 0 {
            ops.extend(drop_stale_break(doc)?);
        } else {
            ops.extend(doc.set_page_break_op(&doc.blocks()[to].id, false)?);
        }
    }
    let last = to + usize::from(replace) >= doc.blocks().len();
    let prev = to.checked_sub(1).map(|j| doc.blocks()[j].id.clone());
    let toc = session.doc_for_ops().new_block(attrs, "");
    let id = toc.id.clone();
    ops.push(Op::InsertBlock { after: prev, block: toc });
    if replace {
        let mut scratch = session.doc().clone();
        scratch.apply(pw_model::Transaction { ops: ops.clone(), ..pw_model::Transaction::user() })?;
        ops.push(scratch.delete_block_op(&at.block)?);
    }
    if last {
        let p = session.doc_for_ops().new_block(BlockAttrs::new(BlockKind::Paragraph), "");
        ops.push(Op::InsertBlock { after: Some(id.clone()), block: p });
    }
    Ok((commit(session, sel, ops, on(&id), Coalesce::Never, now_ms)?, false))
}

/// Changes the settings of the table of contents.
pub fn set(session: &mut Session, sel: &Selection, id: &BlockId, t: Toc, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let b: &Block = doc.block(id).ok_or(ModelError::NoBlock(id.clone()))?;
    if b.kind().toc().is_none_or(|now| now == t) {
        return Ok(sel.clone());
    }
    let op = doc.set_attrs_op(id, BlockAttrs { kind: BlockKind::Toc(t), ..b.attrs.clone() })?;
    commit(session, sel, vec![op], sel.clone(), Coalesce::Never, now_ms)
}
