//! The small furigana window: adding, editing, removing and switching.

use egui::{Key, Modifiers, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_core::command::ids;
use pw_i18n::tr;
use pw_model::{Document, Op, Position, Selection, Transaction};

fn harness<'a>(src: &str) -> Harness<'a, App> {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let mut doc = Document::new();
    let (text, marks) = pw_model::read_source(src);
    let block = doc.blocks()[0].id.clone();
    doc.apply(Transaction { ops: vec![Op::InsertText { block, at: 0, text, marks }], ..Transaction::user() }).unwrap();
    let mut app = App::new(doc, None);
    app.set_autosave_root(None);
    let mut h = Harness::builder()
        .with_size(Vec2::new(1280.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    h.run_steps(4);
    h
}

fn select(h: &mut Harness<'_, App>, a: usize, z: usize) {
    let doc = h.state().session().doc().clone();
    let p = |o| Position::new(doc.blocks()[0].id.clone(), o);
    let sel = Selection { anchor: p(a), focus: p(z) };
    h.state_mut().canvas_mut().set_selection(&doc, sel);
    h.state_mut().canvas_mut().focus();
    h.run_steps(2);
}

fn open(h: &mut Harness<'_, App>) {
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::INSERT_RUBY, &ctx);
    h.run_steps(4);
}

fn typed(h: &mut Harness<'_, App>, s: &str) {
    h.event(egui::Event::Text(s.into()));
    h.run_steps(2);
}

fn key(h: &mut Harness<'_, App>, k: Key) {
    h.key_press_modifiers(Modifiers::NONE, k);
    h.run_steps(3);
}

fn source(h: &Harness<'_, App>) -> String {
    h.state().session().doc().blocks()[0].source()
}

#[test]
fn a_reading_is_added_edited_and_removed() {
    let mut h = harness("この図書館は開く");
    select(&mut h, 3, 3);
    open(&mut h);
    assert!(h.query_all_by_label("「図書館」のふりがな").next().is_some());
    // It cannot be confirmed while empty
    key(&mut h, Key::Enter);
    assert!(h.state().ruby_open());
    typed(&mut h, "としょかん");
    key(&mut h, Key::Enter);
    assert!(!h.state().ruby_open());
    assert_eq!(source(&h), "この<ruby>図書館<rt>としょかん</rt></ruby>は開く");
    // Typing continues in the text. Undo goes one step at a time
    typed(&mut h, "ね");
    assert_eq!(source(&h), "この<ruby>図書館<rt>としょかん</rt></ruby>ねは開く");
    for _ in 0..2 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
    }
    assert_eq!(source(&h), "この図書館は開く");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    h.run_steps(2);

    select(&mut h, 4, 4);
    open(&mut h);
    assert!(h.query_all_by_label("「図書館」のふりがなを直す").next().is_some());
    h.get_by_label(&tr("ruby-remove")).click();
    h.run_steps(3);
    assert_eq!(source(&h), "この図書館は開く");
}

#[test]
fn each_character_gets_its_own_field() {
    let mut h = harness("本の貸し出し");
    select(&mut h, 2, 6);
    open(&mut h);
    typed(&mut h, "か");
    key(&mut h, Key::Tab);
    typed(&mut h, "だ");
    key(&mut h, Key::Enter);
    assert_eq!(source(&h), "本の<ruby>貸<rt>か</rt></ruby>し<ruby>出<rt>だ</rt></ruby>し");
}

/// Furigana attached to 2 or more characters together can be edited in one box.
#[test]
fn a_reading_over_several_characters_keeps_one_field() {
    let src = "<ruby>東京<rt>とうきょう</rt>都<rt>と</rt></ruby>へ行く";
    let mut h = harness(src);
    let before = source(&h);
    select(&mut h, 0, 5);
    open(&mut h);
    // Confirming without a change does not change how it is attached
    key(&mut h, Key::Enter);
    assert_eq!(source(&h), before);
    select(&mut h, 0, 5);
    open(&mut h);
    // 3 boxes: 東京, 都 and 行
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    typed(&mut h, "い");
    key(&mut h, Key::Enter);
    assert_eq!(source(&h), format!("{}<ruby>行<rt>い</rt></ruby>く", before.strip_suffix("行く").unwrap()));
}

/// The button is disabled when it cannot be used. Clicking outside closes the window if nothing is partly
/// typed, otherwise it stays. Esc restores the original selection.
#[test]
fn closing_and_disabled_states() {
    let mut h = harness("かなと漢字");
    select(&mut h, 1, 1);
    let st = h.state().cmd_state(ids::INSERT_RUBY);
    assert_eq!((st.enabled, st.why), (false, Some("ruby-select-text")));
    select(&mut h, 4, 4);
    let outside = |h: &mut Harness<'_, App>| {
        let p = egui::pos2(1200.0, 700.0);
        h.hover_at(p);
        h.run_steps(1);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.run_steps(1);
        }
        h.run_steps(2);
    };
    open(&mut h);
    outside(&mut h);
    assert!(!h.state().ruby_open());
    select(&mut h, 4, 4);
    open(&mut h);
    typed(&mut h, "かん");
    outside(&mut h);
    assert!(h.state().ruby_open(), "打ちかけは残す");
    key(&mut h, Key::Escape);
    assert!(!h.state().ruby_open());
    assert_eq!(source(&h), "かなと漢字");
    assert!(h.state_mut().canvas_mut().selection().is_caret());
}

/// Double-clicking the small characters opens it too. The window does not hide the selected text.
#[test]
fn double_click_on_the_reading_opens_it() {
    let mut h = harness("この<ruby>図書館<rt>としょかん</rt></ruby>は");
    let doc = h.state().session().doc().clone();
    let r = h.state_mut().canvas_mut().range_rect(&doc, &doc.blocks()[0].id, 2..5).unwrap();
    // The rectangle of the characters has the height of the line, so the reading is at its top
    let p = r.center_top() + vec2(0.0, 3.0);
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerMoved(p));
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(4);
    assert!(h.state().ruby_open());
    let field = h.get_by_label("「図書館」の読み");
    assert!(field.rect().top() > r.bottom());
}
