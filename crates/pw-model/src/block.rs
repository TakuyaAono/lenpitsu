//! Blocks (headings, paragraphs, list items).

use std::fmt;
use std::ops::Range;

use crate::marks::{Mark, MarkSet};
use crate::text;

/// ID of a block. Unique within the document and never changes after creation. Used as it is for `target_id`
/// in MCP and for the `id` attribute in the XHTML of the reflowable version.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(String);

impl BlockId {
    /// Makes one from a string. Only those usable as an XML `id` (starting with a letter or `_`, followed by
    /// alphanumerics, `_`, `-` and `.`).
    pub fn new(s: impl Into<String>) -> Option<Self> {
        let s = s.into();
        let mut cs = s.chars();
        let ok = matches!(cs.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
            && cs.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
        ok.then_some(Self(s))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BlockId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Kind of block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockKind {
    Paragraph,
    /// Heading. Levels 1 to 6.
    Heading(u8),
    /// List item. `depth` is the nesting depth (0 is the outermost).
    ListItem { ordered: bool, depth: u8 },
    /// A paragraph in a table cell.
    Cell(crate::Cell),
    /// A picture (the text is empty; the contents are in [`BlockAttrs::picture`]).
    Picture,
    /// The table of contents (its text is empty; the contents are made from the headings of the document).
    Toc(crate::Toc),
}

impl BlockKind {
    /// Characters put at the start of an ID (a hint of the kind at creation; changing the kind does not
    /// change the ID).
    pub fn id_prefix(self) -> &'static str {
        match self {
            BlockKind::Paragraph => "p",
            BlockKind::Heading(_) => "h",
            BlockKind::ListItem { .. } => "li",
            BlockKind::Cell(_) => "c",
            BlockKind::Picture => "img",
            BlockKind::Toc(_) => "toc",
        }
    }

    pub fn is_valid(self) -> bool {
        match self {
            BlockKind::Heading(l) => (1..=6).contains(&l),
            BlockKind::ListItem { depth, .. } => depth < 9,
            BlockKind::Cell(c) => c.rows > 0 && c.cols > 0,
            BlockKind::Toc(t) => (1..=3).contains(&t.depth),
            BlockKind::Paragraph | BlockKind::Picture => true,
        }
    }
}

/// Attributes of a block.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BlockAttrs {
    pub kind: BlockKind,
    /// Style name (`class` in the reflowable version).
    pub style: Option<String>,
    /// Whether the AI cannot rewrite the block (`protected_ids`).
    pub protected: bool,
    /// The page breaks before this paragraph. To read it, use
    /// [`Document::page_break_at`](crate::Document::page_break_at).
    pub break_before: bool,
    /// Contents of a picture. Present only when `kind` is [`BlockKind::Picture`].
    pub picture: Option<crate::Picture>,
}

impl BlockAttrs {
    pub fn new(kind: BlockKind) -> Self {
        Self {
            kind,
            style: None,
            protected: false,
            break_before: false,
            picture: None,
        }
    }

    /// Attributes of a picture paragraph.
    pub fn picture(p: crate::Picture) -> Self {
        Self { picture: Some(p), ..Self::new(BlockKind::Picture) }
    }

    /// Whether the value of the kind is valid, and only picture paragraphs have a picture.
    pub(crate) fn is_valid(&self) -> bool {
        self.kind.is_valid() && (self.kind == BlockKind::Picture) == self.picture.is_some()
    }
}

/// A block. The text is held as one string and ranges of marks (no line breaks).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub id: BlockId,
    pub attrs: BlockAttrs,
    text: String,
    /// Number of characters (counting is costly, so it is kept with the text).
    len: usize,
    marks: MarkSet,
}

impl Block {
    /// Creates one. Line breaks in the text are removed (blocks express the separation of paragraphs).
    pub fn new(id: BlockId, attrs: BlockAttrs, text: &str) -> Self {
        let text = strip_newlines(text);
        Self {
            id,
            attrs,
            len: text::grapheme_len(&text),
            text,
            marks: MarkSet::new(),
        }
    }

    pub fn with_marks(mut self, marks: impl IntoIterator<Item = Mark>) -> Self {
        let len = self.len();
        self.marks = MarkSet::from_marks(marks.into_iter().map(|mut m| {
            m.range.end = m.range.end.min(len);
            m.range.start = m.range.start.min(m.range.end);
            m
        }));
        self
    }

    pub fn kind(&self) -> BlockKind {
        self.attrs.kind
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The contents, if it is a picture paragraph.
    pub fn picture(&self) -> Option<&crate::Picture> {
        self.attrs.picture.as_ref()
    }

    /// Whether there is no text, picture or table of contents.
    pub fn is_blank(&self) -> bool {
        self.is_empty() && !self.is_whole()
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.attrs.is_valid() && (!self.is_whole() || self.is_empty())
    }

    pub fn marks(&self) -> &MarkSet {
        &self.marks
    }

    /// Ranges of characters set side by side in one cell (from the front). Only those of 2 or 3 characters
    /// that contain no objects and do not cut a furigana range in the middle.
    pub fn tcy_ranges(&self) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = Vec::new();
        for m in self.marks.iter().filter(|m| matches!(m.kind, crate::MarkKind::Tcy(_))) {
            if self.can_tcy(&m.range) && out.iter().all(|r| m.range.end <= r.start || r.end <= m.range.start) {
                out.push(m.range.clone());
            }
        }
        out.sort_by_key(|r| r.start);
        out
    }

    /// Whether `r` can be set side by side in one cell.
    pub fn can_tcy(&self, r: &Range<usize>) -> bool {
        let inside = |at: usize| r.start < at && at < r.end;
        (2..=3).contains(&r.len())
            && text::slice(&self.text, r.clone()).is_some_and(|t| !t.contains([crate::OBJECT, '\n', '\t']))
            && !self.marks.iter().any(|m| matches!(m.kind, crate::MarkKind::Ruby { .. }) && (inside(m.range.start) || inside(m.range.end)))
    }

    /// Whether it is plain text only, without objects such as math and without furigana.
    pub fn is_plain(&self) -> bool {
        !self.marks.iter().any(|m| m.kind.is_content())
    }

    /// Text shown to the AI (with math and furigana written as characters too; for a picture, the
    /// description).
    pub fn source(&self) -> String {
        if let Some(p) = self.picture() {
            return p.alt.clone();
        }
        crate::Source::of(self).text
    }

    /// The text as characters only, for the list of headings and so on (math as LaTeX, without furigana and
    /// footnotes).
    pub fn label(&self) -> String {
        if !self.text.contains(crate::OBJECT) {
            return self.text.clone();
        }
        crate::text::graphemes(&self.text).iter().enumerate().map(|(i, g)| self.shown_at(i, g)).collect()
    }

    /// The math at character `at` (LaTeX, and whether it is display math).
    pub fn math_at(&self, at: usize) -> Option<(&str, bool)> {
        self.marks.iter().find_map(|m| match &m.kind {
            crate::MarkKind::Math { latex, display } if m.range.contains(&at) => Some((latex.as_str(), *display)),
            _ => None,
        })
    }

    /// The character `g` at `at`, in a form shown with characters only (math as LaTeX, without footnotes).
    pub fn shown_at<'a>(&'a self, at: usize, g: &'a str) -> &'a str {
        if !g.starts_with(crate::OBJECT) {
            return g;
        }
        self.math_at(at).map_or(if self.footnote_at(at).is_some() { "" } else { g }, |m| m.0)
    }

    /// The text of the footnote at character `at`.
    pub fn footnote_at(&self, at: usize) -> Option<&str> {
        self.marks.iter().find_map(|m| match &m.kind {
            crate::MarkKind::Footnote(t) if m.range.contains(&at) => Some(t.as_str()),
            _ => None,
        })
    }

    /// Positions and texts of the footnotes (from the start).
    pub fn footnotes(&self) -> Vec<(usize, &str)> {
        let mut v: Vec<(usize, &str)> = Vec::new();
        for m in self.marks.iter() {
            if let crate::MarkKind::Footnote(t) = &m.kind {
                v.extend(m.range.clone().map(|at| (at, t.as_str())));
            }
        }
        v.sort_by_key(|x| x.0);
        v
    }

    /// Whether the paragraph has just one formula and it is display math.
    pub fn display_math(&self) -> Option<&str> {
        let mut cs = self.text.chars();
        if (cs.next(), cs.next()) != (Some(crate::OBJECT), None) {
            return None;
        }
        self.marks.iter().find_map(|m| match &m.kind {
            crate::MarkKind::Math { latex, display: true } => Some(latex.as_str()),
            _ => None,
        })
    }

    /// Number of characters (grapheme clusters).
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Inserts `s` at position `at`. If the inserted characters would join a neighboring character into one
    /// (such as when inserting only a combining character), positions would go wrong, so nothing is done and
    /// `None` is returned.
    pub(crate) fn insert(&mut self, at: usize, s: &str, marks: &[Mark]) -> Option<()> {
        let b = text::byte_offset(&self.text, at)?;
        let n = text::grapheme_len(s);
        self.text.insert_str(b, s);
        // The number of letters alone is not enough: with halves of flags in a row, for example, it can stay
        // the same although the borders have shifted
        if !text::is_boundary(&self.text, b) || !text::is_boundary(&self.text, b + s.len()) {
            self.text.replace_range(b..b + s.len(), "");
            return None;
        }
        self.len += n;
        self.marks.open_gap(at, n);
        self.marks.add_relative(at, marks);
        Some(())
    }

    /// Removes the range `r` and returns the removed string and marks (relative positions). If the removal
    /// would join the neighboring characters into one, nothing is done and `None` is returned.
    pub(crate) fn remove(&mut self, r: Range<usize>) -> Option<(String, Vec<Mark>)> {
        let br = text::byte_range(&self.text, r.clone())?;
        let removed: String = self.text.drain(br.clone()).collect();
        if !text::is_boundary(&self.text, br.start) {
            self.text.insert_str(br.start, &removed);
            return None;
        }
        self.len -= r.end - r.start;
        let marks = self.marks.remove(r);
        Some((removed, marks))
    }

    pub(crate) fn marks_mut(&mut self) -> &mut MarkSet {
        &mut self.marks
    }
}

/// Removes line breaks and characters that cannot be written in XML (control characters and so on). Tabs
/// stay.
pub(crate) fn strip_newlines(s: &str) -> String {
    s.chars().filter(|c| fits(*c)).collect()
}

/// Whether the character can be in the text. When counting the positions of formatting, characters that
/// cannot are removed first (removing them later would shift the positions).
pub fn fits(c: char) -> bool {
    c == '\t' || !(c < ' ' || matches!(c, '\u{FFFE}' | '\u{FFFF}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_id_rules() {
        assert!(BlockId::new("p_01JX4").is_some());
        assert!(BlockId::new("1abc").is_none());
        assert!(BlockId::new("a b").is_none());
        assert!(BlockId::new("").is_none());
    }

    /// The remembered number of characters matches the text after inserting, deleting and being refused.
    #[test]
    fn length_follows_the_text() {
        let mut b = Block::new(BlockId::new("p").unwrap(), BlockAttrs::new(BlockKind::Paragraph), "か\nき👨‍👩‍👧");
        let same = |b: &Block, n| assert_eq!((b.len(), text::grapheme_len(b.text())), (n, n));
        same(&b, 3);
        assert!(b.insert(1, "がぎ", &[]).is_some());
        same(&b, 5);
        assert!(b.insert(1, "\u{3099}", &[]).is_none());
        same(&b, 5);
        assert!(b.remove(1..4).is_some());
        same(&b, 2);
        assert!(b.remove(0..9).is_none());
        same(&b, 2);
    }
}
