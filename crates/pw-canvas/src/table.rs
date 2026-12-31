//! Editing tables (inserting, adding and deleting rows and columns, moving between cells), and reading pasted
//! text as a table.
//!
//! Every operation is one transaction (undone in one step).

use pw_model::{
    Block, BlockAttrs, BlockKind, Cell, Coalesce, Document, Grid, ModelError, Op, Position, Selection,
    Session, table_blocks, table_range,
};

use crate::edit::{clamp_sel, commit};

/// Upper limit on the table size (when inserting from the UI).
pub const MAX_COLS: usize = 20;
pub const MAX_ROWS: usize = 100;
/// Upper limit on the rows of a pasted table.
pub const MAX_PASTE_ROWS: usize = 1000;

/// Row and column operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableOp {
    RowAbove,
    RowBelow,
    ColLeft,
    ColRight,
    DeleteRow,
    DeleteCol,
    DeleteTable,
    /// Turns the heading of the first row on or off.
    ToggleHeader,
}

/// The cell with the cursor. `None` if not in a table.
pub fn cell_at(doc: &Document, sel: &Selection) -> Option<Cell> {
    doc.block(&sel.focus.block)?.kind().cell()
}

/// Whether the first row of the table with the cursor is a heading. `None` if not in a table.
pub fn header_at(doc: &Document, sel: &Selection) -> Option<bool> {
    let r = table_range(doc.blocks(), doc.index_of(&sel.focus.block)?)?;
    Some(Grid::of(&doc.blocks()[r]).has_header())
}

/// Inserts a table after the selection (the selected text is not deleted). `rows` is the text of the cells
/// per row; line breaks become paragraphs in the cell. In an empty paragraph it is inserted there, and there
/// is always a paragraph after the table to continue writing in. The cursor goes to the first cell.
pub fn insert_table(
    session: &mut Session,
    sel: &Selection,
    rows: &[Vec<String>],
    header: bool,
    now_ms: u64,
) -> Result<Selection, ModelError> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 || cols > MAX_COLS || rows.len() > MAX_PASTE_ROWS {
        return Err(ModelError::Invalid("表の大きさ".into()));
    }
    let doc = session.doc();
    let (_, end) = crate::edit::ordered(doc, sel);
    let i = doc.index_of(&end.block).ok_or(ModelError::NoBlock(end.block.clone()))?;
    // Inside a table, after that table
    let last = table_range(doc.blocks(), i).map_or(i, |r| r.end - 1);
    let here = &doc.blocks()[last];
    let mut ops = Vec::new();
    let replace = sel.is_caret() && here.is_empty() && here.kind() == BlockKind::Paragraph;
    let mut prev = Some(here.id.clone());
    if replace {
        prev = last.checked_sub(1).map(|j| doc.blocks()[j].id.clone());
    }
    let next_kind = doc.blocks().get(last + 1).map(Block::kind);
    // Keep the empty paragraph after the table as a place to continue writing
    let need_para = !replace && next_kind.is_none_or(|k| k.cell().is_some());
    let table = doc.next_table();
    let mut first = None;
    if replace {
        // The page break of the empty paragraph that is replaced goes before the table
        ops.extend(doc.set_page_break_op(&here.id, false)?);
    }
    let break_before = replace && doc.page_break_at(last);
    for mut b in table_blocks(session.doc_for_ops(), table, rows, cols, header) {
        b.attrs.break_before = break_before && first.is_none();
        first.get_or_insert_with(|| b.id.clone());
        let id = b.id.clone();
        ops.push(Op::InsertBlock { after: prev, block: b });
        prev = Some(id);
    }
    if need_para {
        let p = session.doc_for_ops().new_block(BlockAttrs::new(BlockKind::Paragraph), "");
        ops.push(Op::InsertBlock { after: prev, block: p });
    }
    let after = Selection::caret(Position::new(first.expect("セルは 1 つ以上"), 0));
    commit(session, sel, ops, after, Coalesce::Never, now_ms)
}

/// Performs a row or column operation. Does nothing if not in a table.
pub fn apply(session: &mut Session, sel: &Selection, op: TableOp, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let Some(here) = cell_at(doc, sel) else { return Ok(sel.clone()) };
    let i = doc.index_of(&sel.focus.block).expect("カーソルのブロック");
    let range = table_range(doc.blocks(), i).expect("表の中");
    let grid = Grid::of(&doc.blocks()[range.clone()]);
    match op {
        TableOp::RowAbove => insert_line(session, sel, &range, &grid, true, here.row, now_ms),
        TableOp::RowBelow => insert_line(session, sel, &range, &grid, true, here.row + here.rows, now_ms),
        TableOp::ColLeft => insert_line(session, sel, &range, &grid, false, here.col, now_ms),
        TableOp::ColRight => insert_line(session, sel, &range, &grid, false, here.col + here.cols, now_ms),
        TableOp::DeleteRow if grid.rows > 1 => delete_line(session, sel, &range, true, here.row, now_ms),
        TableOp::DeleteCol if grid.cols > 1 => delete_line(session, sel, &range, false, here.col, now_ms),
        TableOp::DeleteRow | TableOp::DeleteCol | TableOp::DeleteTable => {
            let before = range.start.checked_sub(1).map(|j| doc.blocks()[j].id.clone());
            let mut ops: Vec<Op> = doc.blocks()[range.clone()]
                .iter()
                .map(|b| Op::DeleteBlock { after: before.clone(), block: b.clone() })
                .collect();
            doc.keep_page_breaks(&mut ops)?;
            let next = doc.blocks().get(range.end).filter(|b| b.kind().cell().is_none());
            let at = match (next, range.start.checked_sub(1).map(|j| &doc.blocks()[j])) {
                (Some(n), _) => Position::new(n.id.clone(), 0),
                (None, Some(p)) => Position::new(p.id.clone(), p.len()),
                (None, None) => {
                    let p = session.doc_for_ops().new_block(BlockAttrs::new(BlockKind::Paragraph), "");
                    let at = Position::new(p.id.clone(), 0);
                    ops.push(Op::InsertBlock { after: None, block: p });
                    at
                }
            };
            let sel = commit(session, sel, ops, Selection::caret(at), Coalesce::Never, now_ms)?;
            // If the next one is a table of contents that manuscript paper does not show, goes past it
            Ok(clamp_sel(session.doc(), &sel))
        }
        TableOp::ToggleHeader => {
            let on = !grid.has_header();
            let ops = change_cells(doc, &range, |c| Some(if c.row == 0 { Cell { header: on, ..c } } else { c }))?;
            commit(session, sel, ops, sel.clone(), Coalesce::Never, now_ms)
        }
    }
}

/// Ops that change the cell positions of a table with `f` (`None` deletes the block).
fn change_cells(
    doc: &Document,
    range: &std::ops::Range<usize>,
    f: impl Fn(Cell) -> Option<Cell>,
) -> Result<Vec<Op>, ModelError> {
    let mut ops = Vec::new();
    let mut prev = range.start.checked_sub(1).map(|j| doc.blocks()[j].id.clone());
    for b in &doc.blocks()[range.clone()] {
        let c = b.kind().cell().expect("表のブロック");
        match f(c) {
            None => {
                ops.push(Op::DeleteBlock { after: prev.clone(), block: b.clone() });
                continue;
            }
            Some(n) if n != c => ops.push(Op::SetAttrs {
                block: b.id.clone(),
                before: b.attrs.clone(),
                after: BlockAttrs { kind: BlockKind::Cell(n), ..b.attrs.clone() },
            }),
            Some(_) => {}
        }
        prev = Some(b.id.clone());
    }
    Ok(ops)
}

/// Adds an empty row (`row`) or column before number `at`. In the middle of a merged cell, that cell is
/// widened.
fn insert_line(
    session: &mut Session,
    sel: &Selection,
    range: &std::ops::Range<usize>,
    grid: &Grid,
    row: bool,
    at: u16,
    now_ms: u64,
) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let here = cell_at(doc, sel).expect("表の中");
    let shift = |c: Cell| {
        let (start, len) = if row { (c.row, c.rows) } else { (c.col, c.cols) };
        let mut n = c;
        if start >= at {
            *(if row { &mut n.row } else { &mut n.col }) += 1;
        } else if start + len > at {
            *(if row { &mut n.rows } else { &mut n.cols }) += 1;
        }
        n
    };
    let mut ops = change_cells(doc, range, |c| Some(shift(c)))?;
    // The squares of the new row or column not taken by widened cells. Headings are taken over from the same
    // row when adding a column, but not when adding a row
    let inside = |c: Cell| {
        let (start, len) = if row { (c.row, c.rows) } else { (c.col, c.cols) };
        start < at && start + len > at
    };
    let free: Vec<Cell> = (0..if row { grid.cols } else { grid.rows })
        .filter(|&i| {
            let probe = |c: Cell| if row { c.covers(at, i) } else { c.covers(i, at) };
            !grid.cells.iter().any(|g| inside(g.cell) && probe(g.cell))
        })
        .map(|i| {
            if row {
                Cell::new(here.table, at, i, false)
            } else {
                let header = grid.at(i, at.saturating_sub(1)).is_some_and(|g| g.cell.header);
                Cell::new(here.table, i, at, header)
            }
        })
        .collect();
    // Insert keeping the order (row, then column)
    let mut order: Vec<((u16, u16), pw_model::BlockId)> = doc.blocks()[range.clone()]
        .iter()
        .map(|b| {
            let c = shift(b.kind().cell().expect("表のブロック"));
            ((c.row, c.col), b.id.clone())
        })
        .collect();
    let before = range.start.checked_sub(1).map(|j| doc.blocks()[j].id.clone());
    let mut first = None;
    for c in free {
        let b = session.doc_for_ops().new_block(BlockAttrs::new(BlockKind::Cell(c)), "");
        let i = order.iter().rposition(|(k, _)| *k < (c.row, c.col)).map_or(0, |i| i + 1);
        let after = i.checked_sub(1).map(|j| order[j].1.clone()).or_else(|| before.clone());
        order.insert(i, ((c.row, c.col), b.id.clone()));
        // The cursor goes to the same column or row in the added row or column
        if first.is_none() || (if row { c.col <= here.col } else { c.row <= here.row }) {
            first = Some(b.id.clone());
        }
        ops.push(Op::InsertBlock { after, block: b });
    }
    session.doc().keep_page_breaks(&mut ops)?;
    let after = first.map_or_else(|| sel.clone(), |id| Selection::caret(Position::new(id, 0)));
    commit(session, sel, ops, after, Coalesce::Never, now_ms)
}

/// Ops that put the blocks of the table starting at `start` back in the order row, then column, after `ops`
/// are applied. Needed because deleting a row with a cell that spans rows leaves that cell before the cells
/// to its left in the next row.
fn sort_cells(doc: &Document, start: usize, ops: &[Op]) -> Result<Vec<Op>, ModelError> {
    let mut now = doc.clone();
    now.apply(pw_model::Transaction { ops: ops.to_vec(), ..pw_model::Transaction::user() })?;
    let Some(range) = table_range(now.blocks(), start) else { return Ok(Vec::new()) };
    let mut want: Vec<Block> = now.blocks()[range.clone()].to_vec();
    want.sort_by_key(|b| b.kind().cell().map(|c| (c.row, c.col)));
    let mut out = Vec::new();
    for (i, b) in want.into_iter().enumerate() {
        let at = range.start + i;
        if now.blocks()[at].id == b.id {
            continue;
        }
        let after = at.checked_sub(1).map(|j| now.blocks()[j].id.clone());
        let ops = vec![now.delete_block_op(&b.id)?, Op::InsertBlock { after, block: b }];
        now.apply(pw_model::Transaction { ops: ops.clone(), ..pw_model::Transaction::user() })?;
        out.extend(ops);
    }
    Ok(out)
}

/// Deletes row (`row`) or column number `at`. Merged cells shrink to what remains.
fn delete_line(
    session: &mut Session,
    sel: &Selection,
    range: &std::ops::Range<usize>,
    row: bool,
    at: u16,
    now_ms: u64,
) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let here = cell_at(doc, sel).expect("表の中");
    let shrink = |c: Cell| {
        let (start, len) = if row { (c.row, c.rows) } else { (c.col, c.cols) };
        let mut n = c;
        if start > at {
            *(if row { &mut n.row } else { &mut n.col }) -= 1;
        } else if start + len > at {
            if len == 1 {
                return None;
            }
            *(if row { &mut n.rows } else { &mut n.cols }) -= 1;
        }
        Some(n)
    };
    let mut ops = change_cells(doc, range, shrink)?;
    ops.extend(sort_cells(doc, range.start, &ops)?);
    doc.keep_page_breaks(&mut ops)?;
    // The cursor goes to the cell that moved into the deleted place (or else to the one before it)
    let want = if row { (at, here.col) } else { (here.row, at) };
    let left: Vec<(Cell, &Block)> = doc.blocks()[range.clone()]
        .iter()
        .filter_map(|b| Some((shrink(b.kind().cell()?)?, b)))
        .collect();
    let near = left.iter().find(|(c, _)| c.covers(want.0, want.1)).or_else(|| {
        let back = if row { (want.0.wrapping_sub(1), want.1) } else { (want.0, want.1.wrapping_sub(1)) };
        left.iter().find(|(c, _)| c.covers(back.0, back.1))
    });
    let at = near.or(left.first()).map(|(_, b)| Position::new(b.id.clone(), 0));
    let after = at.map_or_else(|| sel.clone(), Selection::caret);
    commit(session, sel, ops, after, Coalesce::Never, now_ms)
}

/// Moves to the next or previous cell (Tab and Shift+Tab) and selects its contents. Moving on from the last
/// cell adds a row.
pub fn next_cell(session: &mut Session, sel: &Selection, back: bool, now_ms: u64) -> Result<Selection, ModelError> {
    let doc = session.doc();
    let Some(here) = cell_at(doc, sel) else { return Ok(sel.clone()) };
    let i = doc.index_of(&sel.focus.block).expect("カーソルのブロック");
    let range = table_range(doc.blocks(), i).expect("表の中");
    let blocks = &doc.blocks()[range];
    let grid = Grid::of(blocks);
    let at = grid.cells.iter().position(|c| c.cell.same_cell(here)).unwrap_or(0);
    let to = if back { at.checked_sub(1) } else { Some(at + 1) };
    let Some(to) = to else { return Ok(sel.clone()) };
    match grid.cells.get(to) {
        Some(c) => {
            let (a, z) = (&blocks[c.blocks.start], &blocks[c.blocks.end - 1]);
            Ok(Selection { anchor: Position::new(a.id.clone(), 0), focus: Position::new(z.id.clone(), z.len()) })
        }
        None => {
            let s = apply(session, sel, TableOp::RowBelow, now_ms)?;
            // To the first cell of the added row
            let doc = session.doc();
            let i = doc.index_of(&s.focus.block).expect("足したセル");
            let row = cell_at(doc, &s).map(|c| c.row);
            let range = table_range(doc.blocks(), i).expect("表の中");
            let first = doc.blocks()[range].iter().find(|b| b.kind().cell().map(|c| c.row) == row);
            Ok(first.map_or(s, |b| Selection::caret(Position::new(b.id.clone(), 0))))
        }
    }
}

/// Result of reading pasted text as a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pasted {
    Table(Vec<Vec<String>>),
    /// It looks like a table but is too large.
    TooBig,
    /// It looks like a table but cannot be read (uneven column counts, an unclosed quote).
    Broken,
    /// Ordinary text.
    Text,
}

/// Whether pasted text is a table (tab-separated from Excel and the like, or CSV).
pub fn read_pasted(s: &str) -> Pasted {
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    let s = s.trim_end_matches('\n');
    let tabs = s.contains('\t');
    let rows = split_fields(s, if tabs { '\t' } else { ',' });
    if tabs {
        let Some(rows) = rows else { return Pasted::Broken };
        let n = rows[0].len();
        // Tabs only at the start of lines mean indented text or code
        if rows.iter().all(|r| r[0].is_empty()) {
            return Pasted::Text;
        }
        if rows.iter().any(|r| r.len() != n) {
            return Pasted::Broken;
        }
        return sized(rows);
    }
    // CSV: to avoid mistaking commas in prose, only with 2 or more lines, equal column counts and no space
    // after the separators
    let Some(rows) = rows else { return Pasted::Text };
    let n = rows[0].len();
    let prose = rows.iter().flatten().any(|f| f.starts_with(' '));
    if rows.len() < 2 || n < 2 || prose || rows.iter().any(|r| r.len() != n) {
        return Pasted::Text;
    }
    sized(rows)
}

fn sized(rows: Vec<Vec<String>>) -> Pasted {
    if rows[0].len() > MAX_COLS || rows.len() > MAX_PASTE_ROWS { Pasted::TooBig } else { Pasted::Table(rows) }
}

/// Splits by separator. A quoted field may contain separators, line breaks and `""` (one quote). `None` if it
/// is not closed.
fn split_fields(s: &str, sep: char) -> Option<Vec<Vec<String>>> {
    let mut rows = vec![Vec::new()];
    let mut field = String::new();
    let mut chars = s.chars().peekable();
    let mut start = true;
    while let Some(c) = chars.next() {
        if start && c == '"' {
            loop {
                match chars.next()? {
                    '"' if chars.peek() == Some(&'"') => {
                        chars.next();
                        field.push('"');
                    }
                    '"' => break,
                    c => field.push(c),
                }
            }
            start = false;
        } else if c == sep {
            rows.last_mut()?.push(std::mem::take(&mut field));
            start = true;
        } else if c == '\n' {
            rows.last_mut()?.push(std::mem::take(&mut field));
            rows.push(Vec::new());
            start = true;
        } else {
            field.push(c);
            start = false;
        }
    }
    rows.last_mut()?.push(field);
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit;

    fn strs(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect()
    }

    fn setup(rows: &[&[&str]]) -> (Session, Selection) {
        let mut s = Session::new(Document::new());
        let sel = edit::select_all(s.doc());
        let sel = insert_table(&mut s, &sel, &strs(rows), true, 0).unwrap();
        (s, sel)
    }

    /// Turns a table into the text of the cells per row (a merged cell appears only at its top left).
    fn dump(s: &Session) -> Vec<String> {
        let blocks = s.doc().blocks();
        let i = blocks.iter().position(|b| b.kind().cell().is_some()).expect("表");
        let blocks = &blocks[table_range(blocks, i).unwrap()];
        let g = Grid::of(blocks);
        // The order is always row, then column
        let keys: Vec<_> = blocks.iter().map(|b| b.kind().cell().map(|c| (c.row, c.col))).collect();
        assert!(keys.is_sorted(), "{keys:?}");
        (0..g.rows)
            .map(|r| {
                let cell = |c| match g.at(r, c) {
                    Some(x) if (x.cell.row, x.cell.col) == (r, c) => {
                        blocks[x.blocks.clone()].iter().map(|b| b.text()).collect::<Vec<_>>().join("/")
                    }
                    Some(_) => "〃".into(),
                    None => "なし".into(),
                };
                (0..g.cols).map(cell).collect::<Vec<_>>().join("|")
            })
            .collect()
    }

    fn put(s: &Session, row: u16, col: u16) -> Selection {
        let b = s.doc().blocks().iter().find(|b| b.kind().cell().is_some_and(|c| c.covers(row, col))).unwrap();
        Selection::caret(Position::new(b.id.clone(), 0))
    }

    #[test]
    fn insert_and_undo() {
        let (mut s, sel) = setup(&[&["月", "数"], &["4 月"]]);
        assert_eq!(dump(&s), ["月|数", "4 月|"]);
        assert_eq!(header_at(s.doc(), &sel), Some(true));
        assert_eq!(s.doc().blocks().last().unwrap().kind(), BlockKind::Paragraph);
        assert_eq!(s.doc().blocks().len(), 5);
        s.undo().unwrap();
        assert_eq!(s.doc().blocks().len(), 1);
    }

    #[test]
    fn rows_and_columns() {
        let (mut s, _) = setup(&[&["a", "b"], &["c", "d"]]);
        for (at, op, want) in [
            ((1, 1), TableOp::RowAbove, vec!["a|b", "|", "c|d"]),
            ((2, 0), TableOp::RowBelow, vec!["a|b", "|", "c|d", "|"]),
            ((0, 0), TableOp::ColLeft, vec!["|a|b", "||", "|c|d", "||"]),
            ((0, 2), TableOp::ColRight, vec!["|a|b|", "|||", "|c|d|", "|||"]),
            ((1, 0), TableOp::DeleteRow, vec!["|a|b|", "|c|d|", "|||"]),
            ((0, 0), TableOp::DeleteCol, vec!["a|b|", "c|d|", "||"]),
        ] {
            let sel = put(&s, at.0, at.1);
            let after = apply(&mut s, &sel, op, 0).unwrap();
            assert_eq!(dump(&s), want, "{op:?}");
            assert!(cell_at(s.doc(), &after).is_some());
        }
        // An added column takes over the heading
        assert_eq!(header_at(s.doc(), &put(&s, 0, 0)), Some(true));
        let sel = put(&s, 0, 0);
        apply(&mut s, &sel, TableOp::ToggleHeader, 0).unwrap();
        assert_eq!(header_at(s.doc(), &sel), Some(false));
        let after = apply(&mut s, &sel, TableOp::DeleteTable, 0).unwrap();
        assert_eq!(s.doc().blocks().len(), 1);
        assert_eq!(cell_at(s.doc(), &after), None);
        for _ in 0..8 {
            s.undo().unwrap();
        }
        assert_eq!(dump(&s), ["a|b", "c|d"]);
    }

    #[test]
    fn merged_cells_grow_and_shrink() {
        let (mut s, _) = setup(&[&["a", "b", "c"], &["d", "e", "f"], &["g", "h", "i"]]);
        // Make a a merged cell of 2 rows × 2 columns
        let r = 0..9;
        let ops = change_cells(s.doc(), &r, |c| match (c.row, c.col) {
            (0, 0) => Some(Cell { rows: 2, cols: 2, ..c }),
            (0, 1) | (1, 0) | (1, 1) => None,
            _ => Some(c),
        })
        .unwrap();
        s.commit(pw_model::Transaction { ops, ..pw_model::Transaction::user() }, Coalesce::Never, 0).unwrap();
        assert_eq!(dump(&s), ["a|〃|c", "〃|〃|f", "g|h|i"]);
        let sel = put(&s, 1, 2);
        apply(&mut s, &sel, TableOp::RowAbove, 0).unwrap();
        assert_eq!(dump(&s), ["a|〃|c", "〃|〃|", "〃|〃|f", "g|h|i"]);
        let sel = put(&s, 3, 1);
        apply(&mut s, &sel, TableOp::ColLeft, 0).unwrap();
        assert_eq!(dump(&s), ["a|〃|〃|c", "〃|〃|〃|", "〃|〃|〃|f", "g||h|i"]);
        let sel = put(&s, 1, 3);
        apply(&mut s, &sel, TableOp::DeleteRow, 0).unwrap();
        let sel = put(&s, 2, 1);
        apply(&mut s, &sel, TableOp::DeleteCol, 0).unwrap();
        assert_eq!(dump(&s), ["a|〃|c", "〃|〃|f", "g|h|i"]);
    }

    /// Deleting a row with a cell merged into the row below keeps the order row, then column.
    #[test]
    fn deleting_a_row_keeps_the_order_of_merged_cells() {
        let (mut s, _) = setup(&[&["a", "b"], &["c", "d"], &["e", "f"]]);
        // Make b a merged cell of 2 rows
        let ops = change_cells(s.doc(), &(0..6), |c| match (c.row, c.col) {
            (0, 1) => Some(Cell { rows: 2, ..c }),
            (1, 1) => None,
            _ => Some(c),
        })
        .unwrap();
        s.commit(pw_model::Transaction { ops, ..pw_model::Transaction::user() }, Coalesce::Never, 0).unwrap();
        let sel = put(&s, 0, 0);
        apply(&mut s, &sel, TableOp::DeleteRow, 0).unwrap();
        assert_eq!(dump(&s), ["c|b", "e|f"]);
        s.undo().unwrap();
        assert_eq!(dump(&s), ["a|b", "c|〃", "e|f"]);
    }

    /// Even with line breaks or quotes in cells, copying and pasting gives the same table back.
    #[test]
    fn copied_cells_are_quoted() {
        let (s, _) = setup(&[&["甲\n二段目", "乙"], &["\"丙\"", "丁"]]);
        let b = s.doc().blocks();
        let sel = Selection { anchor: Position::new(b[0].id.clone(), 0), focus: Position::new(b[4].id.clone(), 1) };
        let text = edit::selected_text(s.doc(), &sel);
        assert_eq!(text, "\"甲\n二段目\"\t乙\n\"\"\"丙\"\"\"\t丁");
        assert_eq!(read_pasted(&text), Pasted::Table(strs(&[&["甲\n二段目", "乙"], &["\"丙\"", "丁"]])));
        // Within a single cell, no quoting
        let one = Selection { anchor: Position::new(b[0].id.clone(), 0), focus: Position::new(b[1].id.clone(), 1) };
        assert_eq!(edit::selected_text(s.doc(), &one), "甲\n二");
    }

    #[test]
    fn tab_moves_and_adds_a_row() {
        let (mut s, sel) = setup(&[&["a", "b"]]);
        let sel = next_cell(&mut s, &sel, false, 0).unwrap();
        assert_eq!(edit::selected_text(s.doc(), &sel), "b");
        let back = next_cell(&mut s, &sel, true, 0).unwrap();
        assert_eq!(edit::selected_text(s.doc(), &back), "a");
        let sel = next_cell(&mut s, &sel, false, 0).unwrap();
        assert_eq!(dump(&s), ["a|b", "|"]);
        assert_eq!(cell_at(s.doc(), &sel).map(|c| (c.row, c.col)), Some((1, 0)));
    }

    /// Text editing does not join across cell borders.
    #[test]
    fn editing_keeps_the_cells() {
        let (mut s, _) = setup(&[&["甲", "乙"], &["丙", "丁"]]);
        // BackSpace at the start of a cell and Delete at its end do nothing
        let sel = put(&s, 0, 1);
        edit::backspace(&mut s, &sel, 0).unwrap();
        let mut end = put(&s, 0, 0);
        end.focus.offset = 1;
        end.anchor.offset = 1;
        edit::delete_forward(&mut s, &end, 0).unwrap();
        assert_eq!(dump(&s), ["甲|乙", "丙|丁"]);
        // Enter splits the paragraph within the cell, and BackSpace reverts it
        let sel = edit::split(&mut s, &end, 0).unwrap();
        let sel = edit::insert_text(&mut s, &sel, "二", &[], 0).unwrap();
        assert_eq!(dump(&s), ["甲/二|乙", "丙|丁"]);
        let mut head = sel.clone();
        head.focus.offset = 0;
        head.anchor.offset = 0;
        edit::backspace(&mut s, &head, 0).unwrap();
        assert_eq!(dump(&s), ["甲二|乙", "丙|丁"]);
        // Deleting across cells deletes only the contents
        let sel = Selection { anchor: put(&s, 0, 0).anchor, focus: Position::new(put(&s, 1, 0).focus.block, 1) };
        edit::backspace(&mut s, &sel, 0).unwrap();
        assert_eq!(dump(&s), ["|", "|丁"]);
        // It does not become a heading or a list item
        let sel = put(&s, 1, 1);
        edit::set_kind(&mut s, &sel, BlockKind::Heading(1), 0).unwrap();
        edit::toggle_list(&mut s, &sel, true, 0).unwrap();
        assert_eq!(dump(&s), ["|", "|丁"]);
        // Selecting from outside to outside and deleting removes the table between whole
        let first = s.doc().blocks()[0].id.clone();
        let sel = Selection::caret(Position::new(first, 0));
        edit::split(&mut s, &sel, 0).unwrap();
        assert_eq!(s.doc().blocks()[0].kind(), BlockKind::Paragraph, "文書の頭の表の前に段落を足せる");
        let all = edit::select_all(s.doc());
        edit::backspace(&mut s, &all, 0).unwrap();
        assert!(s.doc().blocks().iter().all(|b| b.kind().cell().is_none()));
    }

    #[test]
    fn pasted_text() {
        let t = |rows: &[&[&str]]| Pasted::Table(strs(rows));
        assert_eq!(read_pasted("月\t数\r\n4 月\t412\r\n"), t(&[&["月", "数"], &["4 月", "412"]]));
        assert_eq!(read_pasted("a\t\"x\ny\"\"z\"\nb\t"), t(&[&["a", "x\ny\"z"], &["b", ""]]));
        assert_eq!(read_pasted("月,数\n4 月,\"1,200\""), t(&[&["月", "数"], &["4 月", "1,200"]]));
        assert_eq!(read_pasted("a\tb\nc"), Pasted::Broken);
        assert_eq!(read_pasted("a\t\"b"), Pasted::Broken);
        assert_eq!(read_pasted("\tlet a = 1;\n\tlet b = 2;"), Pasted::Text);
        assert_eq!(read_pasted("Hello, world\nGood night, moon"), Pasted::Text);
        assert_eq!(read_pasted("1,200"), Pasted::Text);
        assert_eq!(read_pasted("ふつうの文。\n次の文。"), Pasted::Text);
        assert_eq!(read_pasted(&"a\t".repeat(20)), Pasted::TooBig);
        assert_eq!(read_pasted(&"a\tb\n".repeat(1001)), Pasted::TooBig);
    }
}
