//! Finds and replaces characters in the text (the UI is `find_panel` of `postword`).

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use pw_model::{Block, BlockId, Document, IdGen, Mark, MarkKind, ModelError, Op, Selection, Session, Transaction, ruby_mark, text};

use crate::edit;

/// How to search. All are false at first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Distinguishes upper and lower case.
    pub case: bool,
    /// Distinguishes full width and half width.
    pub width: bool,
    /// Also searches the readings of furigana.
    pub reading: bool,
}

/// A place found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub block: BlockId,
    /// Range in the text (the base characters, if found by the reading).
    pub range: Range<usize>,
    /// The reading and the range within it, if found by the reading.
    pub reading: Option<(String, Range<usize>)>,
}

impl Hit {
    /// Order within the same paragraph.
    pub fn order(&self) -> (usize, usize) {
        (self.range.start, self.reading.as_ref().map_or(0, |r| r.1.start + 1))
    }
}

/// Full-width forms of the half-width katakana and symbols (U+FF61 to U+FF9F).
const WIDE_KANA: &str = "。「」、・ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン゛゜";

fn widen(c: char) -> char {
    match c {
        '\u{FF61}'..='\u{FF9F}' => WIDE_KANA.chars().nth(c as usize - 0xFF61).unwrap_or(c),
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        '\u{3000}' => ' ',
        _ => c,
    }
}

/// One character that is a kana with a voiced or semi-voiced mark.
fn voiced(base: char, half: bool) -> Option<char> {
    let next = |n: u32| char::from_u32(base as u32 + n);
    // Hiragana is looked up in the order of katakana
    let k = if ('ぁ'..='ゖ').contains(&base) { char::from_u32(base as u32 + 0x60)? } else { base };
    match (k, half) {
        ('ハ' | 'ヒ' | 'フ' | 'ヘ' | 'ホ', true) => next(2),
        (_, true) => None,
        ('ウ', false) => Some(if k == base { 'ヴ' } else { 'ゔ' }),
        ('ワ', false) if k == base => Some('ヷ'),
        ('ヲ', false) if k == base => Some('ヺ'),
        _ if "カキクケコサシスセソタチツテトハヒフヘホ".contains(k) => next(1),
        _ => None,
    }
}

/// The form used for comparison. Characters are combined only within one grapheme cluster, so the result is
/// the same when made for each cluster separately.
fn fold(s: &str, o: Options, out: &mut String) {
    let mut last: Option<char> = None;
    for raw in s.chars() {
        let c = if o.width { raw } else { widen(raw) };
        let mark = match raw {
            '\u{3099}' => Some(false),
            '\u{309A}' => Some(true),
            '\u{FF9E}' if !o.width => Some(false),
            '\u{FF9F}' if !o.width => Some(true),
            _ => None,
        };
        if let (Some(half), Some(base)) = (mark, last)
            && let Some(v) = voiced(base, half)
        {
            out.pop();
            out.push(v);
            last = None;
            continue;
        }
        if o.case {
            out.push(c);
        } else {
            out.extend(c.to_lowercase());
        }
        last = Some(c);
    }
}

fn folded(s: &str, o: Options) -> String {
    let mut out = String::with_capacity(s.len());
    fold(s, o, &mut out);
    out
}

/// Whether they are the same character (ignoring case and width).
pub(crate) fn same_letter(a: &str, b: &str) -> bool {
    a == b || folded(a, Options::default()) == folded(b, Options::default())
}

/// Matches in `s`, returned as ranges of grapheme clusters. Those that start or end in the middle of a
/// character are left out.
fn matches(s: &str, word: &str, o: Options, buf: &mut String) -> Vec<Range<usize>> {
    buf.clear();
    fold(s, o, buf);
    if word.is_empty() || !buf.contains(word) {
        return Vec::new();
    }
    // Where each grapheme cluster starts in the form for comparison
    let mut starts = Vec::new();
    let mut again = String::with_capacity(buf.len());
    for g in text::graphemes(s) {
        starts.push(again.len());
        fold(g, o, &mut again);
    }
    starts.push(again.len());
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = again[from..].find(word).map(|i| i + from) {
        let end = i + word.len();
        if let (Ok(a), Ok(b)) = (starts.binary_search(&i), starts.binary_search(&end)) {
            out.push(a..b);
            from = end;
        } else {
            from = i + again[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

fn is_ruby(m: &Mark) -> bool {
    matches!(m.kind, MarkKind::Ruby { .. })
}

/// Furigana of the paragraph (from the front).
fn readings(b: &Block) -> Vec<(Range<usize>, String)> {
    let mut v: Vec<_> = b
        .marks()
        .iter()
        .filter_map(|m| match &m.kind {
            MarkKind::Ruby { text, .. } => Some((m.range.clone(), text.clone())),
            _ => None,
        })
        .collect();
    v.sort_by_key(|r| r.0.start);
    v
}

fn in_block(b: &Block, word: &str, o: Options, buf: &mut String) -> Vec<Hit> {
    let hit = |range, reading| Hit { block: b.id.clone(), range, reading };
    let notes: Vec<usize> = b.footnotes().iter().map(|n| n.0).collect();
    let mut out: Vec<Hit> = if notes.is_empty() {
        matches(b.text(), word, o, buf).into_iter().map(|r| hit(r, None)).collect()
    } else {
        // Skips footnote numbers when searching. The range includes the numbers in between
        let (at, letters): (Vec<usize>, Vec<&str>) = text::graphemes(b.text()).into_iter().enumerate().filter(|(i, _)| !notes.contains(i)).unzip();
        matches(&letters.concat(), word, o, buf).into_iter().map(|r| hit(at[r.start]..at[r.end - 1] + 1, None)).collect()
    };
    if o.reading && b.marks().iter().any(is_ruby) {
        let body = out.len();
        for (r, t) in readings(b) {
            // A place also found in the base characters counts as one
            if out[..body].iter().any(|h| h.range.start < r.end && r.start < h.range.end) {
                continue;
            }
            for part in matches(&t, word, o, buf) {
                out.push(hit(r.clone(), Some((t.clone(), part))));
            }
        }
        out.sort_by_key(Hit::order);
    }
    out
}

/// Remembers the results per paragraph, and searches again only the paragraphs that changed.
#[derive(Default)]
pub struct Finder {
    word: String,
    options: Options,
    seen: HashMap<BlockId, (u64, Vec<Hit>)>,
}

impl Finder {
    /// Discards what was remembered, when the document is changed for another.
    pub fn clear(&mut self) {
        self.seen.clear();
    }

    /// Every place found, in the order of the text.
    pub fn find(&mut self, doc: &Document, word: &str, options: Options) -> Vec<Hit> {
        if self.word != word || self.options != options {
            self.seen.clear();
            self.word = word.to_string();
            self.options = options;
        }
        let key = folded(word, options);
        if key.is_empty() || word.contains(pw_model::OBJECT) {
            return Vec::new();
        }
        let mut seen = std::mem::take(&mut self.seen);
        let (mut buf, mut out) = (String::new(), Vec::new());
        for b in doc.blocks() {
            let rev = doc.changed_at(&b.id);
            let hits = match seen.remove(&b.id) {
                Some((r, h)) if r == rev => h,
                _ => in_block(b, &key, options, &mut buf),
            };
            out.extend(hits.iter().cloned());
            self.seen.insert(b.id.clone(), (rev, hits));
        }
        out
    }
}

/// Result of replacing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Replaced {
    pub count: usize,
    /// Number of furigana removed because the base characters changed.
    pub rubies: usize,
    /// Number of places where the text could not go in because it would join the characters beside it.
    pub refused: usize,
}

/// Ops that replace the `hits` (from the front) in one paragraph.
fn replace_ops(b: &Block, hits: &[&Hit], with: &str) -> Result<(Vec<Op>, Replaced), ModelError> {
    let (mut ops, mut done) = (Vec::new(), Replaced::default());
    let mut rubies = readings(b);
    let had = rubies.clone();
    let new = text::graphemes(with);
    for h in hits.iter().rev() {
        let Some((reading, part)) = &h.reading else { continue };
        if text::slice(reading, part.clone()) == Some(with) {
            continue;
        }
        if let Some(r) = rubies.iter_mut().find(|r| r.0 == h.range)
            && let Some(p) = text::byte_range(&r.1, part.clone())
        {
            r.1.replace_range(p, with);
            done.count += 1;
        }
    }
    rubies.retain(|r| !r.1.trim().is_empty());

    // All the furigana are removed first and added again after the characters are replaced (so that they do
    // not split or merge)
    let set = |marks: &[Mark], on: bool| -> Vec<Op> {
        let set = pw_model::MarkSet::from_marks(marks.to_vec());
        let mut kinds: Vec<_> = marks.iter().map(|m| m.kind.clone()).collect();
        kinds.sort();
        kinds.dedup();
        let one = |kind: MarkKind| {
            let (none, all) = (Vec::new(), set.ranges_of(&kind));
            let (before, after) = if on { (none, all) } else { (all, none) };
            Op::SetMarks { block: b.id.clone(), kind, before, after }
        };
        kinds.into_iter().map(one).collect()
    };
    let old: Vec<Mark> = b.marks().iter().filter(|m| is_ruby(m)).cloned().collect();
    let clear = set(&old, false);
    let mut scratch = Document::from_blocks(vec![b.clone()], IdGen::new())?;
    if !clear.is_empty() {
        scratch.apply(Transaction { ops: clear.clone(), ..Transaction::user() })?;
    }
    let same = Options::default();
    for h in hits.iter().rev().filter(|h| h.reading.is_none()) {
        let now = scratch.block(&b.id).ok_or(ModelError::NoBlock(b.id.clone()))?;
        let Some(old) = text::slice(now.text(), h.range.clone()) else { continue };
        // Footnote numbers in between are kept apart from the characters
        let is_note = |i: usize| now.footnote_at(h.range.start + i).is_some();
        let (places, old): (Vec<usize>, Vec<&str>) = text::graphemes(old).into_iter().enumerate().filter(|(i, _)| !is_note(*i)).unzip();
        // Leaves the same characters at the start and the end
        let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
        let (gone, put) = (&old[head..old.len() - tail], new[head..new.len() - tail].concat());
        if gone.is_empty() && put.is_empty() {
            continue;
        }
        let put_len = text::grapheme_len(&put);
        // The range to delete for each run split by numbers. The first run is replaced, and the rest only
        // deleted
        let first = if head < places.len() { places[head] } else { places.last().map_or(0, |p| p + 1) };
        let mut runs = vec![Range { start: h.range.start + first, end: h.range.start + first }];
        for p in &places[head..head + gone.len()] {
            let p = h.range.start + p;
            match runs.last_mut() {
                Some(r) if r.end == p => r.end += 1,
                _ => runs.push(p..p + 1),
            }
        }
        let at = runs.remove(0);
        let whole = gone.concat();
        let gone = &gone[..at.len()];
        // Styles of the first character that changes. When only adding, those of the character just before
        let from = if gone.is_empty() && head > 0 { at.start - 1 } else { at.start };
        let marks: Vec<MarkKind> = now.marks().kinds_at(from).into_iter().filter(|k| !k.is_content() && (gone.len() == put_len || !matches!(k, MarkKind::Tcy(_)))).collect();
        let keep = runs.is_empty() && folded(&whole, same) == folded(&put, same);
        let (cut, n) = (gone.len(), put_len);
        let put_at = |at: usize| (n > 0).then(|| scratch.insert_text_op(&b.id, at, &put, &marks));
        let cut_op = if cut > 0 { Some(scratch.delete_text_op(&b.id, at.clone())?) } else { None };
        // Inserts first and then deletes (so that the characters on both sides do not join into one where
        // something was deleted). If that does not work, the other way round
        let steps = [vec![put_at(at.end), cut_op.clone()], vec![cut_op, put_at(at.start)]];
        let mut steps = steps.into_iter().map(|s| s.into_iter().flatten().collect::<Vec<Op>>());
        // Characters that would join those beside them cannot go in. Only that place is left
        let Some(step) = steps.find(|s| scratch.apply(Transaction { ops: s.clone(), ..Transaction::user() }).is_ok()) else {
            done.refused += 1;
            continue;
        };
        ops.extend(step);
        done.count += 1;
        rubies.retain_mut(|(r, _)| {
            if r.start >= at.end {
                *r = r.start + n - cut..r.end + n - cut;
                return true;
            }
            if r.end <= at.start {
                return true;
            }
            // The base characters changed. If only the width or the case differs, the reading still fits
            if keep && n == cut {
                return true;
            }
            if keep && r.start <= at.start && at.end <= r.end {
                r.end = r.end + n - cut;
                return true;
            }
            done.rubies += 1;
            false
        });
        for r in runs.iter().rev() {
            let r = r.start + n - cut..r.end + n - cut;
            let op = scratch.delete_text_op(&b.id, r.clone())?;
            if scratch.apply(Transaction { ops: vec![op.clone()], ..Transaction::user() }).is_err() {
                continue;
            }
            ops.push(op);
            rubies.retain_mut(|(b, _)| {
                if b.start >= r.end {
                    *b = b.start - r.len()..b.end - r.len();
                    return true;
                }
                let apart = b.end <= r.start;
                done.rubies += usize::from(!apart);
                apart
            });
        }
    }
    if ops.is_empty() && rubies == had {
        return Ok((Vec::new(), done));
    }
    let mut marks: Vec<Mark> = Vec::new();
    for (r, t) in rubies {
        marks.push(ruby_mark(&marks, r, &t));
    }
    let mut all = clear;
    all.extend(ops);
    all.extend(set(&marks, true));
    Ok((all, done))
}

/// Replaces `hits` (in the order of the text) with `with`. The paragraphs in `skip` are left as they are. One
/// undo puts everything back.
pub fn replace(session: &mut Session, sel: &Selection, hits: &[Hit], with: &str, skip: &HashSet<BlockId>, now_ms: u64) -> Result<Replaced, ModelError> {
    // Line breaks and characters that cannot go into the text are removed
    let with: String = with.chars().filter(|c| *c == '\t' || !c.is_control() && *c != pw_model::OBJECT).collect();
    let blocks: HashMap<&BlockId, &Block> = session.doc().blocks().iter().map(|b| (&b.id, b)).collect();
    let (mut ops, mut all) = (Vec::new(), Replaced::default());
    for group in hits.chunk_by(|a, b| a.block == b.block) {
        let Some(b) = blocks.get(&group[0].block).filter(|b| !skip.contains(&b.id)) else { continue };
        let (o, r) = replace_ops(b, &group.iter().collect::<Vec<_>>(), &with)?;
        ops.extend(o);
        all.count += r.count;
        all.rubies += r.rubies;
        all.refused += r.refused;
    }
    edit::apply_ops(session, sel, ops, now_ms)?;
    Ok(all)
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;
    use pw_model::{BlockAttrs, BlockKind, Position};

    fn doc(blocks: Vec<(&str, Vec<Mark>)>) -> Session {
        let make = |(i, (t, m)): (usize, (&str, Vec<Mark>))| {
            Block::new(BlockId::new(format!("p{i}")).unwrap(), BlockAttrs::new(BlockKind::Paragraph), t).with_marks(m)
        };
        Session::new(Document::from_blocks(blocks.into_iter().enumerate().map(make).collect(), IdGen::new()).unwrap())
    }

    fn ruby(t: &str, r: Range<usize>) -> Mark {
        Mark::new(MarkKind::Ruby { text: t.into(), alt: false }, r)
    }

    const OFF: Options = Options { case: false, width: false, reading: false };

    fn ranges(text: &str, word: &str, o: Options) -> Vec<Range<usize>> {
        Finder::default().find(doc(vec![(text, vec![])]).doc(), word, o).into_iter().map(|h| h.range).collect()
    }

    fn swap(s: &mut Session, word: &str, with: &str, o: Options) -> Replaced {
        let hits = Finder::default().find(s.doc(), word, o);
        let sel = Selection::caret(Position::new(s.doc().blocks()[0].id.clone(), 0));
        let before = (s.doc().blocks().to_vec(), s.can_undo());
        let r = replace(s, &sel, &hits, with, &HashSet::new(), 0).unwrap();
        s.doc().check_invariants().unwrap();
        // One undo puts everything back
        let after = s.doc().blocks().to_vec();
        if after != before.0 {
            s.undo().unwrap();
            assert_eq!((s.doc().blocks().to_vec(), s.can_undo()), before);
            s.redo().unwrap();
            assert_eq!(s.doc().blocks(), after);
        }
        r
    }

    fn text_of(s: &Session, i: usize) -> &str {
        s.doc().blocks()[i].text()
    }

    #[test]
    fn letter_case() {
        let t = "AI と ai と Ai";
        assert_eq!(ranges(t, "ai", OFF), [0..2, 5..7, 10..12]);
        assert_eq!(ranges(t, "ai", Options { case: true, ..OFF }), [5..7]);
    }

    #[test]
    fn full_and_half_width() {
        let wide = Options { width: true, ..OFF };
        assert_eq!(ranges("AI ＡＩ ａｉ", "AI", OFF), [0..2, 3..5, 6..8]);
        assert_eq!(ranges("AI ＡＩ ａｉ", "AI", wide), [0..2]);
        assert_eq!(ranges("AI ＡＩ ａｉ", "Ａi", OFF).len(), 3);
        // A half-width voiced mark makes one character together with the one before it
        assert_eq!(ranges("ﾃﾞｰﾀとデータ", "データ", OFF), [0..3, 4..7]);
        assert_eq!(ranges("ﾃﾞｰﾀとデータ", "データ", wide), [4..7]);
        assert_eq!(ranges("データ", "ﾃﾞｰﾀ", OFF), [0..3]);
        assert_eq!(ranges("ﾊﾟｳﾞ", "パヴ", OFF), [0..2]);
        assert_eq!(ranges("あ\u{3000}い", "あ い", OFF), [0..3]);
        // Only full width and half width are treated as the same
        assert!(ranges("①", "1", OFF).is_empty());
        assert!(ranges("ねこ", "ネコ", OFF).is_empty());
    }

    #[test]
    fn whole_characters_only() {
        // 「が」 written in two parts is 「が」, not 「か」
        assert!(ranges("か\u{3099}く", "か", OFF).is_empty());
        assert_eq!(ranges("か\u{3099}く", "が", OFF), [0..1]);
        assert!(ranges("ﾃﾞｰﾀ", "テ", OFF).is_empty());
        assert!(ranges("👨\u{200d}👩", "👩", OFF).is_empty());
        assert_eq!(ranges("👨\u{200d}👩あ", "あ", OFF), [1..2]);
    }

    #[test]
    fn overlapping_from_the_front() {
        assert_eq!(ranges("あああ", "ああ", OFF), [0..2]);
        assert_eq!(ranges("ああああ", "ああ", OFF), [0..2, 2..4]);
        assert!(ranges("ああ", "", OFF).is_empty());
    }

    #[test]
    fn not_across_a_formula_or_a_paragraph() {
        let o = pw_model::OBJECT;
        let s = doc(vec![(&format!("数{o}式"), vec![Mark::new(MarkKind::math("x", false), 1..2)]), ("東", vec![]), ("京", vec![])]);
        let mut f = Finder::default();
        for w in ["数式", "東京", "x", &o.to_string()] {
            assert!(f.find(s.doc(), w, OFF).is_empty(), "{w}");
        }
        assert_eq!(f.find(s.doc(), "式", OFF)[0].range, 2..3);
    }

    #[test]
    fn readings_only_when_asked() {
        let s = doc(vec![("図書館とか", vec![ruby("としょ", 0..2), ruby("かん", 2..3)])]);
        let mut f = Finder::default();
        assert_eq!(f.find(s.doc(), "か", OFF).len(), 1);
        let hits = f.find(s.doc(), "か", Options { reading: true, ..OFF });
        assert_eq!(hits.iter().map(|h| h.range.clone()).collect::<Vec<_>>(), [2..3, 4..5]);
        assert_eq!(hits[0].reading, Some(("かん".into(), 0..1)));
        // Does not match across readings
        assert!(f.find(s.doc(), "しょか", Options { reading: true, ..OFF }).is_empty());
    }

    #[test]
    fn only_changed_paragraphs_again() {
        let mut s = doc(vec![("本と本", vec![]), ("本", vec![])]);
        let mut f = Finder::default();
        assert_eq!(f.find(s.doc(), "本", OFF).len(), 3);
        let id = s.doc().blocks()[0].id.clone();
        let op = s.doc().insert_text_op(&id, 0, "本", &[]);
        s.commit(Transaction { ops: vec![op], ..Transaction::user() }, pw_model::Coalesce::Never, 0).unwrap();
        assert_eq!(f.find(s.doc(), "本", OFF).iter().map(|h| h.range.start).collect::<Vec<_>>(), [0, 1, 3, 0]);
        s.undo();
        assert_eq!(f.find(s.doc(), "本", OFF).len(), 3);
        // When the words or the way of searching change, everything
        assert_eq!(f.find(s.doc(), "と", OFF).len(), 1);
    }

    #[test]
    fn replaces_what_was_found_only() {
        let mut s = doc(vec![("図書と図書", vec![]), ("図書", vec![])]);
        assert_eq!(swap(&mut s, "図書", "図書館", OFF), Replaced { count: 3, ..Replaced::default() });
        assert_eq!((text_of(&s, 0), text_of(&s, 1)), ("図書館と図書館", "図書館"));
        // If empty, deletes
        assert_eq!(swap(&mut s, "図書館", "", OFF).count, 3);
        assert_eq!((text_of(&s, 0), text_of(&s, 1)), ("と", ""));
    }

    #[test]
    fn same_text_is_not_counted() {
        let mut s = doc(vec![("AI ＡＩ ai", vec![])]);
        assert_eq!(swap(&mut s, "AI", "AI", OFF).count, 2);
        assert_eq!(text_of(&s, 0), "AI AI AI");
        assert_eq!(swap(&mut s, "AI", "AI", OFF).count, 0);
    }

    #[test]
    fn keeps_the_look_of_the_first_changed_letter() {
        let bold = Mark::new(MarkKind::Bold, 0..3);
        let italic = Mark::new(MarkKind::Italic, 4..5);
        let mut s = doc(vec![("図書館の本だ", vec![bold.clone(), italic])]);
        swap(&mut s, "図書館の本", "図書館の書棚", OFF);
        assert_eq!(text_of(&s, 0), "図書館の書棚だ");
        let marks: Vec<Mark> = s.doc().blocks()[0].marks().iter().cloned().collect();
        assert_eq!(marks, [bold, Mark::new(MarkKind::Italic, 4..6)]);
        // When only adding, the same as the character just before
        swap(&mut s, "図書館", "図書館員", OFF);
        assert_eq!(s.doc().blocks()[0].marks().ranges_of(&MarkKind::Bold), vec![0..4]);
    }

    #[test]
    fn a_changed_base_loses_its_reading() {
        let marks = || vec![ruby("としょ", 0..2), ruby("かん", 2..3), ruby("ほん", 4..5)];
        let mut s = doc(vec![("図書館の本", marks())]);
        assert_eq!(swap(&mut s, "図書館", "図書室", OFF), Replaced { count: 1, rubies: 1, refused: 0 });
        assert_eq!(readings(&s.doc().blocks()[0]), [(0..2, "としょ".into()), (4..5, "ほん".into())]);
        // Adding in the middle of the base characters also makes the reading wrong. Adding after them is fine
        let mut s = doc(vec![("図書館の本", marks())]);
        assert_eq!(swap(&mut s, "図書", "図の書", OFF).rubies, 1);
        assert_eq!(readings(&s.doc().blocks()[0]), [(3..4, "かん".into()), (5..6, "ほん".into())]);
        let mut s = doc(vec![("図書館の本", marks())]);
        assert_eq!(swap(&mut s, "図書館", "図書館員", OFF).rubies, 0);
        assert_eq!(readings(&s.doc().blocks()[0]), [(0..2, "としょ".into()), (2..3, "かん".into()), (5..6, "ほん".into())]);
    }

    #[test]
    fn width_and_case_keep_the_reading() {
        let mut s = doc(vec![("ai を使う", vec![ruby("エーアイ", 0..2)])]);
        assert_eq!(swap(&mut s, "ai", "ＡＩ", OFF), Replaced { count: 1, ..Replaced::default() });
        assert_eq!(readings(&s.doc().blocks()[0]), [(0..2, "エーアイ".into())]);
        // The same when replacing more than the base characters
        assert_eq!(swap(&mut s, "ai を", "ai　を", OFF).count, 1);
        assert_eq!(readings(&s.doc().blocks()[0]), [(0..2, "エーアイ".into())]);
    }

    #[test]
    fn a_reading_changes_without_its_base() {
        let o = Options { reading: true, ..OFF };
        let mut s = doc(vec![("本本日", vec![ruby("ほん", 0..1), Mark::new(MarkKind::Ruby { text: "ほん".into(), alt: true }, 1..2)])]);
        assert_eq!(swap(&mut s, "ほん", "もと", o), Replaced { count: 2, ..Replaced::default() });
        assert_eq!(text_of(&s, 0), "本本日");
        assert_eq!(readings(&s.doc().blocks()[0]), [(0..1, "もと".into()), (1..2, "もと".into())]);
        // When nothing is left, it goes away with its furigana
        assert_eq!(swap(&mut s, "もと", "", o).count, 2);
        assert!(s.doc().blocks()[0].marks().is_empty());
        // Two places in one reading
        let mut s = doc(vec![("母", vec![ruby("はは", 0..1)])]);
        assert_eq!(swap(&mut s, "は", "ば", o).count, 2);
        assert_eq!(readings(&s.doc().blocks()[0]), [(0..1, "ばば".into())]);
    }

    /// Characters set side by side stay so only when replaced by the same number of characters.
    #[test]
    fn letters_side_by_side_stay_when_the_count_is_the_same() {
        for (with, left) in [("30", vec![0..2]), ("45", vec![0..2]), ("456", vec![])] {
            let mut s = doc(vec![("31日", vec![Mark::new(MarkKind::tcy(), 0..2)])]);
            assert_eq!(swap(&mut s, "31", with, OFF).count, 1);
            assert_eq!(s.doc().blocks()[0].tcy_ranges(), left, "{with}");
        }
    }

    /// Words with a number in between are found and replaced too, and the footnote stays.
    #[test]
    fn footnotes_inside_a_word() {
        for (from, word, with, to) in [
            ("図書<footnote>い</footnote>館と図書館", "図書館", "図書室", "図書<footnote>い</footnote>室と図書室"),
            ("五冊<footnote>い</footnote>まで", "五冊まで", "十冊まで", "十冊<footnote>い</footnote>まで"),
            ("甲<footnote>い</footnote>乙<footnote>ろ</footnote>丙丁", "甲乙丙", "子", "子<footnote>い</footnote><footnote>ろ</footnote>丁"),
            ("甲<footnote>い</footnote>乙丙", "甲乙", "", "<footnote>い</footnote>丙"),
            ("<footnote>い</footnote>甲乙<footnote>ろ</footnote>", "甲乙", "甲乙丙", "<footnote>い</footnote>甲乙丙<footnote>ろ</footnote>"),
            ("甲<footnote>い</footnote>乙", "甲乙", "甲丙乙", "甲<footnote>い</footnote>丙乙"),
            ("<ruby>甲<rt>こう</rt></ruby><footnote>い</footnote><ruby>乙<rt>おつ</rt></ruby><ruby>丙<rt>へい</rt></ruby>", "甲乙", "子丑", "子丑<footnote>い</footnote><ruby>丙<rt>へい</rt></ruby>"),
        ] {
            let (t, m) = pw_model::read_source(from);
            let mut s = doc(vec![(&t, m)]);
            let r = swap(&mut s, word, with, OFF);
            assert_eq!(s.doc().blocks()[0].source(), to);
            assert!(r.count >= 1 && r.refused == 0);
        }
        // The text of notes is not searched
        let (t, m) = pw_model::read_source("本<footnote>図書館</footnote>");
        assert!(Finder::default().find(doc(vec![(&t, m)]).doc(), "図書館", OFF).is_empty());
    }

    #[test]
    fn letters_that_would_join_are_left() {
        let mut s = doc(vec![("か本", vec![]), ("本", vec![])]);
        assert_eq!(swap(&mut s, "本", "\u{3099}", OFF), Replaced { count: 1, rubies: 0, refused: 1 });
        assert_eq!(text_of(&s, 0), "か本");
    }
}
