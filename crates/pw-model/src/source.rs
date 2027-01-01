//! Text including math and furigana, written with characters only (used for exchanges with the AI and for
//! showing diffs).
//!
//! - Math within a sentence is `$LaTeX$`, and display math is `$$LaTeX$$`
//! - Furigana is `<ruby>base characters<rt>reading</rt></ruby>` (for one character at a time, they are lined
//!   up in one `ruby`)
//! - A footnote is `<footnote>text</footnote>` at the place of its number
//! - `\` is put before `$`, `<ruby>` and so on in the text only when it would otherwise be read as math,
//!   furigana or a footnote

use std::ops::Range;

use crate::marks::{Mark, MarkKind, OBJECT};
use crate::{Block, text};

/// Text written with characters only, and how it corresponds to the original characters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    pub text: String,
    /// For each original character (grapheme), its range in `text` (graphemes).
    spans: Vec<Range<usize>>,
}

/// A function that turns the text of a footnote into the form shown to people (depends on the UI language).
pub type ShowNote<'a> = &'a dyn Fn(&str) -> String;

const TAGS: [&str; 2] = ["<ruby>", NOTE];
const NOTE: &str = "<footnote>";
const NOTE_END: &str = "</footnote>";

/// The notation.
#[derive(Clone, Copy, PartialEq)]
enum Style {
    Plain,
    /// Marks each `$`, `<ruby>` and `<footnote>` in the text that is not markup.
    Escaped,
    Shown,
}

impl Source {
    pub fn of(b: &Block) -> Self {
        let plain = Self::write(b, Style::Plain, &str::to_string);
        if b.is_plain() && !b.text().contains(['$', '<']) {
            return plain;
        }
        let (t, m) = read_source(&plain.text);
        let content: Vec<Mark> = b.marks().iter().filter(|m| m.kind.is_content()).cloned().collect();
        if t == b.text() && same_content(&m, &content) { plain } else { Self::write(b, Style::Escaped, &str::to_string) }
    }

    /// The form shown to people. Uses no markup, and adds furigana in brackets, as in 「記録（きろく）」.
    pub fn shown(b: &Block, note: ShowNote) -> Self {
        Self::write(b, Style::Shown, note)
    }

    fn write(b: &Block, style: Style, note: ShowNote) -> Self {
        let g = text::graphemes(b.text());
        let marks: Vec<&Mark> = b.marks().iter().filter(|m| m.kind.is_content()).collect();
        let mut s = Self::default();
        let mut n = 0;
        let mut in_ruby = false;
        for (i, c) in g.iter().enumerate() {
            let math = marks.iter().find(|m| m.range.contains(&i) && m.kind.is_object());
            let ruby = marks.iter().find(|m| m.range.contains(&i) && !m.kind.is_object());
            let mut w = String::new();
            if ruby.is_some_and(|m| m.range.start == i) && !in_ruby {
                w.push_str(if style == Style::Shown { "" } else { "<ruby>" });
                in_ruby = true;
            }
            match math.map(|m| &m.kind) {
                Some(MarkKind::Math { latex, display }) => {
                    let q = if *display { "$$" } else { "$" };
                    // `$2x$3` cannot be told from prices, so wrap the formula in braces (its meaning does not
                    // change)
                    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
                    let next = g.get(i + 1).and_then(|c| c.chars().next());
                    if !display && digit(latex.chars().next()) && digit(next) {
                        w.push_str(&format!("${{{latex}}}$"));
                    } else {
                        w.push_str(&format!("{q}{latex}{q}"));
                    }
                }
                Some(MarkKind::Footnote(t)) if style == Style::Shown => w.push_str(&note(t)),
                Some(MarkKind::Footnote(t)) => w.push_str(&format!("{NOTE}{}{NOTE_END}", hide_tags(t))),
                _ => {
                    if style == Style::Escaped && (*c == "$" || (*c == "<" && TAGS.iter().any(|t| g[i..].concat().starts_with(t)))) {
                        w.push('\\');
                    }
                    w.push_str(c);
                }
            }
            if let Some(m) = ruby.filter(|m| m.range.end == i + 1)
                && let MarkKind::Ruby { text, .. } = &m.kind
            {
                if style == Style::Shown {
                    w.push_str(&format!("（{text}）"));
                } else {
                    w.push_str(&format!("<rt>{}</rt>", hide_tags(text)));
                }
                // If the next character has furigana too, continue in the same ruby
                if !marks.iter().any(|m| matches!(m.kind, MarkKind::Ruby { .. }) && m.range.start == i + 1) {
                    w.push_str(if style == Style::Shown { "" } else { "</ruby>" });
                    in_ruby = false;
                }
            }
            s.text.push_str(&w);
            // Additions never join the preceding character (only ASCII is added), but count again to be sure
            let end = n + text::grapheme_len(&w);
            s.spans.push(n..end);
            n = end;
        }
        s
    }

    /// The characters without footnotes, and the start of each run (in the characters without them and in
    /// `text`, both in bytes). `b` is the original block. Used to find words with a number in between.
    pub fn without_notes(&self, b: &Block) -> (String, Vec<(usize, usize)>) {
        let (mut out, mut parts) = (String::new(), Vec::new());
        let mut from = 0;
        let ends = b.footnotes().into_iter().map(|(i, _)| (self.spans[i].start, self.spans[i].end)).chain([(usize::MAX, usize::MAX)]);
        for (start, end) in ends {
            let byte = |i| text::byte_offset(&self.text, i).unwrap_or(self.text.len());
            let (a, z) = (byte(from), if start == usize::MAX { self.text.len() } else { byte(start) });
            if a < z {
                parts.push((out.len(), a));
                out.push_str(&self.text[a..z]);
            }
            from = end;
        }
        (out, parts)
    }

    /// The range of original characters that a range in `text` touches.
    pub fn to_block(&self, r: &Range<usize>) -> Range<usize> {
        let hit = |s: &Range<usize>| s.start < r.end && r.start < s.end;
        let Some(a) = self.spans.iter().position(hit) else {
            let at = self.spans.iter().take_while(|s| s.end <= r.start).count();
            return at..at;
        };
        let z = self.spans.iter().rposition(hit).unwrap_or(a);
        a..z + 1
    }
}

fn same_content(a: &[Mark], b: &[Mark]) -> bool {
    let set = |m: &[Mark]| crate::MarkSet::from_marks(m.iter().cloned().map(|mut m| {
        if let MarkKind::Ruby { alt, .. } = &mut m.kind {
            *alt = m.range.start % 2 == 1;
        }
        m
    }));
    set(a) == set(b)
}

/// Turns text written only in characters (any number of lines) into the form shown to people, the same as
/// [`Source::shown`].
pub fn shown_source(s: &str, note: ShowNote) -> String {
    let id = crate::BlockId::new("shown").expect("正しい ID");
    let line = |l: &str| {
        let (t, m) = read_source(l);
        Source::shown(&Block::new(id.clone(), crate::BlockAttrs::new(crate::BlockKind::Paragraph), &t).with_marks(m), note).text
    };
    s.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// Whether there is an unreadable footnote (an empty one, or one with a footnote inside).
pub fn has_bad_footnote(line: &str) -> bool {
    let (t, _) = read_source(line);
    // What could not be read stays as the characters written. Characters escaped with `\` are not counted
    let escaped = line.matches("\\<footnote>").count();
    t.matches(NOTE).filter(|_| t.contains(NOTE_END)).count() > escaped
}

/// Reads text written with characters only. Returns the original text (math and footnotes as [`OBJECT`]) and
/// the marks for math, furigana and footnotes.
pub fn read_source(s: &str) -> (String, Vec<Mark>) {
    let mut out = String::new();
    let mut marks: Vec<Mark> = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        if let Some(r) = rest.strip_prefix('\\')
            && (r.starts_with('$') || TAGS.iter().any(|t| r.starts_with(t)))
        {
            out.push_str(&r[..1]);
            i += 2;
            continue;
        }
        if let Some((latex, display, len)) = math(rest) {
            let at = text::grapheme_len(&out);
            out.push(OBJECT);
            marks.push(Mark::new(MarkKind::math(latex, display), at..at + 1));
            i += len;
            continue;
        }
        if let Some((note, len)) = footnote(rest) {
            let at = text::grapheme_len(&out);
            out.push(OBJECT);
            marks.push(Mark::new(note, at..at + 1));
            i += len;
            continue;
        }
        if let Some((pairs, len)) = ruby(rest) {
            for (base, rt) in pairs {
                let at = text::grapheme_len(&out);
                out.push_str(&base.0);
                let end = text::grapheme_len(&out);
                marks.extend(base.1.into_iter().map(|m| Mark::new(m.kind, m.range.start + at..m.range.end + at)));
                if !MarkKind::one_line(&rt).is_empty() && end > at {
                    marks.push(ruby_mark(&marks, at..end, &rt));
                }
            }
            i += len;
            continue;
        }
        let c = rest.chars().next().expect("残りがある");
        // Removing characters that cannot be in the text later would shift the positions of the formatting
        if crate::block::fits(c) {
            out.push(c);
        }
        i += c.len_utf8();
    }
    (out, marks)
}

/// A furigana mark. If a range with the same reading touches it right before, keeps the two from being
/// joined.
pub fn ruby_mark(marks: &[Mark], range: Range<usize>, reading: &str) -> Mark {
    // If line breaks stayed, a rewrite by AI would split the paragraph
    let reading = MarkKind::one_line(reading);
    let alt = marks
        .iter()
        .find_map(|m| match &m.kind {
            MarkKind::Ruby { text, alt } if m.range.end == range.start && *text == reading => Some(!alt),
            _ => None,
        })
        .unwrap_or(false);
    Mark::new(MarkKind::Ruby { text: reading, alt }, range)
}

/// Math at the start (LaTeX, whether display math, length used). So that prices such as `$5` are not read as
/// math, `$` with a space right inside, and math that starts with a digit and has a digit after the closing
/// sign, are not math.
fn math(s: &str) -> Option<(&str, bool, usize)> {
    let display = s.starts_with("$$");
    let q = if display { "$$" } else { "$" };
    let body = s.strip_prefix(q)?;
    let mut from = 0;
    let end = loop {
        let at = from + body[from..].find('$')?;
        let slashes = body[..at].bytes().rev().take_while(|b| *b == b'\\').count();
        if slashes % 2 == 0 && body[at..].starts_with(q) {
            break at;
        }
        from = at + 1;
    };
    let latex = &body[..end];
    if latex.trim().is_empty() || latex.contains('\n') {
        return None;
    }
    if !display {
        let after = body[end + 1..].chars().next();
        let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
        if latex.starts_with(char::is_whitespace) || latex.ends_with(char::is_whitespace) || (digit(latex.chars().next()) && digit(after)) {
            return None;
        }
    }
    Some((latex.trim(), display, q.len() * 2 + end))
}

/// A footnote at the start (mark, length used). An empty one, or one with a footnote inside, is not read.
fn footnote(s: &str) -> Option<(MarkKind, usize)> {
    let body = s.strip_prefix(NOTE)?;
    let end = body.find(NOTE_END)?;
    let kind = MarkKind::footnote(&show_tags(&body[..end]));
    let ok = !body[..end].contains(['\n']) && !body[..end].contains(NOTE) && !matches!(&kind, MarkKind::Footnote(t) if t.is_empty());
    ok.then_some((kind, NOTE.len() + end + NOTE_END.len()))
}

/// The text and marks that were read.
type Read = (String, Vec<Mark>);

/// Puts `<` and `>` in readings into a form not mistaken for tags.
fn hide_tags(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.char_indices() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            // Tell it apart from text that already said `&lt;`
            '&' if ["&lt;", "&gt;", "&amp;"].iter().any(|t| s[i..].starts_with(t)) => out.push_str("&amp;"),
            c => out.push(c),
        }
    }
    out
}

/// Undoes [`hide_tags`].
fn show_tags(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// `<ruby>` at the start (pairs of base characters and reading, length used). Also reads the form with `<rb>`
/// and `<rp>`.
fn ruby(s: &str) -> Option<(Vec<(Read, String)>, usize)> {
    let body = s.strip_prefix("<ruby>")?;
    let end = body.find("</ruby>")?;
    let mut inner = &body[..end];
    let mut out = Vec::new();
    while let Some(a) = inner.find("<rt>") {
        let z = a + inner[a..].find("</rt>")?;
        let base = inner[..a].trim_end_matches("<rp>（</rp>").trim_end_matches("<rp>(</rp>");
        let base = base.strip_prefix("<rb>").and_then(|b| b.strip_suffix("</rb>")).unwrap_or(base);
        out.push((base, &inner[a + 4..z]));
        inner = inner[z + 5..].trim_start_matches("<rp>）</rp>").trim_start_matches("<rp>)</rp>");
    }
    if !inner.is_empty() {
        out.push((inner, ""));
    }
    let clean = |t: &str| !t.contains(['<', '>', '\n']);
    if out.iter().all(|x| x.1.is_empty()) || !out.iter().all(|x| clean(x.1)) {
        return None;
    }
    // Read math in the base characters too (`<` in a formula is fine)
    let out: Vec<_> = out.into_iter().map(|(b, rt)| (read_source(b), show_tags(rt))).collect();
    let plain = |m: &Mark| matches!(m.kind, MarkKind::Math { .. });
    out.iter().all(|x| clean(&x.0.0) && x.0.1.iter().all(plain)).then_some((out, 6 + end + 7))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlockAttrs, BlockId, BlockKind};

    fn block(src: &str) -> Block {
        let (t, m) = read_source(src);
        Block::new(BlockId::new("p").unwrap(), BlockAttrs::new(BlockKind::Paragraph), &t).with_marks(m)
    }

    /// Even if a reading contains line breaks, it is written on one line (the text is read line by line, so a
    /// remaining break would split the paragraph).
    #[test]
    fn readings_have_no_line_breaks() {
        assert_eq!(ruby_mark(&[], 0..1, "か\r\n  ん\n").kind, MarkKind::Ruby { text: "か ん".into(), alt: false });
        assert_eq!(ruby_mark(&[], 0..1, "か\u{1}ん\u{FFFF} \u{1F}").kind, MarkKind::Ruby { text: "かん".into(), alt: false });
        // A reading with only spaces does not become ruby
        for rt in [" ", "   ", "\u{3000}", " \u{1} "] {
            assert_eq!(read_source(&format!("<ruby>漢<rt>{rt}</rt></ruby>字")), ("漢字".to_string(), vec![]), "{rt:?}");
        }
    }

    /// The form shown to people adds furigana in brackets and uses no markup. How it maps to the original
    /// characters can be found in that form too.
    #[test]
    fn shown_to_people_without_tags() {
        let raw = r"<ruby>記録<rt>きろく</rt></ruby>を\$5で<ruby>図<rt>と</rt>書<rt>しょ</rt></ruby>$x$";
        let note = |t: &str| format!("［{t}］");
        assert_eq!(shown_source("甲<footnote>注&lt;b&gt;</footnote>乙", &note), "甲［注<b>］乙");
        assert_eq!(shown_source(raw, &note), "記録（きろく）を$5で図（と）書（しょ）$x$");
        assert_eq!(shown_source("甲\n<ruby>乙<rt>おつ</rt></ruby>", &note), "甲\n乙（おつ）");
        let (t, m) = read_source(raw);
        let b = Block::new(crate::BlockId::new("p").unwrap(), crate::BlockAttrs::new(crate::BlockKind::Paragraph), &t).with_marks(m);
        let s = Source::shown(&b, &note);
        assert_eq!(s.text, shown_source(raw, &note));
        assert_eq!(s.to_block(&(1..7)), 1..2);
        assert_eq!(s.to_block(&(7..8)), 2..3);
    }

    #[test]
    fn math_and_ruby_round_trip() {
        for s in [
            "式は $x^2$ と $$\\frac{a}{b}$$ です",
            "$x$$y$",
            "$x$$x$",
            "<ruby>図書館<rt>としょかん</rt></ruby>へ",
            "<ruby>日<rt>ひ</rt>日<rt>ひ</rt></ruby>",
            "価格は $5 と $6",
            "値は \\$x\\$ と書く",
            "$x$2 倍",
            "\\alpha はそのまま",
            "\\<ruby>a<rt>b</rt></ruby>",
            "普通の文",
            "<ruby>式$a<b$<rt>しき</rt></ruby>の",
            "<ruby>山<rt>&lt;や&gt;</rt></ruby>",
            "<ruby>山<rt>&amp;lt;</rt></ruby>",
            "本文<footnote>注の文 $5 と &lt;b&gt;</footnote>。",
            "<footnote>同じ</footnote><footnote>同じ</footnote>",
            "\\<footnote>字のまま</footnote>",
            "<footnote></footnote>と<footnote>",
            "$x$<footnote>a</footnote><ruby>山<rt>やま</rt></ruby>",
        ] {
            let b = block(s);
            assert_eq!(b.source(), s);
        }
        assert_eq!(block("$x^2$").text(), "\u{FFFC}");
        assert_eq!(block("価格は $5 と $6").text(), "価格は $5 と $6");
        assert_eq!(block("値は \\$x$ と書く").text(), "値は $x$ と書く");
        assert_eq!(block("$$x$$").display_math(), Some("x"));
        assert_eq!(block("<ruby><rb>山</rb><rp>（</rp><rt>やま</rt><rp>）</rp></ruby>").source(), "<ruby>山<rt>やま</rt></ruby>");
        // A `$` without math also comes back, with an escape added where the original characters would be
        // read as math
        let b = Block::new(BlockId::new("p").unwrap(), BlockAttrs::new(BlockKind::Paragraph), "\\$a$");
        let (t, m) = read_source(&b.source());
        assert_eq!((t.as_str(), m.len()), ("\\$a$", 0));
    }

    #[test]
    fn footnotes_are_objects() {
        let b = block("甲<footnote> 一\r二 </footnote><footnote>三</footnote>乙<footnote>三</footnote>");
        assert_eq!(b.text(), "甲\u{FFFC}\u{FFFC}乙\u{FFFC}");
        assert_eq!(b.footnotes(), [(1, "一 二"), (2, "三"), (4, "三")]);
        assert_eq!(b.label(), "甲乙");
        let twins = block("<footnote>同</footnote><footnote>同</footnote>");
        assert_eq!(twins.footnotes(), [(0, "同"), (1, "同")]);
        for (s, bad) in [
            ("<footnote>注</footnote>", false),
            ("<footnote></footnote>", true),
            ("<footnote>  </footnote>", true),
            ("<footnote>外<footnote>内</footnote></footnote>", true),
            ("\\<footnote></footnote>", false),
            ("<footnote>と書く", false),
        ] {
            assert_eq!(has_bad_footnote(s), bad, "{s}");
        }
    }

    #[test]
    fn positions_map_back() {
        let b = block("あ$x^2$い<ruby>山<rt>やま</rt></ruby>");
        let s = Source::of(&b);
        assert_eq!(s.to_block(&(0..1)), 0..1);
        assert_eq!(s.to_block(&(2..4)), 1..2);
        assert_eq!(s.to_block(&(1..7)), 1..3);
        assert_eq!(s.to_block(&(15..16)), 3..4);
    }
}
