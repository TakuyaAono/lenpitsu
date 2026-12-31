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

/// Whether it is a letter of a language like English that separates words with spaces (including accented
/// letters).
fn is_latin(g: &str) -> bool {
    g.chars().next().is_some_and(|c| c.is_alphabetic() && c < '\u{250}')
}

/// Whether the characters are inside an English word. The apostrophe in don't and o'clock also counts as part
/// of the word.
fn in_word(a: &str, b: &str) -> bool {
    let mark = |g: &str| matches!(g, "'" | "’");
    is_latin(a) && (is_latin(b) || mark(b)) || mark(a) && is_latin(b)
}

/// Whether there is a phrase boundary where `b` follows `a`.
fn is_break(a: &str, b: &str) -> bool {
    if in_word(a, b) {
        return false;
    }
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
    diff_by(old, new, MAX_EXPAND)
}

/// [`diff`] that widens by up to `max_expand` characters on each side. With 0, only the characters that
/// changed.
pub fn diff_by(old: &str, new: &str, max_expand: usize) -> Diff {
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
    // of characters. Positions in the two texts do not correspond inside a neighboring change, so widen only
    // within the equal part (when it is used up to the end, join with the neighboring change)
    let goes_on = |k: usize, a: &str, b: &str| k < max_expand || max_expand > 0 && in_word(a, b);
    let mut hunks: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for (i, (o, n)) in raw.iter().cloned().enumerate() {
        let same_before = o.start - if i == 0 { 0 } else { raw[i - 1].0.end };
        let same_after = raw.get(i + 1).map_or(og.len(), |next| next.0.start) - o.end;
        let first_changed = og.get(o.start).or_else(|| ng.get(n.start)).copied();
        let last_changed = if o.is_empty() { ng.get(n.end.wrapping_sub(1)) } else { og.get(o.end - 1) }.copied();
        let mut left = 0;
        while left < same_before {
            let a = og[o.start - left - 1];
            let b = if left == 0 { first_changed.unwrap_or("") } else { og[o.start - left] };
            // If it is in the middle of an English word in either text, extend to the start of the word
            let word = left == 0 && max_expand > 0 && [og.get(o.start), ng.get(n.start)].into_iter().flatten().any(|c| in_word(a, c));
            if !word && (b.is_empty() || is_break(a, b) || !goes_on(left, a, b)) {
                break;
            }
            left += 1;
        }
        let mut right = 0;
        while right < same_after {
            let a = if right == 0 { last_changed.unwrap_or("") } else { og[o.end + right - 1] };
            let b = og[o.end + right];
            let last = |t: &[&str]| t.last().is_some_and(|c| in_word(c, b));
            let word = right == 0 && max_expand > 0 && (last(&og[..o.end]) || last(&ng[..n.end]));
            if !word && (a.is_empty() || is_break(a, b) || !goes_on(right, a, b)) {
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

    /// Outside the changes the two texts have the same characters, and the ranges are in order and do not
    /// overlap.
    fn check(old: &str, new: &str) {
        let (og, ng): (Vec<&str>, Vec<&str>) = (old.graphemes(true).collect(), new.graphemes(true).collect());
        let (mut o, mut n) = (0, 0);
        for h in &diff(old, new).hunks {
            assert!(o <= h.old.start && n <= h.new.start, "範囲が重なる: {old} → {new}");
            assert_eq!(og[o..h.old.start], ng[n..h.new.start], "{old} → {new}");
            (o, n) = (h.old.end, h.new.end);
        }
        assert_eq!(og[o..], ng[n..], "{old} → {new}");
    }

    #[test]
    fn expansion_stays_inside_the_unchanged_text() {
        let d = diff("添削してもらいながら仕上げるためのワープロです。", "添削してもらえるワープロです。");
        assert_eq!(pairs(&d), vec![("添削してもらいながら仕上げるための", "添削してもらえる")]);
        check("finishing your writing while an AI edits it", "that lets an AI edit your writing");
        // Tries many pairs of short texts with mixed scripts, using random numbers from a fixed seed
        let letters: Vec<&str> = "あいるの漢字アロab 。".graphemes(true).collect();
        let mut seed = 1u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for _ in 0..20_000 {
            let mut text = || (0..next(16)).map(|_| letters[next(letters.len())]).collect::<String>();
            check(&text(), &text());
        }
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

    /// The color does not split in the middle of an English word. Long words and words with an apostrophe are
    /// kept whole.
    #[test]
    fn latin_words_are_whole() {
        for (old, new, want) in [
            ("at two o'clock", "at two of them", vec![("o'clock", "of them")]),
            ("I don’t know", "I didn’t know", vec![("don’t", "didn’t")]),
            ("the internationalization of", "the internationalizing of", vec![("internationalization", "internationalizing")]),
            ("we go on now", "we gone now", vec![("go on", "gone")]),
            ("a café here", "a cafés here", vec![("café", "cafés")]),
        ] {
            assert_eq!(pairs(&diff(old, new)), want, "{old}");
            check(old, new);
        }
        // The edge of an English word does not spread to the word next to the changed characters
        assert_eq!(pairs(&diff("red cat", "red dog")), vec![("cat", "dog")]);
        // Check with random numbers from a fixed seed that the edges of changes are never in the middle of an
        // English word
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let letters = ["a", "b", "o", "n", "'", " ", " ", "。"];
        for _ in 0..20_000 {
            let mut text = || (0..next(24)).map(|_| letters[next(letters.len())]).collect::<String>();
            let (old, new) = (text(), text());
            check(&old, &new);
            let (og, ng): (Vec<&str>, Vec<&str>) = (old.graphemes(true).collect(), new.graphemes(true).collect());
            for h in diff(&old, &new).hunks {
                for (g, r) in [(&og, &h.old), (&ng, &h.new)] {
                    let split = |at: usize| !r.is_empty() && at > 0 && at < g.len() && is_latin(g[at - 1]) && is_latin(g[at]);
                    assert!(!split(r.start) && !split(r.end), "{old} → {new}: {h:?}");
                }
            }
        }
    }

    #[test]
    fn latin_words() {
        let d = diff("Rust で書く", "Rust と書く");
        assert_eq!(pairs(&d), vec![("で", "と")]);
    }
}
