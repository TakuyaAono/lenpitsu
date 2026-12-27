//! Computes positions in grapheme clusters (the unit users perceive as one character).
//!
//! All character positions in the document model are counted in grapheme clusters, so emoji and combining
//! characters do not shift them.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::OBJECT;

/// The grapheme clusters, and the byte positions where they start.
///
/// The mark of a formula or a footnote ([`OBJECT`]) is always one character on its own. By the rules of
/// Unicode, a combining mark right after it (a voiced sound mark, a skin tone and so on) would merge with it
/// into one character, and could then not be put in after it.
fn units(s: &str) -> impl Iterator<Item = (usize, &str)> {
    s.split_inclusive(OBJECT).scan(0, |at, part| Some((std::mem::replace(at, *at + part.len()), part))).flat_map(|(at, part)| {
        let (head, mark) = part.split_at(part.strip_suffix(OBJECT).map_or(part.len(), str::len));
        let mark = (!mark.is_empty()).then_some((at + head.len(), mark));
        head.grapheme_indices(true).map(move |(i, g)| (at + i, g)).chain(mark)
    })
}

/// Number of grapheme clusters.
pub fn grapheme_len(s: &str) -> usize {
    units(s).count()
}

/// Byte position of grapheme position `g`. If `g` equals the number of characters, the end (`s.len()`).
/// `None` if out of range.
pub fn byte_offset(s: &str, g: usize) -> Option<usize> {
    if g == 0 {
        return Some(0);
    }
    let mut n = 0;
    for (i, _) in units(s) {
        if n == g {
            return Some(i);
        }
        n += 1;
    }
    (n == g).then_some(s.len())
}

/// Sequence of grapheme clusters.
pub fn graphemes(s: &str) -> Vec<&str> {
    units(s).map(|(_, g)| g).collect()
}

/// Number of grapheme clusters that start before byte position `b` (the cluster containing `b` is not
/// counted).
pub fn grapheme_index(s: &str, b: usize) -> usize {
    units(s).take_while(|(i, _)| *i < b).count()
}

/// Whether the byte position `b` is a border between letters (including both ends).
pub fn is_boundary(s: &str, b: usize) -> bool {
    b == s.len() || units(s).any(|(i, _)| i == b)
}

/// Turns a range of graphemes into a range of bytes.
pub fn byte_range(s: &str, r: Range<usize>) -> Option<Range<usize>> {
    if r.start > r.end {
        return None;
    }
    Some(byte_offset(s, r.start)?..byte_offset(s, r.end)?)
}

/// Substring for a range of graphemes.
pub fn slice(s: &str, r: Range<usize>) -> Option<&str> {
    byte_range(s, r).map(|b| &s[b])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphemes() {
        // が (with a combining voiced sound mark) and the family emoji are one character each
        let s = "か\u{3099}あ👨\u{200d}👩\u{200d}👧b";
        assert_eq!(grapheme_len(s), 4);
        assert_eq!(slice(s, 1..3), Some("あ👨\u{200d}👩\u{200d}👧"));
        assert_eq!(byte_offset(s, 4), Some(s.len()));
        assert_eq!(byte_offset(s, 5), None);
        let b = byte_offset(s, 2).unwrap();
        assert_eq!(grapheme_index(s, b), 2);
        // For a byte position in the middle of a cluster, that cluster is not counted
        assert_eq!(grapheme_index(s, b + 1), 3);
    }

    /// A combining mark right after the mark of an object does not merge with it.
    #[test]
    fn objects_stand_alone() {
        let s = "か\u{fffc}\u{3099}\u{3099}い\u{fffc}\u{fffc}\u{fe0f}";
        assert_eq!(super::graphemes(s), ["か", "\u{fffc}", "\u{3099}\u{3099}", "い", "\u{fffc}", "\u{fffc}", "\u{fe0f}"]);
        assert_eq!(grapheme_len(s), 7);
        assert!(is_boundary(s, 6) && !is_boundary(s, 9) && is_boundary(s, s.len()));
        assert_eq!((byte_offset(s, 2), grapheme_index(s, 6)), (Some(6), 2));
        assert_eq!((grapheme_len(""), super::graphemes("").len()), (0, 0));
    }
}
