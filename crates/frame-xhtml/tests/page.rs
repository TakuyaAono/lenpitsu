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
        items: vec![text(10.0, "a<b", 30.0, 0.0), text(150.0, "&", 10.0, 0.0)],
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
            Item::Text(Text { x: 0.0, baseline: 20.0, size: 10.0, font: f, color: "#000".into(), text: "字".into(), letter_spacing: 0.0, width: 10.0 }),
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
