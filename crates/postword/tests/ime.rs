//! How Japanese input (TSF) relates to windows and focus. In place of a real IME, TSF is made to start a
//! composition for testing.
#![cfg(windows)]

use egui::{Event, Key, Modifiers, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_model::Document;

fn harness() -> Harness<'static, App> {
    tsf_ime::testing::focus_default_document().unwrap();
    let hwnd = tsf_ime::testing::hidden_window();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1000.0, 700.0))
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), App::new(Document::new(), Some(hwnd)));
    h.run_steps(2);
    assert!(h.state().ime().is_some(), "TSF が使えない");
    h
}

fn text(h: &mut Harness<'static, App>, s: &str) {
    h.event(Event::Text(s.into()));
    h.run_steps(1);
}

fn plain(h: &Harness<'static, App>) -> String {
    h.state().session().doc().plain_text()
}

fn close(h: &mut Harness<'static, App>) {
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    h.run_steps(1);
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.clear();
    h.run_steps(2);
}

/// Even after pressing "×" while composing and returning with "Cancel", the cursor is after the committed
/// text.
#[test]
fn caret_stays_after_text_committed_by_close() {
    for start in ["", "空"] {
        let mut h = harness();
        if !start.is_empty() {
            text(&mut h, start);
        }
        let c = h.state().ime().unwrap().tsf().compose_for_test("はな").unwrap();
        h.run_steps(2);
        assert!(h.state().ime().unwrap().is_composing());
        assert_eq!(plain(&h), start, "変換中の字は文書に入れない");
        close(&mut h);
        drop(c);
        h.get_by_label("やめる");
        assert_eq!(plain(&h), format!("{start}はな"));
        h.key_press_modifiers(Modifiers::NONE, Key::Escape);
        h.run_steps(3);
        text(&mut h, "び");
        assert_eq!(plain(&h), format!("{start}はなび"));
    }
}

/// The same when moving to another widget while composing (such as pressing the ribbon).
#[test]
fn caret_stays_after_text_committed_by_focus_loss() {
    let mut h = harness();
    text(&mut h, "空と海");
    h.key_press_modifiers(Modifiers::NONE, Key::ArrowLeft);
    h.run_steps(1);
    let _c = h.state().ime().unwrap().tsf().compose_for_test("はな").unwrap();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::ALT, Key::Q);
    h.run_steps(6);
    assert!(!h.state_mut().canvas_mut().is_focused());
    assert_eq!(plain(&h), "空とはな海");
    h.state_mut().canvas_mut().focus();
    h.run_steps(2);
    text(&mut h, "び");
    assert_eq!(plain(&h), "空とはなび海");
}

/// The same when only the focus moves without going through a command (such as pressing another widget).
#[test]
fn caret_stays_after_text_when_focus_moves_silently() {
    let mut h = harness();
    text(&mut h, "空と海");
    h.key_press_modifiers(Modifiers::NONE, Key::ArrowLeft);
    h.run_steps(1);
    let _c = h.state().ime().unwrap().tsf().compose_for_test("はな").unwrap();
    h.run_steps(2);
    h.state_mut().ribbon_mut().focus_search();
    h.run_steps(4);
    assert_eq!(plain(&h), "空とはな海");
    h.state_mut().canvas_mut().focus();
    h.run_steps(2);
    text(&mut h, "び");
    assert_eq!(plain(&h), "空とはなび海");
}

/// Pressing a ribbon tab while composing commits the text, and composition can go on in the text (TSF stays
/// with the text).
#[test]
fn ribbon_tab_commits_and_keeps_the_ime_on_the_body() {
    let mut h = harness();
    text(&mut h, "空と海");
    h.key_press_modifiers(Modifiers::NONE, Key::ArrowLeft);
    h.run_steps(1);
    let _c = h.state().ime().unwrap().tsf().compose_for_test("はな").unwrap();
    h.run_steps(2);
    let pos = h.get_by_role_and_label(egui::accesskit::Role::Tab, "挿入").rect().center();
    for pressed in [true, false] {
        h.event(Event::PointerMoved(pos));
        h.event(Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
        let t = h.state().ime().unwrap().tsf();
        assert!(t.has_focus() && !t.is_disabled());
    }
    h.run_steps(2);
    assert_eq!(plain(&h), "空とはな海");
    text(&mut h, "び");
    assert_eq!(plain(&h), "空とはなび海");
}

/// While a window without input boxes is open, the IME is not accepted. After closing, the text accepts it.
#[test]
fn ime_is_off_while_dialog_has_no_text_field() {
    let mut h = harness();
    text(&mut h, "本文");
    h.run_steps(1);
    let tsf = |h: &Harness<'static, App>| {
        let t = h.state().ime().unwrap().tsf();
        (t.has_focus(), t.is_disabled())
    };
    assert_eq!(tsf(&h), (true, false));
    close(&mut h);
    h.get_by_label("やめる");
    assert_eq!(tsf(&h), (false, true));
    h.key_press_modifiers(Modifiers::NONE, Key::Escape);
    h.run_steps(3);
    assert_eq!(tsf(&h), (true, false));
    // In input boxes such as the search box, the default route (winit) accepts it
    h.key_press_modifiers(Modifiers::ALT, Key::Q);
    h.run_steps(6);
    assert!(!h.state_mut().canvas_mut().is_focused());
    assert_eq!(tsf(&h), (false, false));
}

/// Japanese can be typed in the title box of "Document settings" (default route). It is not accepted after
/// leaving the box.
#[test]
fn ime_reaches_text_fields_in_dialogs() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::DOCUMENT_FORMAT, &ctx);
    h.run_steps(3);
    assert!(h.state().ime().unwrap().tsf().is_disabled());
    h.get_by_label("題名と作者").click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "題名").focus();
    h.run_steps(3);
    let t = h.state().ime().unwrap().tsf();
    assert!(!t.is_disabled() && !t.has_focus());
    h.get_by_label("題名と作者").focus();
    h.run_steps(3);
    assert!(h.state().ime().unwrap().tsf().is_disabled());
}
