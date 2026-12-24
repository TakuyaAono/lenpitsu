use super::palette::HOLE;
use super::*;
use pw_model::{Document, Session};

fn window(original: Option<&str>) -> MathWindow {
    let d = Document::new();
    let at = Selection::caret(Position::new(d.blocks()[0].id.clone(), 0));
    MathWindow::new(at, Default::default(), original.map(|l| (l.to_string(), true)), true)
}

fn type_in(w: &mut MathWindow, s: &str) {
    w.text = s.into();
    let n = s.chars().count();
    w.cursor = (n, n);
    w.update(0.0);
}

fn sym(name: &str) -> &'static Symbol {
    GROUPS.iter().flat_map(|g| g.symbols).find(|s| s.name == format!("math-sym-{name}")).unwrap()
}

/// The symbols in the list give the same formula in both notations, and Tab goes through the slots of the
/// templates.
#[test]
fn every_symbol_works_in_both_ways() {
    let same = |a: &[Node], b: &[Node]| suushiki::normalize(a) == suushiki::normalize(b);
    for s in GROUPS.iter().flat_map(|g| g.symbols) {
        assert!(suushiki::parse(s.icon).is_ok(), "{}", s.icon);
        assert_ne!(pw_i18n::tr(s.name), s.name);
        if !s.simple.starts_with(['^', '_']) {
            // With characters in the slots, the same formula
            let fill = |t: &str| t.replace(HOLE, "k");
            let (a, b) = (suushiki::parse_simple(&fill(s.simple)), suushiki::parse(&fill(s.latex)));
            let (a, b) = (a.unwrap_or_else(|e| panic!("{}: {e}", s.simple)).nodes, b.unwrap_or_else(|e| panic!("{}: {e}", s.latex)));
            // Compare with what the simple notation turned into LaTeX
            let a = suushiki::parse(&suushiki::to_latex(&a)).unwrap();
            assert!(same(&a, &b), "{}\n{a:?}\n{b:?}", s.name);
        }
        for (latex, t) in [(false, s.simple), (true, s.latex)] {
            let n = t.matches(HOLE).count();
            let bare = t.replace(HOLE, "");
            if n > 1 && !(latex && s.name == "math-sym-root") {
                assert_eq!(holes(&bare, latex).len(), n, "{bare}");
            }
            let mut w = window(None);
            w.latex = latex;
            type_in(&mut w, "x");
            w.insert(s, 0.0);
            if n > 1 || t.starts_with(['^', '_']) {
                assert!(w.read.error.is_none() && w.read.holes && !w.ready(), "{} → {:?}", w.text, w.read.error);
            }
        }
    }
}

#[test]
fn templates_take_the_selection_and_tab_moves_on() {
    let mut w = window(None);
    type_in(&mut w, "a+b");
    w.cursor = (0, 3);
    w.insert(sym("frac"), 0.0);
    assert_eq!((w.text.as_str(), w.move_to), ("(a+b)/()", Some((7, 7))));
    assert!(!w.ready());
    w.cursor = (7, 7);
    assert_eq!(w.next_hole(), None);
    type_in(&mut w, "()/()");
    w.cursor = (1, 1);
    assert_eq!(w.next_hole(), Some(4));
    w.cursor = (4, 4);
    assert_eq!(w.next_hole(), Some(1));
    // With nothing before it, attach to x
    type_in(&mut w, "");
    w.insert(sym("sup"), 0.0);
    assert_eq!((w.text.as_str(), w.move_to), ("x^()", Some((3, 3))));
    type_in(&mut w, "a");
    w.insert(sym("sup"), 0.0);
    assert_eq!(w.text, "a^()");
    // Names do not stick together. The selected text stays
    type_in(&mut w, "2x");
    w.cursor = (0, 2);
    w.insert(sym("alpha"), 0.0);
    assert_eq!(w.text, "2x alpha ");
    // Even where there is no slot, a LaTeX command is separated from what follows
    w.latex = true;
    type_in(&mut w, "a");
    w.insert(sym("pi"), 0.0);
    assert_eq!(w.text, "a\\pi ");
}

#[test]
fn the_original_latex_is_kept_unless_the_formula_changes() {
    let src = r"\frac{-b\pm\sqrt{b^2-4ac}}{2a}";
    let mut w = window(Some(src));
    assert!(!w.latex && w.ready());
    assert_eq!(w.result(), src);
    w.switch(true, 0.0);
    assert!(w.latex);
    assert_eq!(w.result(), src);
    w.switch(false, 0.0);
    let t = format!("{} + 1", w.text);
    type_in(&mut w, &t);
    assert!(w.result().ends_with("+1"), "{}", w.result());
    // What the simple notation cannot express opens in LaTeX and cannot be switched
    let mut w = window(Some(r"A = \boldsymbol{B} \otimes \boldsymbol{C}"));
    assert!(w.latex && w.read.other.is_none() && w.read.error.is_none());
    w.switch(false, 0.0);
    assert!(w.latex);
    // It cannot be switched while there is an error either. When empty, it can always be switched
    let mut w = window(None);
    type_in(&mut w, "x = (a + b/c");
    assert!(w.read.other.is_none() && !w.ready());
    type_in(&mut w, "");
    w.switch(true, 0.0);
    assert!(w.latex);
}

#[test]
fn errors_are_marked_where_they_were_typed() {
    let at = |s: &str, latex: bool| error_range(s, &Read::new(s, latex).error.unwrap());
    assert_eq!(at("速さ = (a + b/c", false), (5, 6));
    assert_eq!(at(r"x = \fracc{a}{b}", true), (4, 10));
    assert_eq!(at("a/", false), (1, 2));
    assert_eq!(at(r"\frac{a}", true), (7, 8));
    for l in ["ja", "en", "zh-Hans"] {
        crate::lang::set(l);
        for (s, latex) in [("a/", false), ("(a", false), ("x^", false), ("a)", false), ("\"a", false), (r"\foo", true), (r"\left(a", true)] {
            let m = reason(&Read::new(s, latex).error.unwrap().kind);
            assert!(!m.contains("math-err") && !m.contains('$'), "{m}");
        }
    }
}

#[test]
fn a_formula_on_its_own_line_splits_the_paragraph() {
    let mut s = Session::new(Document::new());
    let all = edit::select_all(s.doc());
    let sel = edit::insert_text(&mut s, &all, "前後", &[], 0).unwrap();
    let at = Selection::caret(Position::new(sel.focus.block.clone(), 1));
    edit::insert_math(&mut s, &at, "x", true, 0).unwrap();
    let t: Vec<_> = s.doc().blocks().iter().map(|b| b.label()).collect();
    assert_eq!(t, ["前", "x", "後"]);
    assert_eq!(s.doc().blocks()[1].display_math(), Some("x"));
    s.undo().unwrap();
    assert_eq!(s.doc().blocks().len(), 1);
    edit::insert_math(&mut s, &at, "x", false, 0).unwrap();
    assert_eq!(s.doc().blocks()[0].label(), "前x後");
}
