//! Table of contents: inserting it, pressing a line to move, the bar of actions, manuscript paper, and page
//! view.

mod common;

use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::App;
use pw_i18n::tr;
use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mode, Position, Selection, Toc};
use pw_core::command::ids;

fn doc(c: &[(u8, &str)]) -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let kind = |l: u8| if l == 0 { BlockKind::Paragraph } else { BlockKind::Heading(l) };
    let blocks = c.iter().map(|(l, t)| m.new_block(BlockAttrs::new(kind(*l)), t)).collect();
    Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
}

fn harness<'a>(doc: Document, lang: &str, width: f32) -> Harness<'a, App> {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer(lang)));
    let mut app = App::new(doc, None);
    app.set_autosave_root(None);
    common::show(app, (width, 800.0), 1.0 / 60.0, 4)
}

fn caret(h: &mut Harness<'_, App>, block: usize, at: usize) {
    let doc = h.state().session().doc().clone();
    h.state_mut().canvas_mut().set_selection(&doc, Selection::caret(Position::new(doc.blocks()[block].id.clone(), at)));
    h.state_mut().canvas_mut().focus();
    h.run_steps(3);
}

fn run(h: &mut Harness<'_, App>, c: pw_core::command::CommandId) {
    let ctx = h.ctx.clone();
    h.state_mut().run(c, &ctx);
    h.run_steps(6);
}

fn at(h: &Harness<'_, App>) -> (usize, usize) {
    let p = &h.state().canvas().selection().focus;
    (h.state().session().doc().index_of(&p.block).unwrap(), p.offset)
}

const CHAPTERS: &[(u8, &str)] = &[(1, "報告"), (0, "はじめの文。"), (1, "一学期"), (2, "本の数"), (0, "文。"), (3, "図鑑"), (0, "終わりの文。")];

/// It is selected when inserted, the bar changes its settings, and one undo goes back one step.
#[test]
fn insert_and_change() {
    for (lang, width) in [("ja", 1280.0), ("en", 1280.0), ("zh-Hans", 1280.0), ("ja", 640.0), ("en", 640.0)] {
        let mut h = harness(doc(CHAPTERS), lang, width);
        let first = h.state().session().doc().blocks().to_vec();
        caret(&mut h, 1, 0);
        run(&mut h, ids::INSERT_TOC);
        assert_eq!(at(&h), (1, 0));
        assert_eq!(h.state().session().doc().toc(), Some((1, Toc::default())));
        h.get_by_label(&tr("toc-level-1")).click();
        h.run_steps(4);
        assert_eq!(h.state().session().doc().toc().unwrap().1, Toc { depth: 1, title: true });
        h.get_by_role_and_label(Role::CheckBox, &tr("toc-title")).click();
        h.run_steps(4);
        assert_eq!(h.state().session().doc().toc().unwrap().1, Toc { depth: 1, title: false });
        run(&mut h, ids::UNDO);
        run(&mut h, ids::UNDO);
        assert_eq!(h.state().session().doc().toc().unwrap().1, Toc::default());
        caret(&mut h, 1, 0);
        h.get_by_role_and_label(Role::Button, &tr("toc-remove")).click();
        h.run_steps(4);
        assert_eq!(h.state().session().doc().blocks(), &first[..]);
        assert!(h.query_by_label(&tr("toc-remove")).is_none());
        run(&mut h, ids::UNDO);
        run(&mut h, ids::UNDO);
        assert_eq!(h.state().session().doc().blocks(), &first[..]);
        assert!(!h.state().session().can_undo());
    }
}

/// Even with a table of contents taller than the window, PageDown goes to the next paragraph and PageUp to
/// the table of contents. They do not jump to the end or the start of the document.
#[test]
fn pages_past_a_tall_toc() {
    let many: Vec<(u8, &str)> = [(0, "頭"), (0, "前")].into_iter().chain(std::iter::repeat_n((1, "章"), 80)).collect();
    let mut h = harness(doc(&many), "ja", 1280.0);
    caret(&mut h, 2, 0);
    run(&mut h, ids::INSERT_TOC);
    let toc = at(&h).0;
    for (from, k, want) in [(toc, Key::PageDown, toc + 1), (toc + 1, Key::PageUp, toc)] {
        caret(&mut h, from, 0);
        h.key_press_modifiers(Modifiers::NONE, k);
        h.run_steps(3);
        assert_eq!(at(&h).0, want, "{k:?}");
    }
}

/// A second one is not made; it moves to the one that is there.
#[test]
fn a_second_one_moves_to_the_first() {
    let mut h = harness(doc(CHAPTERS), "ja", 1280.0);
    caret(&mut h, 1, 0);
    run(&mut h, ids::INSERT_TOC);
    caret(&mut h, 7, 2);
    let before = h.state().session().doc().blocks().to_vec();
    run(&mut h, ids::INSERT_TOC);
    assert_eq!(at(&h), (1, 0));
    assert_eq!(h.state().session().doc().blocks(), &before[..]);
    assert!(h.query_by_label_contains(&tr("toc-exists")).is_some());
}

/// Pressing a line goes to the heading. With the keys, Tab selects a line and Enter moves. Correcting a
/// heading changes the line too.
#[test]
fn rows_go_to_headings() {
    let mut h = harness(doc(CHAPTERS), "ja", 1280.0);
    caret(&mut h, 1, 0);
    run(&mut h, ids::INSERT_TOC);
    let rows = |h: &Harness<'_, App>| -> Vec<String> { h.query_all_by_role(Role::Link).filter_map(|n| n.accesskit_node().label()).collect() };
    // Headings before the table of contents are listed too (the same when the title of the document is
    // written as a large heading)
    let all = rows(&h);
    assert!(all.ends_with(&["一学期".into(), "本の数".into(), "図鑑".into()]), "{all:?}");
    h.get_by_role_and_label(Role::Link, "本の数").click();
    h.run_steps(4);
    assert_eq!(at(&h), (4, 0));
    h.event(egui::Event::Text("新しい".into()));
    h.run_steps(4);
    assert!(rows(&h).contains(&"新しい本の数".to_string()));

    caret(&mut h, 1, 0);
    let before = h.state().session().doc().blocks().to_vec();
    h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    h.run_steps(3);
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert_eq!(at(&h), (6, 0));
    assert_eq!(h.state().session().doc().blocks(), &before[..]);
}

/// It cannot be pressed on manuscript paper and in page view, and the reason is shown. After going back to
/// horizontal writing, it is visible again.
#[test]
fn not_in_manuscripts() {
    let mut h = harness(doc(CHAPTERS), "ja", 1280.0);
    caret(&mut h, 1, 0);
    run(&mut h, ids::INSERT_TOC);
    let with = h.state().session().doc().blocks().to_vec();
    run(&mut h, ids::VIEW_PAGE);
    assert_eq!(h.state().cmd_state(ids::INSERT_TOC).why, Some("only-in-writing"));
    run(&mut h, ids::VIEW_EDIT);

    let mut d = h.state().session().doc().clone();
    d.mode = Mode::Genko;
    h.state_mut().replace_document(d, None);
    h.run_steps(4);
    let s = h.state().cmd_state(ids::INSERT_TOC);
    assert_eq!((s.enabled, s.why), (false, Some("toc-horizontal-only")));
    run(&mut h, ids::INSERT_TOC);
    assert!(h.query_by_label(&tr("toc-remove")).is_none());
    assert_eq!(h.state().session().doc().blocks(), &with[..]);
    run(&mut h, ids::YOKOGAKI);
    assert_eq!(h.state().session().doc().blocks(), &with[..]);
    assert_eq!(h.state().session().doc().toc().unwrap().0, 1);
}

/// Even with a large table of contents, the line being written does not move while writing after it.
#[test]
fn the_line_being_written_stays() {
    let many: Vec<(u8, String)> = (0..60).map(|i| if i % 3 == 0 { (1, format!("章{i}")) } else { (0, format!("段落{i}の文。")) }).collect();
    let many: Vec<(u8, &str)> = many.iter().map(|(l, t)| (*l, t.as_str())).collect();
    let mut h = harness(doc(&many), "ja", 1280.0);
    caret(&mut h, 1, 0);
    run(&mut h, ids::INSERT_TOC);
    caret(&mut h, 50, 0);
    h.run_steps(20);
    let y = |h: &Harness<'_, App>| h.state().canvas().caret_rect().unwrap().top();
    let before = y(&h);
    run(&mut h, ids::HEADING1);
    h.run_steps(20);
    let moved = (y(&h) - before).abs();
    // Only as much as the space around it and the size of the text change by becoming a heading. It does not
    // move by the line added to the table of contents (about 30 points)
    assert!(moved < 24.0, "{moved}");
}
