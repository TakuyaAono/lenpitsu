//! Tests that lay out with a real font, given in the environment variable `YOKOGUMI_TEST_FONT`
//! (.ttf/.otf/.ttc). Without it, looks for BIZ UDMincho on Windows, and fails if neither is found.

use std::sync::Arc;

use yokogumi::{Flow, Font, FontSet, Options, ParaStyle, Paragraph, Ruby, Span, TextStyle, layout_paragraph};

/// Fails if there is no font (does not report success without checking anything). To skip where there is
/// none, set `LENPITSU_SKIP_FONT_TESTS=1`.
fn may_skip(what: &str) {
    let ok = std::env::var_os("LENPITSU_SKIP_FONT_TESTS").is_some_and(|v| v == "1");
    assert!(ok, "検査に使うフォントがない: {what}。飛ばすなら LENPITSU_SKIP_FONT_TESTS=1");
    eprintln!("飛ばした: {what}");
}

fn font() -> Option<FontSet> {
    let path = std::env::var("YOKOGUMI_TEST_FONT").unwrap_or_else(|_| "C:/Windows/Fonts/BIZ-UDMinchoM.ttc".into());
    let Ok(data) = std::fs::read(&path) else {
        may_skip(&path);
        return None;
    };
    let mut set = FontSet::default();
    set.add(Font::new(Arc::new(data), 0).expect("フォントとして読めない"));
    Some(set)
}

fn style() -> ParaStyle {
    ParaStyle {
        text: TextStyle { cjk_font: 0, latin_font: 0, size: 10.0 },
        line_height: 17.5,
        space_before: 0.0,
        space_after: 0.0,
        left_indent: 0.0,
        justify: true,
        keep_with_next: false,
        center: false,
    }
}

#[test]
fn shapes_and_justifies() {
    let Some(fonts) = font() else { return };
    let text = "吾輩は猫である。名前はまだ無い。「この書生というのは時々我々を捕えて煮て食うという話である。」LenpitsuはRustで書かれる。";
    let para = Paragraph { id: None, text: text.into(), spans: vec![], ruby: vec![], objects: vec![], marker: None, style: style() };
    for m in 10..=25 {
        let lines = layout_paragraph(&fonts, &para, m as f32 * 10.0, &Options::default());
        let joined: String = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(joined, text);
        for l in &lines[..lines.len() - 1] {
            assert!((l.width - m as f32 * 10.0).abs() < 0.01, "{m}: {} {}", l.width, l.text);
        }
        // Every character has become a glyph
        let glyphs: usize = lines.iter().flat_map(|l| &l.runs).map(|r| r.glyphs.len()).sum();
        assert!(glyphs >= text.chars().count());
    }
}

/// A dash set two characters wide is one connected line even in a font that leaves a gap between the lines
/// (SimSun).
#[test]
fn dashes_of_a_pair_touch() {
    use skrifa::MetadataProvider;
    let path = "C:/Windows/Fonts/simsun.ttc";
    let Ok(data) = std::fs::read(path) else { return may_skip(path) };
    let mut fonts = FontSet::default();
    fonts.add(Font::new(Arc::new(data.clone()), 0).unwrap());
    let para = Paragraph { id: None, text: "他——走了……".into(), spans: vec![], ruby: vec![], objects: vec![], marker: None, style: style() };
    let mut gaps = Vec::new();
    for pair_width in [0.0, 2.0] {
        let rules = yokogumi::Rules { inseparable: "—…".into(), pair_width, ..Default::default() };
        let l = &layout_paragraph(&fonts, &para, 500.0, &Options { rules: Arc::new(rules), ..Options::default() })[0];
        assert!((l.width - 70.0).abs() < 0.01, "全体の幅は変わらない {}", l.width);
        let face = skrifa::FontRef::from_index(&data, 0).unwrap();
        let m = face.glyph_metrics(skrifa::instance::Size::new(10.0), skrifa::instance::LocationRef::default());
        let g: Vec<_> = l.runs.iter().flat_map(|r| &r.glyphs).filter(|g| g.text == "—").collect();
        let ink = |i: usize| m.bounds(u32::from(g[i].id).into()).map(|b| (g[i].x + b.x_min, g[i].x + b.x_max)).unwrap();
        gaps.push(ink(1).0 - ink(0).1);
        let middle = (ink(0).0 + ink(1).1) / 2.0;
        assert!((middle - 20.0).abs() < 0.1, "2 字分の中央 {middle}");
    }
    assert!(gaps.iter().all(|g| (-0.3..0.0).contains(g)), "{gaps:?}");
}

/// 3 or more dashes in a row are joined into one line, even when the space between characters is spread to
/// justify the line.
#[test]
fn long_dashes_are_one_line() {
    use skrifa::MetadataProvider;
    for path in ["C:/Windows/Fonts/simsun.ttc", "C:/Windows/Fonts/yumin.ttf"] {
        let Ok(data) = std::fs::read(path) else { return may_skip(path) };
        let mut fonts = FontSet::default();
        fonts.add(Font::new(Arc::new(data.clone()), 0).unwrap());
        let face = skrifa::FontRef::from_index(&data, 0).unwrap();
        let m = face.glyph_metrics(skrifa::instance::Size::new(10.0), skrifa::instance::LocationRef::default());
        for (dash, inseparable, pair_width) in [("―", "―…‥", 0.0), ("—", "—…", 0.0), ("—", "—…", 2.0), ("—", "", 0.0)] {
            for n in 2..=7 {
                let rules = Arc::new(yokogumi::Rules { inseparable: inseparable.into(), pair_width, ..Default::default() });
                let text = format!("走走{}了了了了了了了了了了了了了了了", dash.repeat(n));
                for l in &layout_paragraph(&fonts, &plain(&text), 104.0, &Options { rules, ..Options::default() }) {
                    let g: Vec<_> = l.runs.iter().flat_map(|r| &r.glyphs).filter(|g| g.text == dash).collect();
                    let ink: Vec<_> = g.iter().map(|g| m.bounds(u32::from(g.id).into()).map(|b| (g.x + b.x_min, g.x + b.x_max)).unwrap()).collect();
                    for w in ink.windows(2) {
                        let gap = w[1].0 - w[0].1;
                        assert!((-0.6..=0.01).contains(&gap), "{path} {dash} {n} {pair_width}: {gap}");
                    }
                }
            }
        }
    }
}

/// ’ in an English word has no gap around it, even in a font with only a full-width glyph (SimSun).
#[test]
fn apostrophes_in_words_are_narrow() {
    use skrifa::MetadataProvider;
    let path = "C:/Windows/Fonts/simsun.ttc";
    let Ok(data) = std::fs::read(path) else { return may_skip(path) };
    let mut fonts = FontSet::default();
    fonts.add(Font::new(Arc::new(data.clone()), 0).unwrap());
    let width = |text: &str| layout_paragraph(&fonts, &plain(text), 500.0, &Options::default())[0].width;
    for (text, letters) in [("students’ books", 14.0), ("rock ’n’ roll", 11.0), ("the students’", 12.0)] {
        let w = width(text);
        assert!(w < letters * 5.0 + 8.0, "{text}: {w}");
    }
    // Quotation marks are as before (half an em for each mark, the space before it at the start of a line,
    // and 3 Latin letters)
    assert!((width("‘yes’") - 30.0).abs() < 0.01, "{}", width("‘yes’"));
    let l = &layout_paragraph(&fonts, &plain("don’t"), 500.0, &Options::default())[0];
    let face = skrifa::FontRef::from_index(&data, 0).unwrap();
    let m = face.glyph_metrics(skrifa::instance::Size::new(10.0), skrifa::instance::LocationRef::default());
    let g: Vec<_> = l.runs.iter().flat_map(|r| &r.glyphs).collect();
    let ink = |i: usize| m.bounds(u32::from(g[i].id).into()).map(|b| (g[i].x + b.x_min, g[i].x + b.x_max)).unwrap();
    // Characters are half width, 5pt. The gaps before and after ’ are both narrower than 2pt
    for (a, z) in [(2, 3), (3, 4)] {
        let gap = ink(z).0 - ink(a).1;
        assert!((0.0..2.0).contains(&gap), "{gap}");
    }
    assert!((20.0..25.0).contains(&l.width), "{}", l.width);
}

#[test]
fn group_ruby_is_centered() {
    let Some(fonts) = font() else { return };
    let text = "連筆は";
    let para = Paragraph {
        id: None,
        text: text.into(),
        spans: vec![], ruby: vec![Ruby { base: 0..6, text: "れんぴつ".into() }],
        objects: vec![],
        marker: None,
        style: style(),
    };
    let lines = layout_paragraph(&fonts, &para, 100.0, &Options::default());
    assert!(lines[0].has_ruby);
    // 4 ruby characters (5pt×4 = 20pt) fit exactly over 2 base characters (20pt)
    let ruby_run = lines[0].runs.iter().find(|r| r.baseline < 0.0).expect("ルビ");
    assert_eq!(ruby_run.glyphs.len(), 4);
    let first = ruby_run.glyphs[0].x;
    let last = ruby_run.glyphs[3].x + ruby_run.glyphs[3].advance;
    assert!(first.abs() < 0.01 && (last - 20.0).abs() < 0.01, "{first} {last}");
}

fn plain(text: &str) -> Paragraph {
    Paragraph { id: None, text: text.into(), spans: vec![], ruby: vec![], objects: vec![], marker: None, style: style() }
}

/// URLs and long furigana that do not fit on one line are split without running off the paper.
#[test]
fn long_words_and_readings_are_split() {
    let Some(fonts) = font() else { return };
    let url = "資料はhttps://example.com/a/very/long/path/to/some-document.html?query=1を見る。";
    let word = "あ".to_string() + &"x".repeat(80);
    for text in [url, &word] {
        for m in [6, 9, 15] {
            let measure = m as f32 * 10.0;
            let lines = layout_paragraph(&fonts, &plain(text), measure, &Options::default());
            assert_eq!(lines.iter().map(|l| l.text.as_str()).collect::<String>(), text);
            for l in &lines {
                let end = l.runs.iter().flat_map(|r| &r.glyphs).map(|g| g.x + g.advance).fold(0.0f32, f32::max);
                assert!(end <= measure + 0.1, "{m}: {end} {}", l.text);
            }
        }
    }
    // Words that fit are not split in the middle, as before
    let lines = layout_paragraph(&fonts, &plain("あいうえおかきくword"), 100.0, &Options::default());
    assert_eq!(lines[1].text, "word");
    let mut p = plain("東西南北春夏秋冬の話");
    p.ruby = vec![Ruby { base: 0..24, text: "とうざいなんぼくしゅんかしゅうとう".into() }];
    let lines = layout_paragraph(&fonts, &p, 50.0, &Options::default());
    assert!(lines.iter().all(|l| l.width <= 50.1), "{lines:?}");
    assert_eq!(lines.iter().map(|l| l.text.as_str()).collect::<String>(), p.text);
}

/// A change of look in the middle of base characters takes effect per character.
#[test]
fn styles_inside_a_ruby_base() {
    let Some(mut fonts) = font() else { return };
    let Ok(data) = std::fs::read("C:/Windows/Fonts/consola.ttf") else { return may_skip("consola.ttf") };
    let other = fonts.add(Font::new(Arc::new(data), 0).unwrap());
    let mut p = plain("漢字X");
    p.ruby = vec![Ruby { base: 0..7, text: "かんじえっくす".into() }];
    let st = TextStyle { cjk_font: other, latin_font: other, size: 10.0 };
    p.spans = vec![Span { range: 6..7, style: st, shift: 0.0, tag: 3 }];
    let lines = layout_paragraph(&fonts, &p, 100.0, &Options::default());
    let base: Vec<_> = lines[0].runs.iter().filter(|r| r.baseline >= 0.0).collect();
    assert!(base.iter().any(|r| r.font == other && r.tag == 3 && r.glyphs.len() == 1), "{base:?}");
    assert!(base.iter().any(|r| r.font == 0 && r.glyphs.len() == 2));
}

#[test]
fn every_character_has_a_place() {
    let Some(fonts) = font() else { return };
    let mut p = plain("夏休みの本「図鑑」は word と、漢字。");
    p.id = Some("p".into());
    let at = p.text.find("漢字").unwrap();
    p.ruby = vec![yokogumi::Ruby { base: at..at + 6, text: "かんじ".into() }];
    let page = yokogumi::PageSpec { width: 140.0, height: 300.0, margin_top: 10.0, margin_bottom: 10.0, margin_left: 20.0, margin_right: 20.0 };
    let pages = yokogumi::layout(&fonts, std::slice::from_ref(&p), &page, &Options::default());
    let spots = &pages[0].spots;
    // The characters in a line are lined up from the left without gaps
    for w in spots.windows(2).filter(|w| w[0].y == w[1].y) {
        assert!(w[0].at < w[1].at && w[0].x + w[0].width <= w[1].x + 0.01, "{w:?}");
    }
    // Every character has a place, except spaces at the start of a line
    for (i, c) in p.text.char_indices().filter(|(_, c)| *c != ' ') {
        assert!(spots.iter().any(|s| s.at == i), "{i} {c}");
    }
    assert!(spots.iter().all(|s| s.block == 0 && s.width >= 0.0 && s.height > 0.0));
    assert!(spots.last().unwrap().y > spots[0].y);
}

#[test]
fn pages_can_be_taken_one_by_one() {
    let Some(fonts) = font() else { return };
    let flow: Vec<Flow> = (0..40).map(|_| Flow::Paragraph(plain("一行の文。"))).collect();
    let page = yokogumi::PageSpec { width: 200.0, height: 100.0, margin_top: 10.0, margin_bottom: 10.0, margin_left: 10.0, margin_right: 10.0 };
    let all = yokogumi::layout_flow(&fonts, &flow, &page, &Options::default());
    let mut some = Vec::new();
    yokogumi::layout_flow_each(&fonts, &flow, &page, &Options::default(), |p| {
        some.push(p);
        some.len() < 3
    });
    assert_eq!(some, all[..3]);
}

/// Always moves on by one page at a page break. No blank page is added even if the previous page was exactly
/// full.
#[test]
fn a_page_break_starts_one_new_page() {
    let Some(fonts) = font() else { return };
    let line = || Flow::Paragraph(plain("一行の文。"));
    let page = yokogumi::PageSpec { width: 200.0, height: 100.0, margin_top: 10.0, margin_bottom: 10.0, margin_left: 10.0, margin_right: 10.0 };
    let pages = |flow: Vec<Flow>| yokogumi::layout_flow(&fonts, &flow, &page, &Options::default()).iter().map(|p| p.runs.len()).collect::<Vec<_>>();
    let full = pages((0..30).map(|_| line()).collect())[0];
    for n in [1, full - 1, full] {
        let mut flow: Vec<Flow> = (0..n).map(|_| line()).collect();
        flow.extend([Flow::PageBreak, line(), Flow::PageBreak, Flow::Paragraph(plain("")), Flow::PageBreak, line()]);
        assert_eq!(pages(flow), [n, 1, 0, 1], "{n} 行のあと");
    }
    // A heading stays on the previous page if a page break follows
    let head = Flow::Paragraph(Paragraph { style: ParaStyle { keep_with_next: true, ..plain("").style }, ..plain("見出し") });
    let mut flow: Vec<Flow> = (0..full - 1).map(|_| line()).collect();
    flow.extend([head, Flow::PageBreak, line()]);
    assert_eq!(pages(flow), [full, 1]);
}

/// Tabs become a space of 2 characters, not box symbols.
#[test]
fn a_tab_is_a_wide_space() {
    let Some(fonts) = font() else { return };
    let lines = layout_paragraph(&fonts, &plain("月\t貸出"), 200.0, &Options::default());
    let glyphs: Vec<_> = lines[0].runs.iter().flat_map(|r| &r.glyphs).collect();
    assert!(glyphs.iter().all(|g| g.id != 0), "{glyphs:?}");
    let x = |t: &str| glyphs.iter().find(|g| g.text == t).unwrap().x;
    assert!((x("貸") - x("月") - 30.0).abs() < 0.01, "{glyphs:?}");
}

/// Reusing the results for characters already looked up gives the same as laying out with the font reloaded
/// every time.
#[test]
fn shaped_text_is_reused_without_changes() {
    let Some(shared) = font() else { return };
    let words = ["吾輩は猫である。", "「AVATAR To fi」、がき\u{3099}", "１２ Lenpitsu 2026", "吾輩は、AVATAR To"];
    for size in [10.0, 6.5, 24.0] {
        for (i, w) in words.iter().chain(&words).enumerate() {
            let mut st = style();
            st.text.size = size;
            let ruby = if i % 2 == 0 { vec![Ruby { base: 0..6, text: "わがはい".into() }] } else { vec![] };
            let ruby = if w.starts_with("吾輩") { ruby } else { vec![] };
            let para = Paragraph { id: None, text: w.repeat(3), spans: vec![], ruby, objects: vec![], marker: None, style: st };
            let once = |f: &FontSet| layout_paragraph(f, &para, 120.0, &Options::default());
            assert_eq!(once(&shared), once(&font().unwrap()), "{w} {size}");
        }
    }
}
