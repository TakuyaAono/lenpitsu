//! Paper and margins of the author's layout version (per document).

use crate::Mode;

/// Paper size and margins. All lengths are in units of 0.1mm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageSetup {
    pub width: u16,
    pub height: u16,
    pub top: u16,
    pub bottom: u16,
    pub left: u16,
    pub right: u16,
}

/// List of paper sizes (name, width and height in portrait, in units of 0.1mm). The B series is JIS.
pub const PAPERS: &[(&str, u16, u16)] = &[
    ("A3", 2970, 4200),
    ("A4", 2100, 2970),
    ("A5", 1480, 2100),
    ("A6", 1050, 1480),
    ("B4", 2570, 3640),
    ("B5", 1820, 2570),
    ("B6", 1280, 1820),
    ("Letter", 2159, 2794),
];

/// Lower limits of width and height after subtracting the margins.
const MIN_BODY: u16 = 300;
const MIN_PAPER: u16 = 700;
const MAX_PAPER: u16 = 6000;

impl PageSetup {
    /// Paper and margins when not specified. A5 for horizontal writing, B4 landscape for manuscript paper.
    pub fn default_for(mode: Mode) -> Self {
        match mode {
            Mode::Yokogaki => Self { width: 1480, height: 2100, top: 180, bottom: 180, left: 150, right: 150 },
            Mode::Genko => Self { width: 3640, height: 2570, top: 120, bottom: 120, left: 120, right: 120 },
        }
    }

    /// Brings it within the range that can be laid out (values from files and the UI go through this).
    pub fn normalized(self) -> Self {
        let width = self.width.clamp(MIN_PAPER, MAX_PAPER);
        let height = self.height.clamp(MIN_PAPER, MAX_PAPER);
        let left = self.left.min(width - MIN_BODY);
        let top = self.top.min(height - MIN_BODY);
        Self {
            width,
            height,
            left,
            right: self.right.min(width - MIN_BODY - left),
            top,
            bottom: self.bottom.min(height - MIN_BODY - top),
        }
    }

    pub fn is_landscape(self) -> bool {
        self.width > self.height
    }

    /// Swaps portrait and landscape (the margin values stay).
    pub fn rotated(self) -> Self {
        Self { width: self.height, height: self.width, ..self }.normalized()
    }

    /// Name of the paper ([`PAPERS`], either orientation). `None` if not in the list.
    pub fn paper_name(self) -> Option<&'static str> {
        let (a, b) = (self.width.min(self.height), self.width.max(self.height));
        PAPERS.iter().find(|p| p.1 == a && p.2 == b).map(|p| p.0)
    }

    /// Changes the paper (keeping the current orientation).
    pub fn with_paper(self, name: &str) -> Self {
        let Some(&(_, w, h)) = PAPERS.iter().find(|p| p.0 == name) else { return self };
        let (width, height) = if self.is_landscape() { (h, w) } else { (w, h) };
        Self { width, height, ..self }.normalized()
    }
}

/// Character size and line spacing of the body text in the author's layout version, both in units of 0.1pt.
/// The sizes of headings and so on are proportional to the body text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BodyText {
    pub size: u16,
    /// From the top of one line to the top of the next.
    pub pitch: u16,
}

impl Default for BodyText {
    fn default() -> Self {
        Self { size: 100, pitch: 175 }
    }
}

impl BodyText {
    /// Sizes that can be chosen.
    pub const SIZES: std::ops::RangeInclusive<u16> = 50..=400;

    /// Brings it within the range that can be laid out. The line spacing is at least large enough that
    /// characters do not overlap.
    pub fn normalized(self) -> Self {
        let size = self.size.clamp(*Self::SIZES.start(), *Self::SIZES.end());
        Self { size, pitch: self.pitch.clamp(size, size * 4) }
    }

    /// Ratio of the line spacing to the size.
    pub fn ratio(self) -> f32 {
        let t = self.normalized();
        f32::from(t.pitch) / f32::from(t.size)
    }

    /// Makes one from the size and the ratio of the line spacing to the size.
    pub fn with_ratio(size: u16, ratio: f32) -> Self {
        let size = size.clamp(*Self::SIZES.start(), *Self::SIZES.end());
        Self { size, pitch: (f32::from(size) * ratio).round() as u16 }.normalized()
    }
}

/// Grid of the manuscript paper (per document).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GridSetup {
    /// Characters per line.
    pub chars: u16,
    /// Lines per sheet.
    pub lines: u16,
    /// Text size (in units of 0.1pt). `None` is as large as the paper allows.
    pub size: Option<u16>,
    /// Shows the lines of the grid.
    pub ruled: bool,
    /// Hangs 「、」「。」 outside the line (if false, they share the last cell).
    pub hang: bool,
    /// 「っ」「ー」 and the like are not put at the start of a line either.
    pub strict: bool,
}

impl Default for GridSetup {
    /// 400 characters per sheet.
    fn default() -> Self {
        Self { chars: 20, lines: 20, size: None, ruled: true, hang: true, strict: false }
    }
}

impl GridSetup {
    /// Characters and lines that can be chosen.
    pub const COUNTS: std::ops::RangeInclusive<u16> = 5..=60;
    /// Lower limit of the text size (in units of 0.1pt). The upper limit depends on the paper and the grid.
    pub const MIN_SIZE: u16 = 50;

    /// Brings it within the range that can be laid out.
    pub fn normalized(self) -> Self {
        let count = |v: u16| v.clamp(*Self::COUNTS.start(), *Self::COUNTS.end());
        Self { chars: count(self.chars), lines: count(self.lines), size: self.size.map(|s| s.max(Self::MIN_SIZE)), ..self }
    }
}

/// Base fonts of the document (family names). `None` is "Automatic".
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct BaseFonts {
    pub body: Option<String>,
    pub heading: Option<String>,
    /// Math.
    pub math: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_and_direction() {
        let p = PageSetup::default_for(Mode::Yokogaki);
        assert_eq!(p.paper_name(), Some("A5"));
        let p = p.rotated().with_paper("A4");
        assert_eq!((p.width, p.height), (2970, 2100));
        assert_eq!(p.paper_name(), Some("A4"));
        assert_eq!(p.with_paper("ない"), p);
    }

    #[test]
    fn body_text_keeps_lines_apart() {
        let t = BodyText::default();
        assert_eq!(t.normalized(), t);
        assert_eq!(BodyText::with_ratio(120, t.ratio()), BodyText { size: 120, pitch: 210 });
        // A size that cannot be chosen is brought into range keeping the ratio
        assert_eq!(BodyText::with_ratio(10, t.ratio()), BodyText { size: 50, pitch: 88 });
        assert_eq!(BodyText { size: 200, pitch: 10 }.normalized(), BodyText { size: 200, pitch: 200 });
        assert_eq!(BodyText { size: 0, pitch: 9999 }.normalized(), BodyText { size: 50, pitch: 200 });
    }

    #[test]
    fn grid_counts_stay_in_range() {
        let g = GridSetup::default();
        assert_eq!(g.normalized(), g);
        let n = GridSetup { chars: 4, lines: 61, size: Some(1), ..g }.normalized();
        assert_eq!((n.chars, n.lines, n.size), (5, 60, Some(50)));
        let n = GridSetup { chars: 60, lines: 5, ..g }.normalized();
        assert_eq!((n.chars, n.lines, n.size), (60, 5, None));
    }

    #[test]
    fn margins_always_leave_room() {
        for m in [Mode::Yokogaki, Mode::Genko] {
            assert_eq!(PageSetup::default_for(m).normalized(), PageSetup::default_for(m));
        }
        let p = PageSetup { width: 1, height: u16::MAX, top: 9999, bottom: 9999, left: 9999, right: 9999 }.normalized();
        assert_eq!((p.width, p.height), (700, 6000));
        assert_eq!(p.width - p.left - p.right, 300);
        assert_eq!(p.height - p.top - p.bottom, 300);
    }
}
