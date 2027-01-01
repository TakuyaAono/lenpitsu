//! Ranges of inline marks (bold, italic, links and so on).

use std::ops::Range;

/// Kind of mark.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MarkKind {
    Bold,
    Italic,
    Underline,
    Strike,
    Superscript,
    Subscript,
    /// Link (target URL).
    Link(String),
    /// Font (font family name). Only one applies to a character.
    Font(String),
    /// Furigana (ruby). The range is the base characters. `alt` keeps adjacent ranges with the same reading
    /// from being joined into one, and has no other meaning.
    Ruby { text: String, alt: bool },
    /// Math (LaTeX). Applies to one [`OBJECT`] character. `display` means display math.
    Math { latex: String, display: bool },
    /// The text of a footnote. Applied to one [`OBJECT`] character. It has no number; the numbers are counted
    /// in document order when shown. Adjacent footnotes with the same text join into one range, but as with
    /// math, each character in the range is a footnote of its own.
    Footnote(String),
    /// Tate-chu-yoko (characters set side by side in one cell on manuscript paper). The number is a mark that
    /// keeps neighboring ranges from merging into one, and has no meaning. A range whose number of characters
    /// became wrong, for example by deleting, is the same as having no mark
    /// ([`Block::tcy_ranges`](crate::Block::tcy_ranges)).
    Tcy(u32),
}

/// The character that marks the place of something other than a character (math and so on) in the text.
pub const OBJECT: char = '\u{FFFC}';

impl MarkKind {
    /// A new tate-chu-yoko mark.
    pub fn tcy() -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(1);
        MarkKind::Tcy(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    pub fn math(latex: &str, display: bool) -> Self {
        // `$` separates math in exchanges with the AI, so leave no bare `$`
        let mut out = String::new();
        let mut escaped = false;
        for c in latex.trim().chars().map(|c| if matches!(c, '\n' | '\r') { ' ' } else { c }) {
            if c == '$' && !escaped {
                out.push('\\');
            }
            escaped = c == '\\' && !escaped;
            out.push(c);
        }
        MarkKind::Math { latex: out, display }
    }

    /// Makes it one line: each line break becomes one space, and spaces at both ends and characters that
    /// cannot be in the text (such as control characters) are removed.
    pub fn one_line(text: &str) -> String {
        let text: String = text.chars().filter(|c| matches!(c, '\n' | '\r') || crate::block::fits(*c)).collect();
        let lines: Vec<&str> = text.split(['\n', '\r']).map(str::trim).filter(|l| !l.is_empty()).collect();
        lines.join(" ")
    }

    /// A footnote mark. The text is made one line (line breaks become one space, and surrounding spaces are
    /// removed).
    pub fn footnote(text: &str) -> Self {
        MarkKind::Footnote(Self::one_line(text).chars().filter(|c| *c != OBJECT).collect())
    }

    /// Whether the mark stands for an object (math and so on) rather than characters.
    pub fn is_object(&self) -> bool {
        matches!(self, MarkKind::Math { .. } | MarkKind::Footnote(_))
    }

    /// Whether the mark is treated as part of the contents (written in the text the AI reads, and compared as
    /// contents on rewriting). Does not include decorations.
    pub fn is_content(&self) -> bool {
        self.is_object() || matches!(self, MarkKind::Ruby { .. })
    }

    /// Whether the mark is taken over by characters typed right after it.
    pub fn is_inherited(&self) -> bool {
        !(self.is_content() || matches!(self, MarkKind::Link(_) | MarkKind::Tcy(_)))
    }
}

/// One mark. The range is in grapheme cluster positions.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Mark {
    pub range: Range<usize>,
    pub kind: MarkKind,
}

impl Mark {
    pub fn new(kind: MarkKind, range: Range<usize>) -> Self {
        Self { range, kind }
    }
}

/// The set of marks of one block.
///
/// Always kept normalized: no empty ranges, and ranges of the same kind neither overlap nor touch (touching
/// ones are joined into one). Ordered by kind, then by starting position.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkSet(Vec<Mark>);

impl MarkSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes one from any sequence of marks (normalizing it).
    pub fn from_marks(marks: impl IntoIterator<Item = Mark>) -> Self {
        let mut s = Self(marks.into_iter().collect());
        s.normalize();
        s
    }

    pub fn iter(&self) -> impl Iterator<Item = &Mark> {
        self.0.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Ranges of the kind `kind` (normalized).
    pub fn ranges_of(&self, kind: &MarkKind) -> Vec<Range<usize>> {
        self.0
            .iter()
            .filter(|m| &m.kind == kind)
            .map(|m| m.range.clone())
            .collect()
    }

    /// Replaces all ranges of the kind `kind`.
    pub fn set_ranges(&mut self, kind: &MarkKind, ranges: &[Range<usize>]) {
        self.0.retain(|m| &m.kind != kind);
        self.0
            .extend(ranges.iter().map(|r| Mark::new(kind.clone(), r.clone())));
        self.normalize();
    }

    /// Kinds of marks on the character at position `pos` (`pos..pos+1`).
    pub fn kinds_at(&self, pos: usize) -> Vec<MarkKind> {
        let mut v: Vec<MarkKind> = self
            .0
            .iter()
            .filter(|m| m.range.start <= pos && pos < m.range.end)
            .map(|m| m.kind.clone())
            .collect();
        v.dedup();
        v
    }

    /// Whether every character of the range `r` has the kind `kind` (false for an empty range).
    pub fn covers(&self, kind: &MarkKind, r: Range<usize>) -> bool {
        !r.is_empty()
            && self
                .0
                .iter()
                .any(|m| &m.kind == kind && m.range.start <= r.start && r.end <= m.range.end)
    }

    /// Shifts for `len` characters inserted at position `at`. A mark spanning `at` is split in two
    /// (the caller decides which marks the inserted characters get).
    pub fn open_gap(&mut self, at: usize, len: usize) {
        if len == 0 {
            return;
        }
        let mut out = Vec::with_capacity(self.0.len() + 1);
        for m in self.0.drain(..) {
            let r = m.range;
            if r.end <= at {
                out.push(Mark::new(m.kind, r));
            } else if r.start >= at {
                out.push(Mark::new(m.kind, r.start + len..r.end + len));
            } else {
                out.push(Mark::new(m.kind.clone(), r.start..at));
                out.push(Mark::new(m.kind, at + len..r.end + len));
            }
        }
        self.0 = out;
        // The split marks are deliberately not normalized (there is a gap, so they do not touch)
    }

    /// Removes the range `r` and closes the gap. Returns the marks on the removed part in positions relative
    /// to `r.start`.
    pub fn remove(&mut self, r: Range<usize>) -> Vec<Mark> {
        let len = r.end - r.start;
        let mut removed = Vec::new();
        if len == 0 {
            return removed;
        }
        let mut out = Vec::with_capacity(self.0.len());
        for m in self.0.drain(..) {
            let mr = m.range;
            // Overlap with the range to remove
            let s = mr.start.max(r.start);
            let e = mr.end.min(r.end);
            if s < e {
                removed.push(Mark::new(m.kind.clone(), s - r.start..e - r.start));
            }
            let map = |p: usize| {
                if p <= r.start {
                    p
                } else if p >= r.end {
                    p - len
                } else {
                    r.start
                }
            };
            let nr = map(mr.start)..map(mr.end);
            if !nr.is_empty() {
                out.push(Mark::new(m.kind, nr));
            }
        }
        self.0 = out;
        self.normalize();
        removed
    }

    /// Adds marks written in positions relative to `at`.
    pub fn add_relative(&mut self, at: usize, marks: &[Mark]) {
        self.0.extend(
            marks
                .iter()
                .map(|m| Mark::new(m.kind.clone(), m.range.start + at..m.range.end + at)),
        );
        self.normalize();
    }

    /// Returns the marks of the range `r` in positions relative to `r.start`.
    pub fn slice(&self, r: Range<usize>) -> Vec<Mark> {
        self.0
            .iter()
            .filter_map(|m| {
                let s = m.range.start.max(r.start);
                let e = m.range.end.min(r.end);
                (s < e).then(|| Mark::new(m.kind.clone(), s - r.start..e - r.start))
            })
            .collect()
    }

    /// The largest end position (for checking).
    pub fn max_end(&self) -> usize {
        self.0.iter().map(|m| m.range.end).max().unwrap_or(0)
    }

    /// Whether it is normalized (for checking).
    pub fn is_normalized(&self) -> bool {
        let mut c = self.clone();
        c.normalize();
        c == *self
    }

    fn normalize(&mut self) {
        self.0.retain(|m| !m.range.is_empty());
        self.0
            .sort_by(|a, b| (&a.kind, a.range.start).cmp(&(&b.kind, b.range.start)));
        let mut out: Vec<Mark> = Vec::with_capacity(self.0.len());
        for m in self.0.drain(..) {
            if let Some(last) = out.last_mut()
                && last.kind == m.kind
                && m.range.start <= last.range.end
            {
                last.range.end = last.range.end.max(m.range.end);
                continue;
            }
            out.push(m);
        }
        self.0 = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold(r: Range<usize>) -> Mark {
        Mark::new(MarkKind::Bold, r)
    }

    #[test]
    fn merges_touching() {
        let s = MarkSet::from_marks([bold(0..2), bold(2..4), bold(6..6)]);
        assert_eq!(s.ranges_of(&MarkKind::Bold), vec![0..4]);
    }

    #[test]
    fn gap_splits_and_shifts() {
        let mut s = MarkSet::from_marks([bold(1..5), Mark::new(MarkKind::Italic, 6..8)]);
        s.open_gap(3, 2);
        assert_eq!(s.ranges_of(&MarkKind::Bold), vec![1..3, 5..7]);
        assert_eq!(s.ranges_of(&MarkKind::Italic), vec![8..10]);
        // Making the inserted characters bold restores the original
        s.add_relative(3, &[bold(0..2)]);
        assert_eq!(s.ranges_of(&MarkKind::Bold), vec![1..7]);
    }

    #[test]
    fn remove_returns_relative() {
        let mut s = MarkSet::from_marks([bold(1..5)]);
        let removed = s.remove(3..7);
        assert_eq!(removed, vec![bold(0..2)]);
        assert_eq!(s.ranges_of(&MarkKind::Bold), vec![1..3]);
    }
}
