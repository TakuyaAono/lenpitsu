//! How Japanese input (TSF) relates to windows and focus. In place of a real IME, TSF is made to start a
//! composition for testing.
#![cfg(windows)]

mod common;

use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_model::Document;

fn harness() -> Harness<'static, App> {
    tsf_ime::testing::focus_default_document().unwrap();
    let hwnd = tsf_ime::testing::hidden_window();
    let h = common::show(App::new(Document::new(), Some(hwnd)), (1000.0, 700.0), 0.25, 2);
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

/// An AI change that arrives while composing is not cancelled. The typed text stays too.
#[test]
fn a_change_during_conversion_is_not_undone() {
    let mut h = harness();
    text(&mut h, "空と海");
    let _c = h.state().ime().unwrap().tsf().compose_for_test("はな").unwrap();
    h.run_steps(2);
    let (session, ai) = h.state_mut().session_and_ai();
    let (rev, id) = (session.doc().rev(), session.doc().blocks()[0].id.clone());
    let edit = vec![pw_core::Edit::block(id, pw_core::EditKind::Replace, "青い空と海")];
    ai.queue.propose(session, pw_core::AiPolicy::Auto, pw_core::DeleteGuard::default(), "c#1", rev, edit, "", "", 0).unwrap();
    close(&mut h);
    let t = plain(&h);
    assert!(t.contains("青い") && t.contains("はな"), "{t}");
}

/// Typing over a selection that spans paragraphs replaces the selection.
#[test]
fn typing_over_several_paragraphs_replaces_them() {
    let mut h = harness();
    text(&mut h, "一二");
    h.key_press_modifiers(Modifiers::NONE, Key::Enter);
    h.run_steps(1);
    text(&mut h, "三四");
    let doc = h.state().session().doc().clone();
    let at = |i: usize| pw_model::Position::new(doc.blocks()[i].id.clone(), 1);
    for sel in [(0, 1), (1, 0)] {
        let sel = pw_model::Selection { anchor: at(sel.0), focus: at(sel.1) };
        h.state_mut().canvas_mut().set_selection(&doc, sel);
        h.run_steps(2);
        let c = h.state().ime().unwrap().tsf().compose_for_test("はな").unwrap();
        h.run_steps(2);
        close(&mut h);
        drop(c);
        assert_eq!(plain(&h), "一はな四");
        h.key_press_modifiers(Modifiers::NONE, Key::Escape);
        h.run_steps(3);
        h.state_mut().canvas_mut().focus();
        h.run_steps(2);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        assert_eq!(plain(&h), "一二\n三四", "1 回の取り消しで戻る");
    }
}

/// Text composed while a picture is selected does not delete the picture; on commit it goes into the
/// paragraph below.
#[test]
fn text_converted_on_a_picture_goes_below() {
    let mut h = harness();
    text(&mut h, "前");
    let png = pw_image::Pixels { width: 40, height: 20, rgba: vec![9; 3200] }.to_png().unwrap();
    let file = std::env::temp_dir().join(format!("lenpitsu-ime-{}.png", std::process::id()));
    std::fs::write(&file, png).unwrap();
    h.state_mut().insert_picture_files(std::slice::from_ref(&file), pw_canvas::picture::Place::Caret);
    h.run_steps(3);
    let picture = h.state().canvas().caret_rect().unwrap();
    let _c = h.state().ime().unwrap().tsf().compose_for_test("はな").unwrap();
    h.run_steps(2);
    assert!(h.state().canvas().caret_rect().unwrap().top() >= picture.bottom(), "変換中の字は画像の下に出す");
    assert_eq!(plain(&h).matches("はな").count(), 0);
    h.state_mut().ribbon_mut().focus_search();
    h.run_steps(4);
    let doc = h.state().session().doc();
    let kinds: Vec<_> = doc.blocks().iter().map(|b| (b.picture().is_some(), b.text())).collect();
    assert_eq!(kinds, [(false, "前"), (true, ""), (false, "はな")]);
    std::fs::remove_file(file).unwrap();
}

/// In overwrite, characters are pushed along during conversion, and as many as were committed are replaced
/// after it.
#[test]
fn overwriting_replaces_when_committed() {
    let mut h = harness();
    text(&mut h, "空と青い海");
    let put = |h: &mut Harness<'static, App>, at: usize| {
        let doc = h.state().session().doc().clone();
        let p = pw_model::Position::new(doc.blocks()[0].id.clone(), at);
        h.state_mut().canvas_mut().set_selection(&doc, pw_model::Selection::caret(p));
        h.run_steps(2);
    };
    put(&mut h, 2);
    h.key_press_modifiers(Modifiers::NONE, Key::Insert);
    h.run_steps(2);
    let c = h.state().ime().unwrap().tsf().compose_for_test("赤い").unwrap();
    h.run_steps(2);
    assert_eq!(plain(&h), "空と青い海");
    assert_eq!(h.state().ime().unwrap().tsf().text(), "空と赤い青い海", "変換中は押し出して見せる");
    let end = |h: &mut Harness<'static, App>, c| {
        h.key_press_modifiers(Modifiers::ALT, Key::Q);
        h.run_steps(4);
        drop(c);
        h.key_press_modifiers(Modifiers::NONE, Key::Escape);
        h.state_mut().canvas_mut().focus();
        h.run_steps(3);
    };
    end(&mut h, c);
    assert_eq!(plain(&h), "空と赤い海");
    assert_eq!(h.state().ime().unwrap().tsf().text(), "空と赤い海", "IME の側も合わせる");
    // The caret is after the committed characters
    text(&mut h, "山");
    assert_eq!(plain(&h), "空と赤い山");
    // Reconversion (converting existing characters again) replaces only those characters, and deletes nothing
    // after them
    put(&mut h, 4);
    let tsf = h.state().ime().unwrap().tsf();
    tsf.set_selection(2..4).unwrap();
    let c = tsf.compose_for_test("赤い花").unwrap();
    h.run_steps(2);
    end(&mut h, c);
    assert_eq!(plain(&h), "空と赤い花山");
    // The characters after stay as they are even if it gets shorter, the caret is before the characters, or
    // they are selected in the text
    for (at, select, to, want) in [(4, false, "紅", "空と紅花山"), (2, false, "青い", "空と青い山"), (3, true, "緑の", "空緑のい山")] {
        put(&mut h, at);
        let doc = h.state().session().doc().clone();
        if select {
            let p = |o| pw_model::Position::new(doc.blocks()[0].id.clone(), o);
            h.state_mut().canvas_mut().set_selection(&doc, pw_model::Selection { anchor: p(1), focus: p(3) });
            h.run_steps(2);
        }
        let tsf = h.state().ime().unwrap().tsf();
        tsf.set_selection(if select { 1..3 } else { 2..4 }).unwrap();
        let c = tsf.compose_for_test(to).unwrap();
        h.run_steps(2);
        end(&mut h, c);
        assert_eq!(plain(&h), want);
        assert!(h.state().canvas().overwrite(), "上書きのまま");
    }
}

/// Text that arrives during a composition without going through the IME (tools that type canned text and so
/// on) is not lost. It goes in in the order it arrived.
#[test]
fn text_that_bypasses_the_ime_is_kept_while_composing() {
    for (event, want) in [(Event::Text("目".into()), "二つの目"), (Event::Paste("目".into()), "二つの目")] {
        let mut h = harness();
        text(&mut h, "二");
        h.run_steps(1);
        let _c = h.state().ime().unwrap().tsf().compose_for_test("つの").unwrap();
        h.run_steps(2);
        assert!(h.state().ime().unwrap().is_composing());
        h.event(event);
        h.run_steps(2);
        assert_eq!(plain(&h), want);
        assert!(!h.state().ime().unwrap().is_composing());
        // Composing can go on afterwards
        let _c = h.state().ime().unwrap().tsf().compose_for_test("が").unwrap();
        h.run_steps(2);
        text(&mut h, "痛");
        h.run_steps(1);
        assert_eq!(plain(&h), format!("{want}が痛"));
    }
}
