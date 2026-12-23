//! Tests that lay out with a real font, given in the environment variable `YOKOGUMI_TEST_FONT`
//! (.ttf/.otf/.ttc). Without it, looks for BIZ UDMincho on Windows, and does nothing if neither is found.

use std::sync::Arc;

use yokogumi::{Font, FontSet, Options, ParaStyle, Paragraph, Ruby, TextStyle, layout_paragraph};

fn font() -> Option<FontSet> {
    let path = std::env::var("YOKOGUMI_TEST_FONT").unwrap_or_else(|_| "C:/Windows/Fonts/BIZ-UDMinchoM.ttc".into());
    let data = std::fs::read(path).ok()?;
    let mut set = FontSet::default();
    set.add(Font::new(Arc::new(data), 0)?);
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
