//! Tests that typeset with a real math font, given in `SUUSHIKI_TEST_FONT` (path) and
//! `SUUSHIKI_TEST_FONT_INDEX`. Without them, looks for Cambria Math on Windows, and fails if it is missing.

use suushiki::{MathFont, MathItem};

/// Fails if there is no font (does not report success without checking anything). To skip where there is
/// none, set `LENPITSU_SKIP_FONT_TESTS=1`.
fn may_skip(what: &str) {
    let ok = std::env::var_os("LENPITSU_SKIP_FONT_TESTS").is_some_and(|v| v == "1");
    assert!(ok, "検査に使うフォントがない: {what}。飛ばすなら LENPITSU_SKIP_FONT_TESTS=1");
    eprintln!("飛ばした: {what}");
}

fn with_font(f: impl FnOnce(&MathFont<'_>)) {
    let path = std::env::var("SUUSHIKI_TEST_FONT").unwrap_or_else(|_| "C:/Windows/Fonts/cambria.ttc".into());
    let index = std::env::var("SUUSHIKI_TEST_FONT_INDEX").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let Ok(data) = std::fs::read(&path) else { return may_skip(&path) };
    let font = MathFont::new(&data, index).expect("MATH 表のあるフォント");
    f(&font);
}

#[test]
fn superscript_is_raised_and_subscript_lowered() {
    with_font(|f| {
        let b = f.layout_latex("x^2_i", 10.0, false).unwrap();
        let ys: Vec<f32> = b.items.iter().filter_map(|i| if let MathItem::Glyph { y, .. } = i { Some(*y) } else { None }).collect();
        assert_eq!(ys.len(), 3);
        assert_eq!(ys[0], 0.0);
        assert!(ys[1] < -2.0, "上付きは上へ: {}", ys[1]);
        assert!(ys[2] > 1.0, "下付きは下へ: {}", ys[2]);
        // Scripts are small
        let sizes: Vec<f32> = b.items.iter().filter_map(|i| if let MathItem::Glyph { size, .. } = i { Some(*size) } else { None }).collect();
        assert!(sizes[1] < 10.0 && sizes[2] < 10.0);
    });
}

#[test]
fn fraction_rule_is_on_axis() {
    with_font(|f| {
        let b = f.layout_latex(r"\frac{a}{b}", 10.0, true).unwrap();
        let axis = f.axis_height(10.0);
        let rule = b.items.iter().find_map(|i| if let MathItem::Rule { y, h, .. } = i { Some(y + h / 2.0) } else { None }).unwrap();
        assert!((rule + axis).abs() < 0.01, "線の中心 {rule}、軸 {axis}");
        assert!(b.ascent > axis && b.descent > 0.0);
    });
}

#[test]
fn delimiters_grow_with_content() {
    with_font(|f| {
        let small = f.layout_latex(r"\left( x \right)", 10.0, false).unwrap();
        let big = f.layout_latex(r"\left( \frac{\frac{a}{b}}{\frac{c}{d}} \right)", 10.0, true).unwrap();
        assert!(big.ascent + big.descent > (small.ascent + small.descent) * 2.0);
    });
}

#[test]
fn display_operator_is_larger() {
    with_font(|f| {
        let t = f.layout_latex(r"\sum", 10.0, false).unwrap();
        let d = f.layout_latex(r"\sum", 10.0, true).unwrap();
        assert!(d.ascent + d.descent > t.ascent + t.descent);
        // In display style, limits go above and below (the width is the wider of operator and limits, and
        // scripts do not stick out to the right)
        let lim = f.layout_latex(r"\sum_{k=1}^{n}", 10.0, true).unwrap();
        assert!(lim.ascent > d.ascent && lim.descent > d.descent);
    });
}

#[test]
fn spacing_between_atoms() {
    with_font(|f| {
        // A thick space (5mu) goes on both sides of a relation
        let tight = f.layout_latex("ab", 10.0, false).unwrap();
        let rel = f.layout_latex("a=b", 10.0, false).unwrap();
        let eq = f.layout_latex("=", 10.0, false).unwrap();
        let expected = tight.width + eq.width + 2.0 * 5.0 * 10.0 / 18.0;
        assert!((rel.width - expected).abs() < 0.01, "{} {}", rel.width, expected);
        // Not used in script size
        let s = f.layout_latex("x^{a=b}", 10.0, false).unwrap();
        let s0 = f.layout_latex("x^{ab=}", 10.0, false).unwrap();
        assert!((s.width - s0.width).abs() < 0.5);
    });
}
