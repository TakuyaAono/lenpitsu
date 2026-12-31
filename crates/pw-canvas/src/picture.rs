//! Editing picture paragraphs (inserting, changing the width and description, replacing, deleting).
//! Independent of the UI.
//!
//! Every operation is one transaction (undone in one step). The cursor being in a picture paragraph counts as
//! the picture being selected.

use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Coalesce, Document, ModelError, Op, Picture, Position, Selection, Session, table_range};

use crate::edit::{clamp_sel, commit, drop_stale_break, ordered};

/// Where to insert a picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// After the paragraph at the end of the selection. If that paragraph is empty, replaces it.
    Caret,
    /// After this paragraph (`None` is the start of the document).
    After(Option<BlockId>),
}

/// The selected picture.
pub fn picture_at<'a>(doc: &'a Document, sel: &Selection) -> Option<&'a Block> {
    sel.is_caret().then(|| doc.block(&sel.focus.block)).flatten().filter(|b| b.picture().is_some())
}

/// Inserts pictures in a row and selects the last one. In a table, inserts them after the table.
pub fn insert(session: &mut Session, sel: &Selection, place: &Place, pictures: Vec<Picture>, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let mut ops = Vec::new();
    let mut prev = match place {
        Place::After(None) => {
            ops.extend(drop_stale_break(doc)?);
            None
        }
        Place::After(id) => id.clone(),
        Place::Caret => {
            let (_, end) = ordered(doc, sel);
            let i = doc.index_of(&end.block).ok_or(ModelError::NoBlock(end.block.clone()))?;
            let last = table_range(doc.blocks(), i).map_or(i, |r| r.end - 1);
            let here = &doc.blocks()[last];
            if sel.is_caret() && here.is_blank() && here.kind() == BlockKind::Paragraph {
                ops.push(doc.delete_block_op(&here.id)?);
                last.checked_sub(1).map(|j| doc.blocks()[j].id.clone())
            } else {
                Some(here.id.clone())
            }
        }
    };
    if pictures.is_empty() {
        return Ok(sel.clone());
    }
    for p in pictures {
        let b = session.doc_for_ops().new_block(BlockAttrs::picture(p), "");
        let id = b.id.clone();
        ops.push(Op::InsertBlock { after: prev, block: b });
        prev = Some(id);
    }
    // The page break of the empty paragraph that is replaced goes before the first picture
    session.doc().keep_page_breaks(&mut ops)?;
    let after = Selection::caret(Position::new(prev.expect("1 枚は入れた"), 0));
    commit(session, sel, ops, after, Coalesce::Never, now_ms)
}

/// Changes the contents of a picture (width, description, data).
pub fn set(session: &mut Session, sel: &Selection, id: &BlockId, p: Picture, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let b = doc.block(id).ok_or(ModelError::NoBlock(id.clone()))?;
    if b.picture() == Some(&p) {
        return Ok(sel.clone());
    }
    let op = doc.set_attrs_op(id, BlockAttrs { picture: Some(p), ..b.attrs.clone() })?;
    commit(session, sel, vec![op], sel.clone(), Coalesce::Never, now_ms)
}

/// Deletes a picture. The cursor goes to the end of the preceding paragraph (or else to the start of the
/// next). If there is no other paragraph, leaves an empty one.
pub fn delete(session: &mut Session, sel: &Selection, id: &BlockId, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let i = doc.index_of(id).ok_or(ModelError::NoBlock(id.clone()))?;
    let prev = i.checked_sub(1).map(|j| &doc.blocks()[j]);
    let next = doc.blocks().get(i + 1);
    let (op, at) = match (prev, next) {
        (Some(p), _) => (doc.delete_block_op(id)?, Position::new(p.id.clone(), p.len())),
        (None, Some(n)) => (doc.delete_block_op(id)?, Position::new(n.id.clone(), 0)),
        (None, None) => (emptied(doc, id)?, Position::new(id.clone(), 0)),
    };
    let mut ops = vec![op];
    doc.keep_page_breaks(&mut ops)?;
    let sel = commit(session, sel, ops, Selection::caret(at), Coalesce::Never, now_ms)?;
    Ok(clamp_sel(session.doc(), &sel))
}

/// An Op that turns a picture paragraph into an empty paragraph.
pub(crate) fn emptied(doc: &Document, id: &BlockId) -> Result<Op, ModelError> {
    let break_before = doc.block(id).is_some_and(|b| b.attrs.break_before);
    doc.set_attrs_op(id, BlockAttrs { break_before, ..BlockAttrs::new(BlockKind::Paragraph) })
}

/// Where typed text goes while a picture is selected: the start of the paragraph right below. If there is
/// none, also returns an Op that adds it.
pub(crate) fn below(session: &mut Session, id: &BlockId) -> Result<(Vec<Op>, Position, Option<Block>), ModelError> {
    let doc = session.doc();
    let i = doc.index_of(id).ok_or(ModelError::NoBlock(id.clone()))?;
    if let Some(n) = doc.blocks().get(i + 1).filter(|n| n.kind() == BlockKind::Paragraph) {
        return Ok((Vec::new(), Position::new(n.id.clone(), 0), None));
    }
    let nb = session.doc_for_ops().new_block(BlockAttrs::new(BlockKind::Paragraph), "");
    let at = Position::new(nb.id.clone(), 0);
    Ok((vec![Op::InsertBlock { after: Some(id.clone()), block: nb.clone() }], at, Some(nb)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit;
    use pw_model::{IdGen, ImageData};

    fn image(name: &str) -> Picture {
        Picture::new(ImageData::new(name, "image/png", vec![1, 2], Some((40, 20))), 600)
    }

    /// Characters are paragraphs, `#` is a picture.
    fn session(s: &str) -> Session {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let blocks = s
            .split('/')
            .map(|t| if t == "#" { m.new_block(BlockAttrs::picture(image("a.png")), "") } else { m.new_block(BlockAttrs::new(BlockKind::Paragraph), t) })
            .collect();
        Session::new(Document::from_blocks(blocks, IdGen::fixed(2)).unwrap())
    }

    fn show(s: &Session) -> String {
        s.doc().check_invariants().unwrap();
        s.doc().blocks().iter().map(|b| if b.picture().is_some() { "#" } else { b.text() }).collect::<Vec<_>>().join("/")
    }

    fn at(s: &Session, i: usize, o: usize) -> Position {
        Position::new(s.doc().blocks()[i].id.clone(), o)
    }

    fn caret(s: &Session, i: usize, o: usize) -> Selection {
        Selection::caret(at(s, i, o))
    }

    /// Place of the cursor (paragraph number and character).
    fn place(s: &Session, sel: &Selection) -> (usize, usize) {
        assert!(sel.is_caret());
        (s.doc().index_of(&sel.focus.block).unwrap(), sel.focus.offset)
    }

    #[test]
    fn insert_and_undo_once() {
        let mut s = session("前/後");
        let c = caret(&s, 0, 1);
        let a = insert(&mut s, &c, &Place::Caret, vec![image("1.png"), image("2.png")], 0).unwrap();
        assert_eq!((show(&s).as_str(), place(&s, &a)), ("前/#/#/後", (2, 0)));
        assert_eq!(picture_at(s.doc(), &a).unwrap().picture().unwrap().image.name(), "2.png");
        s.undo().unwrap();
        assert_eq!(show(&s), "前/後");
        // Replaces an empty paragraph
        let mut s = session("前/");
        let c = caret(&s, 1, 0);
        insert(&mut s, &c, &Place::Caret, vec![image("1.png")], 0).unwrap();
        assert_eq!(show(&s), "前/#");
        let c = caret(&s, 0, 0);
        insert(&mut s, &c, &Place::After(None), vec![image("1.png")], 0).unwrap();
        assert_eq!(show(&s), "#/前/#");
    }

    #[test]
    fn typing_on_a_picture_goes_below() {
        for (from, to, end) in [("#/後", "#/字後", (1, 1)), ("#", "#/字", (1, 1)), ("#/#", "#/字/#", (1, 1))] {
            let mut s = session(from);
            let c = caret(&s, 0, 0);
            let a = edit::insert_text(&mut s, &c, "字", &[], 0).unwrap();
            assert_eq!((show(&s).as_str(), place(&s, &a)), (to, end), "{from}");
            s.undo().unwrap();
            assert_eq!(show(&s), from);
        }
        let mut s = session("#/後");
        let c = caret(&s, 0, 0);
        let a = edit::split(&mut s, &c, 0).unwrap();
        assert_eq!((show(&s).as_str(), place(&s, &a)), ("#//後", (1, 0)));
        assert_eq!(s.doc().blocks()[1].kind(), BlockKind::Paragraph);
    }

    #[test]
    fn deleting_around_pictures() {
        // A selected picture is deleted by either key
        for (from, i, to, end) in [("前/#/後", 1, "前/後", (0, 1)), ("#/後", 0, "後", (0, 0)), ("#", 0, "", (0, 0))] {
            for back in [true, false] {
                let mut s = session(from);
                let c = caret(&s, i, 0);
                let a = if back { edit::backspace(&mut s, &c, 0) } else { edit::delete_forward(&mut s, &c, 0) }.unwrap();
                assert_eq!((show(&s).as_str(), place(&s, &a)), (to, end), "{from}");
            }
        }
        // From the neighboring paragraphs, it is only selected, not deleted
        let mut s = session("前/#/後");
        let c = caret(&s, 2, 0);
        let a = edit::backspace(&mut s, &c, 0).unwrap();
        assert_eq!((show(&s).as_str(), place(&s, &a)), ("前/#/後", (1, 0)));
        let c = caret(&s, 0, 1);
        let a = edit::delete_forward(&mut s, &c, 0).unwrap();
        assert_eq!((show(&s).as_str(), place(&s, &a)), ("前/#/後", (1, 0)));
    }

    #[test]
    fn ranges_over_pictures() {
        // (document, start, end, after deletion, cursor)
        let cases = [
            ("前半/#/後半", (0, 1), (2, 1), "前半", (0, 1)),
            ("前半/#", (0, 1), (1, 0), "前", (0, 1)),
            ("#/後半", (0, 0), (1, 1), "半", (0, 0)),
            ("前/#/#/後", (1, 0), (2, 0), "前//後", (1, 0)),
            ("#/中/#", (0, 0), (2, 0), "", (0, 0)),
        ];
        for (from, a, z, to, end) in cases {
            let mut s = session(from);
            let sel = Selection { anchor: at(&s, a.0, a.1), focus: at(&s, z.0, z.1) };
            let r = edit::backspace(&mut s, &sel, 0).unwrap();
            assert_eq!((show(&s).as_str(), place(&s, &r)), (to, end), "{from}");
            s.undo().unwrap();
            assert_eq!(show(&s), from);
            // Typing over it also deletes first and then inserts
            edit::insert_text(&mut s, &sel, "字", &[], 0).unwrap();
            assert!(show(&s).contains('字') && !show(&s).contains('#'), "{from}");
            s.undo().unwrap();
            edit::split(&mut s, &sel, 0).unwrap();
            assert!(!show(&s).contains('#'), "{from}");
        }
    }

    #[test]
    fn copy_and_paste_keep_pictures() {
        let mut s = session("前/#/後");
        let sel = caret(&s, 1, 0);
        let one = edit::copy_blocks(s.doc(), &sel);
        let c = caret(&s, 2, 1);
        let a = edit::insert_blocks(&mut s, &c, &one, 0).unwrap();
        assert_eq!((show(&s).as_str(), place(&s, &a)), ("前/#/後/#", (3, 0)));
        // In the middle of a paragraph, split it and insert between
        let mut s = session("前/#/中央");
        let sel = Selection { anchor: at(&s, 0, 0), focus: at(&s, 1, 0) };
        let two = edit::copy_blocks(s.doc(), &sel);
        let c = caret(&s, 2, 1);
        edit::insert_blocks(&mut s, &c, &two, 0).unwrap();
        assert_eq!(show(&s), "前/#/中前/#/央");
        // Replaces an empty paragraph
        let mut s = session("前/");
        let c = caret(&s, 1, 0);
        edit::insert_blocks(&mut s, &c, &one, 0).unwrap();
        assert_eq!(show(&s), "前/#");
    }

    #[test]
    fn styles_do_not_touch_pictures() {
        let mut s = session("前/#");
        let all = Selection { anchor: at(&s, 0, 0), focus: at(&s, 1, 0) };
        edit::set_kind(&mut s, &all, BlockKind::Heading(1), 0).unwrap();
        edit::toggle_list(&mut s, &all, false, 0).unwrap();
        edit::toggle_list(&mut s, &all, false, 0).unwrap();
        assert_eq!(show(&s), "前/#");
        assert_eq!(s.doc().blocks()[0].kind(), BlockKind::Paragraph);
    }
}
