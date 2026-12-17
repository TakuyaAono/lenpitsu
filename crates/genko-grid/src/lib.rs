//! # genko-grid
//!
//! Grid layout and kinsoku for Japanese manuscript paper (vertical writing in fixed cells).
//!
//! The input is "paragraph text plus tate-chu-yoko ranges"; the output is "which character goes in which cell
//! of which line of which page". In principle one cell holds one character (grapheme cluster), and positions
//! follow from arithmetic alone. Glyph forms (such as substitution of vertical forms) are out of scope. Use
//! OpenType `vert` and the like when drawing.
//!
//! Notation (paragraph indents, kanji numerals, treatment of Latin letters and so on) is placed as typed,
//! never converted.
//!
//! ```
//! use genko_grid::{layout, GridSpec, Paragraph};
//!
//! let spec = GridSpec { chars_per_line: 5, lines_per_page: 4, ..GridSpec::default() };
//! let out = layout(&spec, &[Paragraph::new("あいうえお。かきく")]);
//! // "。" hangs outside the frame of the previous line
//! assert_eq!(out.lines(), vec!["あいうえお。".to_string(), "かきく".to_string()]);
//! ```

pub mod geometry;
pub mod kinsoku;

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

pub use kinsoku::{KinsokuLevel, KinsokuRules};

/// Grid and kinsoku settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridSpec {
    /// Characters per line (1 to 60).
    pub chars_per_line: u16,
    /// Lines per page (1 to 60).
    pub lines_per_page: u16,
    /// Whether commas and periods hang outside the frame. `false` puts them in the last cell of the previous
    /// line.
    pub burasage: bool,
    pub kinsoku: KinsokuRules,
}

impl Default for GridSpec {
    /// 20 characters × 20 lines (400-character paper). A preset, not a constraint.
    fn default() -> Self {
        Self { chars_per_line: 20, lines_per_page: 20, burasage: true, kinsoku: KinsokuRules::default() }
    }
}

/// Input of one paragraph.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Paragraph {
    pub text: String,
    /// Ranges set as tate-chu-yoko (byte ranges of `text`, aligned to grapheme cluster boundaries). Each fits
    /// in one cell.
    pub tcy: Vec<Range<usize>>,
}

impl Paragraph {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), tcy: Vec::new() }
    }

    pub fn with_tcy(mut self, range: Range<usize>) -> Self {
        self.tcy.push(range);
        self
    }
}

/// Kind of placement unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitKind {
    /// One character (one grapheme cluster). One cell.
    Char,
    /// Tate-chu-yoko. Several characters set horizontally in one cell.
    Tcy,
    /// An inseparable pair (―― or ……). Takes 2 cells and never spans lines.
    Pair,
}

/// Position within a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotPosition {
    /// An ordinary cell.
    Cell,
    /// Hung outside the frame of the line (below the last cell). `slot == chars_per_line`.
    Hanging,
    /// Put in the same last cell as the previous character (when `burasage = false`).
    Shared,
}

/// Placement of one unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    /// Paragraph number in the input.
    pub para: usize,
    /// Byte range within the paragraph.
    pub bytes: Range<usize>,
    pub text: String,
    pub kind: UnitKind,
    /// Page number, starting at 0.
    pub page: u32,
    /// Line number within the page (0 is the rightmost line).
    pub line: u32,
    /// Cell number within the line (0 is the top).
    pub slot: u16,
    /// Number of cells used (2 for `Pair`, otherwise 1).
    pub span: u16,
    pub position: SlotPosition,
}

/// Warning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// Kinsoku was broken because the push-out limit was exceeded. `bytes` is the character that ended up at
    /// the start (or end) of a line.
    KinsokuBroken { para: usize, bytes: Range<usize> },
}

/// Layout result.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GridLayout {
    pub placements: Vec<Placement>,
    /// Total number of lines used (an empty paragraph is one line too).
    pub line_count: u32,
    /// Number of pages (1 even for an empty document).
    pub page_count: u32,
    /// Actual number of characters (grapheme clusters. Cells left empty by pushing out are not counted).
    pub char_count: usize,
    pub warnings: Vec<Warning>,
    /// Lines per page used for the layout.
    pub lines_per_page: u32,
}

impl GridLayout {
    /// Text of each line (for tests and checking). Hanging and sharing characters are included at the end of
    /// the line.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![String::new(); self.line_count as usize];
        for p in &self.placements {
            lines[self.global_line(p) as usize].push_str(&p.text);
        }
        lines
    }

    /// Running line number of a placement.
    pub fn global_line(&self, p: &Placement) -> u32 {
        p.page * self.lines_per_page + p.line
    }
}

#[derive(Debug, Clone)]
struct Unit {
    bytes: Range<usize>,
    kind: UnitKind,
    /// First grapheme, used to test the start of a line.
    first: Range<usize>,
    /// Last grapheme, used to test the end of a line.
    last: Range<usize>,
    graphemes: usize,
}

impl Unit {
    fn span(&self) -> u16 {
        if self.kind == UnitKind::Pair { 2 } else { 1 }
    }
}

fn units_of(para: &Paragraph, rules: &KinsokuRules) -> Vec<Unit> {
    let text = para.text.as_str();
    let graphemes: Vec<(usize, &str)> = text.grapheme_indices(true).collect();
    let mut units = Vec::with_capacity(graphemes.len());
    let mut i = 0;
    while i < graphemes.len() {
        let (start, g) = graphemes[i];
        let g_range = start..start + g.len();
        // Tate-chu-yoko
        if let Some(r) = para.tcy.iter().find(|r| r.start == start && r.end > start) {
            let mut j = i;
            while j < graphemes.len() && graphemes[j].0 < r.end {
                j += 1;
            }
            let last_start = graphemes[j - 1].0;
            units.push(Unit {
                bytes: start..r.end,
                kind: UnitKind::Tcy,
                first: g_range,
                last: last_start..last_start + graphemes[j - 1].1.len(),
                graphemes: j - i,
            });
            i = j;
            continue;
        }
        // Inseparable pair
        if rules.inseparable.contains(g) && graphemes.get(i + 1).is_some_and(|&(_, n)| n == g) {
            let (s2, g2) = graphemes[i + 1];
            units.push(Unit {
                bytes: start..s2 + g2.len(),
                kind: UnitKind::Pair,
                first: g_range,
                last: s2..s2 + g2.len(),
                graphemes: 2,
            });
            i += 2;
            continue;
        }
        units.push(Unit { bytes: g_range.clone(), kind: UnitKind::Char, first: g_range.clone(), last: g_range, graphemes: 1 });
        i += 1;
    }
    units
}

/// Allocation of one line.
struct LineSpan {
    start: usize,
    end: usize,
    /// The unit that hangs (or shares a cell).
    extra: Option<usize>,
}

fn break_paragraph(text: &str, units: &[Unit], spec: &GridSpec, para: usize, warnings: &mut Vec<Warning>) -> Vec<LineSpan> {
    let rules = &spec.kinsoku;
    let cpl = spec.chars_per_line.max(1);
    let n = units.len();
    let g = |r: &Range<usize>| &text[r.clone()];
    // Whether a line may start at position i
    let ok_start = |i: usize| -> bool {
        i >= n || units[i].kind == UnitKind::Tcy || !rules.forbids_line_start(g(&units[i].first))
    };
    // Whether a line may end just before position i
    let ok_end = |i: usize| -> bool {
        i == 0 || units[i - 1].kind == UnitKind::Tcy || !rules.forbids_line_end(g(&units[i - 1].last))
    };

    let mut lines = Vec::new();
    let mut s = 0;
    if n == 0 {
        lines.push(LineSpan { start: 0, end: 0, extra: None });
        return lines;
    }
    while s < n {
        // Fill as much as fits
        let mut e = s;
        let mut used = 0u16;
        while e < n && used + units[e].span() <= cpl {
            used += units[e].span();
            e += 1;
        }
        if e == s {
            // Not even one unit fits (for example a 2-cell pair with 1 character per line). Place it
            // overflowing.
            e = s + 1;
        }
        if e >= n {
            lines.push(LineSpan { start: s, end: n, extra: None });
            break;
        }
        if ok_start(e) && ok_end(e) {
            lines.push(LineSpan { start: s, end: e, extra: None });
            s = e;
            continue;
        }
        // Hanging (or sharing)
        let is_hang = units[e].kind == UnitKind::Char && rules.is_hangable(g(&units[e].first));
        if is_hang && ok_end(e) && ok_start(e + 1) {
            lines.push(LineSpan { start: s, end: e, extra: Some(e) });
            s = e + 1;
            continue;
        }
        // Pushing out
        let lowest = e.saturating_sub(rules.max_push_out).max(s + 1);
        let found = (lowest..e).rev().find(|&b| ok_start(b) && ok_end(b));
        match found {
            Some(b) => {
                lines.push(LineSpan { start: s, end: b, extra: None });
                s = b;
            }
            None => {
                warnings.push(Warning::KinsokuBroken { para, bytes: units[e].bytes.clone() });
                lines.push(LineSpan { start: s, end: e, extra: None });
                s = e;
            }
        }
    }
    lines
}

/// Places a sequence of paragraphs in the grid.
pub fn layout(spec: &GridSpec, paragraphs: &[Paragraph]) -> GridLayout {
    let lpp = u32::from(spec.lines_per_page.max(1));
    let cpl = spec.chars_per_line.max(1);
    let mut out = GridLayout { lines_per_page: lpp, ..GridLayout::default() };
    let mut line_no: u32 = 0;

    for (pi, para) in paragraphs.iter().enumerate() {
        let units = units_of(para, &spec.kinsoku);
        out.char_count += units.iter().map(|u| u.graphemes).sum::<usize>();
        let lines = break_paragraph(&para.text, &units, spec, pi, &mut out.warnings);
        for ls in lines {
            let page = line_no / lpp;
            let line = line_no % lpp;
            let mut slot = 0u16;
            for u in &units[ls.start..ls.end] {
                out.placements.push(Placement {
                    para: pi,
                    bytes: u.bytes.clone(),
                    text: para.text[u.bytes.clone()].to_string(),
                    kind: u.kind,
                    page,
                    line,
                    slot,
                    span: u.span(),
                    position: SlotPosition::Cell,
                });
                slot += u.span();
            }
            if let Some(x) = ls.extra {
                let u = &units[x];
                let (slot, position) =
                    if spec.burasage { (cpl, SlotPosition::Hanging) } else { (cpl - 1, SlotPosition::Shared) };
                out.placements.push(Placement {
                    para: pi,
                    bytes: u.bytes.clone(),
                    text: para.text[u.bytes.clone()].to_string(),
                    kind: u.kind,
                    page,
                    line,
                    slot,
                    span: 1,
                    position,
                });
            }
            line_no += 1;
        }
    }
    out.line_count = line_no;
    out.page_count = line_no.div_ceil(lpp).max(1);
    out
}
