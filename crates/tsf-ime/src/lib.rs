//! # tsf-ime
//!
//! A crate for receiving Windows Japanese input directly from the Text Services Framework (TSF) in an editing
//! canvas that draws its own text (game-engine-style GUIs, custom layout engines).
//!
//! It handles the following, which IME support based on IMM32 (as in winit) cannot provide:
//!
//! - **Clause boundaries and attributes** (being typed, converted, focused clause). Underlines can be drawn
//!   per clause, as in Word
//! - **Position of the candidate window in vertical writing**. The text store tells the IME that the text is
//!   vertical (`TSATTRID_Text_VerticalWriting`) and returns a rectangle per character, so the IME can show
//!   candidates beside the column
//! - **Reconversion**. The text store shows committed text to the IME, so the IME can reconvert it with the
//!   Convert key
//!
//! How it works: it creates a text store (`ITextStoreACP`) that holds a copy of the text in UTF-16, and ties
//! it to the application window as a TSF document. The IME writes the composition string directly into this
//! store (the application does not need to receive "preedit" events and insert the text itself). Every frame
//! the application reads [`TsfIme::text`], [`TsfIme::composition`] and [`TsfIme::clauses`] to draw, and
//! passes the rectangle of each character with [`TsfIme::set_layout`]. Edits by the application itself (input
//! without the IME, deletion, cursor movement) go through [`TsfIme::replace`] and [`TsfIme::set_selection`].
//!
//! All positions (ACP) are in UTF-16 units. Windows only (an empty crate on other systems).
//!
//! Status: a minimal version for the M0 validation. Checked with Microsoft IME.

#[cfg(windows)]
mod store;

#[cfg(windows)]
pub use store::TsfIme;

#[cfg(all(windows, feature = "testing"))]
pub use store::testing;

use std::ops::Range;

/// A rectangle on screen (physical pixels, with the origin at the top left of the client area of the window).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PxRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PxRect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    /// The rectangle enclosing two rectangles.
    pub fn union(self, o: PxRect) -> PxRect {
        PxRect {
            left: self.left.min(o.left),
            top: self.top.min(o.top),
            right: self.right.max(o.right),
            bottom: self.bottom.max(o.bottom),
        }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// Layout of characters. The IME uses it to place the candidate window and so on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// A rectangle per UTF-16 unit of the text (both halves of a surrogate pair have the same rectangle). The
    /// length is the same as that of the text.
    pub char_rects: Vec<PxRect>,
    /// Rectangle of the caret at the end of the text.
    pub caret: PxRect,
    /// Rectangle of the whole canvas.
    pub editor: PxRect,
}

impl Layout {
    /// The rectangle enclosing `start..end` (UTF-16). If the range is empty, the rectangle of the character
    /// at that position (of the caret at the end).
    pub fn range_rect(&self, start: usize, end: usize) -> Option<PxRect> {
        let at = |i: usize| self.char_rects.get(i).copied().unwrap_or(self.caret);
        if self.char_rects.is_empty() && self.caret == PxRect::default() {
            return None;
        }
        if start >= end {
            return Some(at(start));
        }
        let mut r = at(start);
        for c in self.char_rects.iter().take(end).skip(start + 1) {
            r = r.union(*c);
        }
        if end > self.char_rects.len() {
            r = r.union(self.caret);
        }
        Some(r)
    }

    /// The position (UTF-16) closest to a point (client coordinates).
    pub fn position_at(&self, x: i32, y: i32) -> usize {
        if let Some(i) = self.char_rects.iter().position(|r| r.contains(x, y)) {
            return i;
        }
        let dist = |r: &PxRect| {
            let cx = (r.left + r.right) / 2;
            let cy = (r.top + r.bottom) / 2;
            (i64::from(cx - x)).pow(2) + (i64::from(cy - y)).pow(2)
        };
        let mut best = (self.char_rects.len(), dist(&self.caret));
        for (i, r) in self.char_rects.iter().enumerate() {
            let d = dist(r);
            if d < best.1 {
                best = (i, d);
            }
        }
        best.0
    }
}

/// Kind of clause in a composition (TSF display attribute `TF_DA_ATTR_INFO`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClauseKind {
    /// Being typed (a reading not converted yet).
    Input,
    /// Focused clause (converted). The one candidates are chosen for.
    TargetConverted,
    /// Converted (other than the focused clause).
    Converted,
    /// Focused clause (not converted).
    TargetNotConverted,
    /// Input error.
    InputError,
    /// Converted and treated as fixed.
    FixedConverted,
    /// Others (parts the IME gives no attribute).
    Other,
}

impl ClauseKind {
    /// Whether it is the focused clause (drawn with a thick underline).
    pub fn is_target(self) -> bool {
        matches!(self, ClauseKind::TargetConverted | ClauseKind::TargetNotConverted)
    }
}

/// One clause of the composition string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clause {
    /// Range in the text (UTF-16).
    pub range: Range<usize>,
    pub kind: ClauseKind,
}

/// An event that came from TSF (for logging and debugging). For drawing, reading the state of [`TsfIme`] is
/// enough.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImeEvent {
    /// The composition started.
    CompositionStarted,
    /// The composition range changed.
    CompositionUpdated(Range<usize>),
    /// The composition ended (committed or canceled).
    CompositionEnded,
    /// The IME rewrote the text (`start..old_end` became `start..new_end`).
    TextChanged { start: usize, old_end: usize, new_end: usize, text: String },
    /// The IME changed the selection.
    SelectionChanged(Range<usize>),
    /// The IME asked for attributes (vertical writing and so on).
    AttrsRequested(Vec<&'static str>),
    /// The clause boundaries changed.
    ClausesChanged(Vec<Clause>),
    /// The number of mouse sinks registered by the IME changed (events can be passed with
    /// [`TsfIme::mouse_event`]).
    MouseSinks(usize),
}

/// Turns a mouse position into the arguments of `ITfMouseSink::OnMouseEvent`. `offset` is the position of the
/// character under the pointer (from the start of the sink's range), and `quarter` is which of the 4 parts of
/// that character from the left (0 to 3). Returns the closer character boundary (from the start of the
/// range), and the position of the pointer seen from it (quadrant; 0 and 1 are left of the boundary, 2 and 3
/// right of it).
pub fn mouse_edge(offset: usize, quarter: u32) -> (u32, u32) {
    let quarter = quarter.min(3);
    // The left half of a character is closer to the boundary before it, the right half to the one after it
    let edge = offset + usize::from(quarter >= 2);
    (edge as u32, (quarter + 2) % 4)
}

#[cfg(test)]
mod mouse_tests {
    use super::mouse_edge;

    #[test]
    fn edge_and_quadrant() {
        // The leftmost quarter of the 3rd character: the boundary is 3, to the right of the boundary
        assert_eq!(mouse_edge(3, 0), (3, 2));
        assert_eq!(mouse_edge(3, 1), (3, 3));
        // The right half: the boundary is 4, to the left of the boundary
        assert_eq!(mouse_edge(3, 2), (4, 0));
        assert_eq!(mouse_edge(3, 3), (4, 1));
        assert_eq!(mouse_edge(0, 9), (1, 1));
    }
}

/// Error.
#[derive(Debug)]
pub enum Error {
    /// A TSF call failed (HRESULT and its description).
    Tsf(i32, String),
    /// The application cannot rewrite the document because it is locked or a composition is in progress.
    Busy,
    /// The position is outside the text.
    InvalidRange,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Tsf(hr, m) => write!(f, "TSF の呼び出しに失敗（0x{hr:08X}）: {m}"),
            Error::Busy => write!(f, "文書がロック中か変換中のため書き換えられない"),
            Error::InvalidRange => write!(f, "位置が本文の範囲外"),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Layout {
        // 3 horizontal characters (width 10)
        Layout {
            char_rects: (0..3).map(|i| PxRect::new(i * 10, 0, i * 10 + 10, 20)).collect(),
            caret: PxRect::new(30, 0, 32, 20),
            editor: PxRect::new(0, 0, 100, 100),
        }
    }

    #[test]
    fn range_rect_unions_chars() {
        let l = layout();
        assert_eq!(l.range_rect(0, 2), Some(PxRect::new(0, 0, 20, 20)));
        assert_eq!(l.range_rect(1, 1), Some(PxRect::new(10, 0, 20, 20)));
        assert_eq!(l.range_rect(3, 3), Some(PxRect::new(30, 0, 32, 20)));
        assert_eq!(l.range_rect(2, 4), Some(PxRect::new(20, 0, 32, 20)));
        assert_eq!(Layout::default().range_rect(0, 0), None);
    }

    #[test]
    fn position_at_finds_nearest() {
        let l = layout();
        assert_eq!(l.position_at(15, 5), 1);
        assert_eq!(l.position_at(24, 50), 2);
        assert_eq!(l.position_at(60, 10), 3);
    }

    #[test]
    fn target_clauses() {
        assert!(ClauseKind::TargetConverted.is_target());
        assert!(!ClauseKind::Converted.is_target());
    }
}
