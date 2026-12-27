//! Computes positions in grapheme clusters (the unit users perceive as one character).
//!
//! All character positions in the document model are counted in grapheme clusters, so emoji and combining
//! characters do not shift them.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// Number of grapheme clusters.
pub fn grapheme_len(s: &str) -> usize {
    s.graphemes(true).count()
}

/// Byte position of grapheme position `g`. If `g` equals the number of characters, the end (`s.len()`).
/// `None` if out of range.
pub fn byte_offset(s: &str, g: usize) -> Option<usize> {
    if g == 0 {
        return Some(0);
    }
    let mut n = 0;
    for (i, _) in s.grapheme_indices(true) {
        if n == g {
            return Some(i);
        }
        n += 1;
    }
    (n == g).then_some(s.len())
}

/// Sequence of grapheme clusters.
pub fn graphemes(s: &str) -> Vec<&str> {
    s.graphemes(true).collect()
}

/// Number of grapheme clusters that start before byte position `b` (the cluster containing `b` is not
/// counted).
pub fn grapheme_index(s: &str, b: usize) -> usize {
    s.grapheme_indices(true).take_while(|(i, _)| *i < b).count()
}

/// Whether the byte position `b` is a border between letters (including both ends).
pub fn is_boundary(s: &str, b: usize) -> bool {
    b == s.len() || s.grapheme_indices(true).any(|(i, _)| i == b)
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
}
