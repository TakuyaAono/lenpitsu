//! Page breaks on screen: adding, pressing a band or tag to select and remove it, arrow keys, AI proposals.
//! Tests of the editing itself are in pw-canvas.
#![cfg(windows)]

mod common;

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_canvas::Composition;
use pw_core::command::ids;
use pw_core::{DeleteGuard, Edit, EditKind};
use pw_i18n::tr;
use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Cell, Document, GridSetup, IdGen, ImageData, Mode, Picture, Position, Selection};

fn block(id: &str, kind: BlockKind, text: &str) -> Block {
    Block::new(BlockId::new(id).unwrap(), BlockAttrs::new(kind), text)
}

fn text(id: &str, text: &str) -> Block {
    block(id, BlockKind::Paragraph, text)
}

fn broken(mut b: Block) -> Block {
    b.attrs.break_before = true;
    b
}

fn cell(id: &str, col: u16, s: &str) -> Block {
    block(id, BlockKind::Cell(Cell { table: 1, row: 0, col, header: false, rows: 1, cols: 1 }), s)
}

fn open<'a>(blocks: Vec<Block>, genko: Option<(u16, u16)>) -> Harness<'a, App> {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let mut doc = Document::from_blocks(blocks, IdGen::new()).unwrap();
    if let Some((chars, lines)) = genko {
        doc.set_mode(Mode::Genko);
        doc.grid = Some(GridSetup { chars, lines, ..GridSetup::default() });
    }
    let mut app = App::new(Document::new(), None);
    app.set_autosave_root(None);
    app.replace_document(doc, None);
    let mut h = common::show(app, (1280.0, 800.0), 1.0 / 60.0, 4);
    if genko.is_some() {
        h.state_mut().canvas_mut().set_zoom(0.35);
        h.run_steps(4);
    }
    h
}

fn doc<'a>(h: &'a Harness<'_, App>) -> &'a Document {
    h.state().session().doc()
}

/// The text. ^ at the start of a paragraph with a page break.
fn all(h: &Harness<'_, App>) -> String {
    let d = doc(h);
    d.blocks().iter().enumerate().map(|(i, b)| format!("{}{}", if d.page_break_at(i) { "^" } else { "" }, b.text())).collect::<Vec<_>>().join("/")
}

fn at(h: &Harness<'_, App>) -> (String, usize) {
    let p = &h.state().canvas().selection().focus;
    (p.block.to_string(), p.offset)
}

fn put(h: &mut Harness<'_, App>, id: &str, offset: usize) {
    let d = doc(h).clone();
    h.state_mut().canvas_mut().set_selection(&d, Selection::caret(Position::new(BlockId::new(id).unwrap(), offset)));
    h.run_steps(3);
}

fn press(h: &mut Harness<'_, App>, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.run_steps(3);
}

fn key(h: &mut Harness<'_, App>, k: Key) {
    press(h, Modifiers::NONE, k);
}

fn click(h: &mut Harness<'_, App>, p: Pos2) {
    h.hover_at(p);
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(40);
}

/// Presses band or tag number `n` (at its left end, avoiding the text in the middle).
fn pick(h: &mut Harness<'_, App>, n: usize) {
    let r = h.get_all_by_role_and_label(Role::Splitter, &tr("page-break")).nth(n).expect("改ページ").rect();
    click(h, r.left_center() + vec2(5.0, 0.0));
}

fn picked(h: &Harness<'_, App>) -> bool {
    h.state().canvas().picked_break().is_some()
}

fn remove_shown(h: &Harness<'_, App>) -> bool {
    h.query_by_role_and_label(Role::Button, &tr("page-break-remove")).is_some()
}

/// Ctrl+Enter adds one, and one Ctrl+Z takes it back. During conversion, the characters are committed first.
#[test]
fn ctrl_enter_puts_one_in() {
    for genko in [None, Some((10, 5))] {
        let mut h = open(vec![text("a", "一二"), text("b", "三四")], genko);
        put(&mut h, "a", 1);
        press(&mut h, Modifiers::COMMAND, Key::Enter);
        assert_eq!(all(&h), "一/^二/三四");
        assert_eq!(at(&h).1, 0);
        assert!(h.state().canvas().is_focused());
        assert_eq!(h.query_all_by_role_and_label(Role::Splitter, "改ページ").count(), 1);
        press(&mut h, Modifiers::COMMAND, Key::Z);
        assert_eq!((all(&h), at(&h)), ("一二/三四".into(), ("a".into(), 1)));
    }
}

/// Selecting, deselecting, removing.
#[test]
fn a_picked_break_is_removed() {
    for genko in [None, Some((10, 5))] {
        let mut h = open(vec![text("a", "一二"), broken(text("b", "三四"))], genko);
        put(&mut h, "a", 1);
        // Ways to deselect
        for k in [Key::Escape, Key::ArrowDown, Key::ArrowLeft] {
            pick(&mut h, 0);
            assert!(picked(&h) && remove_shown(&h));
            assert_eq!(at(&h), ("a".into(), 1), "本文の選択は変えない");
            key(&mut h, k);
            assert_eq!((picked(&h), remove_shown(&h), at(&h)), (false, false, ("a".into(), 1)), "{k:?}");
        }
        pick(&mut h, 0);
        h.event(Event::Text("字".into()));
        h.run_steps(3);
        assert_eq!((picked(&h), all(&h)), (false, "一字二/^三四".into()));
        // Pressing somewhere else
        pick(&mut h, 0);
        let caret = h.state().canvas().caret_rect().unwrap();
        click(&mut h, caret.center());
        assert!(!picked(&h));
        // Ways to remove
        for how in 0..3 {
            pick(&mut h, 0);
            match how {
                0 => key(&mut h, Key::Backspace),
                1 => key(&mut h, Key::Delete),
                _ => {
                    h.get_by_role_and_label(Role::Button, "消す").click();
                    h.run_steps(4);
                }
            }
            assert_eq!((all(&h), picked(&h)), ("一字二/三四".into(), false), "{how}");
            assert!(h.state().canvas().is_focused());
            press(&mut h, Modifiers::COMMAND, Key::Z);
            assert_eq!(all(&h), "一字二/^三四");
        }
        // Starting a conversion deselects it
        pick(&mut h, 0);
        let c = Composition { block: Some(BlockId::new("b").unwrap()), text: "三四ご".into(), range: 2..3, clauses: vec![], caret: 3 };
        h.state_mut().canvas_mut().set_composition(c);
        h.run_steps(2);
        assert!(!picked(&h));
    }
}

/// Arrow keys do not stop at a band, and pressing on a band and dragging selects a range.
#[test]
fn arrows_pass_the_band() {
    let mut h = open(vec![text("a", "一二"), broken(text("b", &"三四".repeat(18))), broken(cell("c", 0, "五")), cell("d", 1, "六"), broken(text("e", "七"))], None);
    // 4 sheets in "See as pages" (the table also starts on a new page)
    let pages = pw_export::layout::layout(doc(&h), "").unwrap().pages;
    assert_eq!(pages.iter().map(|p| p.block_ids.is_empty()).collect::<Vec<_>>(), [false; 4]);
    put(&mut h, "a", 1);
    for want in ["b", "c", "e"] {
        key(&mut h, Key::ArrowDown);
        assert_eq!(at(&h).0, want);
    }
    for want in ["c", "b", "a"] {
        key(&mut h, Key::ArrowUp);
        assert_eq!(at(&h).0, want);
    }
    // When entering the table below a band, goes to the cell nearest in horizontal position
    put(&mut h, "b", 34);
    key(&mut h, Key::ArrowDown);
    assert_eq!(at(&h).0, "d");
    // To the right column
    put(&mut h, "d", 0);
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::ArrowUp);
    assert_eq!(at(&h).0, "d", "帯をまたいでも列を保つ");
    let band = h.get_all_by_role_and_label(Role::Splitter, "改ページ").next().unwrap().rect();
    h.hover_at(band.left_center());
    h.run_steps(1);
    h.drag_at(band.left_center());
    h.run_steps(1);
    h.hover_at(band.left_center() + vec2(60.0, 32.0));
    h.run_steps(2);
    h.drop_at(band.left_center() + vec2(60.0, 32.0));
    h.run_steps(2);
    assert!(!h.state().canvas().selection().is_caret());
    assert_eq!(at(&h).0, "b");
}

/// Manuscript paper: skipped lines belong to the end of the previous paragraph. They do not count as lines,
/// but do count for sheets. The number of sheets is the same as in "See as pages".
#[test]
fn sheets_leave_the_rest_empty() {
    let full = "あ".repeat(50);
    let mut h = open(vec![text("a", "一二"), broken(text("b", "三四")), broken(text("c", &full)), broken(text("d", "")), broken(text("e", "五"))], Some((10, 5)));
    let counts = |h: &Harness<'_, App>| h.state().canvas().sheet_counts(doc(h)).unwrap();
    put(&mut h, "a", 1);
    assert_eq!(counts(&h), (1 + 1 + 5 + 1 + 1, 5, 1));
    assert_eq!(pw_export::layout::layout(doc(&h), "").unwrap().pages.len(), 5);
    // ← goes to the next sheet, → comes back
    for want in [("b", 1, 2), ("c", 1, 3)] {
        key(&mut h, Key::ArrowLeft);
        assert_eq!((at(&h), counts(&h).2), ((want.0.into(), want.1), want.2));
    }
    key(&mut h, Key::ArrowRight);
    key(&mut h, Key::ArrowRight);
    assert_eq!(at(&h), ("a".into(), 1));
    // Pressing a skipped cell
    let sheet = h.state().canvas().sheet_rect(0);
    click(&mut h, sheet.left_center() + vec2(sheet.width() * 0.2, 0.0));
    assert_eq!(at(&h), ("a".into(), 2));
}

#[test]
fn before_a_table_or_a_picture() {
    let mut p = block("p", BlockKind::Picture, "");
    p.attrs.picture = Some(Picture::new(ImageData::new("a.png", "image/png", vec![1], Some((10, 10))), 500));
    let mut h = open(vec![text("a", "一"), cell("b", 0, "二"), cell("c", 1, "三"), text("d", "四"), p], None);
    put(&mut h, "c", 1);
    press(&mut h, Modifiers::COMMAND, Key::Enter);
    assert_eq!((all(&h).as_str(), h.state().message()), ("一/^二/三/四/", Some("表の前で改ページしました")));
    put(&mut h, "p", 0);
    press(&mut h, Modifiers::COMMAND, Key::Enter);
    assert_eq!((all(&h).as_str(), h.state().message()), ("一/^二/三/四/^", Some("画像の前で改ページしました")));
}

/// Cannot be used in "See as pages".
#[test]
fn not_in_the_page_view() {
    let mut h = open(vec![text("a", "一")], None);
    assert!(h.state().cmd_state(ids::PAGE_BREAK).enabled);
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::VIEW_PAGE, &ctx);
    h.run_steps(5);
    let s = h.state().cmd_state(ids::PAGE_BREAK);
    assert_eq!((s.enabled, s.why), (false, Some("only-in-writing")));
    press(&mut h, Modifiers::COMMAND, Key::Enter);
    assert_eq!(all(&h), "一");
}

/// On manuscript paper the labels do not overlap even when one-line paragraphs follow one another.
#[test]
fn tags_do_not_overlap() {
    let mut h = open(vec![text("a", "一"), broken(text("b", "二")), text("c", "三")], Some((10, 5)));
    {
        let (session, ai) = h.state_mut().session_and_ai();
        let rev = session.doc().rev();
        let id = |s: &str| BlockId::new(s).unwrap();
        let edits = vec![Edit::page_break(id("c"), true)];
        ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, edits, "", "", 0).expect("提案");
    }
    h.run_steps(5);
    // The clickable area extends 2 beyond the label on each side
    let mut tags: Vec<_> = h.query_all_by_role_and_label(Role::Splitter, "改ページ").map(|n| n.rect().shrink(2.0)).collect();
    assert_eq!(tags.len(), 2);
    tags.push(h.get_by_role_and_label(Role::Button, &pw_i18n::t!("sheet-suggestion", n = 1)).rect().shrink(2.0));
    for (i, a) in tags.iter().enumerate() {
        assert!(tags[i + 1..].iter().all(|b| !a.intersects(*b)), "{tags:?}");
    }
}

/// AI proposals: shows the band or tag, and accepting adds or removes the page break. The panel does not
/// offer to edit it.
#[test]
fn proposals() {
    for genko in [None, Some((10, 5))] {
        let mut h = open(vec![text("a", "一"), text("b", "二"), broken(text("c", "三"))], genko);
        {
            let (session, ai) = h.state_mut().session_and_ai();
            let rev = session.doc().rev();
            let id = |s: &str| BlockId::new(s).unwrap();
            let mut with = Edit::block(id("c"), EditKind::InsertAfter, "四");
            with.page_break = true;
            let edits = vec![Edit::page_break(id("b"), true), Edit::page_break(id("c"), false), with];
            ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, edits, "", "", 0).expect("提案");
        }
        h.run_steps(5);
        assert_eq!(all(&h), "一/二/^三");
        assert_eq!(h.query_all_by_role_and_label(Role::Splitter, "改ページ").count(), 2);
        let texts: Vec<_> = h.state().canvas().suggestions().iter().map(|s| (s.page_break, s.label.contains("改ページを入れる"))).collect();
        assert_eq!(texts, [(Some(true), true), (Some(false), false), (None, true)]);
        for _ in 0..3 {
            let ctx = h.ctx.clone();
            h.state_mut().run(ids::ACCEPT, &ctx);
            h.run_steps(4);
        }
        assert_eq!(all(&h), "一/^二/三/^四");
    }
}
