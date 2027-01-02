//! Layout of manuscript paper. The pages (the author's layout version and PDF) and the view for writing on
//! the grid use the same one.
//!
//! Laid out per paragraph ([`ParaGrid`]). Lines within a paragraph are counted from 0, and adding the first
//! line of the paragraph gives the line in the document.

use std::ops::Range;

use genko_grid::geometry::{Geometry, Paper};
use genko_grid::{GridSpec, KinsokuRules, SlotPosition, UnitKind};
use pw_model::{Block, Document, GridSetup, MarkKind, PageSetup};
use yokogumi as yk;

use crate::layout::{Fonts, Registry, fonts};
use crate::typeset::Typeset;

/// Length of 1 pt (mm).
const PT_MM: f64 = 25.4 / 72.0;
/// Side of a cell (relative to the text size), and line gap (relative to the cell).
const CELL: f64 = 1.25;
const GAP: f64 = 0.4;

fn mm10(v: u16) -> f64 {
    f64::from(v) / 10.0
}

/// Turns mm into pt.
pub fn pt(mm: f64) -> f32 {
    (mm / PT_MM) as f32
}

/// Margin of the manuscript paper (0.1 mm). The grid is placed at the center of the paper, so there is only
/// one: the widest of the four margins.
pub fn margin(p: PageSetup) -> u16 {
    p.top.max(p.bottom).max(p.left).max(p.right).min(max_margin(p))
}

/// Upper limit of [`margin`].
pub fn max_margin(p: PageSetup) -> u16 {
    p.width.min(p.height) / 3
}

/// Turns the grid settings into the form used for layout.
pub fn grid_spec(g: GridSetup, t: &Typeset) -> GridSpec {
    GridSpec { kinsoku: t.kinsoku(g.strict), ..size_spec(g) }
}

/// Settings with only the numbers of the grid (for finding dimensions, which do not depend on the language).
fn size_spec(g: GridSetup) -> GridSpec {
    GridSpec { chars_per_line: g.chars, lines_per_page: g.lines, burasage: g.hang, kinsoku: KinsokuRules::default() }
}

/// A grid that fills the paper.
fn fit(p: PageSetup, g: GridSetup) -> Geometry {
    let paper = Paper { width_mm: mm10(p.width), height_mm: mm10(p.height) };
    Geometry::fit(&size_spec(g), paper, mm10(margin(p)), GAP)
}

/// The largest text that fits the paper (0.1 pt).
pub fn max_size(p: PageSetup, g: GridSetup) -> u16 {
    (fit(p, g).auto_font_size_pt() * 10.0 + 1e-6) as u16
}

/// Dimensions of the grid. If the size does not fit the paper, it fills the paper.
pub fn geometry(p: PageSetup, g: GridSetup) -> Geometry {
    let fit = fit(p, g);
    let cell = g.size.map(|s| f64::from(s) / 10.0 * CELL * PT_MM).filter(|c| *c < fit.cell_mm);
    cell.map_or(fit, |c| Geometry::with_cell(&size_spec(g), fit.paper, c, GAP))
}

/// Columns of the grid drawn in the sample (mm. x and y of the top left, width, height).
pub fn columns_mm(p: PageSetup, g: GridSetup) -> Vec<[f32; 4]> {
    let geo = geometry(p, g);
    (0..u32::from(g.lines))
        .map(|line| {
            let (x, y) = geo.cell_origin(line, 0);
            let cell = geo.cell_mm as f32;
            [x as f32, y as f32, cell, cell * f32::from(g.chars)]
        })
        .collect()
}

/// Characters of a paragraph to put in cells, with typefaces and furigana (byte ranges in `text`).
#[derive(Clone, Debug, Default)]
pub struct GridText {
    pub text: String,
    /// Byte position in `text`, and position in the original paragraph (grapheme number).
    from: Vec<(usize, usize)>,
    fonts: Vec<(Range<usize>, String)>,
    ruby: Vec<(Range<usize>, String)>,
    /// Characters set side by side in one cell.
    tcy: Vec<Range<usize>>,
    /// The places of footnote numbers (byte position in `text`, and position in the original paragraph). They
    /// use no cell.
    notes: Vec<(usize, usize)>,
}

impl GridText {
    pub fn of(b: &Block) -> Self {
        let mut out = Self::default();
        // Pictures cannot be placed on manuscript paper, so show the description as text
        if let Some(p) = b.picture() {
            out.text = p.alt.clone();
            return out;
        }
        let mut ruby_from = 0;
        for seg in crate::flow::segments(b) {
            let start = out.text.len();
            if seg.ruby_start {
                ruby_from = start;
            }
            if seg.note.is_some() {
                out.notes.push((start, seg.at));
                continue;
            }
            match seg.math {
                // Math cannot be typeset on manuscript paper, so show the LaTeX as is
                Some((latex, _)) => {
                    out.from.push((start, seg.at));
                    out.text.push_str(latex);
                }
                None => {
                    for (i, g) in pw_model::text::graphemes(&seg.text).into_iter().enumerate() {
                        let at = out.text.len();
                        out.from.push((at, seg.at + i));
                        out.text.extend(g.chars().filter(|c| !matches!(*c, '\n' | yk::OBJECT)));
                        // A combining mark right after a footnote number or a formula gets its own cell, and
                        // is not put on the character before the number
                        if i == 0 && !pw_model::text::is_boundary(&out.text, at) {
                            out.text.insert(at, '\u{3000}');
                        }
                    }
                }
            }
            for k in &seg.kinds {
                if let MarkKind::Font(f) = k {
                    out.fonts.push((start..out.text.len(), f.clone()));
                }
            }
            if let Some(rt) = seg.ruby.filter(|_| seg.ruby_end) {
                out.ruby.push((ruby_from..out.text.len(), rt.to_string()));
            }
        }
        let byte = |at: usize| out.from.iter().find(|f| f.1 >= at).map_or(out.text.len(), |f| f.0);
        out.tcy = b.tcy_ranges().into_iter().map(|r| byte(r.start)..byte(r.end)).collect();
        out
    }

    /// A footnote placed after the text (number, one empty cell, text).
    fn note(n: usize, text: &str) -> Self {
        let number = n.to_string();
        let tcy = (2..=3).contains(&number.len()).then_some(0..number.len()).into_iter().collect();
        Self { text: format!("{number}\u{3000}{text}"), tcy, ..Self::default() }
    }

    /// Position in the original paragraph (grapheme number) for a byte position in `text`.
    fn offset(&self, at: usize) -> usize {
        self.from.partition_point(|f| f.0 <= at).checked_sub(1).map_or(0, |i| self.from[i].1)
    }
}

/// One character to put in a cell.
#[derive(Clone, Debug, PartialEq)]
pub struct GridCell {
    /// Line within the paragraph (from 0), and cell within the line. A character outside the line has the
    /// same number as the characters per line.
    pub line: u32,
    pub slot: u16,
    pub place: SlotPosition,
    /// Byte range in [`GridText::text`].
    pub bytes: Range<usize>,
    /// Position in the original paragraph (grapheme number), and the number of characters this cell stands
    /// for (for math, every cell points to the same one character).
    pub offset: usize,
    pub len: usize,
    /// Characters set side by side in vertical text (the ’ in an English word is also placed with its
    /// horizontal shape).
    pub tcy: bool,
}

/// A paragraph that has been laid out.
#[derive(Clone, Debug, Default)]
pub struct ParaGrid {
    pub text: GridText,
    /// In the order of the characters.
    pub cells: Vec<GridCell>,
    /// Number of lines (an empty paragraph has one line too).
    pub lines: u32,
}

/// One character of furigana (line in the document, and place within the grid of that line. mm).
#[derive(Clone, Debug, PartialEq)]
pub struct RubyCell<'a> {
    pub line: u32,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub text: &'a str,
    /// Base characters (range of grapheme clusters in the paragraph).
    pub base: Range<usize>,
}

/// A footnote number (line in the document, and the place within that line, in mm).
#[derive(Clone, Debug, PartialEq)]
pub struct NoteNumber {
    pub line: u32,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    /// Its order in the paragraph (from 0), and its position in the original paragraph.
    pub index: usize,
    pub offset: usize,
}

/// The footnotes placed after the text. `used` is the number of lines of the main text. Gives the first line,
/// and the cells of each footnote.
pub fn note_grids(doc: &Document, used: u32, spec: &GridSpec, t: &Typeset) -> Vec<(u32, ParaGrid)> {
    let mut line = used + 1;
    let notes = doc.blocks().iter().flat_map(Block::footnotes).enumerate();
    notes
        .map(|(i, (_, text))| {
            let g = ParaGrid::of_text(GridText::note(i + 1, text), spec, t);
            let first = line;
            line += g.lines;
            (first, g)
        })
        .collect()
}

/// First line of paragraph `i`, when the paragraphs before it used `used` lines. With a page break, skips to
/// the start of the next sheet.
pub fn first_line(doc: &Document, i: usize, used: u32, spec: &GridSpec) -> u32 {
    if doc.page_break_shown(i) { used.next_multiple_of(u32::from(spec.lines_per_page.max(1))) } else { used }
}

impl ParaGrid {
    /// The table of contents is not shown, so it uses no lines.
    pub fn new(b: &Block, spec: &GridSpec, t: &Typeset) -> Self {
        if b.kind().toc().is_some() {
            return Self::default();
        }
        Self::of_text(GridText::of(b), spec, t)
    }

    fn of_text(text: GridText, spec: &GridSpec, t: &Typeset) -> Self {
        // The ’ in an English word is not turned into a vertical quotation mark
        let letter = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
        let in_word = |r: &Range<usize>| {
            t.latin_apostrophe() && &text.text[r.clone()] == "’" && letter(text.text[..r.start].chars().next_back()) && letter(text.text[r.end..].chars().next())
        };
        let para = genko_grid::Paragraph { text: text.text.clone(), tcy: text.tcy.clone() };
        let laid = genko_grid::layout(spec, &[para]);
        let mut cells = Vec::with_capacity(laid.placements.len());
        for p in &laid.placements {
            let line = laid.global_line(p);
            let offset = text.offset(p.bytes.start);
            if p.kind == UnitKind::Pair {
                // Pairs that take two cells also become one cell per character
                for (i, (at, g)) in pw_model::text::graphemes(&p.text).into_iter().scan(p.bytes.start, |at, g| {
                    let here = *at;
                    *at += g.len();
                    Some((here, g))
                }).enumerate() {
                    let bytes = at..at + g.len();
                    cells.push(GridCell { line, slot: p.slot + i as u16, place: p.position, offset: text.offset(at), len: 1, tcy: false, bytes });
                }
                continue;
            }
            let tcy = p.kind == UnitKind::Tcy;
            let len = if tcy { pw_model::text::grapheme_len(&p.text) } else { 1 };
            let tcy = tcy || in_word(&p.bytes);
            cells.push(GridCell { line, slot: p.slot, place: p.position, bytes: p.bytes.clone(), offset, len, tcy });
        }
        Self { text, cells, lines: laid.line_count }
    }

    /// Continues with `more` lines.
    pub fn append(&mut self, more: ParaGrid) {
        let at = self.text.text.len();
        let moved = |r: Range<usize>| r.start + at..r.end + at;
        self.text.text.push_str(&more.text.text);
        self.text.from.extend(more.text.from.into_iter().map(|(b, o)| (b + at, o)));
        self.text.fonts.extend(more.text.fonts.into_iter().map(|(r, f)| (moved(r), f)));
        self.text.ruby.extend(more.text.ruby.into_iter().map(|(r, t)| (moved(r), t)));
        self.text.notes.extend(more.text.notes.into_iter().map(|(b, o)| (b + at, o)));
        let lines = self.lines;
        self.cells.extend(more.cells.into_iter().map(|c| GridCell { line: c.line + lines, bytes: moved(c.bytes.clone()), ..c }));
        self.lines += more.lines;
    }

    /// Numbers of the characters on line `line`.
    pub fn line_cells(&self, line: u32) -> Range<usize> {
        self.cells.partition_point(|c| c.line < line)..self.cells.partition_point(|c| c.line <= line)
    }

    /// Characters in cells.
    pub fn char(&self, c: &GridCell) -> &str {
        &self.text.text[c.bytes.clone()]
    }

    /// The place of a footnote number. It goes in the margin to the right of the previous character (between
    /// the lines). If there is furigana or a number right before it, it is moved below that.
    pub fn note_numbers(&self, first: u32, geo: &Geometry) -> Vec<NoteNumber> {
        let mut out: Vec<NoteNumber> = Vec::new();
        if self.text.notes.is_empty() {
            return out;
        }
        let ruby = self.ruby(first, geo);
        let size = (geo.cell_mm * 0.45).min(geo.gap_mm);
        for (index, (at, offset)) in self.text.notes.iter().enumerate() {
            let before = self.cells.partition_point(|c| c.bytes.end <= *at).checked_sub(1);
            // With no character before it, the upper right of the next character. In a paragraph without
            // characters, the start of the line
            let start = GridCell { line: 0, slot: 0, place: SlotPosition::Cell, bytes: 0..0, offset: 0, len: 0, tcy: false };
            let c = before.or(if self.cells.is_empty() { None } else { Some(0) }).map_or(&start, |i| &self.cells[i]);
            let line = first + c.line;
            let (x, top) = cell_origin(geo, line, c);
            let mut y = if before.is_some() { top + geo.cell_mm - size } else { top };
            let taken = ruby.iter().map(|r| (r.line, r.y, r.size)).chain(out.iter().map(|n| (n.line, n.y, n.size)));
            let mut taken: Vec<(f64, f64)> = taken.filter(|t| t.0 == line).map(|t| (t.1, t.1 + t.2)).collect();
            taken.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (from, to) in taken {
                if from < y + size - 0.01 && y + 0.01 < to {
                    y = to;
                }
            }
            out.push(NoteNumber { line, x: x + geo.cell_mm + (geo.gap_mm - size) / 2.0, y, size, index, offset: *offset });
        }
        out
    }

    /// Places of the furigana. Put in the space to the right of the cells of the base characters (between the
    /// lines), aligned with the height of the base characters. When the base characters span lines, the
    /// reading is divided in proportion to the number of base characters. `first` is the first line of this
    /// paragraph.
    pub fn ruby(&self, first: u32, geo: &Geometry) -> Vec<RubyCell<'_>> {
        let mut out = Vec::new();
        for (range, reading) in &self.text.ruby {
            let from = self.cells.partition_point(|c| c.bytes.end <= range.start);
            let base = &self.cells[from..self.cells.partition_point(|c| c.bytes.start < range.end).max(from)];
            // If the next character has furigana too, it does not extend to that side (the readings would
            // overlap)
            let read = |i: Option<usize>, line: u32| {
                let c = i.and_then(|i| self.cells.get(i)).filter(|c| c.line == line);
                c.is_some_and(|c| self.text.ruby.iter().any(|(r, _)| r.contains(&c.bytes.start)))
            };
            let whole = base.first().map_or(0, |c| c.offset)..base.last().map_or(0, |c| c.offset + c.len);
            let chars: Vec<&str> = pw_model::text::graphemes(reading);
            let (mut done, mut i) = (0, 0);
            while i < base.len() {
                let same = base[i..].iter().take_while(|p| p.line == base[i].line).count();
                let part = &base[i..i + same];
                let room = |taken: bool| if taken { 0.0 } else { geo.cell_mm / 2.0 };
                let above = room(read((from + i).checked_sub(1), part[0].line));
                i += same;
                let below = room(read(Some(from + i), part[0].line));
                let to = chars.len() * i / base.len();
                let text = &chars[done..to];
                done = to;
                if text.is_empty() {
                    continue;
                }
                let line = first + part[0].line;
                let (x, top) = cell_origin(geo, line, &part[0]);
                let height = cell_origin(geo, line, &part[part.len() - 1]).1 + geo.cell_mm - top;
                // The size is half of the base characters. A long reading may extend half a cell above and
                // below (except on a side where the neighbor has furigana too), and is shrunk if it still
                // does not fit
                let half = geo.cell_mm * 0.8 * 0.5;
                let n = text.len() as f64;
                let size = half.min((height + above + below) / n).min(geo.gap_mm);
                let step = (height / n).max(size);
                let over = step * n - height;
                let start = top - (over / 2.0).clamp((over - below).min(above), above) + (step - size) / 2.0;
                let left = x + geo.cell_mm + (geo.gap_mm - size) / 2.0;
                out.extend(text.iter().enumerate().map(|(k, t)| RubyCell { line, x: left, y: start + step * k as f64, size, text: t, base: whole.clone() }));
            }
        }
        out
    }
}

/// Top left of the cell of a character on line `line` of the document (place within the sheet that has the
/// line. mm).
pub fn cell_origin(geo: &Geometry, line: u32, c: &GridCell) -> (f64, f64) {
    let (x, y) = geo.cell_origin(line % u32::from(geo.lines_per_page.max(1)), c.slot);
    // Place a shared one toward the bottom of the last cell
    (x, if c.place == SlotPosition::Shared { y + geo.cell_mm * 0.35 } else { y })
}

/// The color of the text of paragraph `i` (from the look; only headings have one).
pub fn ink(doc: &Document, i: usize) -> pw_page::Color {
    match (&doc.look, doc.blocks()[i].kind()) {
        (Some(l), pw_model::BlockKind::Heading(level)) => {
            let [r, g, b] = l.color(level);
            pw_page::Color(r, g, b)
        }
        _ => pw_page::Color::BLACK,
    }
}

/// Fonts used for the characters of manuscript paper, and glyphs to put in cells.
pub struct GridFonts {
    reg: Registry,
    body: usize,
    shaper: pw_page::CellShaper,
}

impl GridFonts {
    /// If no font for the body text is found, the reason.
    pub fn new(doc: &Document) -> Result<Self, String> {
        Ok(Self::with(&fonts(doc)?))
    }

    pub(crate) fn with(f: &Fonts) -> Self {
        let mut reg = Registry::new(f.book.clone(), f.typeset);
        let body = reg.add(&f.body.0, "serif");
        Self { reg, body, shaper: f.typeset.cell_shaper() }
    }

    /// Whether the list of available fonts is still the one it was made with (made again when fonts are
    /// added).
    pub fn is_current(&self) -> bool {
        std::sync::Arc::ptr_eq(&self.reg.book, &crate::fonts::book())
    }

    /// Number of the font for the body text.
    pub fn body(&self) -> usize {
        self.body
    }

    /// Number of the font used for notice text that is not in the document (characters of the UI language).
    pub fn pick_char(&mut self, c: char) -> usize {
        let st = yk::TextStyle { cjk_font: self.body, latin_font: self.body, size: 1.0 };
        self.reg.rescue(st, c).map_or(self.body, |st| st.cjk_font)
    }

    /// Number of the font used for the cell of a character.
    pub fn pick(&mut self, p: &ParaGrid, c: &GridCell) -> usize {
        let ch = p.char(c).chars().next().unwrap_or(' ');
        let family = p.text.fonts.iter().find(|(r, _)| r.contains(&c.bytes.start)).map(|x| x.1.as_str());
        let base = yk::TextStyle { cjk_font: self.body, latin_font: self.body, size: 1.0 };
        let st = self.reg.apply(base, family, false);
        let st = self.reg.rescue_whole(st, p.char(c)).unwrap_or(st);
        let id = if self.reg.has(st.cjk_font, ch) && !ch.is_ascii() { st.cjk_font } else { st.latin_font };
        // If the font has neither glyphs for vertical writing nor substitute characters, draws with a font
        // that has the substitute
        let form = if c.tcy { None } else { self.shaper.missing_form(id, &self.reg.page[id], p.char(c)) };
        form.and_then(|f| self.reg.other(f)).unwrap_or(id)
    }

    /// If squares placed one after the other (`lower` right after `upper`) are dashes, the rectangle that
    /// fills the gap between them (x, y of the top left, width and height).
    pub fn dash_link(&self, upper: &pw_page::Cell, lower: &pw_page::Cell) -> Option<[f32; 4]> {
        let next = (upper.x - lower.x).abs() < 0.01 && lower.y > upper.y && lower.y < upper.y + upper.size * 1.05;
        if next { pw_page::dash_link(&self.reg.page[upper.run.font], upper, lower) } else { None }
    }

    /// Fonts used by [`GridFonts::pick`] (in the order of their numbers).
    pub fn fonts(&self) -> &[pw_page::Font] {
        &self.reg.page
    }

    /// Characters found in no font.
    pub fn missing(&self) -> &str {
        &self.reg.missing
    }

    /// Glyphs to put in a cell. `square` is x and y of the top left of the cell and its side length, and
    /// `size` is the text size (in the same unit).
    pub fn cell(&mut self, font: usize, square: (f32, f32, f32), size: f32, text: &str, tcy: bool) -> pw_page::Cell {
        // No font has a glyph for tabs (a box symbol would appear), so make it an empty cell
        let text = text.replace('\t', " ");
        let size = if tcy { size * 0.9 } else { size };
        self.shaper.cell(font, &self.reg.page[font], square, size, &text, tcy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A combining mark right after a footnote number or a formula is not put on the character before the
    /// number or on the formula.
    #[test]
    fn a_mark_after_a_note_has_its_own_cell() {
        for (src, want) in [("前<footnote>注</footnote>", "前\u{3000}\u{3099}後"), ("前$x$", "前x\u{3000}\u{3099}後")] {
            let (text, marks) = pw_model::read_source(src);
            let b = pw_model::Block::new(pw_model::BlockId::new("a").unwrap(), pw_model::BlockAttrs::new(pw_model::BlockKind::Paragraph), &format!("{text}\u{3099}後")).with_marks(marks);
            let g = GridText::of(&b);
            assert_eq!(g.text, want);
            assert_eq!(g.offset(g.text.find('\u{3000}').unwrap()), 2);
        }
    }

    /// Long readings next to each other do not overlap. Without furigana on the neighbor, a reading extends
    /// up to half a cell.
    #[test]
    fn long_readings_of_neighbours_do_not_overlap() {
        let mut m = Document::new();
        m.mode = pw_model::Mode::Genko;
        let ruby = |r, t: &str| pw_model::Mark::new(MarkKind::Ruby { text: t.into(), alt: false }, r);
        let mut place = |text: &str, marks: Vec<pw_model::Mark>| {
            let b = m.new_block(pw_model::BlockAttrs::new(pw_model::BlockKind::Paragraph), text).with_marks(marks);
            let setup = m.grid_setup();
            let geo = geometry(m.page_setup(), setup);
            let g = ParaGrid::new(&b, &grid_spec(setup, Typeset::of("ja")), Typeset::of("ja"));
            let r: Vec<_> = g.ruby(0, &geo).into_iter().map(|r| (r.base.start, r.y / geo.cell_mm, (r.y + r.size) / geo.cell_mm)).collect();
            r
        };
        let r = place("中装承る", vec![ruby(0..1, "zhōng"), ruby(1..2, "zhuāng"), ruby(2..3, "うけたまわ")]);
        for (a, b) in r.iter().zip(&r[1..]) {
            assert!(b.1 >= a.2 - 0.001, "{r:?}");
        }
        // The first reading extends only upward, and the last one only downward (toward 「る」, which has no
        // furigana)
        let top = r[0].1;
        assert!(r.iter().filter(|x| x.0 == 0).all(|x| x.2 <= r[5].1 + 0.001) && r.last().unwrap().2 > top + 3.0);
        // If there is only one, it extends equally above and below
        let r = place("前承る", vec![ruby(1..2, "うけたまわ")]);
        assert!((r[0].2 - r[0].1 - 0.4).abs() < 0.01 || r[0].2 - r[0].1 > 0.35, "{r:?}");
        let origin = place("前承る", vec![ruby(1..2, "う")])[0].1 + 0.2 - 0.5;
        assert!(((origin - r[0].1) - (r[4].2 - origin - 1.0)).abs() < 0.02, "{r:?} {origin}");
    }

    /// Footnote numbers use no cell, and overlap neither furigana nor each other in the space to the right of
    /// the line.
    #[test]
    fn footnote_numbers_take_no_square() {
        let t = Typeset::of("ja");
        let block = |s: &str| {
            let (t, m) = pw_model::read_source(s);
            Document::new().new_block(pw_model::BlockAttrs::new(pw_model::BlockKind::Paragraph), &t).with_marks(m)
        };
        let setup = GridSetup::default();
        let (spec, geo) = (grid_spec(setup, t), geometry(PageSetup::default_for(pw_model::Mode::Genko), setup));
        let b = block("<footnote>頭</footnote>甲<ruby>乙<rt>おつおつ</rt></ruby><footnote>あ</footnote><footnote>い</footnote>丙");
        let g = ParaGrid::new(&b, &spec, t);
        assert_eq!(g.cells.len(), 3);
        assert_eq!(g.cells.iter().map(|c| c.offset).collect::<Vec<_>>(), [1, 2, 5]);
        let numbers = g.note_numbers(0, &geo);
        assert_eq!(numbers.iter().map(|n| (n.index, n.offset)).collect::<Vec<_>>(), [(0, 0), (1, 3), (2, 4)]);
        let mut taken: Vec<(f64, f64)> = g.ruby(0, &geo).iter().map(|r| (r.y, r.y + r.size)).collect();
        for n in &numbers {
            assert!(taken.iter().all(|t| t.1 <= n.y + 0.02 || n.y + n.size <= t.0 + 0.02), "{n:?} {taken:?}");
            taken.push((n.y, n.y + n.size));
        }
        // There is a place even in a paragraph without characters
        assert_eq!(ParaGrid::new(&block("<footnote>頭</footnote>"), &spec, t).note_numbers(3, &geo)[0].line, 3);
    }
}
