//! The view for writing on the grid of manuscript paper. Tests of the layout itself are in pw-export and
//! genko-grid.
#![cfg(windows)]
#![allow(clippy::single_range_in_vec_init)]

mod common;

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_canvas::{Composition, edit};
use pw_core::{DeleteGuard, Edit, EditKind};
use pw_core::command::ids;
use pw_i18n::{t, tr};
use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Cell, Document, GridSetup, IdGen, ImageData, Mark, MarkKind, Mode, Picture, Position, Selection};

fn block(id: &str, kind: BlockKind, text: &str) -> Block {
    Block::new(BlockId::new(id).unwrap(), BlockAttrs::new(kind), text)
}

fn text(id: &str, text: &str) -> Block {
    block(id, BlockKind::Paragraph, text)
}

fn cell(id: &str, col: u16, s: &str) -> Block {
    block(id, BlockKind::Cell(Cell { table: 1, row: 0, col, header: false, rows: 1, cols: 1 }), s)
}

fn picture(id: &str, alt: &str) -> Block {
    let mut b = block(id, BlockKind::Picture, "");
    let mut p = Picture::new(ImageData::new("a.png", "image/png", vec![1], Some((10, 10))), 500);
    p.alt = alt.into();
    b.attrs.picture = Some(p);
    b
}

/// Opens on manuscript paper with `chars` characters per line and `lines` lines per sheet.
fn sheets<'a>(blocks: Vec<Block>, chars: u16, lines: u16) -> Harness<'a, App> {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let mut doc = Document::from_blocks(blocks, IdGen::new()).unwrap();
    doc.set_mode(Mode::Genko);
    doc.grid = Some(GridSetup { chars, lines, ..GridSetup::default() });
    let mut app = App::new(Document::new(), None);
    app.set_autosave_root(None);
    app.replace_document(doc, None);
    let h = common::show(app, (1280.0, 800.0), 1.0 / 60.0, 4);
    assert!(h.state().canvas().is_vertical());
    h
}

fn doc<'a>(h: &'a Harness<'_, App>) -> &'a Document {
    h.state().session().doc()
}

/// The paragraph with the caret, and the number of the character.
fn at(h: &Harness<'_, App>) -> (String, usize) {
    let p = &h.state().canvas().selection().focus;
    (p.block.to_string(), p.offset)
}

/// The cell at `slot` from the top of a line (counted from the start of the document), in screen coordinates.
fn square(h: &Harness<'_, App>, row: u32, slot: u16) -> Rect {
    let d = doc(h);
    let geo = pw_export::genko::geometry(d.page_setup(), d.grid_setup());
    let n = u32::from(d.grid_setup().lines);
    let sheet = h.state().canvas().sheet_rect(row / n);
    let scale = sheet.width() / geo.paper.width_mm as f32;
    let (x, y) = geo.cell_origin(row % n, slot);
    Rect::from_min_size(sheet.min + vec2(x as f32, y as f32) * scale, vec2(1.0, 1.0) * geo.cell_mm as f32 * scale)
}

/// The line with the caret, and the cell counted from the top.
fn caret(h: &Harness<'_, App>) -> (u32, u16) {
    let r = h.state().canvas().caret_rect().unwrap();
    let g = doc(h).grid_setup();
    for row in 0..200 {
        for slot in 0..=g.chars + 1 {
            let s = square(h, row, slot);
            if (s.center().x - r.center().x).abs() < 1.0 && (s.top() - r.center().y).abs() < 1.0 {
                assert!((r.width() - s.width() - 4.0).abs() < 0.1 && (r.height() - 2.0).abs() < 0.1, "{r:?}");
                return (row, slot);
            }
        }
    }
    panic!("マスの上にない: {r:?}");
}

fn press(h: &mut Harness<'_, App>, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.run_steps(3);
}

fn key(h: &mut Harness<'_, App>, k: Key) {
    press(h, Modifiers::NONE, k);
}

fn put(h: &mut Harness<'_, App>, id: &str, offset: usize) {
    let p = Position::new(BlockId::new(id).unwrap(), offset);
    let d = doc(h).clone();
    h.state_mut().canvas_mut().set_selection(&d, Selection::caret(p));
    h.run_steps(3);
}

fn click(h: &mut Harness<'_, App>, p: Pos2) {
    h.hover_at(p);
    h.run_steps(1);
    h.drag_at(p);
    h.run_steps(1);
    h.drop_at(p);
    // Waits long enough that clicking again does not count as a double-click
    h.run_steps(40);
}

fn double(h: &mut Harness<'_, App>, p: Pos2) {
    h.hover_at(p);
    for pressed in [true, false, true, false] {
        h.event(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(3);
}

fn shows(h: &Harness<'_, App>, text: &str) -> bool {
    h.query_all_by_label(text).next().is_some()
}

/// A size at which two sheets fit in the window.
fn small(h: &mut Harness<'_, App>) {
    h.state_mut().canvas_mut().set_zoom(0.35);
    h.run_steps(4);
}

fn upper(r: Rect) -> Pos2 {
    pos2(r.center().x, r.top() + r.height() * 0.25)
}

fn lower(r: Rect) -> Pos2 {
    pos2(r.center().x, r.top() + r.height() * 0.75)
}

/// A line of long text, a full line, 「。」 outside the line, and an empty paragraph.
fn lines<'a>() -> Harness<'a, App> {
    // Lines: a is 0 to 2, b is 3, c is 4, the empty one is 5, d is 6
    sheets(vec![text("a", "あいうえおかきくけこさし"), text("b", "たちつてと"), text("c", "なにぬねの。"), text("e", ""), text("d", "はひ")], 5, 5)
}

/// The characters are in the same places in the writing view and on the page.
#[test]
fn letters_are_where_the_pages_have_them() {
    let ruby = Mark::new(MarkKind::Ruby { text: "としょ".into(), alt: false }, 0..2);
    let math = Mark::new(MarkKind::Math { latex: "x+1".into(), display: false }, 1..2);
    let blocks = vec![
        text("a", "図書室だより、夏の号。「本」を読む人へ。a1とABCの話ーーっと。").with_marks([ruby]),
        text("b", ""),
        picture("g", "白い花"),
        cell("s", 0, "左の、セル"),
        cell("t", 1, ""),
        text("m", "式\u{fffc}の。").with_marks([math]),
        text("z", &"長い文。".repeat(20)),
    ];
    let h = sheets(blocks, 7, 5);
    let made = pw_export::layout::layout(doc(&h), "").unwrap();
    assert_eq!(h.state().canvas().sheet_counts(doc(&h)).unwrap().1 as usize, made.pages.len());
    let mut seen = 0;
    for (i, page) in made.pages.iter().enumerate() {
        let sheet = h.state().canvas().sheet_rect(i as u32);
        let scale = sheet.width() / page.width;
        assert!((sheet.height() / page.height - scale).abs() < 0.001);
        for s in &page.spots {
            let id = BlockId::new(&page.block_ids[s.block as usize]).unwrap();
            // A formula takes many cells, and the description of a picture appears as one object
            if id.as_str() == "g" || id.as_str() == "m" && s.offset == 1 {
                continue;
            }
            let r = h.state().canvas().range_rect(doc(&h), &id, s.offset as usize..s.offset as usize + 1).unwrap();
            let want = Rect::from_min_size(sheet.min + vec2(s.x, s.y) * scale, vec2(s.w, s.h) * scale);
            assert!(r.min.distance(want.min) < 0.1 && r.max.distance(want.max) < 0.1, "{id} {}: {r:?} {want:?}", s.offset);
            seen += 1;
        }
    }
    let chars: usize = doc(&h).blocks().iter().map(|b| b.len()).sum();
    assert_eq!(seen, chars - 1);
}

#[test]
fn arrows_follow_the_lines() {
    let mut h = lines();
    put(&mut h, "a", 0);
    assert_eq!(caret(&h), (0, 0));
    for _ in 0..4 {
        key(&mut h, Key::ArrowDown);
    }
    assert_eq!((at(&h), caret(&h)), (("a".into(), 4), (0, 4)));
    // Remembers the height, and on a short line shows it at the end of the line
    key(&mut h, Key::ArrowLeft);
    assert_eq!((at(&h), caret(&h)), (("a".into(), 9), (1, 4)));
    key(&mut h, Key::ArrowLeft);
    assert_eq!((at(&h), caret(&h)), (("a".into(), 12), (2, 2)));
    key(&mut h, Key::ArrowLeft);
    assert_eq!((at(&h), caret(&h)), (("b".into(), 4), (3, 4)));
    key(&mut h, Key::ArrowLeft);
    key(&mut h, Key::ArrowLeft);
    assert_eq!((at(&h), caret(&h)), (("e".into(), 0), (5, 0)));
    key(&mut h, Key::ArrowRight);
    assert_eq!((at(&h), caret(&h)), (("c".into(), 4), (4, 4)));
    // At the end of a line, to the start of the next. The end of a paragraph is below the full line
    put(&mut h, "a", 4);
    key(&mut h, Key::ArrowDown);
    assert_eq!((at(&h), caret(&h)), (("a".into(), 5), (1, 0)));
    key(&mut h, Key::ArrowUp);
    assert_eq!(caret(&h), (0, 4));
    put(&mut h, "b", 5);
    assert_eq!(caret(&h), (3, 5));
    key(&mut h, Key::ArrowDown);
    assert_eq!((at(&h), caret(&h)), (("c".into(), 0), (4, 0)));
    // Below the 「。」 outside the line
    put(&mut h, "c", 5);
    assert_eq!(caret(&h), (4, 5));
    key(&mut h, Key::ArrowDown);
    assert_eq!(caret(&h), (4, 6));
    // The ends of the document
    put(&mut h, "a", 2);
    key(&mut h, Key::ArrowRight);
    assert_eq!(at(&h), ("a".into(), 0));
    put(&mut h, "d", 1);
    key(&mut h, Key::ArrowLeft);
    assert_eq!(at(&h), ("d".into(), 2));
    // Shift selects. An arrow key after selecting goes to the end of the selection
    put(&mut h, "a", 1);
    press(&mut h, Modifiers::SHIFT, Key::ArrowLeft);
    let sel = h.state().canvas().selection().clone();
    assert_eq!((sel.anchor.offset, sel.focus.offset), (1, 6));
    key(&mut h, Key::ArrowUp);
    assert_eq!(at(&h), ("a".into(), 1));
}

#[test]
fn line_ends_and_sheets() {
    let mut h = lines();
    put(&mut h, "a", 7);
    key(&mut h, Key::End);
    assert_eq!((at(&h), caret(&h)), (("a".into(), 10), (1, 5)));
    // Pressing again does not go to the next line
    key(&mut h, Key::End);
    assert_eq!(caret(&h), (1, 5));
    key(&mut h, Key::Home);
    assert_eq!((at(&h), caret(&h)), (("a".into(), 5), (1, 0)));
    // Being shown at the end of the line is forgotten on typing or moving
    key(&mut h, Key::End);
    key(&mut h, Key::ArrowLeft);
    assert_eq!(caret(&h), (2, 2));
    put(&mut h, "a", 7);
    key(&mut h, Key::End);
    h.event(Event::Text("ん".into()));
    h.run_steps(3);
    assert_eq!((at(&h), caret(&h)), (("a".into(), 11), (2, 1)));
    press(&mut h, Modifiers::COMMAND, Key::Z);
    put(&mut h, "c", 1);
    key(&mut h, Key::End);
    assert_eq!((at(&h), caret(&h)), (("c".into(), 6), (4, 6)));

    // To the same cell on the next sheet, to the end of the line if it is short, and to the end of the
    // document if there is no sheet
    put(&mut h, "a", 6);
    key(&mut h, Key::PageDown);
    assert_eq!((at(&h), caret(&h)), (("d".into(), 1), (6, 1)));
    key(&mut h, Key::PageUp);
    assert_eq!((at(&h), caret(&h)), (("a".into(), 6), (1, 1)));
    put(&mut h, "b", 1);
    key(&mut h, Key::PageDown);
    assert_eq!(at(&h), ("d".into(), 2));
    press(&mut h, Modifiers::COMMAND, Key::Home);
    assert_eq!(at(&h), ("a".into(), 0));
    press(&mut h, Modifiers::COMMAND, Key::End);
    assert_eq!(at(&h), ("d".into(), 2));
    // Enter continues on the next line. If the first sheet is full, on the next sheet
    put(&mut h, "a", 12);
    key(&mut h, Key::Enter);
    h.event(Event::Text("「".into()));
    h.run_steps(3);
    assert_eq!(caret(&h), (3, 1));
    assert_eq!(h.state().canvas().sheet_counts(doc(&h)), Some((8, 2, 1)));
}

#[test]
fn clicking_the_squares() {
    let mut h = lines();
    small(&mut h);
    let mut hit = |row, slot, low: bool| {
        let r = square(&h, row, slot);
        click(&mut h, if low { lower(r) } else { upper(r) });
        (at(&h), caret(&h))
    };
    assert_eq!(hit(0, 2, false), (("a".into(), 2), (0, 2)));
    assert_eq!(hit(0, 2, true), (("a".into(), 3), (0, 3)));
    // The lower half of the last cell is the bottom of that line. The start of the next line is shown on the
    // next line
    assert_eq!(hit(0, 4, true), (("a".into(), 5), (0, 5)));
    assert_eq!(hit(1, 0, false), (("a".into(), 5), (1, 0)));
    // A cell without a character is the end of the paragraph on that line
    assert_eq!(hit(2, 4, false), (("a".into(), 12), (2, 2)));
    assert_eq!(hit(5, 3, false), (("e".into(), 0), (5, 0)));
    // The 「。」 outside the line
    assert_eq!(hit(4, 5, true), (("c".into(), 6), (4, 6)));
    // To the left of the last line is the end of the document
    assert_eq!(hit(8, 0, false), (("d".into(), 2), (6, 2)));
    // In the margin, the nearest cell
    let r = square(&h, 0, 1);
    let edge = h.state().canvas().sheet_rect(0).right() - 3.0;
    click(&mut h, pos2(edge, r.top() + 2.0));
    assert_eq!(at(&h), ("a".into(), 1));

    // Dragging selects across sheets
    let (from, to) = (upper(square(&h, 3, 1)), lower(square(&h, 6, 0)));
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    for i in 1..=8 {
        h.hover_at(from + (to - from) * (i as f32 / 8.0));
        h.run_steps(1);
    }
    h.drop_at(to);
    h.run_steps(3);
    let sel = h.state().canvas().selection().clone();
    assert_eq!((sel.anchor.block.as_str(), sel.anchor.offset, sel.focus.block.as_str(), sel.focus.offset), ("b", 1, "d", 1));
    assert!(shows(&h, &t!("status-selected", selected = 11, count = 25)));
}

/// Tables, pictures and math appear as characters, and the shape of the document does not change.
#[test]
fn things_shown_as_text_stay_whole() {
    let math = Mark::new(MarkKind::Math { latex: "abcdefgh".into(), display: false }, 1..2);
    // Lines: p is 0, g is 1, n is 2, s is 3, t is 4, m is 5 to 6
    let blocks = vec![text("p", "前"), picture("g", "白い花"), picture("n", ""), cell("s", 0, "左右"), cell("t", 1, "う"), text("m", "式\u{fffc}と").with_marks([math])];
    let mut h = sheets(blocks, 5, 10);
    small(&mut h);
    let before = doc(&h).blocks().to_vec();
    put(&mut h, "s", 1);
    key(&mut h, Key::Enter);
    assert_eq!(doc(&h).blocks(), before);
    // Tab selects the characters of the next cell. It does not add a row in the last cell
    key(&mut h, Key::Tab);
    assert_eq!(at(&h), ("t".into(), 1));
    key(&mut h, Key::Tab);
    assert_eq!((doc(&h).blocks(), at(&h)), (&before[..], ("t".into(), 1)));
    press(&mut h, Modifiers::SHIFT, Key::Tab);
    assert_eq!(at(&h), ("s".into(), 2));
    // The characters of a cell can be edited, and arrow keys go on to the next cell
    put(&mut h, "s", 2);
    h.event(Event::Text("の".into()));
    h.run_steps(3);
    assert_eq!(doc(&h).blocks()[3].text(), "左右の");
    key(&mut h, Key::ArrowDown);
    assert_eq!(at(&h), ("t".into(), 0));

    // A formula is one object. ← and → do not stop inside it even if it spans lines
    put(&mut h, "m", 0);
    key(&mut h, Key::ArrowDown);
    assert_eq!((at(&h), caret(&h)), (("m".into(), 1), (5, 1)));
    key(&mut h, Key::ArrowDown);
    assert_eq!((at(&h), caret(&h)), (("m".into(), 2), (6, 4)));
    let r = square(&h, 6, 1);
    double(&mut h, r.center());
    assert!(shows(&h, &tr("math-edit-title")));
    key(&mut h, Key::Escape);

    // A picture is selected as one object, and Enter opens the description window. Typing does not change the
    // description
    for (id, row) in [("g", 1), ("n", 2)] {
        let r = square(&h, row, 1);
        click(&mut h, r.center());
        assert_eq!(at(&h), (id.into(), 0));
        assert!(h.state().canvas().selected_picture(doc(&h)).is_some());
    }
    key(&mut h, Key::ArrowDown);
    assert_eq!(at(&h), ("s".into(), 0));
    key(&mut h, Key::ArrowUp);
    key(&mut h, Key::Enter);
    assert_eq!(doc(&h).blocks().len(), before.len());
    assert!(shows(&h, &tr("picture-title")));
    key(&mut h, Key::Escape);
    put(&mut h, "g", 0);
    key(&mut h, Key::Delete);
    assert_eq!(doc(&h).blocks().len(), before.len() - 1);
    press(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(doc(&h).blocks()[1], before[1]);
}

/// Horizontal → manuscript paper → horizontal. Switches while staying in the writing view, the caret and the
/// marks remain, and the zoom is kept separately.
#[test]
fn switching_keeps_the_place() {
    let bold = Mark::new(MarkKind::Bold, 0..2);
    let mut h = sheets(vec![block("h", BlockKind::Heading(1), "題"), text("a", "あいうえお").with_marks([bold])], 20, 20);
    let before = doc(&h).blocks().to_vec();
    put(&mut h, "a", 3);
    let ctx = h.ctx.clone();
    let run = |h: &mut Harness<'_, App>, c| {
        h.state_mut().run(c, &ctx);
        h.run_steps(4);
    };
    assert!(shows(&h, &t!("status-lines", count = 2)));
    assert!(shows(&h, &t!("status-sheet", total = 1, page = 1)));
    // Fits the window at first, and once chosen, that size
    let fit = h.state().canvas().zoom();
    assert!(fit <= 1.0);
    run(&mut h, ids::ZOOM_IN);
    assert!((h.state().canvas().zoom() - fit - 0.1).abs() < 0.001);
    run(&mut h, ids::YOKOGAKI);
    assert!(!h.state().canvas().is_vertical());
    assert_eq!((h.state().canvas().zoom(), at(&h)), (1.0, ("a".into(), 3)));
    assert!(shows(&h, &t!("status-paragraphs", count = 2)));
    run(&mut h, ids::GENKO);
    h.get_by_label("決定").click();
    h.run_steps(4);
    assert!(h.state().canvas().is_vertical() && !h.state().page_view_open());
    assert_eq!((at(&h), caret(&h)), (("a".into(), 3), (1, 3)));
    assert!((h.state().canvas().zoom() - fit - 0.1).abs() < 0.001);
    assert_eq!(doc(&h).blocks(), before);
    // Formatting remains, and it says just once that the look does not change
    run(&mut h, ids::HEADING1);
    assert_eq!(h.state().message(), Some(tr("sheet-same-look").as_str()));
    run(&mut h, ids::YOKOGAKI);
    run(&mut h, ids::GENKO);
    h.get_by_label("決定").click();
    h.run_steps(4);
    run(&mut h, ids::BOLD);
    assert_ne!(h.state().message(), Some(tr("sheet-same-look").as_str()));
}

/// In a small window, starts from the right edge where writing begins, and follows the caret both vertically
/// and horizontally.
#[test]
fn the_caret_stays_in_view() {
    let mut h = sheets(vec![text("a", &"あいうえおかきくけこ".repeat(50))], 40, 30);
    h.set_size(vec2(640.0, 400.0));
    put(&mut h, "a", 0);
    h.run_steps(30);
    // Characters are not made smaller than 14
    assert!(square(&h, 0, 0).width() * 0.8 > 13.99);
    let seen = |h: &Harness<'_, App>| {
        let r = h.state().canvas().caret_rect().unwrap();
        r.left() > 0.0 && r.right() < 640.0 && r.top() > 0.0 && r.bottom() < 400.0
    };
    assert!(seen(&h));
    for (k, n) in [(Key::ArrowLeft, 11), (Key::End, 1), (Key::ArrowRight, 11), (Key::PageDown, 1)] {
        for _ in 0..n {
            key(&mut h, k);
        }
        h.run_steps(60);
        assert!(seen(&h), "{k:?}: {:?}", h.state().canvas().caret_rect());
    }
}

/// The view also scrolls when text that is not yet committed grows out of sight (manuscript paper and
/// horizontal writing). If the person scrolls, it does not go back until the next character.
#[test]
fn composing_letters_stay_in_view() {
    for genko in [true, false] {
        let body = "あいうえおかきくけこ".repeat(50);
        let mut h = sheets(vec![text("a", &body)], 40, 30);
        if !genko {
            let mut d = doc(&h).clone();
            d.set_mode(Mode::Yokogaki);
            h.state_mut().replace_document(d, None);
        }
        h.set_size(vec2(640.0, 400.0));
        put(&mut h, "a", 0);
        h.run_steps(30);
        let seen = |h: &Harness<'_, App>| {
            let r = h.state().canvas().caret_rect().unwrap();
            r.left() > 0.0 && r.right() < 640.0 && r.top() > 0.0 && r.bottom() < 400.0
        };
        let compose = |h: &mut Harness<'_, App>, n: usize| {
            let typed = "かな".repeat(n);
            let c = Composition { block: Some(BlockId::new("a").unwrap()), text: format!("{typed}{body}"), range: 0..n * 2, clauses: vec![], caret: n * 2 };
            h.state_mut().canvas_mut().set_composition(c);
            h.run_steps(30);
        };
        for n in [1, 30, 200, 260] {
            compose(&mut h, n);
            assert!(seen(&h), "原稿用紙 {genko} {n}: {:?}", h.state().canvas().caret_rect());
        }
        // With the same text, scroll back up to look
        h.hover_at(egui::pos2(400.0, 330.0));
        for _ in 0..40 {
            h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, 5.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE });
            h.run_steps(2);
        }
        h.run_steps(30);
        let away = h.state().canvas().caret_rect();
        compose(&mut h, 260);
        assert_eq!(h.state().canvas().caret_rect(), away, "原稿用紙 {genko}");
        compose(&mut h, 261);
        assert!(seen(&h));
    }
}

/// Characters being converted go into cells as if already there, and push what follows. The same across lines
/// and sheets.
#[test]
fn composing_in_the_squares() {
    let mut h = lines();
    let compose = |h: &mut Harness<'_, App>, id: &str, before: &str, typed: &str, after: &str| {
        let (from, n) = (before.chars().count(), typed.chars().count());
        let c = Composition {
            block: Some(BlockId::new(id).unwrap()),
            text: format!("{before}{typed}{after}"),
            range: from..from + n,
            clauses: vec![(from..from + 1, true), (from + 1..from + n, false)],
            caret: from + n,
        };
        h.state_mut().canvas_mut().set_composition(c);
        // Until the view has finished scrolling to where it can be seen
        h.run_steps(30);
    };
    let place = |h: &Harness<'_, App>, id: &str, i: usize| h.state().canvas().range_rect(doc(h), &BlockId::new(id).unwrap(), i..i + 1).unwrap();
    // From the middle of a line to the next
    compose(&mut h, "a", "あいう", "かんじを", "えおかきくけこさし");
    assert_eq!(place(&h, "a", 4), square(&h, 0, 4));
    assert_eq!(place(&h, "a", 5), square(&h, 1, 0));
    assert_eq!(caret(&h), (1, 2));
    // Later paragraphs move by one line too, and characters just before the end of the sheet go to the next
    // sheet
    assert_eq!(place(&h, "b", 0), square(&h, 4, 0));
    assert_eq!(place(&h, "c", 0), square(&h, 5, 0));
    // At the end of a sheet, to the next sheet
    compose(&mut h, "c", "なにぬねの", "はひふ", "。");
    for (i, row, slot) in [(4, 4, 4), (5, 5, 0)] {
        let (a, b) = (place(&h, "c", i), square(&h, row, slot));
        assert!(a.min.distance(b.min) < 0.01 && a.max.distance(b.max) < 0.01, "{a:?} {b:?}");
    }
    assert_eq!(caret(&h), (5, 3));
    // A character that cannot start a line is pushed out during conversion too
    compose(&mut h, "b", "たちつてと", "。な", "");
    assert_eq!(place(&h, "b", 5), square(&h, 3, 5));
    assert_eq!(place(&h, "b", 6), square(&h, 4, 0));
    // Cancelling puts everything back
    h.state_mut().canvas_mut().set_composition(Composition::default());
    h.run_steps(3);
    assert_eq!(place(&h, "b", 0), square(&h, 3, 0));
    assert_eq!(doc(&h).blocks()[1].text(), "たちつてと");

    // Typing with a picture selected shows the characters after the description line
    let mut h = sheets(vec![picture("g", "白い花"), text("z", "あ")], 5, 5);
    compose(&mut h, "g", "", "かな", "");
    assert_eq!((place(&h, "g", 0), caret(&h)), (square(&h, 1, 0), (1, 2)));
    assert_eq!(place(&h, "z", 0), square(&h, 2, 0));
}

/// AI proposals: the lines on the paper do not move, pressing a tag opens a card, and deciding opens the next
/// card.
#[test]
fn suggestions_on_the_squares() {
    let mut h = lines();
    small(&mut h);
    let before = square(&h, 6, 0);
    {
        let (session, ai) = h.state_mut().session_and_ai();
        let rev = session.doc().rev();
        let id = |s: &str| BlockId::new(s).unwrap();
        let edits = vec![
            Edit::block(id("d"), EditKind::InsertAfter, "足した段落"),
            Edit::block(id("a"), EditKind::Replace, "あいうえおかきくけこさし。"),
            Edit::block(id("b"), EditKind::Replace, "たちてと"),
        ];
        ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, edits, "", "", 0).expect("提案");
    }
    h.run_steps(5);
    // Characters to delete, and places to add (after the end of a paragraph, between characters)
    let marks: Vec<_> = h.state().canvas().suggestions().iter().map(|s| (s.block.to_string(), s.strike.clone(), s.insert.clone())).collect();
    let n = doc(&h).block(&BlockId::new("d").unwrap()).unwrap().len();
    assert_eq!(marks, [("d".into(), vec![], vec![n]), ("a".into(), vec![], vec![12]), ("b".into(), vec![0..5], vec![])]);
    // Does not open by itself. The lines on the paper do not move
    let shown = |h: &Harness<'_, App>| h.state().canvas().open_card(doc(h)).map(|c| (c.0, c.1, c.3.block.to_string()));
    assert_eq!((shown(&h), square(&h, 6, 0)), (None, before));
    assert!(h.query_by_role(Role::Dialog).is_none());
    let tag = |h: &mut Harness<'_, App>, n: usize| {
        let name = t!("sheet-suggestion", n = n);
        let p = h.get_by_role_and_label(Role::Button, &name).rect().center();
        click(h, p);
    };
    // Numbers follow the order of the document
    tag(&mut h, 2);
    assert_eq!(shown(&h), Some((2, 3, "b".into())));
    assert!(shows(&h, &t!("sheet-suggestion-of", n = 2, total = 3)));
    // Does not hide the characters to be changed
    let button = h.get_by_label("承認").rect();
    let from = square(&h, 3, 2);
    assert!(button.right() < from.left() || button.left() > from.right(), "{button:?} {from:?}");
    // Esc or pressing somewhere else closes it. The proposal remains
    key(&mut h, Key::Escape);
    assert_eq!(shown(&h), None);
    tag(&mut h, 2);
    let r = square(&h, 0, 1);
    click(&mut h, upper(r));
    assert_eq!((shown(&h), at(&h)), (None, ("a".into(), 1)));
    assert_eq!(h.state().canvas().suggestions().len(), 3);

    tag(&mut h, 1);
    let press_button = |h: &mut Harness<'_, App>, name: &str| {
        h.get_by_label(name).click();
        h.run_steps(5);
    };
    press_button(&mut h, "承認");
    assert_eq!(doc(&h).blocks()[0].text(), "あいうえおかきくけこさし。");
    assert_eq!(shown(&h), Some((1, 2, "b".into())));
    press_button(&mut h, "却下");
    assert_eq!(doc(&h).blocks()[1].text(), "たちつてと");
    assert_eq!(shown(&h), Some((1, 1, "d".into())));
    press_button(&mut h, "承認");
    assert_eq!(shown(&h), None);
    assert_eq!(doc(&h).blocks().last().unwrap().text(), "足した段落");
    assert!(h.state().canvas().is_focused());
}

/// Setting characters side by side in vertical text.
#[test]
fn letters_side_by_side() {
    let ruby = Mark::new(MarkKind::Ruby { text: "ひ".into(), alt: false }, 4..5);
    let mut h = sheets(vec![text("a", "八月31日と12月").with_marks([ruby]), text("b", "あ")], 5, 5);
    let pick = |h: &mut Harness<'_, App>, from: usize, to: usize| {
        let d = doc(h).clone();
        let id = d.blocks()[0].id.clone();
        h.state_mut().canvas_mut().set_selection(&d, Selection { anchor: Position::new(id.clone(), from), focus: Position::new(id, to) });
        h.run_steps(2);
    };
    let state = |h: &Harness<'_, App>| {
        let s = h.state().cmd_state(ids::INSERT_TCY);
        (s.enabled, s.checked, s.why)
    };
    let press = |h: &mut Harness<'_, App>| {
        let ctx = h.ctx.clone();
        h.state_mut().run(ids::INSERT_TCY, &ctx);
        h.run_steps(3);
    };
    let place = |h: &Harness<'_, App>, i: usize| h.state().canvas().range_rect(doc(h), &BlockId::new("a").unwrap(), i..i + 1).unwrap();
    let ranges = |h: &Harness<'_, App>| doc(h).blocks()[0].tcy_ranges();
    for (from, to, why) in [(2, 3, "tcy-select"), (0, 4, "tcy-select"), (2, 2, "tcy-select")] {
        pick(&mut h, from, to);
        assert_eq!(state(&h), (false, false, Some(why)), "{from}..{to}");
    }
    // 「31」 and 「12」 in one cell each
    pick(&mut h, 2, 4);
    assert_eq!(state(&h), (true, false, None));
    press(&mut h);
    assert_eq!(state(&h), (true, true, None));
    pick(&mut h, 6, 8);
    press(&mut h);
    assert_eq!(ranges(&h), [2..4, 6..8]);
    assert_eq!((place(&h, 2), place(&h, 3), place(&h, 4)), (square(&h, 0, 2), square(&h, 0, 2), square(&h, 0, 3)));
    // One more character fits on the line
    assert_eq!((place(&h, 5), place(&h, 6), place(&h, 7)), (square(&h, 0, 4), square(&h, 1, 0), square(&h, 1, 0)));
    // The same on the page
    let made = pw_export::layout::layout(doc(&h), "").unwrap();
    let cells = made.pages[0].items.iter().filter_map(|i| if let pw_page::Item::Cell(c) = i { Some((c.text.clone(), c.tcy)) } else { None });
    assert_eq!(cells.filter(|c| c.1).map(|c| c.0).collect::<Vec<_>>(), ["31", "12"]);
    // The caret moves over them as one
    put(&mut h, "a", 2);
    key(&mut h, Key::ArrowDown);
    assert_eq!((at(&h).1, caret(&h)), (4, (0, 3)));
    key(&mut h, Key::ArrowUp);
    assert_eq!((at(&h).1, caret(&h)), (2, (0, 2)));

    // Remains after saving and reading. Neighboring ones do not mix
    let bytes = save(doc(&h));
    let back = load(&bytes);
    assert_eq!(back.blocks()[0].tcy_ranges(), [2..4, 6..8]);
    assert_eq!(back.blocks()[0].text(), "八月31日と12月");
    // Remains after copying and pasting, and does not mix when pasted side by side. A part that was cut off
    // does not remain
    pick(&mut h, 2, 4);
    let copied = edit::copy_blocks(doc(&h), h.state().canvas().selection());
    pick(&mut h, 9, 9);
    for _ in 0..2 {
        let at = h.state().canvas().selection().clone();
        let next = edit::insert_blocks(h.state_mut().session_and_ai().0, &at, &copied, 0).unwrap();
        let d = doc(&h).clone();
        h.state_mut().canvas_mut().set_selection(&d, next);
    }
    assert_eq!(ranges(&h), [2..4, 6..8, 9..11, 11..13]);
    pick(&mut h, 3, 6);
    assert!(edit::copy_blocks(doc(&h), h.state().canvas().selection())[0].tcy_ranges().is_empty());

    let three = block("x", BlockKind::Paragraph, "100").with_marks([Mark::new(MarkKind::tcy(), 0..3)]);
    let part = Document::from_blocks(vec![three], IdGen::new()).unwrap();
    let id = part.blocks()[0].id.clone();
    let cut = edit::copy_blocks(&part, &Selection { anchor: Position::new(id.clone(), 0), focus: Position::new(id, 2) });
    assert!(cut[0].tcy_ranges().is_empty());

    // Backspace deletes the characters inside one by one. When only one remains the mark is removed, and does
    // not come back when typing after it
    put(&mut h, "a", 4);
    key(&mut h, Key::Backspace);
    assert_eq!((doc(&h).blocks()[0].text(), ranges(&h).len()), ("八月3日と12月3131", 3));
    h.event(Event::Text("0".into()));
    h.run_steps(3);
    assert_eq!((doc(&h).blocks()[0].text(), ranges(&h).len()), ("八月30日と12月3131", 3));
    // Pressing again puts it back. Ctrl+Z sets them side by side again
    pick(&mut h, 6, 8);
    press(&mut h);
    assert_eq!((ranges(&h), state(&h)), (vec![9..11, 11..13], (true, false, None)));
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::UNDO, &ctx);
    h.run_steps(2);
    assert_eq!(ranges(&h), [6..8, 9..11, 11..13]);
    // Something that would cut furigana in the middle
    let ruby = Mark::new(MarkKind::Ruby { text: "に".into(), alt: false }, 1..3);
    let mut h = sheets(vec![text("a", "あ12い").with_marks([ruby])], 5, 5);
    pick(&mut h, 0, 2);
    assert_eq!(state(&h), (false, false, Some("tcy-in-ruby")));
    pick(&mut h, 1, 3);
    press(&mut h);
    assert_eq!(load(&save(doc(&h))).blocks()[0].source(), doc(&h).blocks()[0].source());
    // Cannot be used in horizontal writing
    let mut h = common::show(App::new(Document::new(), None), (1280.0, 800.0), 1.0 / 60.0, 3);
    h.state_mut().set_autosave_root(None);
    assert_eq!(state(&h), (false, false, Some("only-in-genko")));
}

fn save(d: &Document) -> Vec<u8> {
    pw_export::epub::save(&mut d.clone(), &Default::default()).unwrap()
}

fn load(bytes: &[u8]) -> Document {
    pw_export::epub::load(bytes).unwrap().doc
}
