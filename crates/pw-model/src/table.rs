//! Tables.
//!
//! A paragraph in a cell is one block in the flat sequence like any other paragraph, and its kind
//! ([`BlockKind::Cell`]) says which row and column of which table it belongs to. Typing, marks, proposals and
//! undo work with the same Ops as ordinary paragraphs.
//!
//! A table is a range of consecutive cells with the same number, in the order row, then column. A cell may
//! have any number of paragraphs (the same row and column repeat).

use std::ops::Range;

use crate::block::{Block, BlockAttrs, BlockKind};
use crate::doc::Document;

/// Position of a cell. Rows and columns are counted from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cell {
    /// Table number (only tells the tables in a document apart).
    pub table: u32,
    pub row: u16,
    pub col: u16,
    /// Number of rows and columns a merged cell takes (1 if not merged).
    pub rows: u16,
    pub cols: u16,
    /// Heading cell.
    pub header: bool,
}

impl Cell {
    pub fn new(table: u32, row: u16, col: u16, header: bool) -> Self {
        Self { table, row, col, rows: 1, cols: 1, header }
    }

    /// Whether it is the same cell (only the paragraph differs).
    pub fn same_cell(self, o: Self) -> bool {
        (self.table, self.row, self.col) == (o.table, o.row, o.col)
    }

    /// Whether it takes the square `(row, col)`.
    pub fn covers(self, row: u16, col: u16) -> bool {
        (self.row..self.row.saturating_add(self.rows)).contains(&row)
            && (self.col..self.col.saturating_add(self.cols)).contains(&col)
    }
}

impl BlockKind {
    /// The position, if it is a table cell.
    pub fn cell(self) -> Option<Cell> {
        match self {
            BlockKind::Cell(c) => Some(c),
            _ => None,
        }
    }
}

/// Range of the table containing the `i`-th block. `None` if not in a table.
pub fn table_range(blocks: &[Block], i: usize) -> Option<Range<usize>> {
    let id = blocks.get(i)?.kind().cell()?.table;
    let same = |b: &Block| b.kind().cell().is_some_and(|c| c.table == id);
    let start = blocks[..i].iter().rposition(|b| !same(b)).map_or(0, |j| j + 1);
    let end = blocks[i..].iter().position(|b| !same(b)).map_or(blocks.len(), |j| i + j);
    Some(start..end)
}

/// Makes the blocks of a table. Missing cells are empty.
pub fn table_blocks(
    doc: &mut Document,
    table: u32,
    rows: &[Vec<String>],
    cols: usize,
    header: bool,
) -> Vec<Block> {
    let mut out = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        for c in 0..cols {
            let kind = BlockKind::Cell(Cell::new(table, r as u16, c as u16, header && r == 0));
            for line in row.get(c).map_or("", String::as_str).split('\n') {
                out.push(doc.new_block(BlockAttrs::new(kind), line));
            }
        }
    }
    out
}

/// One cell of a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridCell {
    pub cell: Cell,
    /// The paragraphs inside (numbers counted from the first block of the table as 0).
    pub blocks: Range<usize>,
}

/// Shape of a table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grid {
    pub rows: u16,
    pub cols: u16,
    /// In the order row, then column.
    pub cells: Vec<GridCell>,
}

impl Grid {
    /// Makes one from the blocks of one table (blocks that are not cells are ignored).
    pub fn of(blocks: &[Block]) -> Self {
        let mut g = Self::default();
        for (i, b) in blocks.iter().enumerate() {
            let Some(c) = b.kind().cell() else { continue };
            g.rows = g.rows.max(c.row.saturating_add(c.rows));
            g.cols = g.cols.max(c.col.saturating_add(c.cols));
            match g.cells.last_mut() {
                Some(last) if last.cell.same_cell(c) && last.blocks.end == i => last.blocks.end = i + 1,
                _ => g.cells.push(GridCell { cell: c, blocks: i..i + 1 }),
            }
        }
        g.cells.sort_by_key(|c| (c.cell.row, c.cell.col));
        g
    }

    /// The cell that takes the square `(row, col)`.
    pub fn at(&self, row: u16, col: u16) -> Option<&GridCell> {
        self.cells.iter().find(|c| c.cell.covers(row, col))
    }

    /// Whether the 1st row is a heading.
    pub fn has_header(&self) -> bool {
        let mut first = self.cells.iter().filter(|c| c.cell.row == 0).peekable();
        first.peek().is_some() && first.all(|c| c.cell.header)
    }

    /// Whether the column contains only numbers (shown right-aligned). Headings and empty cells are not
    /// looked at. If a table of one column has a single number, there is nothing to align it with, so it
    /// stays at the left (a table used as a box).
    pub fn numeric_cols(&self, blocks: &[Block]) -> Vec<bool> {
        let mut out = vec![(0, true); usize::from(self.cols)];
        for c in self.cells.iter().filter(|c| !c.cell.header) {
            let mut texts = blocks[c.blocks.clone()].iter().map(|b| b.text().trim()).filter(|t| !t.is_empty());
            let Some(first) = texts.next() else { continue };
            let o = &mut out[usize::from(c.cell.col)];
            o.0 += 1;
            o.1 &= texts.next().is_none() && is_number(first);
        }
        out.into_iter().map(|(n, all)| all && n > usize::from(self.cols == 1)).collect()
    }
}

/// Whether it can be read as a number (may include digit separators, signs, decimals, % and currency
/// symbols).
fn is_number(s: &str) -> bool {
    let s = s.trim_start_matches(['-', '+', '−', '▲', '△', '¥', '￥', '$', '€']).trim_end_matches(['%', '％', '円']);
    s.chars().any(|c| c.is_ascii_digit() || ('０'..='９').contains(&c))
        && s.chars().all(|c| c.is_ascii_digit() || ('０'..='９').contains(&c) || matches!(c, ',' | '.' | '，' | '．'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BlockId;

    fn block(i: usize, kind: BlockKind, t: &str) -> Block {
        Block::new(BlockId::new(format!("b{i}")).unwrap(), BlockAttrs::new(kind), t)
    }

    #[test]
    fn finds_tables_and_cells() {
        let cell = |r, c, h| BlockKind::Cell(Cell::new(1, r, c, h));
        let kinds = [
            (BlockKind::Paragraph, "前"),
            (cell(0, 0, true), "月"),
            (cell(0, 1, true), "数"),
            (cell(1, 0, false), "4 月"),
            (cell(1, 0, false), "（春）"),
            (cell(1, 1, false), "1,200"),
            (BlockKind::Cell(Cell::new(2, 0, 0, false)), "隣の表"),
            (BlockKind::Paragraph, "後"),
        ];
        let blocks: Vec<Block> = kinds.iter().enumerate().map(|(i, (k, t))| block(i, *k, t)).collect();
        assert_eq!(table_range(&blocks, 0), None);
        assert_eq!(table_range(&blocks, 3), Some(1..6));
        assert_eq!(table_range(&blocks, 6), Some(6..7));
        let g = Grid::of(&blocks[1..6]);
        assert_eq!((g.rows, g.cols, g.cells.len()), (2, 2, 4));
        assert_eq!(g.at(1, 0).unwrap().blocks, 2..4);
        assert!(g.has_header());
        assert_eq!(g.numeric_cols(&blocks[1..6]), [false, true]);
        for (rows, right) in [(vec!["出力", "10"], false), (vec!["数", "10", "9"], true)] {
            let mut m = Document::new();
            let rows: Vec<Vec<String>> = rows.into_iter().map(|t| vec![t.to_string()]).collect();
            let b = table_blocks(&mut m, 1, &rows, 1, true);
            assert_eq!(Grid::of(&b).numeric_cols(&b), [right]);
        }
    }

    #[test]
    fn numbers() {
        for s in ["1", "-3.5", "1,200", "▲12", "45%", "¥300", "１２"] {
            assert!(is_number(s), "{s}");
        }
        for s in ["", "-", "4 月", "12-23", "a1"] {
            assert!(!is_number(s), "{s}");
        }
    }
}
