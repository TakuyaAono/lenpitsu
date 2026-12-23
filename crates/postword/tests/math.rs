//! The math window: typing, pressing symbols, confirming, and editing math in the text.

use egui::{Key, Modifiers, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_core::command::ids;
use pw_i18n::tr;
use pw_model::{Document, Position, Selection};

fn harness<'a>(dt: f32) -> Harness<'a, App> {
    postword::lang::set("ja");
    let mut app = App::new(Document::new(), None);
    app.set_autosave_root(None);
    let mut h = Harness::builder()
        .with_size(Vec2::new(1280.0, 800.0))
        .with_step_dt(dt)
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    h.run_steps(4);
    h
}

fn open(h: &mut Harness<'_, App>) {
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::INSERT_MATH, &ctx);
    h.run_steps(3);
}

fn type_text(h: &mut Harness<'_, App>, s: &str) {
    h.event(egui::Event::Text(s.into()));
    h.run_steps(2);
}

fn first_math(h: &Harness<'_, App>) -> Vec<(String, bool)> {
    let doc = h.state().session().doc();
    doc.blocks().iter().flat_map(|b| (0..b.len()).filter_map(|i| b.math_at(i)).map(|(l, d)| (l.to_string(), d))).collect()
}

#[test]
fn typed_formula_goes_into_the_document_and_can_be_edited() {
    let mut h = harness(1.0 / 20.0);
    open(&mut h);
    type_text(&mut h, "速さ = 距離/時間");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run_steps(3);
    let latex = r"\text{速さ}=\frac{\text{距離}}{\text{時間}}".to_string();
    assert_eq!(first_math(&h), [(latex.clone(), true)]);
    assert!(h.query_by_label(&tr("math-ok")).is_none(), "窓が閉じていない");

    // Select math and press Enter → the edit window. Change it to inline
    let id = h.state().session().doc().blocks()[0].id.clone();
    let doc = h.state().session().doc().clone();
    let sel = Selection { anchor: Position::new(id.clone(), 0), focus: Position::new(id, 1) };
    h.state_mut().canvas_mut().set_selection(&doc, sel);
    h.state_mut().canvas_mut().focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.query_all_by_label(&tr("math-edit-title")).next().is_some());
    h.get_by_label(&tr("math-in-text")).click();
    h.run_steps(2);
    h.get_by_label(&tr("math-ok")).click();
    h.run_steps(3);
    assert_eq!(first_math(&h), [(latex, false)]);
}

#[test]
fn symbols_holes_and_errors() {
    let mut h = harness(1.0 / 20.0);
    open(&mut h);
    h.get_by_label(&tr("math-sym-frac")).click();
    h.run_steps(3);
    type_text(&mut h, "a");
    // "OK" is not possible while the denominator is empty
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run_steps(2);
    assert_eq!(first_math(&h), []);
    h.key_press(Key::Tab);
    h.run_steps(2);
    type_text(&mut h, "b");
    // Errors appear a while after typing stops
    h.key_press(Key::End);
    h.run_steps(1);
    type_text(&mut h, "+(");
    let msg = "「(」が閉じていません。「)」を足してください";
    let shown = |h: &Harness<'_, App>| h.query_all_by_label_contains("閉じていません").next().is_some();
    assert!(!shown(&h));
    h.run_steps(12);
    assert!(shown(&h), "{msg}");
    type_text(&mut h, "c)");
    h.run_steps(12);
    assert!(!shown(&h));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run_steps(3);
    assert_eq!(first_math(&h), [(r"\frac{a}{b}+(c)".to_string(), true)]);

    // Esc inserts nothing
    open(&mut h);
    type_text(&mut h, "x");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label(&tr("math-ok")).is_none());
    assert_eq!(first_math(&h).len(), 1);
}

/// Typing works right after opening even when the screen updates slowly.
#[test]
fn the_field_takes_focus_even_when_frames_are_slow() {
    let mut h = harness(0.25);
    open(&mut h);
    type_text(&mut h, "a/b");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run_steps(3);
    assert_eq!(first_math(&h), [(r"\frac{a}{b}".to_string(), true)]);
}

/// With something partly typed in the math window, "×" does not end silently.
#[test]
fn closing_asks_when_a_formula_is_half_written() {
    let mut h = harness(1.0 / 20.0);
    open(&mut h);
    type_text(&mut h, "x+1");
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    h.run_steps(1);
    let out = &h.output().viewport_output[&egui::ViewportId::ROOT];
    assert!(out.commands.contains(&egui::ViewportCommand::CancelClose), "{:?}", out.commands);
}

/// "Copy" and "Cut" on the ribbon take the math along too.
#[test]
fn ribbon_copy_and_cut_keep_formulas() {
    let mut h = harness(1.0 / 20.0);
    open(&mut h);
    type_text(&mut h, "x+1");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run_steps(3);
    let ctx = h.ctx.clone();
    for cmd in [ids::COPY, ids::CUT] {
        let doc = h.state().session().doc().clone();
        let id = doc.blocks()[0].id.clone();
        let n = doc.blocks()[0].len();
        h.state_mut().canvas_mut().set_selection(&doc, Selection { anchor: Position::new(id.clone(), 0), focus: Position::new(id, n) });
        h.state_mut().canvas_mut().focus();
        h.run_steps(2);
        h.state_mut().run(cmd, &ctx);
        let copied = ctx.output(|o| {
            o.commands.iter().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None })
        });
        h.run_steps(1);
        h.event(egui::Event::Paste(copied.expect("写していない")));
        h.run_steps(2);
        assert_eq!(first_math(&h), [("x+1".to_string(), true)], "{cmd:?}");
    }
}
