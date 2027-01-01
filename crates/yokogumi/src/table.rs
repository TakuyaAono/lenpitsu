//! Layout of tables, and how tables that span pages are divided.
//!
//! First lays out the whole table on one sheet of unlimited height, then cuts it into pages. Cuts are made
//! preferably at row boundaries (where no merged cell is crossed), and between lines of text only when one
//! row is taller than a page. Heading rows are repeated on the following pages.

use crate::notes::Foot;
use crate::{FontSet, Options, Page, Paragraph, layout_paragraph, place_line};

/// One cell of a table.
#[derive(Debug, Clone, PartialEq)]
pub struct TableCell {
    pub row: usize,
    pub col: usize,
    /// Number of rows and columns it takes (1 if not merged).
    pub rows: usize,
    pub cols: usize,
    pub header: bool,
    /// Right-aligned (columns of numbers and so on).
    pub align_right: bool,
    pub paragraphs: Vec<Paragraph>,
}

/// A table. Column widths are equal.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub cells: Vec<TableCell>,
    /// Margins in cells (left and right, top and bottom; pt).
    pub padding: (f32, f32),
    pub space_before: f32,
    pub space_after: f32,
}

/// Frame of a cell placed on a page (pt). A cell that spans pages has one per page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub header: bool,
}

/// A laid-out line of text. `y` is the position from the top of the table.
struct Placed<'a> {
    top: f32,
    bottom: f32,
    x: f32,
    line: crate::Line,
    para: &'a Paragraph,
}

/// A table laid out on one sheet of unlimited height.
pub(crate) struct Sheet<'a> {
    lines: Vec<Placed<'a>>,
    /// Frames of cells (x, top, width, bottom, whether a heading).
    boxes: Vec<(f32, f32, f32, f32, bool)>,
    /// Row boundaries that do not cross a merged cell (including the bottom of the table).
    cuts: Vec<f32>,
    height: f32,
    /// Height of the consecutive heading rows at the start.
    head: f32,
    pad: f32,
}

impl Table {
    pub(crate) fn sheet<'a>(&'a self, fonts: &FontSet, measure: f32, opts: &Options) -> Sheet<'a> {
        let rows = self.cells.iter().map(|c| c.row + c.rows.max(1)).max().unwrap_or(0);
        let cols = self.cells.iter().map(|c| c.col + c.cols.max(1)).max().unwrap_or(1);
        let col_w = measure / cols as f32;
        let (_, pad_y) = self.padding;
        // When there are many narrow columns, reduce the margins to keep width for the characters
        let pad_x = self.padding.0.min(col_w * 0.15);
        let mut heights = vec![0.0f32; rows];
        // Lines per cell (position from the top of the cell), and the height of the contents
        let mut bodies = Vec::with_capacity(self.cells.len());
        for c in &self.cells {
            let w = col_w * c.cols.max(1) as f32 - pad_x * 2.0;
            let mut y = pad_y;
            let mut lines = Vec::new();
            for p in &c.paragraphs {
                let inner = (w - p.style.left_indent).max(p.style.text.size);
                for line in layout_paragraph(fonts, p, inner, opts) {
                    let h = place_line(fonts, &line, &p.style, opts, 0.0, 0.0, false).height;
                    let rest = (inner - line.width).max(0.0);
                    let shift = if c.align_right { rest } else if p.style.center { rest / 2.0 } else { 0.0 };
                    let x = col_w * c.col as f32 + pad_x + p.style.left_indent + shift;
                    lines.push(Placed { top: y, bottom: y + h, x, line, para: p });
                    y += h;
                }
            }
            let h = y + pad_y;
            if c.rows <= 1 {
                heights[c.row] = heights[c.row].max(h);
            }
            bodies.push((lines, h));
        }
        // If a cell spanning rows does not fit, make the last row taller
        for (c, (_, h)) in self.cells.iter().zip(&bodies).filter(|(c, _)| c.rows > 1) {
            let short = h - heights[c.row..c.row + c.rows].iter().sum::<f32>();
            heights[c.row + c.rows - 1] += short.max(0.0);
        }
        let mut tops = vec![0.0f32];
        for h in &heights {
            tops.push(tops[tops.len() - 1] + h);
        }
        let mut lines = Vec::new();
        let mut boxes = Vec::new();
        let mut crossed = vec![false; rows + 1];
        for (c, (body, _)) in self.cells.iter().zip(bodies) {
            let top = tops[c.row];
            let end = c.row + c.rows.max(1);
            crossed[c.row + 1..end].fill(true);
            boxes.push((col_w * c.col as f32, top, col_w * c.cols.max(1) as f32, tops[end], c.header));
            lines.extend(body.into_iter().map(|l| Placed { top: l.top + top, bottom: l.bottom + top, ..l }));
        }
        let mut plain = vec![false; rows];
        for c in self.cells.iter().filter(|c| !c.header) {
            plain[c.row..c.row + c.rows.max(1)].fill(true);
        }
        let mut head_rows = plain.iter().position(|p| *p).unwrap_or(0);
        while crossed[head_rows] {
            head_rows -= 1;
        }
        let cuts = (1..=rows).filter(|r| !crossed[*r]).map(|r| tops[r]).collect();
        Sheet { lines, boxes, cuts, height: tops[rows], head: tops[head_rows], pad: pad_y }
    }
}

impl Sheet<'_> {
    /// Height up to the first place where it can be divided (heading rows stay with the next row).
    pub(crate) fn first_height(&self) -> f32 {
        self.cuts.iter().copied().find(|c| *c > self.head + 0.01).unwrap_or(self.height)
    }

    /// A cut that fits within the height `room` from `from`. `None` if it cannot be cut at a row boundary.
    fn row_cut(&self, from: f32, room: f32) -> Option<f32> {
        // Do not leave only the heading rows at the bottom of a page
        let min = if from < self.head { self.head } else { from };
        self.cuts.iter().copied().rfind(|c| *c > min + 0.01 && *c <= from + room + 0.01)
    }

    /// The cuts between lines of text. `head` is the height of the heading repeated on the following pages
    /// (no cuts in the middle of it).
    fn line_cut(&self, from: f32, room: f32, head: f32) -> f32 {
        let limit = from + room;
        let mut cut = limit;
        while let Some(l) = self.lines.iter().find(|l| l.top < cut - 0.01 && l.bottom > cut + 0.01) {
            cut = l.top;
        }
        // If not even one line fits, go on even if it sticks out
        let start = from.max(head) - 0.01;
        if cut <= from + 0.01 || (cut < limit || from < head - 0.01) && !self.lines.iter().any(|l| l.top >= start && l.bottom <= cut + 0.01) {
            let next = self.lines.iter().filter(|l| l.top >= start).map(|l| l.bottom);
            return next.fold(f32::INFINITY, f32::min).max(limit).min(self.height);
        }
        cut
    }

    /// Places it on pages. Returns the bottom after placing.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paginate(
        &self,
        fonts: &FontSet,
        opts: &Options,
        x0: f32,
        mut y: f32,
        (top, bottom): (f32, f32),
        mut at_top: bool,
        pages: &mut Vec<Page>,
        foot: &mut Foot,
    ) -> f32 {
        let mut from = 0.0;
        // Repeat the heading on the following pages only if it is lower than half a page
        let head = if self.head < (bottom - top) / 2.0 { self.head } else { 0.0 };
        // Whether it is the continuation of a row cut in the middle (adds a margin at the top)
        let mut inside = false;
        while from < self.height - 0.01 {
            let repeat = if from > 0.0 { head } else { 0.0 };
            let gap = if inside { self.pad } else { 0.0 };
            let room = bottom - y - repeat - gap;
            // The height of the footnotes changes with where the table is split, so lower it until it fits
            let fits = |cut: f32| cut - from <= room - foot.grown(&self.notes(from, cut)) + 0.01;
            let mut rows = self.row_cut(from, room);
            while let Some(c) = rows.filter(|c| !fits(*c)) {
                rows = self.row_cut(from, c - from - 0.02).filter(|n| *n < c - 0.005);
            }
            let cut = match rows {
                Some(c) => c,
                None if !at_top => {
                    // Whether starting at the top of the next page avoids cutting in the middle of a row; if
                    // not, at least start from the top
                    foot.turn(pages);
                    y = top;
                    at_top = true;
                    continue;
                }
                None => {
                    let inner = room - self.pad;
                    let cut = self.line_cut(from, inner, head).min(self.height);
                    // If the footnotes do not fit, splits that much earlier (the place for footnotes is up to
                    // two thirds of the page)
                    let need = foot.grown(&self.notes(from, cut)).min(foot.limit());
                    if need > 0.0 && cut - from > inner - need { self.line_cut(from, inner - need, head).min(self.height) } else { cut }
                }
            };
            // The place to cut always moves forward (even if the calculation is wrong, the rest is placed on
            // this page rather than never finishing)
            let cut = if cut > from + 0.001 { cut } else { self.height };
            foot.add(&self.notes(from, cut), room - (cut - from));
            let pg = pages.last_mut().expect("ページ");
            if repeat > 0.0 {
                self.put(fonts, opts, pg, x0, y, 0.0, repeat, 0.0);
                y += repeat;
            }
            let split = !self.cuts.iter().any(|c| (c - cut).abs() < 0.01);
            self.put(fonts, opts, pg, x0, y, from, cut, gap);
            y += cut - from + gap;
            if split {
                // Leave a margin below the cut too
                for b in pg.cells.iter_mut().filter(|b| (b.y + b.height - y).abs() < 0.01) {
                    b.height += self.pad;
                }
                y += self.pad;
            }
            from = cut;
            inside = split;
            at_top = false;
            if from < self.height - 0.01 {
                foot.turn(pages);
                y = top;
                at_top = true;
            }
        }
        y
    }

    /// The footnote numbers in the part `from` to `to` of a table.
    fn notes(&self, from: f32, to: f32) -> Vec<usize> {
        let on = self.lines.iter().filter(|l| l.top >= from - 0.01 && l.top < to - 0.01);
        on.flat_map(|l| crate::notes::refs(l.para, std::slice::from_ref(&l.line))).collect()
    }

    /// Places the part `from` to `to` of the table at `y` of the page. `gap` is the margin added above the
    /// frame.
    #[allow(clippy::too_many_arguments)]
    fn put(&self, fonts: &FontSet, opts: &Options, pg: &mut Page, x0: f32, y: f32, from: f32, to: f32, gap: f32) {
        for &(x, t, w, b, header) in &self.boxes {
            let (t2, b2) = (t.max(from), b.min(to));
            if b2 - t2 > 0.01 {
                let extra = if t2 - from < 0.01 { gap } else { 0.0 };
                let py = y + t2 - from + gap - extra;
                pg.cells.push(CellBox { x: x0 + x, y: py, width: w, height: b2 - t2 + extra, header });
            }
        }
        let mut prev: Option<&Paragraph> = None;
        for l in self.lines.iter().filter(|l| l.top >= from - 0.01 && l.top < to - 0.01) {
            let py = y + l.top - from + gap;
            let placed = place_line(fonts, &l.line, &l.para.style, opts, x0 + l.x, py, false);
            crate::push_objects(pg, l.para, &placed.objects);
            pg.push_line(placed, !prev.is_some_and(|p| std::ptr::eq(p, l.para)));
            prev = Some(l.para);
            if let Some(id) = &l.para.id
                && pg.block_ids.last() != Some(id)
            {
                pg.block_ids.push(id.clone());
            }
            crate::push_spots(pg, l.para, &l.line, x0 + l.x, py, l.bottom - l.top);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looks at how pages are divided, with a table without text (heights only).
    fn sheet(rows: &[f32], head: usize, lines: &[(f32, f32)], para: &'static Paragraph) -> Sheet<'static> {
        let mut tops = vec![0.0];
        for h in rows {
            tops.push(tops[tops.len() - 1] + h);
        }
        let line = |&(top, bottom)| Placed {
            top,
            bottom,
            x: 0.0,
            para,
            line: crate::Line {
                text: String::new(),
                runs: vec![],
                width: 0.0,
                adjustment: 0.0,
                has_ruby: false,
                forced: false,
                objects: vec![],
                object_ascent: 0.0,
                object_descent: 0.0,
                stops: vec![],
            },
        };
        Sheet {
            lines: lines.iter().map(line).collect(),
            boxes: (0..rows.len()).map(|i| (0.0, tops[i], 10.0, tops[i + 1], i < head)).collect(),
            cuts: tops[1..].to_vec(),
            height: tops[rows.len()],
            head: tops[head],
            pad: 2.0,
        }
    }

    fn para() -> &'static Paragraph {
        let text = crate::TextStyle { cjk_font: 0, latin_font: 0, size: 10.0 };
        Box::leak(Box::new(Paragraph {
            id: None,
            text: String::new(),
            spans: vec![],
            ruby: vec![],
            objects: vec![],
            marker: None,
            style: crate::ParaStyle {
                text,
                line_height: 10.0,
                space_before: 0.0,
                space_after: 0.0,
                left_indent: 0.0,
                justify: false,
                keep_with_next: false,
                center: false,
            },
        }))
    }

    /// Frames of cells per page (top, height, whether a heading).
    type Boxes = Vec<Vec<(f32, f32, bool)>>;

    fn run(s: &Sheet, y: f32) -> (Boxes, f32) {
        let mut pages = vec![Page::default()];
        let (fonts, opts, notes) = (FontSet::default(), Options::default(), crate::Notes::default());
        let page = crate::PageSpec { width: 100.0, height: 100.0, margin_top: 0.0, margin_bottom: 0.0, margin_left: 0.0, margin_right: 0.0 };
        let mut foot = Foot::new(&fonts, &notes, &page, &opts);
        let end = s.paginate(&fonts, &opts, 0.0, y, (0.0, 100.0), y == 0.0, &mut pages, &mut foot);
        (pages.iter().map(|p| p.cells.iter().map(|b| (b.y, b.height, b.header)).collect()).collect(), end)
    }

    #[test]
    fn breaks_between_rows_and_repeats_the_header() {
        let s = sheet(&[20.0, 30.0, 30.0, 30.0, 30.0], 1, &[], para());
        let (p, end) = run(&s, 0.0);
        assert_eq!(p[0], [(0.0, 20.0, true), (20.0, 30.0, false), (50.0, 30.0, false)]);
        assert_eq!(p[1], [(0.0, 20.0, true), (20.0, 30.0, false), (50.0, 30.0, false)]);
        assert_eq!(end, 80.0);
        // Do not leave only the heading rows at the bottom of a page
        let (p, _) = run(&s, 60.0);
        assert!(p[0].is_empty(), "{p:?}");
        assert_eq!(p[1].len(), 3);
    }

    #[test]
    fn a_row_taller_than_the_page_breaks_between_lines() {
        let para = para();
        let all: Vec<(f32, f32)> = (0..15).map(|i| (2.0 + 10.0 * i as f32, 12.0 + 10.0 * i as f32)).collect();
        let s = sheet(&[154.0], 0, &all, para);
        assert_eq!(s.row_cut(0.0, 100.0), None);
        // Go back to where the line (92 to 102) is not crossed
        assert_eq!(s.line_cut(0.0, 98.0, 0.0), 92.0);
        assert_eq!(s.row_cut(92.0, 98.0), Some(154.0));
        // Even at a height where not even one line fits, advance by one line
        assert_eq!(s.line_cut(0.0, 5.0, 0.0), 12.0);
        // Does not go back even if there is no height left (when there is a tall heading row and a long
        // footnote)
        assert_eq!(s.line_cut(12.0, 0.0, 0.0), 22.0);
        assert_eq!(s.line_cut(12.0, -30.0, 0.0), 22.0);
    }

    /// Do not cut in the middle of a heading repeated on the following pages (the same lines appeared once
    /// more on the next page).
    #[test]
    fn a_repeated_header_is_not_cut() {
        // The heading (height 40, lines at 2 to 12 and 12 to 22, padding below), and the lines of a body row
        // (42 to 52, 52 to 62)
        let s = sheet(&[40.0, 70.0], 1, &[(2.0, 12.0), (12.0, 22.0), (42.0, 52.0), (52.0, 62.0)], para());
        for room in [5.0, 22.0, 30.0, 39.0, 41.0, 45.0] {
            assert_eq!(s.line_cut(0.0, room, 40.0), 52.0, "{room}");
        }
        assert_eq!(s.line_cut(0.0, 55.0, 40.0), 52.0);
    }
}
