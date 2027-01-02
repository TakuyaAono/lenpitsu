//! Tests that lay out with a real font, given in the environment variable `YOKOGUMI_TEST_FONT`
//! (.ttf/.otf/.ttc). Without it, looks for BIZ UDMincho on Windows, and fails if neither is found.

use std::sync::Arc;

use yokogumi::{Flow, Notes, Font, FontSet, Options, ParaStyle, Paragraph, Ruby, Span, TextStyle, layout_paragraph};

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

/// Kinsoku at line starts and ends is also kept with fonts whose characters have different widths (BIZ
/// UDPMincho, MS PMincho and so on).
#[test]
fn narrow_punctuation_keeps_the_line_rules() {
    for (path, index) in [("BIZ-UDMinchoM.ttc", 1), ("BIZ-UDGothicR.ttc", 1), ("msmincho.ttc", 1), ("msgothic.ttc", 2)] {
        let Ok(data) = std::fs::read(format!("C:/Windows/Fonts/{path}")) else { continue };
        let mut fonts = FontSet::default();
        fonts.add(Font::new(Arc::new(data), index).unwrap());
        let text = "名前は、まだ無い。「ニャー」と（鳴く）。『本』・【注】と、「『二重』」。それから、「はい。」と。".repeat(3);
        let para = Paragraph { id: None, text: text.clone(), spans: vec![], ruby: vec![], objects: vec![], marker: None, style: style() };
        for m in 60..=260 {
            let lines = layout_paragraph(&fonts, &para, m as f32, &Options::default());
            assert_eq!(lines.iter().map(|l| l.text.as_str()).collect::<String>(), text);
            for (i, l) in lines.iter().enumerate().filter(|(_, l)| !l.forced) {
                assert!(!l.text.ends_with(['「', '（', '『', '【']), "{path} {m}: {}", l.text);
                let after_forced = i > 0 && lines[i - 1].forced;
                assert!(i == 0 || after_forced || !l.text.starts_with(['」', '）', '』', '】', '。', '、', '・']), "{path} {m}: {}", l.text);
            }
        }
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

/// 3 or more dashes in a row are not split at the end of a line. Long runs are split.
#[test]
fn long_dashes_stay_together() {
    let path = "C:/Windows/Fonts/yumin.ttf";
    let Ok(data) = std::fs::read(path) else { return may_skip(path) };
    let mut fonts = FontSet::default();
    fonts.add(Font::new(Arc::new(data), 0).unwrap());
    let lines = |text: &str| layout_paragraph(&fonts, &plain(text), 100.0, &Options::default());
    for dash in ["―", "—"] {
        for n in 3..=8 {
            for before in 0..12 {
                let ls = lines(&format!("{}{}走走走", "走".repeat(before), dash.repeat(n)));
                assert_eq!(ls.iter().filter(|l| l.text.contains(dash)).count(), 1, "{dash} {before} {n}");
                assert!(ls.iter().all(|l| !l.forced && l.width < 100.1), "{dash} {before} {n}");
            }
        }
        assert!(lines(&dash.repeat(30)).len() >= 3);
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
        spans: vec![], ruby: vec![Ruby { base: 0..6, text: "れんぴつ".into(), tag: 0 }],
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
    p.ruby = vec![Ruby { base: 0..24, text: "とうざいなんぼくしゅんかしゅうとう".into(), tag: 0 }];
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
    p.ruby = vec![Ruby { base: 0..7, text: "かんじえっくす".into(), tag: 0 }];
    let st = TextStyle { cjk_font: other, latin_font: other, size: 10.0 };
    p.spans = vec![Span { range: 6..7, style: st, shift: 0.0, tag: 3, note: None }];
    let lines = layout_paragraph(&fonts, &p, 100.0, &Options::default());
    let base: Vec<_> = lines[0].runs.iter().filter(|r| r.baseline >= 0.0).collect();
    assert!(base.iter().any(|r| r.font == other && r.tag == 3 && r.glyphs.len() == 1), "{base:?}");
    assert!(base.iter().any(|r| r.font == 0 && r.glyphs.len() == 2));
}

/// Even if the base text starts or ends with a half-width space, in the middle or at the end of a line, the
/// characters and the reading do not disappear.
#[test]
fn a_base_with_spaces_is_kept() {
    let Some(fonts) = font() else { return };
    for (text, base) in [("前 漢字 後", 3..11), ("前 漢字", 3..10), (" 漢字", 0..7), ("漢字 ", 0..7), ("前  ", 3..5)] {
        let mut p = plain(text);
        p.ruby = vec![Ruby { base, text: "かんじ".into(), tag: 0 }];
        let lines = layout_paragraph(&fonts, &p, 100.0, &Options::default());
        let drawn = |ruby: bool| -> String {
            lines[0].runs.iter().filter(|r| (r.baseline < 0.0) == ruby).flat_map(|r| &r.glyphs).map(|g| g.text.as_str()).collect::<String>().split_whitespace().collect()
        };
        assert_eq!((drawn(false), drawn(true)), (text.split_whitespace().collect(), "かんじ".into()), "{text:?}");
    }
}

#[test]
fn every_character_has_a_place() {
    let Some(fonts) = font() else { return };
    let mut p = plain("夏休みの本「図鑑」は word と、漢字。");
    p.id = Some("p".into());
    let at = p.text.find("漢字").unwrap();
    p.ruby = vec![yokogumi::Ruby { base: at..at + 6, text: "かんじ".into(), tag: 0 }];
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
            let ruby = if i % 2 == 0 { vec![Ruby { base: 0..6, text: "わがはい".into(), tag: 0 }] } else { vec![] };
            let ruby = if w.starts_with("吾輩") { ruby } else { vec![] };
            let para = Paragraph { id: None, text: w.repeat(3), spans: vec![], ruby, objects: vec![], marker: None, style: st };
            let once = |f: &FontSet| layout_paragraph(f, &para, 120.0, &Options::default());
            assert_eq!(once(&shared), once(&font().unwrap()), "{w} {size}");
        }
    }
}

/// Lays out paragraphs of `lines` lines each, with one number and one footnote each.
fn with_notes(fonts: &FontSet, paras: &[(&str, Option<&str>)], height: f32) -> Vec<yokogumi::Page> {
    let small = TextStyle { cjk_font: 0, latin_font: 0, size: 6.5 };
    let mut notes = Notes { gap: (6.0, 4.0), ..Notes::default() };
    let mut flow = Vec::new();
    for (text, note) in paras {
        let mut p = plain(text);
        if let Some(n) = note {
            let i = notes.paragraphs.len();
            let number = (i + 1).to_string();
            let from = p.text.len();
            p.text.push_str(&number);
            p.text.push_str("、終わり。");
            p.spans.push(Span { range: from..from + number.len(), style: small, shift: 3.8, tag: 0, note: Some(i) });
            let mut np = plain(n);
            np.marker = Some(number);
            np.style = ParaStyle { text: TextStyle { size: 8.0, ..small }, line_height: 12.0, left_indent: 10.0, ..style() };
            notes.paragraphs.push(np);
        }
        flow.push(Flow::Paragraph(p));
    }
    let page = yokogumi::PageSpec { width: 240.0, height, margin_top: 20.0, margin_bottom: 20.0, margin_left: 20.0, margin_right: 20.0 };
    let mut out = Vec::new();
    yokogumi::layout_notes_each(fonts, &flow, &notes, &page, &Options::default(), |p| {
        out.push(p);
        true
    });
    out
}

fn text_of(p: &yokogumi::Page, size: f32) -> String {
    p.runs.iter().filter(|r| (r.size - size).abs() < 0.01).flat_map(|r| &r.glyphs).map(|g| g.text.as_str()).collect()
}

/// A number is not separated from the previous character, and the footnote is at the bottom of the same page
/// as its number, without overlapping the text.
#[test]
fn notes_stay_with_their_numbers() {
    let Some(fonts) = font() else { return };
    let body = "本文の文字が続く。".repeat(9);
    let paras: Vec<_> = (0..12).map(|i| (body.as_str(), (i % 2 == 0).then_some("注の文。二行に届くほどの長さがある、少し長めの注を書いておく。もう少し。"))).collect();
    let pages = with_notes(&fonts, &paras, 260.0);
    assert!(pages.len() > 3);
    let mut seen = 0;
    for p in &pages {
        let numbers = p.runs.iter().filter(|r| (r.size - 6.5).abs() < 0.01).count();
        let notes = text_of(p, 8.0).matches("注の文。").count();
        assert_eq!(numbers, notes);
        seen += notes;
        let lowest = p.runs.iter().filter(|r| r.size > 9.0).map(|r| r.baseline).fold(0.0, f32::max);
        if let Some((_, y, w)) = p.note_rule {
            assert!(lowest < y, "{lowest} {y}");
            assert!((w - 200.0 / 3.0).abs() < 0.1);
            let last = p.runs.iter().map(|r| r.baseline).fold(0.0, f32::max);
            assert!(last < 240.0 && last > 228.0, "ページの下に置く {last}");
        }
    }
    assert_eq!(seen, 6);
    // Whatever the width, a number never comes at the start of a line
    for n in 10..40 {
        let text = "字".repeat(n);
        let p = &with_notes(&fonts, &[(&text, Some("注"))], 260.0)[0];
        let x = p.runs.iter().find(|r| (r.size - 6.5).abs() < 0.01).unwrap().glyphs[0].x;
        assert!(x > 25.0, "{n}: {x}");
    }
}

/// A Latin "." is not separated from the number even when spaces are spread to justify the line.
#[test]
fn a_stop_stays_with_the_number() {
    let Some(fonts) = font() else { return };
    let small = TextStyle { cjk_font: 0, latin_font: 0, size: 6.5 };
    let mut p = plain("Call me Ishmael1. Some years ago I thought I would sail about a little and see the watery part of the world.");
    p.spans.push(Span { range: 15..16, style: small, shift: 3.8, tag: 0, note: Some(0) });
    let notes = Notes { paragraphs: vec![plain("注")], gap: (6.0, 4.0) };
    let page = yokogumi::PageSpec { width: 240.0, height: 260.0, margin_top: 20.0, margin_bottom: 20.0, margin_left: 20.0, margin_right: 20.0 };
    let mut pages = Vec::new();
    yokogumi::layout_notes_each(&fonts, &[Flow::Paragraph(p)], &notes, &page, &Options::default(), |p| {
        pages.push(p);
        true
    });
    let x = |size: f32, text: &str| pages[0].runs.iter().filter(|r| (r.size - size).abs() < 0.01).flat_map(|r| &r.glyphs).find(|g| g.text.contains(text)).unwrap().x;
    let gap = x(10.0, ".") - x(6.5, "1");
    assert!(gap > 0.0 && gap < 6.0, "{gap}");
}

/// A very long footnote continues on the next page, and no character is lost.
#[test]
fn long_notes_continue() {
    let Some(fonts) = font() else { return };
    let long = "長い注の文。".repeat(200);
    let pages = with_notes(&fonts, &[("前の段落。", None), ("本文", Some(&long)), ("次の本文", Some("短い注。")), ("後の段落。", None)], 260.0);
    let all: String = pages.iter().map(|p| text_of(p, 8.0)).collect();
    assert_eq!(all.matches("長い注の文。").count(), 200);
    assert_eq!(all.matches("短い注。").count(), 1);
    for p in &pages[..pages.len() - 1] {
        let (_, y, _) = p.note_rule.expect("続きがある");
        assert!(y > 20.0 + 220.0 / 3.0 - 13.0, "{y}");
    }
    assert!(text_of(&pages[0], 10.0).contains("、終わり。"), "ページを送らずに始める");
}

/// Footnotes in a table. The footnotes of a repeated heading appear only once.
#[test]
fn notes_in_tables() {
    let Some(fonts) = font() else { return };
    let small = TextStyle { cjk_font: 0, latin_font: 0, size: 6.5 };
    let mut notes = Notes { gap: (6.0, 4.0), ..Notes::default() };
    let cells = (0..30)
        .map(|row| {
            let mut p = plain("項目");
            p.style.space_after = 0.0;
            if row % 5 == 0 {
                let i = notes.paragraphs.len();
                p.text.push_str(&format!("{}", i + 1));
                p.spans.push(Span { range: 6..p.text.len(), style: small, shift: 3.8, tag: 0, note: Some(i) });
                let mut np = plain("表の注。");
                np.style = ParaStyle { text: TextStyle { size: 8.0, ..small }, line_height: 12.0, left_indent: 10.0, ..style() };
                notes.paragraphs.push(np);
            }
            yokogumi::TableCell { row, col: 0, rows: 1, cols: 1, header: row == 0, align_right: false, paragraphs: vec![p] }
        })
        .collect();
    let flow = [Flow::Table(yokogumi::Table { cells, padding: (5.0, 3.0), space_before: 0.0, space_after: 0.0 })];
    let page = yokogumi::PageSpec { width: 240.0, height: 260.0, margin_top: 20.0, margin_bottom: 20.0, margin_left: 20.0, margin_right: 20.0 };
    let mut pages = Vec::new();
    yokogumi::layout_notes_each(&fonts, &flow, &notes, &page, &Options::default(), |p| {
        pages.push(p);
        true
    });
    assert!(pages.len() > 2);
    let all: String = pages.iter().map(|p| text_of(p, 8.0)).collect();
    assert_eq!(all.matches("表の注。").count(), 6);
    for p in &pages {
        let low = p.cells.iter().map(|c| c.y + c.height).fold(0.0, f32::max);
        assert!(low <= p.note_rule.map_or(240.1, |r| r.1), "{low} {:?}", p.note_rule);
    }
}

/// A table that repeats a tall heading row is laid out to the end even with a long footnote, and no
/// characters are lost.
#[test]
fn tall_headers_and_long_notes_in_tables_end() {
    let Some(fonts) = font() else { return };
    let small = TextStyle { cjk_font: 0, latin_font: 0, size: 6.5 };
    let mut all = Vec::new();
    for height in 200..330 {
        all.extend((3..=6).flat_map(|h| [(20, 60), (90, 60), (90, 200)].map(|(b, n)| (height as f32, h, b, n))));
    }
    for (height, head, body, note) in all {
        let page = yokogumi::PageSpec { width: 240.0, height, margin_top: 20.0, margin_bottom: 20.0, margin_left: 20.0, margin_right: 20.0 };
        let mut p = plain(&"本文の字。".repeat(body));
        let at = p.text.len();
        p.text.push('1');
        p.spans.push(Span { range: at..at + 1, style: small, shift: 3.8, tag: 0, note: Some(0) });
        let mut np = plain(&"長い注の文。".repeat(note));
        np.style = ParaStyle { text: TextStyle { size: 8.0, ..small }, line_height: 12.0, left_indent: 10.0, ..style() };
        let notes = Notes { paragraphs: vec![np], gap: (6.0, 4.0) };
        let cell = |row, p| yokogumi::TableCell { row, col: 0, rows: 1, cols: 1, header: row == 0, align_right: false, paragraphs: vec![p] };
        let cells = vec![cell(0, plain(&"見出しの字。".repeat(3 * head))), cell(1, p), cell(2, plain("後"))];
        let flow = [Flow::Table(yokogumi::Table { cells, padding: (5.0, 3.0), space_before: 0.0, space_after: 0.0 })];
        let mut pages = Vec::new();
        yokogumi::layout_notes_each(&fonts, &flow, &notes, &page, &Options::default(), |p| {
            pages.push(p);
            pages.len() < 200
        });
        assert!(pages.len() < 200, "終わらない: {height} {head} {body} {note}");
        let all: String = pages.iter().map(|p| text_of(p, 10.0)).collect();
        assert_eq!(all.matches('本').count(), body);
        let notes: String = pages.iter().map(|p| text_of(p, 8.0)).collect();
        assert_eq!(notes.matches('長').count(), note, "{head} {body} {note}");
    }
}
