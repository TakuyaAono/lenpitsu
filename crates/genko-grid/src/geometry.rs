//! Physical positions of the cells (in mm). Vertical writing (lines run from right to left).
//!
//! Between lines there is space for ruby (the line gap). Cells are square.

use crate::{GridSpec, Placement, SlotPosition};

/// Paper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paper {
    pub width_mm: f64,
    pub height_mm: f64,
}

impl Paper {
    pub const A4_PORTRAIT: Paper = Paper { width_mm: 210.0, height_mm: 297.0 };
    pub const A4_LANDSCAPE: Paper = Paper { width_mm: 297.0, height_mm: 210.0 };
    pub const B4_LANDSCAPE: Paper = Paper { width_mm: 364.0, height_mm: 257.0 };
    pub const B5_PORTRAIT: Paper = Paper { width_mm: 182.0, height_mm: 257.0 };
}

/// Dimensions of the grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub paper: Paper,
    /// Side length of the cell.
    pub cell_mm: f64,
    /// Width of the line gap (space for ruby).
    pub gap_mm: f64,
    /// Top left of the whole grid.
    pub origin_x_mm: f64,
    pub origin_y_mm: f64,
    pub chars_per_line: u16,
    pub lines_per_page: u16,
}

impl Geometry {
    /// Finds the largest cell that fits the paper and centers the grid.
    ///
    /// `gap_ratio` is the line gap as a multiple of the cell (for example 0.4). `margin_mm` is the minimum
    /// margin on all four sides. One cell of space is kept below the lines for hanging punctuation.
    pub fn fit(spec: &GridSpec, paper: Paper, margin_mm: f64, gap_ratio: f64) -> Self {
        let cpl = f64::from(spec.chars_per_line.max(1));
        let lpp = f64::from(spec.lines_per_page.max(1));
        let avail_w = paper.width_mm - 2.0 * margin_mm;
        let avail_h = paper.height_mm - 2.0 * margin_mm;
        // Width: lpp lines + (lpp + 1) gaps (gaps at both ends too, so that the ruby of the outer lines fits)
        let by_w = avail_w / (lpp + (lpp + 1.0) * gap_ratio);
        // Height: cpl cells + 1 cell for hanging
        let by_h = avail_h / (cpl + 1.0);
        Self::with_cell(spec, paper, by_w.min(by_h), gap_ratio)
    }

    /// Places the grid at the center of the paper with a given cell size. Does not check whether it fits (do
    /// not make it larger than the cell of [`Geometry::fit`]).
    pub fn with_cell(spec: &GridSpec, paper: Paper, cell: f64, gap_ratio: f64) -> Self {
        let cpl = f64::from(spec.chars_per_line.max(1));
        let lpp = f64::from(spec.lines_per_page.max(1));
        let gap = cell * gap_ratio;
        let grid_w = lpp * cell + (lpp + 1.0) * gap;
        let grid_h = cpl * cell;
        Self {
            paper,
            cell_mm: cell,
            gap_mm: gap,
            origin_x_mm: (paper.width_mm - grid_w) / 2.0,
            origin_y_mm: (paper.height_mm - grid_h - cell) / 2.0,
            chars_per_line: spec.chars_per_line,
            lines_per_page: spec.lines_per_page,
        }
    }

    /// Width of the whole grid.
    pub fn grid_width_mm(&self) -> f64 {
        let lpp = f64::from(self.lines_per_page);
        lpp * self.cell_mm + (lpp + 1.0) * self.gap_mm
    }

    /// Top left of cell `slot` (0 is the top) of line `line` (0 is the rightmost) on a page.
    pub fn cell_origin(&self, line: u32, slot: u16) -> (f64, f64) {
        let right = self.origin_x_mm + self.grid_width_mm();
        let x = right - self.gap_mm - f64::from(line + 1) * self.cell_mm - f64::from(line) * self.gap_mm;
        let y = self.origin_y_mm + f64::from(slot) * self.cell_mm;
        (x, y)
    }

    /// Top left of the cell of a placement, and the size it takes up (width, height).
    pub fn placement_rect(&self, p: &Placement) -> (f64, f64, f64, f64) {
        let (x, y) = self.cell_origin(p.line, p.slot);
        let h = match p.position {
            SlotPosition::Cell => f64::from(p.span) * self.cell_mm,
            SlotPosition::Hanging | SlotPosition::Shared => self.cell_mm,
        };
        (x, y, self.cell_mm, h)
    }

    /// Default character size (pt). 80% of the cell.
    pub fn auto_font_size_pt(&self) -> f64 {
        self.cell_mm * 0.8 * 72.0 / 25.4
    }
}
