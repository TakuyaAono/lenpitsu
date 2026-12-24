//! Page breaks (the paragraph attribute [`BlockAttrs::break_before`](crate::BlockAttrs)).
//!
//! For a table, the attribute of the first paragraph of the first cell is read as that of the whole table. On
//! the first paragraph of the document it has no effect (it can remain there after all the paragraphs before
//! it are deleted).

use std::ops::Range;

use crate::{BlockAttrs, BlockId, Document, ModelError, Op, Origin, Transaction, table_range};

impl Document {
    /// Whether the page breaks before paragraph `i` (for a table, its first paragraph).
    pub fn page_break_at(&self, i: usize) -> bool {
        i > 0 && self.blocks().get(i).is_some_and(|b| b.attrs.break_before) && self.page_break_owner(i) == i
    }

    /// Number of the paragraph that holds the page break before paragraph `i` (inside a table, the first
    /// paragraph of the table).
    pub fn page_break_owner(&self, i: usize) -> usize {
        table_range(self.blocks(), i).map_or(i, |r| r.start)
    }

    /// Op that sets or clears the page break before a paragraph (`None` if it is already so).
    pub fn set_page_break_op(&self, id: &BlockId, on: bool) -> Result<Option<Op>, ModelError> {
        let b = self.block(id).ok_or_else(|| ModelError::NoBlock(id.clone()))?;
        if b.attrs.break_before == on {
            return Ok(None);
        }
        self.set_attrs_op(id, BlockAttrs { break_before: on, ..b.attrs.clone() }).map(Some)
    }

    /// If `ops` make a paragraph with a page break go away (or stop being the first cell of a table), adds
    /// Ops that give the page break to the paragraph that comes to its place.
    pub fn keep_page_breaks(&self, ops: &mut Vec<Op>) -> Result<(), ModelError> {
        self.keep_page_breaks_in(0..self.blocks().len(), ops)
    }

    /// [`Document::keep_page_breaks`] for the page breaks of the paragraphs in `range` only.
    pub fn keep_page_breaks_in(&self, range: Range<usize>, ops: &mut Vec<Op>) -> Result<(), ModelError> {
        let breaks: Vec<usize> = range.filter(|i| self.page_break_at(*i)).collect();
        if breaks.is_empty() || ops.is_empty() {
            return Ok(());
        }
        let mut now = self.clone();
        now.apply(Transaction { ops: ops.clone(), ..Transaction::new(Origin::System) })?;
        for i in breaks {
            let at = now.index_of(&self.blocks()[i].id);
            let to = match at {
                Some(k) => now.page_break_owner(k),
                // After the nearest remaining paragraph before it
                None => self.blocks()[..i].iter().rev().find_map(|b| now.index_of(&b.id)).map_or(0, |k| k + 1),
            };
            if at == Some(to) {
                continue;
            }
            let ids = [(at, false), (Some(to), true)].map(|(k, on)| Some((now.blocks().get(k?)?.id.clone(), on)));
            for (id, on) in ids.into_iter().flatten().filter(|(_, on)| !on || to > 0) {
                if let Some(op) = now.set_page_break_op(&id, on)? {
                    now.apply_op(&op)?;
                    ops.push(op);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlockKind, IdGen, table_blocks};

    /// `|` is a table of 1 row and 2 columns, and `^` at the start is a page break.
    fn doc(s: &str) -> Document {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let mut blocks = Vec::new();
        for (n, t) in s.split('/').enumerate() {
            let (on, t) = t.strip_prefix('^').map_or((false, t), |t| (true, t));
            let mut new = match t {
                "|" => table_blocks(&mut m, n as u32 + 1, &[vec!["左".into(), "右".into()]], 2, false),
                _ => vec![m.new_block(BlockAttrs::new(BlockKind::Paragraph), t)],
            };
            new[0].attrs.break_before = on;
            blocks.extend(new);
        }
        Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
    }

    fn breaks(d: &Document) -> Vec<usize> {
        (0..d.blocks().len()).filter(|i| d.page_break_at(*i)).collect()
    }

    #[test]
    fn first_block_and_inner_cells_have_no_break() {
        let mut d = doc("^一/^二/^|/三");
        assert_eq!(breaks(&d), [1, 2]);
        let id = d.blocks()[3].id.clone();
        let op = d.set_page_break_op(&id, true).unwrap().unwrap();
        d.apply_op(&op).unwrap();
        assert_eq!(breaks(&d), [1, 2], "2 つ目のセルのものは読まない");
        assert_eq!((d.page_break_owner(3), d.page_break_owner(4)), (2, 4));
        assert!(d.set_page_break_op(&id, true).unwrap().is_none());
    }

    #[test]
    fn a_break_moves_to_what_takes_the_place() {
        let gone = |s: &str, which: &[usize]| {
            let d = doc(s);
            let mut now = d.clone();
            let mut ops = Vec::new();
            for i in which {
                let op = now.delete_block_op(&d.blocks()[*i].id).unwrap();
                now.apply_op(&op).unwrap();
                ops.push(op);
            }
            d.keep_page_breaks(&mut ops).unwrap();
            now = d.clone();
            now.apply(Transaction { ops, ..Transaction::new(Origin::System) }).unwrap();
            now.check_invariants().unwrap();
            breaks(&now)
        };
        assert_eq!(gone("一/^二/三", &[1]), [1]);
        assert_eq!(gone("一/^二/^三", &[1]), [1]);
        assert_eq!(gone("一/^二/三", &[2]), [1]);
        assert_eq!(gone("一/^二/三/四", &[1, 2]), [1]);
        assert_eq!(gone("一/二/^三", &[2]), [] as [usize; 0]);
        assert_eq!(gone("一/^二", &[0]), [] as [usize; 0], "文書の最初に来たら効かない");
        assert_eq!(gone("一/^|/二", &[1]), [1], "最初のセルが消えたら、次のセルへ");
        assert_eq!(gone("一/^|/二", &[1, 2]), [1]);
    }
}
