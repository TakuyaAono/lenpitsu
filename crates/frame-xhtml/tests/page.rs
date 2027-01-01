use frame_xhtml::*;

fn font() -> FontRef {
    FontRef { family: "f".into(), weight: 400, italic: false, synthetic_bold: false, generic: None }
}

fn text(x: f64, s: &str, width: f64, ls: f64) -> Item {
    Item::Text(Text {
        x,
        baseline: 100.0,
        size: 10.0,
        font: font(),
        color: "#000000".into(),
        text: s.into(),
        letter_spacing: ls,
        width,
        line: None,
    })
}

#[test]
fn baseline_uses_two_em_strut() {
    let page = Page { width: 200.0, height: 300.0, items: vec![text(10.0, "あ", 10.0, 0.0)], src_ids: vec!["p_1".into()] };
    let x = page_xhtml(&page, &PageOptions { title: "t".into(), lang: "ja".into(), css_href: "c.css".into() });
    assert!(x.contains("content=\"width=200, height=300\""));
    assert!(x.contains("top:80px"), "{x}"); // 100 - 2 * 10
    assert!(x.contains("data-src=\"p_1\""));
}

#[test]
fn runs_on_one_line_are_merged_with_gap_as_letter_spacing() {
    // 3px of space after 「あい」, then 「う」
    let page = Page {
        width: 200.0,
        height: 300.0,
        items: vec![text(10.0, "あい", 20.0, 0.0), text(33.0, "う", 10.0, 0.0)],
        src_ids: vec![],
    };
    let x = page_xhtml(&page, &PageOptions { title: "t".into(), lang: "ja".into(), css_href: "c.css".into() });
    assert_eq!(x.matches("class=\"t\"").count(), 1, "{x}");
    assert!(x.contains("あ<span style=\"letter-spacing:3px\">い</span>う"), "{x}");
}

#[test]
fn far_apart_runs_are_not_merged_and_text_is_escaped() {
    let page = Page {
        width: 200.0,
        height: 300.0,
        items: vec![text(10.0, "a\u{1}<\u{FFFF}b", 30.0, 0.0), text(150.0, "&", 10.0, 0.0)],
        src_ids: vec![],
    };
    let x = page_xhtml(&page, &PageOptions { title: "t".into(), lang: "ja".into(), css_href: "c.css".into() });
    assert_eq!(x.matches("class=\"t\"").count(), 2);
    assert!(x.contains("a&lt;b") && x.contains("&amp;"));
}

#[test]
fn css_disables_automatic_spacing() {
    let css = page_css(&[FontFace { family: "f".into(), sources: vec![FontSource::Url("f.ttf".into())], weight: "400".into(), italic: false }]);
    assert!(css.contains("text-spacing-trim: space-all"));
    assert!(css.contains("@font-face { font-family: 'f'; src: url('f.ttf')"));
}

#[test]
fn css_refers_to_local_fonts_without_embedding() {
    let face = FontFace {
        family: "rpm".into(),
        sources: vec![FontSource::Local("BIZ UDMincho Medium".into()), FontSource::Local("BIZUDMincho-Medium".into())],
        weight: "400".into(),
        italic: false,
    };
    let css = page_css(&[face, FontFace { family: "none".into(), sources: vec![], weight: "400".into(), italic: false }]);
    assert!(css.contains("src: local('BIZ UDMincho Medium'), local('BIZUDMincho-Medium');"));
    assert!(!css.contains("url("));
    assert!(!css.contains("'none'"));
}

#[test]
fn generic_family_is_written_as_fallback() {
    let mut f = font();
    f.generic = Some("sans-serif".into());
    let page = Page {
        width: 100.0,
        height: 100.0,
        items: vec![Item::Text(Text {
            x: 0.0,
            baseline: 10.0,
            size: 10.0,
            font: f,
            color: "#000000".into(),
            text: "a".into(),
            letter_spacing: 0.0,
            width: 0.0,
            line: None,
        })],
        src_ids: vec![],
    };
    let x = page_xhtml(&page, &PageOptions { title: "t".into(), lang: "ja".into(), css_href: "c.css".into() });
    assert!(x.contains("font-family:&apos;f&apos;,sans-serif;"), "{x}");
}

/// A font without bold or italic faces allows synthesis for that text only. Links are laid over as
/// transparent rectangles.
#[test]
fn synthetic_styles_and_links() {
    let mut f = font();
    f.synthetic_bold = true;
    f.italic = true;
    let page = Page {
        width: 100.0,
        height: 100.0,
        items: vec![
            Item::Text(Text { x: 0.0, baseline: 20.0, size: 10.0, font: f, color: "#000".into(), text: "字".into(), letter_spacing: 0.0, width: 10.0, line: None }),
            Item::Link(frame_xhtml::Link { x: 0.0, y: 10.0, width: 10.0, height: 12.0, href: "https://example.com/?a=1&b=2".into(), label: None }),
        ],
        src_ids: vec![],
    };
    let x = page_xhtml(&page, &PageOptions { title: "t".into(), lang: "ja".into(), css_href: "c.css".into() });
    assert!(x.contains("font-weight:700;font-style:italic;font-synthesis:weight style;"), "{x}");
    assert!(x.contains("<a class=\"l\" href=\"https://example.com/?a=1&amp;b=2\""), "{x}");
}

/// Text placed directly remains even if every character has letter spacing (lines with only spans looked
/// shifted down on Kindle).
#[test]
fn the_common_spacing_is_on_the_line_itself() {
    let render = |items| page_xhtml(&Page { width: 200.0, height: 300.0, items, src_ids: vec![] }, &PageOptions { title: "t".into(), lang: "ja".into(), css_href: "c.css".into() });
    let x = render(vec![text(10.0, "あいう", 31.5, 0.5)]);
    assert!(x.contains("letter-spacing:0.5px;color") && x.contains("</span>あいう</div>"), "{x}");
    // Only characters with a different letter spacing become spans. 0 is written too
    let x = render(vec![text(10.0, "あいう", 31.5, 0.5), text(41.5, "え", 10.0, 0.0)]);
    assert!(x.contains("</span>あいう<span style=\"letter-spacing:0px\">え</span></div>"), "{x}");
}

/// A paragraph becomes one element, and the text inside a line flows continuously even if the fonts differ.
/// Line spacing and indents stay as set.
#[test]
fn a_paragraph_is_one_block_with_fixed_lines() {
    let t = |index, x, up: f64, s: &str, family: &str| {
        let baseline = 100.0 + 20.0 * index as f64;
        Item::Text(Text {
            x,
            baseline: baseline - up,
            size: 10.0,
            font: FontRef { family: family.into(), ..font() },
            color: "#000000".into(),
            text: s.into(),
            letter_spacing: 0.0,
            width: 10.0 * s.chars().count() as f64,
            line: Some(Line { para: 0, index, baseline, part: usize::from(s == "お") }),
        })
    };
    let ruby = text(20.0, "る", 5.0, 0.0);
    // Line 1: "あいう" + "ab" in another font. Line 2: "え" + superscript "2" + (after a formula) "お"
    let items = vec![t(0, 20.0, 0.0, "あいう", "f"), ruby, t(0, 52.0, 0.0, "ab", "g"), t(1, 10.0, 0.0, "え", "f"), t(1, 20.0, 3.0, "2", "f"), t(1, 32.0, 0.0, "お", "f")];
    let x = page_xhtml(&Page { width: 200.0, height: 300.0, items, src_ids: vec![] }, &PageOptions { title: "t".into(), lang: "ja".into(), css_href: "c.css".into() });
    let b = "<span class=\"b\" style=\"height:20px\"></span>";
    let want = format!(
        "<p class=\"t\" style=\"left:20px;top:80px;font-size:10px;font-family:&apos;f&apos;;color:#000000\">\
         <span class=\"n\" style=\"height:20px\">{b}あい<span style=\"letter-spacing:2px\">う</span><span style=\"font-family:&apos;g&apos;\">ab</span></span>\
         <span class=\"n\" style=\"margin-left:-10px\">{b}え<span style=\"vertical-align:3px\">2</span>\
         <span class=\"a\" style=\"left:12px;top:20px\">{b}お</span></span></p>\n<div class=\"t\""
    );
    assert!(x.contains(&want), "{x}\n{want}");
}

/// Even in a paragraph with mostly superscripts, ordinary characters are on the baseline of the line, and
/// superscripts above it.
#[test]
fn a_line_with_mostly_raised_letters_keeps_its_baseline() {
    let t = |x, up: f64, s: &str| {
        Item::Text(Text {
            x,
            baseline: 100.0 - up,
            size: 10.0,
            font: font(),
            color: "#000000".into(),
            text: s.into(),
            letter_spacing: 0.0,
            width: 10.0 * s.chars().count() as f64,
            line: Some(Line { para: 0, index: 0, baseline: 100.0, part: 0 }),
        })
    };
    let b = "<span class=\"b\" style=\"height:20px\"></span>";
    for (up, style) in [(3.0, "vertical-align:3px"), (-2.0, "vertical-align:-2px")] {
        let x = page_xhtml(
            &Page { width: 200.0, height: 300.0, items: vec![t(20.0, 0.0, "2"), t(30.0, up, "100")], src_ids: vec![] },
            &PageOptions { title: "t".into(), lang: "ja".into(), css_href: "c.css".into() },
        );
        assert!(x.contains("left:20px;top:80px;"), "{x}");
        assert!(x.contains(&format!("{b}2<span style=\"{style}\">100</span>")), "{x}");
    }
}

/// Voiced marks, accents and variation selectors go into the same element as the character they belong to,
/// even if the spacing is adjusted after them.
#[test]
fn marks_stay_with_their_letter() {
    for (a, n) in [("あか\u{3099}", "か\u{3099}"), ("ae\u{301}", "e\u{301}"), ("あ葛\u{e0100}", "葛\u{e0100}")] {
        let t = |x, s: &str, width| Item::Text(Text { x, baseline: 100.0, size: 10.0, font: font(), color: "#000000".into(), text: s.into(), letter_spacing: 0.0, width, line: Some(Line { para: 0, index: 0, baseline: 100.0, part: 0 }) });
        let x = page_xhtml(
            &Page { width: 200.0, height: 300.0, items: vec![t(20.0, a, 20.0), t(42.5, "うえお", 30.0)], src_ids: vec![] },
            &PageOptions { title: "t".into(), lang: "ja".into(), css_href: "c.css".into() },
        );
        assert!(x.contains(&format!("<span style=\"letter-spacing:2.5px\">{n}</span>")), "{x}");
    }
}
