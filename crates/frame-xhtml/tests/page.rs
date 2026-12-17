use frame_xhtml::*;

fn font() -> FontRef {
    FontRef { family: "f".into(), weight: 400, italic: false }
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
    let css = page_css(&[FontFace { family: "f".into(), href: "f.ttf".into(), weight: "400".into(), italic: false }]);
    assert!(css.contains("text-spacing-trim: space-all"));
    assert!(css.contains("@font-face { font-family: 'f'; src: url('f.ttf')"));
}
