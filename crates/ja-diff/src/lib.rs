//! Character-level diff for Japanese.
//!
//! The diff is taken by grapheme cluster (what a person counts as one character) with the Myers algorithm of
//! [`similar`], and changes are widened and grouped to roughly phrase level so that they read well on screen.
//! The boundaries are changes of script (hiragana that follows kanji, katakana or alphanumerics continues the
//! same phrase), punctuation, brackets and spaces. No morphological dictionary is used.
//!
//! ```
//! let d = ja_diff::diff("今日は晴れです。", "今日は雨です。");
//! assert_eq!(d.hunks.len(), 1);
//! assert_eq!(d.hunks[0].old_text, "晴れです");
//! assert_eq!(d.hunks[0].new_text, "雨です");
//! ```

use std::ops::Range;

use similar::{Algorithm, DiffTag, capture_diff_slices};
use unicode_segmentation::UnicodeSegmentation;

/// How much of the original text must change before it is treated as a rewrite of the whole paragraph
/// (default).
pub const REWRITE_RATIO: f32 = 0.6;

/// When widening to a phrase, the maximum number of characters on each side (so that a long run of hiragana
/// is not taken in whole).
pub const MAX_EXPAND: usize = 8;

/// One change. Positions are counted in grapheme clusters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// Range in the old text.
    pub old: Range<usize>,
    /// Range in the new text.
    pub new: Range<usize>,
    pub old_text: String,
    pub new_text: String,
}

impl Hunk {
    /// Whether it only deletes.
    pub fn is_delete(&self) -> bool {
        self.new.is_empty()
    }

    /// Whether it only inserts.
    pub fn is_insert(&self) -> bool {
        self.old.is_empty()
    }
}

/// Result of a diff.
#[derive(Clone, Debug, PartialEq)]
pub struct Diff {
    /// Changes grouped for display (in order).
    pub hunks: Vec<Hunk>,
    /// Changed characters as a ratio of the length of the old text (of the new text if there are only
    /// insertions).
    pub changed_ratio: f32,
    /// There are many changes, so comparing side by side is better ([`REWRITE_RATIO`] exceeded).
    pub rewrite: bool,
}

/// Kind of character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Hiragana,
    Katakana,
    Kanji,
    Alnum,
    /// Punctuation, brackets, spaces and symbols (always a boundary).
    Break,
    Other,
}

fn class(g: &str) -> Class {
    let Some(c) = g.chars().next() else {
        return Class::Other;
    };
    match c {
        'ぁ'..='ゖ' | 'ゝ' | 'ゞ' => Class::Hiragana,
        'ァ'..='ヺ' | 'ー' | 'ヽ' | 'ヾ' | 'ｦ'..='ﾟ' => Class::Katakana,
        '々' | '〆' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' => {
            Class::Kanji
        }
        '\u{20000}'..='\u{3FFFF}' => Class::Kanji,
        c if c.is_alphanumeric() => Class::Alnum,
        c if c.is_whitespace() => Class::Break,
        '、' | '。' | '，' | '．' | '・' | '！' | '？' | '!' | '?' | ',' | '.' | ':' | ';' | '：' | '；' => Class::Break,
        '「' | '」' | '『' | '』' | '（' | '）' | '(' | ')' | '［' | '］' | '[' | ']' | '【' | '】' | '〈' | '〉'
        | '《' | '》' | '〔' | '〕' | '"' | '\'' | '“' | '”' | '‘' | '’' | '…' | '‥' | '―' | '—' => Class::Break,
        _ => Class::Other,
    }
}

/// Whether there is a phrase boundary where `b` follows `a`.
fn is_break(a: &str, b: &str) -> bool {
    let (ca, cb) = (class(a), class(b));
    if ca == Class::Break || cb == Class::Break {
        return true;
    }
    if ca == cb {
        return false;
    }
    // Hiragana after kanji, katakana or alphanumerics (okurigana, particles) continues the same phrase
    !(cb == Class::Hiragana && matches!(ca, Class::Kanji | Class::Katakana | Class::Alnum))
}

/// Character-level changes (not including the equal parts around them).
fn raw_hunks(old: &[&str], new: &[&str]) -> Vec<(Range<usize>, Range<usize>)> {
    let mut out: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for op in capture_diff_slices(Algorithm::Myers, old, new) {
        let (tag, o, n) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            continue;
        }
        // Join adjacent changes
        if let Some(last) = out.last_mut()
            && last.0.end == o.start
            && last.1.end == n.start
        {
            last.0.end = o.end;
            last.1.end = n.end;
            continue;
        }
        out.push((o, n));
    }
    out
}

/// Takes the diff of two texts and groups it to roughly phrase level for display.
pub fn diff(old: &str, new: &str) -> Diff {
    let og: Vec<&str> = old.graphemes(true).collect();
    let ng: Vec<&str> = new.graphemes(true).collect();
    let raw = raw_hunks(&og, &ng);
    let changed: usize = raw.iter().map(|(o, n)| o.len().max(n.len())).sum();
    let base = og.len().max(1);
    let changed_ratio = if og.is_empty() {
        if ng.is_empty() { 0.0 } else { 1.0 }
    } else {
        changed as f32 / base as f32
    };

    // Widen into the equal parts on both sides, up to phrase boundaries. The equal parts have the same
    // characters in both texts, so decide the width on the old text and widen the new text by the same number
    // of characters
    let mut hunks: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for (o, n) in raw {
        let first_changed = og.get(o.start).or_else(|| ng.get(n.start)).copied();
        let last_changed = if o.is_empty() { ng.get(n.end.wrapping_sub(1)) } else { og.get(o.end - 1) }.copied();
        let mut left = 0;
        while left < MAX_EXPAND && o.start > left && n.start > left {
            let a = og[o.start - left - 1];
            let b = if left == 0 { first_changed.unwrap_or("") } else { og[o.start - left] };
            if b.is_empty() || is_break(a, b) {
                break;
            }
            left += 1;
        }
        let mut right = 0;
        while right < MAX_EXPAND && o.end + right < og.len() && n.end + right < ng.len() {
            let a = if right == 0 { last_changed.unwrap_or("") } else { og[o.end + right - 1] };
            let b = og[o.end + right];
            if a.is_empty() || is_break(a, b) {
                break;
            }
            right += 1;
        }
        let o2 = o.start - left..o.end + right;
        let n2 = n.start - left..n.end + right;
        // If the widened result overlaps or touches the previous change, join them
        if let Some(last) = hunks.last_mut()
            && o2.start <= last.0.end
        {
            last.0.end = last.0.end.max(o2.end);
            last.1.end = last.1.end.max(n2.end);
            continue;
        }
        hunks.push((o2, n2));
    }
    let hunks = hunks
        .into_iter()
        .map(|(o, n)| Hunk {
            old_text: og[o.clone()].concat(),
            new_text: ng[n.clone()].concat(),
            old: o,
            new: n,
        })
        .collect();
    Diff {
        hunks,
        changed_ratio,
        rewrite: changed_ratio > REWRITE_RATIO,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(d: &Diff) -> Vec<(&str, &str)> {
        d.hunks.iter().map(|h| (h.old_text.as_str(), h.new_text.as_str())).collect()
    }

    #[test]
    fn same_text_has_no_hunks() {
        let d = diff("吾輩は猫である。", "吾輩は猫である。");
        assert!(d.hunks.is_empty());
        assert_eq!(d.changed_ratio, 0.0);
        assert!(!d.rewrite);
    }

    #[test]
    fn expands_to_phrase() {
        // Even a one-character change (晴→雨, with れ removed) is shown as 「晴れです」→「雨です」
        let d = diff("今日は晴れです。", "今日は雨です。");
        assert_eq!(pairs(&d), vec![("晴れです", "雨です")]);
        assert_eq!(d.hunks[0].old, 3..7);
        assert_eq!(d.hunks[0].new, 3..6);
    }

    #[test]
    fn stops_at_punctuation_and_brackets() {
        let d = diff("彼は「走る」と言った。", "彼は「歩く」と言った。");
        assert_eq!(pairs(&d), vec![("走る", "歩く")]);
        let d = diff("一、二、三。", "一、弐、三。");
        assert_eq!(pairs(&d), vec![("二", "弐")]);
    }

    #[test]
    fn okurigana_stays_with_kanji() {
        // A change in the okurigana alone is shown together with its kanji
        let d = diff("書きます", "書けます");
        assert_eq!(pairs(&d), vec![("書きます", "書けます")]);
    }

    #[test]
    fn insert_and_delete() {
        let d = diff("猫である。", "猫である。名前はまだ無い。");
        assert_eq!(d.hunks.len(), 1);
        assert!(d.hunks[0].is_insert());
        assert_eq!(d.hunks[0].new_text, "名前はまだ無い。");
        let d = diff("とても大きな犬", "大きな犬");
        assert_eq!(pairs(&d), vec![("とても", "")]);
        assert!(d.hunks[0].is_delete());
    }

    #[test]
    fn separate_changes_stay_separate() {
        let d = diff("東京へ行く。大阪へ戻る。", "京都へ行く。神戸へ戻る。");
        assert_eq!(pairs(&d), vec![("東京へ", "京都へ"), ("大阪へ", "神戸へ")]);
    }

    #[test]
    fn rewrite_when_mostly_changed() {
        let d = diff("今日は晴れです。", "明日の天気は雨の予報だ。");
        assert!(d.rewrite);
        assert!(!diff("今日は晴れです。", "今日は雨です。").rewrite);
    }

    #[test]
    fn graphemes_are_not_split() {
        // Combining characters (か+゛) and emoji variants count as one character
        let d = diff("か\u{3099}き", "か\u{3099}く");
        assert_eq!(d.hunks[0].old.len() + d.hunks[0].new.len(), 4);
        let d = diff("👍🏽です", "👍です");
        assert_eq!(d.hunks.len(), 1);
        // The emoji is replaced as one character including its skin tone modifier (not a deletion of the
        // modifier alone)
        assert_eq!(d.hunks[0].old_text, "👍🏽");
        assert_eq!(d.hunks[0].new_text, "👍");
    }

    #[test]
    fn latin_words() {
        let d = diff("Rust で書く", "Rust と書く");
        assert_eq!(pairs(&d), vec![("で", "と")]);
    }
}
