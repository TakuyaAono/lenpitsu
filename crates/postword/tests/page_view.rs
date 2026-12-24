//! "See as pages": keeping the place, moving between pages, double-click, rebuilding, notices, and the
//! remembered way of viewing.

mod common;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_core::ids;
use pw_i18n::{t, tr};
use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mode, Position, Selection};

const TEXT: &str = "夏休みの前には、一人五冊まで本を借りられます。借りる本は、図書館の入り口の台で受け付けます。混み合うのは昼休みなので、急がない人は放課後に来てください。";

/// 60 paragraphs alternating headings and body text (several A5 pages).
fn doc() -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let blocks = (0..60)
        .map(|i| {
            if i % 6 == 0 { m.new_block(BlockAttrs::new(BlockKind::Heading(1)), &format!("見出し{}", i / 6)) } else { m.new_block(BlockAttrs::new(BlockKind::Paragraph), TEXT) }
        })
        .collect();
    Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
}

fn harness<'a>(doc: Document) -> Harness<'a, App> {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let mut app = App::new(doc, None);
    app.set_autosave_root(None);
    common::show(app, (1280.0, 800.0), 1.0 / 60.0, 4)
}

fn run(h: &mut Harness<'_, App>, c: pw_core::CommandId) {
    let ctx = h.ctx.clone();
    h.state_mut().run(c, &ctx);
    h.run_steps(2);
}

/// Waits until the pages and images are ready.
fn wait(h: &mut Harness<'_, App>) {
    for _ in 0..1000 {
        h.run_steps(2);
        if h.state().pages_ready() {
            h.run_steps(2);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("ページができない: {:?}", h.state().page_position());
}

fn open(h: &mut Harness<'_, App>) {
    run(h, ids::VIEW_PAGE);
    wait(h);
}

fn page(h: &Harness<'_, App>) -> usize {
    h.state().page_position().unwrap().0 + 1
}

fn key(h: &mut Harness<'_, App>, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.run_steps(4);
}

fn plain(h: &mut Harness<'_, App>, k: Key) {
    key(h, Modifiers::NONE, k);
}

fn double_click(h: &mut Harness<'_, App>, p: Pos2) {
    h.event(Event::PointerMoved(p));
    h.run_steps(1);
    for pressed in [true, false, true, false] {
        h.event(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(3);
}

fn caret(h: &mut Harness<'_, App>, block: usize, at: usize) {
    let doc = h.state().session().doc().clone();
    let sel = Selection::caret(Position::new(doc.blocks()[block].id.clone(), at));
    h.state_mut().canvas_mut().set_selection(&doc, sel);
    h.run_steps(4);
}

fn shows(h: &Harness<'_, App>, text: &str) -> bool {
    h.query_by_label(text).is_some()
}

#[test]
fn the_place_is_kept_when_switching() {
    let mut h = harness(doc());
    caret(&mut h, 40, 3);
    open(&mut h);
    let (at, n) = h.state().page_position().unwrap();
    assert!(at > 1 && n > 4, "{at}/{n}");
    // Go back with Esc. The cursor does not move
    plain(&mut h, Key::Escape);
    assert!(!h.state().page_view_open());
    assert_eq!(h.state().canvas().selection().focus.offset, 3);
    assert_eq!(h.state().canvas().place_in_view(h.state().session().doc()), h.state().canvas().selection().focus);
    // Going back from another page shows the first paragraph of that page. The cursor stays
    open(&mut h);
    plain(&mut h, Key::Home);
    assert_eq!(page(&h), 1);
    h.get_by_label(&tr("page-view-back")).click();
    h.run_steps(4);
    let doc = h.state().session().doc();
    assert_eq!(doc.index_of(&h.state().canvas().selection().focus.block), Some(40));
    assert_eq!(doc.index_of(&h.state().canvas().place_in_view(doc).block), Some(0));
    // After going back, typing works at once
    h.event(Event::Text("あ".into()));
    h.run_steps(3);
    assert!(h.state().session().doc().blocks()[40].text().contains('あ'));
}

#[test]
fn keys_and_the_number_field_move_between_pages() {
    let mut h = harness(doc());
    open(&mut h);
    let n = h.state().page_position().unwrap().1;
    assert_eq!(page(&h), 1);
    plain(&mut h, Key::PageDown);
    plain(&mut h, Key::ArrowRight);
    assert_eq!(page(&h), 3);
    plain(&mut h, Key::PageUp);
    assert_eq!(page(&h), 2);
    plain(&mut h, Key::End);
    assert_eq!(page(&h), n);
    plain(&mut h, Key::PageDown);
    assert_eq!(page(&h), n);
    for (typed, want) in [("２", 2), ("999", n), ("0", 1), ("x", 1), ("3", 3)] {
        key(&mut h, Modifiers::COMMAND, Key::G);
        h.event(Event::Text(typed.into()));
        h.run_steps(2);
        plain(&mut h, Key::Enter);
        assert_eq!(page(&h), want, "{typed}");
    }
    // Esc in the box only leaves the box
    key(&mut h, Modifiers::COMMAND, Key::G);
    plain(&mut h, Key::Escape);
    assert!(h.state().page_view_open());
    // Spreads: 1, 2-3, 4-5
    h.get_by_label(&tr("page-view-two")).click();
    h.run_steps(4);
    assert_eq!(page(&h), 2);
    plain(&mut h, Key::PageDown);
    assert_eq!(page(&h), 4);
    h.get_by_label(&tr("page-view-prev")).click();
    h.run_steps(3);
    assert_eq!(page(&h), 2);
    plain(&mut h, Key::ArrowLeft);
    assert_eq!(page(&h), 1);
}

#[test]
fn scrolling_changes_the_page() {
    let mut h = harness(doc());
    open(&mut h);
    h.event(Event::PointerMoved(Pos2::new(700.0, 500.0)));
    for _ in 0..12 {
        h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, -150.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE });
        h.run_steps(20);
    }
    let at = page(&h);
    assert!(at > 1, "{at}");
    // Changing the zoom stays on the page in view
    run(&mut h, ids::ZOOM_OUT);
    wait(&mut h);
    assert_eq!(page(&h), at);
    run(&mut h, ids::ZOOM_100);
    wait(&mut h);
    assert_eq!(page(&h), at);
}

#[test]
fn double_click_opens_the_character_for_writing() {
    let mut h = harness(doc());
    open(&mut h);
    let r = h.get_by_label(&t!("page-view-page", page = 1)).rect();
    let k = r.width() / 1480.0; // Per 0.1mm
    // Slightly inside the left margin of 15mm, the 1st line below the heading
    let p = Pos2::new(r.left() + (150.0 + 5.0) * k, r.top() + 330.0 * k);
    // A single click does nothing
    h.event(Event::PointerMoved(p));
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(60);
    assert!(h.state().page_view_open());
    double_click(&mut h, p);
    assert!(!h.state().page_view_open());
    let doc = h.state().session().doc();
    let at = &h.state().canvas().selection().focus;
    assert_eq!((doc.index_of(&at.block), at.offset), (Some(1), 0));
}

#[test]
fn writing_is_refused_and_changes_rebuild_the_pages() {
    let mut h = harness(doc());
    caret(&mut h, 0, 0);
    h.event(Event::Text("あ".into()));
    h.run_steps(2);
    open(&mut h);
    let rev = h.state().session().doc().rev();
    h.event(Event::Text("い".into()));
    h.run_steps(2);
    plain(&mut h, Key::Backspace);
    assert_eq!(h.state().session().doc().rev(), rev);
    assert!(shows(&h, &tr("page-view-read-only")));
    // Buttons that change the text cannot be pressed, and the reason is shown
    for c in [ids::BOLD, ids::PASTE, ids::HEADING1, ids::INSERT_TABLE, ids::INSERT_RUBY, ids::AI_PROTECT] {
        let s = h.state().cmd_state(c);
        assert!(!s.enabled && s.why == Some("only-in-writing"), "{}", c.0);
    }
    for c in [ids::SAVE, ids::EXPORT_PDF, ids::DOCUMENT_FORMAT, ids::UNDO, ids::VIEW_EDIT] {
        assert!(h.state().cmd_state(c).enabled, "{}", c.0);
    }
    // Undo and changing the orientation rebuild in place
    let before = h.get_by_label(&t!("page-view-page", page = 1)).rect();
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(h.state().session().doc().blocks()[0].text(), "見出し0");
    run(&mut h, ids::ORIENTATION);
    wait(&mut h);
    let after = h.get_by_label(&t!("page-view-page", page = 1)).rect();
    assert!(before.height() > before.width() && after.width() > after.height());
}

#[test]
fn the_page_stays_with_the_paragraph_after_a_change() {
    let mut h = harness(doc());
    caret(&mut h, 40, 0);
    open(&mut h);
    let before = page(&h);
    // Add many paragraphs near the front (as if changed elsewhere)
    let first = h.state().session().doc().blocks()[0].id.clone();
    let (session, _) = h.state_mut().session_and_ai();
    let mut maker = Document::with_id_gen(IdGen::fixed(9));
    let ops = (0..60).map(|_| pw_model::Op::InsertBlock { after: Some(first.clone()), block: maker.new_block(BlockAttrs::new(BlockKind::Paragraph), TEXT) }).collect();
    session.commit(pw_model::Transaction { ops, ..pw_model::Transaction::user() }, pw_model::Coalesce::Never, 0).unwrap();
    wait(&mut h);
    assert!(page(&h) >= before + 5, "{} → {}", before, page(&h));
    plain(&mut h, Key::Escape);
    // What was in view was around the original 40th paragraph (shifted by 60)
    let d = h.state().session().doc();
    let at = d.index_of(&h.state().canvas().place_in_view(d).block).unwrap();
    assert!((92..=106).contains(&at), "{at}");
    // Opening a new document goes to the writing view
    h.state_mut().replace_document(doc(), None);
    h.run_steps(2);
    assert!(!h.state().page_view_open());
}

#[test]
fn manuscript_pages_run_from_right_to_left() {
    let mut d = doc();
    d.mode = Mode::Genko;
    let mut h = harness(d);
    open(&mut h);
    plain(&mut h, Key::ArrowLeft);
    assert_eq!(page(&h), 2);
    let (prev, next) = (h.get_by_label(&tr("page-view-prev")).rect(), h.get_by_label(&tr("page-view-next")).rect());
    assert!(next.left() < prev.left());
}

#[test]
fn headings_jump_and_the_choice_is_remembered() {
    let dir = std::env::temp_dir().join(format!("lenpitsu-pages-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("settings.toml");
    let mut h = harness(doc());
    h.state_mut().set_settings_path(Some(path.clone()));
    open(&mut h);
    h.get_by_label("見出し8").click();
    h.run_steps(4);
    assert!(page(&h) > 3);
    h.get_by_label(&tr("page-view-two")).click();
    h.run_steps(2);
    h.get_by_label(&tr("page-view-whole")).click();
    wait(&mut h);
    let s = postword::settings::Settings::load_from(&path);
    assert!(s.pages.spread && s.pages.whole);
    let mut h = harness(doc());
    h.state_mut().set_settings_path(Some(path));
    open(&mut h);
    // The whole of page 1 is visible
    let r = h.get_by_label(&t!("page-view-page", page = 1)).rect();
    assert!(r.top() > 200.0 && r.bottom() < 775.0, "{r:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_hundred_thousand_characters_show_the_first_page_soon() {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let blocks = (0..1400).map(|_| m.new_block(BlockAttrs::new(BlockKind::Paragraph), TEXT)).collect();
    let mut h = harness(Document::from_blocks(blocks, IdGen::fixed(2)).unwrap());
    run(&mut h, ids::VIEW_PAGE);
    let start = std::time::Instant::now();
    // The first page is visible before all are ready
    while h.state().page_position().is_none() {
        h.run_steps(1);
        assert!(start.elapsed().as_secs() < 30);
    }
    let first = h.state().page_position().unwrap().1;
    wait(&mut h);
    assert!(h.state().page_position().unwrap().1 > first);
}

/// The wheel with Ctrl held changes only the zoom and does not move the page.
#[test]
fn ctrl_wheel_zooms_without_scrolling() {
    let mut h = harness(doc());
    open(&mut h);
    let wheel = |h: &mut Harness<'_, App>, y: f32, modifiers: Modifiers| {
        h.event(Event::ModifiersChanged(modifiers));
        h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, y), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers });
        h.run_steps(20);
        h.event(Event::ModifiersChanged(Modifiers::NONE));
        wait(h);
    };
    let sheet = |h: &Harness<'_, App>| h.get_by_label(&t!("page-view-page", page = 1)).rect();
    h.event(Event::PointerMoved(Pos2::new(700.0, 500.0)));
    h.run_steps(2);
    let before = sheet(&h);
    wheel(&mut h, -100.0, Modifiers::COMMAND);
    let small = sheet(&h);
    assert!(small.width() < before.width() * 0.95, "{before:?} {small:?}");
    assert_eq!(page(&h), 1);
    wheel(&mut h, 200.0, Modifiers::COMMAND);
    let large = sheet(&h);
    assert!(large.width() > small.width() * 1.05, "{small:?} {large:?}");
    assert_eq!(page(&h), 1);
    // Without Ctrl, it moves and the zoom does not change
    wheel(&mut h, -150.0, Modifiers::NONE);
    let moved = sheet(&h);
    assert!((moved.width() - large.width()).abs() < 0.5, "{large:?} {moved:?}");
    assert!(moved.top() < large.top() - 50.0, "{large:?} {moved:?}");
}

/// A long document with a paragraph that spans many pages (1 heading and 1 paragraph repeated `times` times).
fn long(mode: Mode, sections: usize, times: usize) -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let blocks = (0..sections * 2)
        .map(|i| {
            if i % 2 == 0 { m.new_block(BlockAttrs::new(BlockKind::Heading(1)), &format!("見出し{}", i / 2)) } else { m.new_block(BlockAttrs::new(BlockKind::Paragraph), &TEXT.repeat(times)) }
        })
        .collect();
    let mut d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
    d.mode = mode;
    d
}

fn wheel(h: &mut Harness<'_, App>, y: f32) {
    h.hover_at(egui::pos2(700.0, 500.0));
    h.run_steps(1);
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, y),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    });
}

/// Even in a long document, the page with the place in view is shown, and going to and from the writing view
/// does not drift.
fn long_document_keeps_the_place(mode: Mode) {
    let d = long(mode, 3, 50);
    let made = pw_export::layout::layout(&d, "").unwrap();
    let page_of = |i: usize| made.pages.iter().position(|p| p.block_ids.iter().any(|b| b == d.blocks()[i].id.as_str())).unwrap() + 1;
    let mut h = harness(d.clone());
    // From a heading
    for i in [2, 4] {
        h.get_by_label(&format!("見出し{}", i / 2)).click();
        h.run_steps(10);
        open(&mut h);
        assert_eq!(page(&h), page_of(i), "見出し {i}");
        plain(&mut h, Key::Escape);
    }
    // From a page in the middle of a paragraph (the cursor is at the start of the document)
    caret(&mut h, 0, 0);
    open(&mut h);
    plain(&mut h, Key::End);
    for _ in 0..2 {
        for _ in 0..3 {
            plain(&mut h, Key::PageUp);
        }
        let at = page(&h);
        for turn in 0..2 {
            plain(&mut h, Key::Escape);
            h.run_steps(10);
            open(&mut h);
            assert_eq!(page(&h), at, "{turn} 回目");
        }
    }
    // From a place reached with the wheel in the writing view. One screen is about one page, so the page
    // advances by as much
    plain(&mut h, Key::Home);
    plain(&mut h, Key::Escape);
    let mut last = 1;
    for _ in 0..2 {
        wheel(&mut h, -3000.0);
        h.run_steps(60);
        open(&mut h);
        let at = page(&h);
        assert!(at > last, "{last} → {at}");
        last = at;
        plain(&mut h, Key::Escape);
        h.run_steps(10);
        open(&mut h);
        assert_eq!(page(&h), at);
        plain(&mut h, Key::Escape);
        h.run_steps(10);
    }
}

#[test]
fn a_long_document_keeps_the_place() {
    long_document_keeps_the_place(Mode::Yokogaki);
}

#[test]
fn a_long_manuscript_keeps_the_place() {
    long_document_keeps_the_place(Mode::Genko);
}

/// Even on a PC set to a light screen, it opens at the page that was being looked at and does not move by
/// itself. The window starts with the look for dark screens and switches to the light one when the OS setting
/// arrives (the window in tests stays dark).
#[test]
fn the_place_is_kept_on_a_light_desktop() {
    for mode in [Mode::Yokogaki, Mode::Genko] {
        let d = long(mode, 3, 50);
        let made = pw_export::layout::layout(&d, "").unwrap();
        let last = made.pages.iter().position(|p| p.block_ids.iter().any(|b| b == d.blocks()[4].id.as_str())).unwrap() + 1;
        let mut h = harness(d);
        h.ctx.set_theme(egui::Theme::Light);
        h.run_steps(3);
        for turn in 0..2 {
            caret(&mut h, 4, 0);
            open(&mut h);
            assert_eq!(page(&h), last, "{mode:?} {turn}");
            h.run_steps(120);
            assert_eq!(page(&h), last, "{mode:?} {turn}: 何もしていない");
            plain(&mut h, Key::Escape);
            h.run_steps(10);
        }
    }
}
