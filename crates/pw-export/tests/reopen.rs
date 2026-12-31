//! A document stays the same after saving and opening it again. Checked with randomly made documents.

use proptest::prelude::*;
use pw_export::{SaveOptions, load, save};
use pw_model::{Block, BlockAttrs, BlockKind, Document, IdGen, ImageData, Mark, MarkKind, Mode, Picture, Toc, text};

/// The seeds of the text: characters with a meaning in XML, control characters, those that join into one
/// letter, and invisible ones.
const PIECES: &[&str] = &[
    "あ", "漢字", "abc", " ", "  ", "\u{3000}", "\t", "\u{a0}", "<b>", "</p>", "&amp;", "&", "\"", "'", "]]>", "<!--", "$", "\\$", "$x$", "<ruby>", "<footnote>",
    "👨\u{200d}👩\u{200d}👧", "か\u{3099}", "\u{3099}", "\u{fe0f}", "𠮷", "葛\u{e0100}", "\u{200b}", "\u{feff}", "\u{2028}", "\u{85}", "\u{b}", "\u{c}", "\u{1}", "\u{0}", "\u{7f}",
    "\u{fffe}", "\u{ffff}", "\u{e000}", "\u{202e}", "#", "|", "1. ", "- ", "﻿", "🇯🇵", "\r", "é", "e\u{301}",
];

/// Fields other than the body text (links, math, footnotes, title and so on). Control characters may be
/// dropped when saving.
fn field() -> impl Strategy<Value = String> {
    words().prop_map(|s| s.chars().filter(|c| *c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}' | '\u{fffc}')).collect())
}

fn words() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..6).prop_map(|v| v.concat())
}

#[derive(Clone, Debug)]
struct Piece {
    kind: u8,
    level: u8,
    text: String,
    marks: Vec<(u8, usize, usize, String)>,
    object: Option<(bool, usize, String)>,
    page_break: bool,
    protected: bool,
    rows: Vec<Vec<String>>,
}

fn piece() -> impl Strategy<Value = Piece> {
    let marks = proptest::collection::vec((0u8..12, any::<usize>(), any::<usize>(), field()), 0..5);
    let rows = (1usize..4).prop_flat_map(|n| proptest::collection::vec(proptest::collection::vec(words(), n), 1..4));
    (0u8..13, 0u8..9, words(), marks, proptest::option::of((any::<bool>(), any::<usize>(), field())), any::<bool>(), any::<bool>(), rows).prop_map(
        |(kind, level, text, marks, object, page_break, protected, rows)| Piece { kind, level, text, marks, object, page_break, protected, rows },
    )
}

fn build(pieces: &[Piece]) -> Vec<Block> {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let mut out: Vec<Block> = Vec::new();
    let mut tables = 0;
    for (n, p) in pieces.iter().enumerate() {
        let kind = match p.kind {
            0..=3 => BlockKind::Paragraph,
            4 | 5 => BlockKind::Heading(p.level % 6 + 1),
            6..=8 => BlockKind::ListItem { ordered: p.kind == 6, depth: p.level },
            9 => {
                let png = pw_image::Pixels { width: 3, height: 2, rgba: vec![n as u8; 24] }.to_png().unwrap();
                let image = ImageData::new("a.png", "image/png", png, Some((3, 2)));
                let mut pic = Picture::new(image, 100 + u16::from(p.level) * 100);
                pic.alt = Picture::clean_alt(p.text.replace(|c: char| c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}'), "").trim()).trim().into();
                let mut b = m.new_block(BlockAttrs::picture(pic), "");
                b.attrs.break_before = p.page_break;
                out.push(b);
                continue;
            }
            // Only one table of contents
            12 if out.iter().any(|b| b.kind().toc().is_some()) => continue,
            12 => {
                let mut b = m.new_block(BlockAttrs::new(BlockKind::Toc(Toc { depth: p.level % 3 + 1, title: p.protected })), "");
                b.attrs.break_before = p.page_break;
                out.push(b);
                continue;
            }
            _ => {
                let cols = p.rows[0].len();
                tables += 1;
                out.extend(pw_model::table_blocks(&mut m, tables, &p.rows, cols, p.page_break));
                continue;
            }
        };
        // Line breaks and control characters are dropped when the paragraph is made
        let mut t = m.new_block(BlockAttrs::new(kind), &p.text).text().to_string();
        let mut marks = Vec::new();
        if let Some((math, at, src)) = &p.object {
            let g = text::graphemes(&t);
            let at = at % (g.len() + 1);
            let joined = format!("{}{}{}", g[..at].concat(), pw_model::OBJECT, g[at..].concat());
            // Inserted only where it does not join with the letters around it (editing cannot insert what
            // would join either)
            if text::graphemes(&joined).get(at) == Some(&"\u{fffc}") {
                t = joined;
                // Empty math and footnotes cannot be made anywhere
                let src = if *math { format!("x{src}") } else { format!("注{src}") };
                marks.push(Mark::new(if *math { MarkKind::math(&src, p.protected) } else { MarkKind::footnote(&src) }, at..at + 1));
            }
        }
        let len = text::grapheme_len(&t);
        for (k, a, b, s) in &p.marks {
            let (a, b) = (a % (len + 1), b % (len + 1));
            let r = a.min(b)..a.max(b);
            if r.is_empty() {
                continue;
            }
            let kind = match k {
                0 => MarkKind::Bold,
                1 => MarkKind::Italic,
                2 => MarkKind::Underline,
                3 => MarkKind::Strike,
                4 => MarkKind::Superscript,
                5 => MarkKind::Subscript,
                6 => MarkKind::Link(format!("https://example.com/?{s}")),
                7 => MarkKind::Font("It's \"A\" & B".into()),
                8 => MarkKind::Font("M+ 1p".into()),
                9 => MarkKind::tcy(),
                10 if !s.trim().is_empty() => MarkKind::Ruby { text: s.trim().into(), alt: false },
                _ => continue,
            };
            // Furigana do not overlap, and do not cover math or footnotes
            let over = |m: &Mark| matches!(m.kind, MarkKind::Ruby { .. }) && m.range.start <= r.end && r.start <= m.range.end;
            if matches!(kind, MarkKind::Ruby { .. }) && (t.contains(pw_model::OBJECT) || marks.iter().any(over)) {
                continue;
            }
            // One typeface per letter
            if matches!(kind, MarkKind::Font(_)) && marks.iter().any(|m: &Mark| matches!(m.kind, MarkKind::Font(_))) {
                continue;
            }
            // The number of a footnote is itself a superscript link, so other links and superscript do not
            // cover it
            if matches!(kind, MarkKind::Link(_) | MarkKind::Superscript) && t.contains(pw_model::OBJECT) {
                continue;
            }
            marks.push(Mark::new(kind, r));
        }
        let mut b = m.new_block(BlockAttrs::new(kind), &t).with_marks(marks);
        b.attrs.break_before = p.page_break;
        b.attrs.protected = p.protected;
        out.push(b);
    }
    out
}

/// The contents to compare. Horizontal-in-vertical text is compared by the ranges set side by side (the
/// numbers have no meaning).
fn shape(d: &Document) -> Vec<String> {
    (0..d.blocks().len())
        .map(|i| {
            let b = &d.blocks()[i];
            let marks: Vec<&Mark> = b.marks().iter().filter(|m| !matches!(m.kind, MarkKind::Tcy(_))).collect();
            let pic = b.picture().map(|p| (p.alt.clone(), p.width, p.image.bytes().len(), p.image.size()));
            format!("{} {:?} {:?} {marks:?} tcy={:?} break={} protected={} {pic:?}", b.id, b.kind(), b.text(), b.tcy_ranges(), d.page_break_at(i), b.attrs.protected)
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn a_saved_document_opens_as_it_was(pieces in proptest::collection::vec(piece(), 1..7), title in field(), author in field(), genko in any::<bool>()) {
        let mut d = Document::from_blocks(build(&pieces), IdGen::fixed(2)).unwrap();
        d.mode = if genko { Mode::Genko } else { Mode::Yokogaki };
        d.meta.title = title;
        d.meta.author = author;
        let opts = SaveOptions { draft: true, ..SaveOptions::default() };
        let bytes = save(&mut d, &opts).unwrap();
        let back = load(&bytes);
        prop_assert!(back.is_ok(), "開けない: {:?}", back.err());
        let back = back.unwrap();
        prop_assert_eq!(shape(&back.doc), shape(&d));
        prop_assert_eq!(&back.notes, &pw_export::ReadNotes::default());
        // The same the second time
        let mut again = back.doc;
        let twice = load(&save(&mut again, &opts).unwrap()).unwrap();
        prop_assert_eq!(shape(&twice.doc), shape(&d));
    }

    /// The ordinary save, including the version with the author's layout. Any contents can be laid out, and
    /// the text does not change.
    #[test]
    fn any_document_can_be_saved_with_both_versions(pieces in proptest::collection::vec(piece(), 1..7), genko in any::<bool>()) {
        let mut d = Document::from_blocks(build(&pieces), IdGen::fixed(2)).unwrap();
        d.mode = if genko { Mode::Genko } else { Mode::Yokogaki };
        let bytes = save(&mut d, &SaveOptions::default());
        prop_assert!(bytes.is_ok(), "保存できない: {:?}", bytes.err());
        prop_assert_eq!(shape(&load(&bytes.unwrap()).unwrap().doc), shape(&d));
    }
}
