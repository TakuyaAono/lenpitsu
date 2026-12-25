//! Input method (outside Windows). The test sends the same notices in place of the IME notices that come from
//! winit.
#![cfg(not(windows))]

mod common;

use egui::{Event, ImeEvent, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_model::Document;

fn harness() -> Harness<'static, App> {
    let mut h = common::show(App::new(Document::new(), None), (1000.0, 700.0), 0.25, 2);
    h.state_mut().canvas_mut().focus();
    h.run_steps(2);
    h
}

fn text(h: &mut Harness<'static, App>, s: &str) {
    h.event(Event::Text(s.into()));
    h.run_steps(1);
}

fn preedit(h: &mut Harness<'static, App>, s: &str, active: Option<std::ops::Range<usize>>) {
    h.event(Event::Ime(ImeEvent::Preedit { text: s.into(), active_range_chars: active }));
    h.run_steps(1);
}

fn commit(h: &mut Harness<'static, App>, s: &str) {
    preedit(h, "", None);
    h.event(Event::Ime(ImeEvent::Commit(s.into())));
    h.run_steps(1);
}

fn plain(h: &Harness<'static, App>) -> String {
    h.state().session().doc().plain_text()
}

fn composing(h: &mut Harness<'static, App>) -> bool {
    h.state_mut().canvas_mut().composition().block.is_some()
}

/// Characters being composed are only shown, and go into the document when committed. One undo reverts them.
#[test]
fn text_goes_in_when_committed() {
    let mut h = harness();
    text(&mut h, "空と海");
    h.key_press_modifiers(Modifiers::NONE, Key::ArrowLeft);
    h.run_steps(1);
    preedit(&mut h, "はなび", Some(1..2));
    assert_eq!(plain(&h), "空と海");
    let c = h.state_mut().canvas_mut().composition().clone();
    assert_eq!((c.text.as_str(), c.range, c.caret), ("空とはなび海", 2..5, 4));
    assert_eq!(c.clauses, [(2..3, false), (3..4, true), (4..5, false)]);
    commit(&mut h, "花火");
    assert_eq!(plain(&h), "空と花火海");
    assert!(!composing(&mut h));
    text(&mut h, "の");
    assert_eq!(plain(&h), "空と花火の海");
}

/// Nothing is entered when it is canceled. Keys during composition (arrows and so on) do not move the text.
#[test]
fn cancelled_text_leaves_nothing() {
    let mut h = harness();
    text(&mut h, "空");
    preedit(&mut h, "はな", None);
    h.key_press_modifiers(Modifiers::NONE, Key::ArrowLeft);
    h.run_steps(1);
    preedit(&mut h, "", None);
    assert_eq!(plain(&h), "空");
    text(&mut h, "と");
    assert_eq!(plain(&h), "空と");
}

/// The selected characters are replaced with the composed ones.
#[test]
fn a_selection_is_replaced() {
    let mut h = harness();
    text(&mut h, "空と海");
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowLeft);
    h.run_steps(1);
    preedit(&mut h, "やま", None);
    assert_eq!(h.state_mut().canvas_mut().composition().text, "空とやま");
    commit(&mut h, "山");
    assert_eq!(plain(&h), "空と山");
}

/// Moving elsewhere during composition commits the characters shown.
#[test]
fn moving_away_commits() {
    let mut h = harness();
    text(&mut h, "空と海");
    h.key_press_modifiers(Modifiers::NONE, Key::ArrowLeft);
    h.run_steps(1);
    preedit(&mut h, "はな", None);
    h.state_mut().ribbon_mut().focus_search();
    h.run_steps(4);
    assert_eq!(plain(&h), "空とはな海");
    assert!(!composing(&mut h));
    // Composition for the search field does not go into the text
    preedit(&mut h, "ふと", None);
    commit(&mut h, "太");
    assert_eq!(plain(&h), "空とはな海");
    h.state_mut().canvas_mut().focus();
    h.run_steps(2);
    text(&mut h, "び");
    assert_eq!(plain(&h), "空とはなび海");
}

/// Pressing a ribbon tab during composition commits the characters, and typing can go on.
#[test]
fn ribbon_tab_commits_and_keeps_typing() {
    let mut h = harness();
    text(&mut h, "空");
    preedit(&mut h, "はな", None);
    let pos = h.get_by_role_and_label(egui::accesskit::Role::Tab, "挿入").rect().center();
    for pressed in [true, false] {
        h.event(Event::PointerMoved(pos));
        h.event(Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
    assert_eq!(plain(&h), "空はな");
    preedit(&mut h, "び", None);
    commit(&mut h, "火");
    assert_eq!(plain(&h), "空はな火");
}

/// The IME is accepted only while in the text. The candidate window appears below the characters being
/// composed.
#[test]
fn the_ime_is_told_where_to_show_candidates() {
    let mut h = harness();
    let place = |h: &Harness<'static, App>| h.output().platform_output.ime.map(|i| i.cursor_rect);
    let before = place(&h).expect("本文では受ける");
    preedit(&mut h, "はなび", None);
    h.run_steps(1);
    let first = place(&h).unwrap();
    assert!((first.left() - before.left()).abs() < 3.0, "変換の始まりに出す: {before:?} {first:?}");
    let caret = h.state_mut().canvas_mut().caret_rect().unwrap();
    assert!(first.top() >= caret.bottom() - 3.0, "字を隠さない: {first:?} {caret:?}");
    commit(&mut h, "花火");
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::ABOUT, &ctx);
    h.run_steps(3);
    assert_eq!(place(&h), None, "入力欄のない窓では受けない");
}
