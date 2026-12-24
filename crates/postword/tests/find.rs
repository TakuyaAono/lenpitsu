//! The "Find" and "Replace" lists on the right. Tests of the search rules themselves are in `find.rs` of
//! pw-canvas.
#![cfg(windows)]

mod common;

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_core::command::ids;
use pw_core::{DeleteGuard, Edit, EditKind};
use pw_i18n::{t, tr};
use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Cell, Document, IdGen, Mark, MarkKind, Mode, Position, Selection};

fn doc(blocks: &[(BlockKind, &str)]) -> Document {
    let make = |(i, (k, t)): (usize, &(BlockKind, &str))| Block::new(BlockId::new(format!("b{i}")).unwrap(), BlockAttrs::new(*k), t);
    Document::from_blocks(blocks.iter().enumerate().map(make).collect(), IdGen::new()).unwrap()
}

/// 「図書館」 is in 5 places (the start, 2 under a heading, a table cell, and under the next heading).
fn sample() -> Document {
    let cell = |row, col| BlockKind::Cell(Cell { table: 1, row, col, header: false, rows: 1, cols: 1 });
    doc(&[
        (BlockKind::Paragraph, "図書館のたより。"),
        (BlockKind::Heading(1), "夏の貸し出し"),
        (BlockKind::Paragraph, "夏のあいだも図書館は開いています。図書館の入り口へどうぞ。"),
        (cell(0, 0), "図書館の窓口"),
        (cell(0, 1), "九時から"),
        (BlockKind::Heading(1), "おすすめの本"),
        (BlockKind::Paragraph, "市の図書館から借りた図鑑は、棚にあります。"),
    ])
}

fn harness<'a>(doc: Document) -> Harness<'a, App> {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let mut app = App::new(Document::new(), None);
    app.set_autosave_root(None);
    app.replace_document(doc, None);
    common::show(app, (1280.0, 800.0), 0.25, 4)
}

fn run(h: &mut Harness<'_, App>, c: pw_core::CommandId) {
    let ctx = h.ctx.clone();
    h.state_mut().run(c, &ctx);
    h.run_steps(4);
}

fn key(h: &mut Harness<'_, App>, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.run_steps(3);
}

/// Types, and waits until the search ends (the wait is measured with a real clock).
fn write(h: &mut Harness<'_, App>, s: &str) {
    h.event(egui::Event::Text(s.into()));
    settle(h);
}

fn settle(h: &mut Harness<'_, App>) {
    h.run_steps(1);
    std::thread::sleep(std::time::Duration::from_millis(180));
    h.run_steps(4);
}

fn click(h: &mut Harness<'_, App>, name: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, name).click();
    h.run_steps(4);
}

/// The "Replace" button at the bottom (it has the same name as the folding heading, so it is the later one).
fn press_replace(h: &mut Harness<'_, App>) {
    let name = tr("find-replace");
    let all: Vec<_> = h.get_all_by_role_and_label(egui::accesskit::Role::Button, &name).collect();
    all.iter().max_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap().click();
    drop(all);
    h.run_steps(4);
}

fn shows(h: &Harness<'_, App>, text: &str) -> bool {
    h.query_all_by_label(text).next().is_some()
}

fn count(h: &Harness<'_, App>, at: usize, count: usize) {
    let text = t!("find-count", at = at, count = count);
    assert!(shows(h, &text), "「{text}」が出ていない");
}

fn texts(h: &Harness<'_, App>) -> Vec<String> {
    h.state().session().doc().blocks().iter().map(|b| b.text().to_string()).collect()
}

fn selection(h: &Harness<'_, App>) -> (usize, usize, usize) {
    let s = h.state().canvas().selection();
    (h.state().session().doc().index_of(&s.focus.block).unwrap(), s.anchor.offset, s.focus.offset)
}

fn select(h: &mut Harness<'_, App>, block: usize, r: std::ops::Range<usize>) {
    let app = h.state_mut();
    let d = app.session().doc().clone();
    let at = |o| Position::new(d.blocks()[block].id.clone(), o);
    app.canvas_mut().set_selection(&d, Selection { anchor: at(r.start), focus: at(r.end) });
    h.run_steps(2);
}

/// Puts in one proposal waiting for approval.
fn propose(h: &mut Harness<'_, App>, block: usize, kind: EditKind, text: &str) {
    let (session, ai) = h.state_mut().session_and_ai();
    let (id, rev) = (session.doc().blocks()[block].id.clone(), session.doc().rev());
    let edit = vec![Edit::block(id, kind, text)];
    ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, edit, "", "", 0).unwrap();
    h.run_steps(2);
}

/// Rectangle of the frame around the current place in "See as pages" (where it is on screen).
fn page_mark(h: &Harness<'_, App>) -> Option<egui::Rect> {
    h.output().shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.stroke.color == pw_ui::theme::AI_BLUE && r.fill == egui::Color32::TRANSPARENT && r.corner_radius == egui::CornerRadius::ZERO => {
            s.clip_rect.contains_rect(r.rect).then_some(r.rect)
        }
        _ => None,
    })
}

/// In "See as pages", characters low on a page are also brought into view.
#[test]
fn a_hit_low_on_the_page_is_brought_into_view() {
    for mode in [Mode::Yokogaki, Mode::Genko] {
        let texts: Vec<String> = (0..150).map(|i| format!("{i}番目。雨の音が遠くなる。窓ぎわの席で、読みかけの本を開いた。")).collect();
        let blocks: Vec<_> = texts.iter().map(|t| (BlockKind::Paragraph, t.as_str())).collect();
        let mut d = doc(&blocks);
        d.mode = mode;
        let mut h = harness(d);
        h.set_size(egui::vec2(700.0, 500.0));
        run(&mut h, ids::VIEW_PAGE);
        for n in ["31番目", "44番目", "58番目", "77番目", "93番目", "149番目"] {
            // Each press selects the characters in the box again
            key(&mut h, Modifiers::COMMAND, Key::F);
            write(&mut h, n);
            for _ in 0..400 {
                h.run_steps(2);
                if h.state().pages_ready() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            h.run_steps(5);
            assert!(page_mark(&h).is_some(), "{mode:?} {n}: {:?}", h.state().page_position());
        }
    }
}

#[test]
fn typing_shows_the_nearest_and_enter_goes_on() {
    let mut h = harness(sample());
    select(&mut h, 2, 0..0);
    key(&mut h, Modifiers::COMMAND, Key::F);
    write(&mut h, "図書館");
    // Only shows the nearest place after the caret. The caret does not move
    count(&h, 2, 5);
    assert_eq!(selection(&h), (2, 0, 0));
    key(&mut h, Modifiers::NONE, Key::Enter);
    count(&h, 3, 5);
    assert_eq!(selection(&h), (2, 17, 17));
    key(&mut h, Modifiers::SHIFT, Key::Enter);
    key(&mut h, Modifiers::SHIFT, Key::Enter);
    count(&h, 1, 5);
    // Wraps at the end, and says so for just 3 seconds
    key(&mut h, Modifiers::SHIFT, Key::F3);
    assert!(shows(&h, &tr("find-moved-to-end")));
    assert_eq!(selection(&h).0, 6);
    key(&mut h, Modifiers::NONE, Key::F3);
    assert!(shows(&h, &tr("find-back-to-start")));
    std::thread::sleep(std::time::Duration::from_millis(3100));
    h.run_steps(3);
    count(&h, 1, 5);
    // When closed, the current place is selected
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(!shows(&h, &tr("find-word")));
    assert_eq!(selection(&h), (0, 0, 3));
    assert!(h.state().canvas().is_focused());
}

#[test]
fn closing_without_moving_puts_everything_back() {
    // A long document, where the places to show are outside the view
    let mut blocks = vec![(BlockKind::Paragraph, "雨の音が遠くなる。"); 80];
    blocks.push((BlockKind::Paragraph, "図書館"));
    let mut h = harness(doc(&blocks));
    select(&mut h, 3, 2..2);
    let top = |h: &Harness<'_, App>| h.state().canvas().top_in_view(h.state().session().doc());
    let before = top(&h);
    key(&mut h, Modifiers::COMMAND, Key::F);
    write(&mut h, "図書館");
    assert_ne!(top(&h), before, "見つけた所を見せる");
    key(&mut h, Modifiers::NONE, Key::Escape);
    h.run_steps(3);
    assert_eq!((selection(&h), top(&h)), ((3, 2, 2), before));
}

#[test]
fn selected_text_becomes_the_word_and_is_remembered() {
    let mut h = harness(sample());
    select(&mut h, 2, 6..9);
    key(&mut h, Modifiers::COMMAND, Key::F);
    count(&h, 2, 5);
    key(&mut h, Modifiers::NONE, Key::Escape);
    // With no selection the previous words stay, all selected, so typing replaces them
    select(&mut h, 0, 0..0);
    key(&mut h, Modifiers::COMMAND, Key::F);
    count(&h, 1, 5);
    write(&mut h, "図鑑");
    count(&h, 1, 1);
}

#[test]
fn a_word_being_converted_is_not_searched() {
    let mut h = harness(sample());
    key(&mut h, Modifiers::COMMAND, Key::F);
    write(&mut h, "図");
    count(&h, 1, 6);
    let ime = |h: &mut Harness<'_, App>, e| {
        h.event(egui::Event::Ime(e));
        settle(h);
    };
    ime(&mut h, egui::ImeEvent::Preedit { text: "しょかん".into(), active_range_chars: None });
    count(&h, 1, 6);
    // Enter and Esc during conversion belong to the conversion
    let before = selection(&h);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(selection(&h), before);
    ime(&mut h, egui::ImeEvent::Commit("書館".into()));
    count(&h, 1, 5);
    ime(&mut h, egui::ImeEvent::Preedit { text: "の".into(), active_range_chars: None });
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(shows(&h, &tr("find-word")), "一覧は閉じない");
}

#[test]
fn the_list_is_grouped_by_heading() {
    let mut h = harness(sample());
    propose(&mut h, 6, EditKind::Replace, "市の図書館で借りた図鑑です。");
    run(&mut h, ids::FIND);
    write(&mut h, "図書館");
    assert!(shows(&h, "図書館のたより。"));
    assert!(shows(&h, &format!("図書館の窓口 {}", tr("find-table"))));
    let last = format!("市の図書館から借りた図鑑は、棚にあります。 {}", tr("find-suggestion"));
    click(&mut h, &last);
    count(&h, 5, 5);
    assert_eq!(selection(&h), (6, 2, 2));
}

#[test]
fn options_and_the_way_out_of_nothing() {
    let mut h = harness(doc(&[(BlockKind::Paragraph, "AI と ai と ＡＩ")]));
    run(&mut h, ids::FIND);
    write(&mut h, "Ai");
    count(&h, 1, 3);
    click(&mut h, &tr("find-options"));
    h.get_by_label(&tr("find-case")).click();
    h.run_steps(4);
    assert!(shows(&h, &tr("find-none")));
    assert!(shows(&h, &t!("find-turn-off", option = tr("find-case"), count = 3)));
    h.get_by_label(&tr("find-case")).click();
    h.get_by_label(&tr("find-width")).click();
    h.run_steps(4);
    count(&h, 1, 2);
}

#[test]
fn replacing_one_by_one_goes_past_what_was_put() {
    let mut h = harness(doc(&[(BlockKind::Paragraph, "図書と図書"), (BlockKind::Paragraph, "図書")]));
    run(&mut h, ids::REPLACE);
    write(&mut h, "図書");
    h.get_by_label(&tr("find-with")).focus();
    h.run_steps(2);
    write(&mut h, "図書館");
    press_replace(&mut h);
    assert_eq!(texts(&h), ["図書館と図書", "図書"]);
    count(&h, 2, 3);
    // The same with Enter in the box
    h.get_by_label(&tr("find-with")).focus();
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::Enter);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(texts(&h), ["図書館と図書館", "図書館"]);
    assert!(shows(&h, &tr("find-back-to-start")));
    // Replacing once more works after wrapping, too. Undo goes back one place at a time
    press_replace(&mut h);
    assert_eq!(texts(&h), ["図書館館と図書館", "図書館"]);
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(texts(&h), ["図書館と図書館", "図書館"]);
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(texts(&h), ["図書館と図書館", "図書"]);
    h.event(egui::Event::Key { key: Key::Y, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND });
    h.run_steps(3);
    assert_eq!(texts(&h), ["図書館と図書館", "図書館"]);
    // The text can be undone even while on a button of the list
    h.get_by_role_and_label(egui::accesskit::Role::Button, &tr("find-next")).focus();
    h.run_steps(2);
    key(&mut h, Modifiers::COMMAND, Key::Z);
    // Ctrl+Z while in the box belongs to the box
    h.get_by_label(&tr("find-with")).focus();
    h.run_steps(2);
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(texts(&h), ["図書館と図書館", "図書"]);
}

#[test]
fn replacing_all_leaves_waiting_paragraphs_and_undoes_at_once() {
    let mut d = sample();
    let id = d.blocks()[2].id.clone();
    for (r, t) in [(6..8, "としょ"), (8..9, "かん")] {
        let op = d.set_mark_op(&id, r, MarkKind::Ruby { text: t.into(), alt: false }, true).unwrap();
        d.apply_op(&op).unwrap();
    }
    let mut h = harness(d);
    propose(&mut h, 6, EditKind::Delete, "");
    propose(&mut h, 0, EditKind::InsertAfter, "足す段落");
    let before = texts(&h);
    run(&mut h, ids::REPLACE);
    write(&mut h, "図書館");
    h.get_by_label(&tr("find-with")).focus();
    h.run_steps(2);
    write(&mut h, "図書室");
    click(&mut h, &tr("find-replace-all"));
    // Only the paragraph with a deletion proposed is left. A proposal that only adds after it does not matter
    assert_eq!(h.state().message(), Some(t!("find-replaced-left-ruby", count = 4, left = 1, ruby = 1).as_str()));
    let now = texts(&h);
    assert_eq!((now[0].as_str(), now[3].as_str()), ("図書室のたより。", "図書室の窓口"));
    assert_eq!(now[6], before[6]);
    count(&h, 1, 1);
    assert_eq!(h.state().ai().queue.pending_count(), 2, "提案は残る");
    assert!(shows(&h, &tr("find-suggestion-warn")));
    // If only skipped places remain, "all" cannot be pressed
    click(&mut h, &tr("find-replace-all"));
    assert_eq!(texts(&h), now);
    // Ctrl+Z right after puts everything back
    h.state_mut().canvas_mut().focus();
    h.run_steps(2);
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(texts(&h), before);
    let marks: Vec<Mark> = h.state().session().doc().blocks()[2].marks().iter().cloned().collect();
    assert_eq!(marks.len(), 2, "ふりがなも戻る");
    count(&h, 5, 5);
    // One place at a time, it can be replaced even with a proposal
    press_replace(&mut h);
    assert!(texts(&h)[6].starts_with("市の図書室"));
    assert_eq!(h.state().ai().queue.pending_count(), 1);
}

#[test]
fn focus_returns_to_the_text_after_replacing_all() {
    let mut h = harness(sample());
    run(&mut h, ids::REPLACE);
    write(&mut h, "図書館");
    // With an empty box, the name becomes "Delete all". The focus does not stay on the button even when
    // pressed with a key
    h.get_by_role_and_label(egui::accesskit::Role::Button, &tr("find-delete-all")).focus();
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(texts(&h)[3], "の窓口");
    assert!(h.state().canvas().is_focused());
    key(&mut h, Modifiers::COMMAND, Key::Z);
    let all = sample().blocks().iter().map(|b| b.text().to_string()).collect::<Vec<_>>();
    assert_eq!(texts(&h), all);
    // Moves to the text even if the words are found again in what was put in and the button could still be
    // pressed
    h.get_by_label(&tr("find-with")).focus();
    h.run_steps(2);
    write(&mut h, "図書館員");
    h.get_by_role_and_label(egui::accesskit::Role::Button, &tr("find-replace-all")).focus();
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(texts(&h)[3], "図書館員の窓口");
    assert!(h.state().canvas().is_focused());
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(texts(&h), all);
    // "Close" is the same. The key pressed does not go into the text
    h.get_by_role_and_label(egui::accesskit::Role::Button, &tr("dialog-close")).focus();
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(!shows(&h, &tr("find-word")) && h.state().canvas().is_focused());
    assert_eq!(texts(&h), all);
}

#[test]
fn shortcuts_switch_the_panel_from_its_own_fields() {
    let mut h = harness(sample());
    key(&mut h, Modifiers::COMMAND, Key::F);
    assert!(h.query_by_label(&tr("find-with")).is_none());
    assert!(h.state().cmd_state(ids::FIND).checked && !h.state().cmd_state(ids::REPLACE).checked);
    key(&mut h, Modifiers::COMMAND, Key::H);
    assert!(h.query_by_label(&tr("find-with")).is_some());
    assert!(h.state().cmd_state(ids::REPLACE).checked && !h.state().cmd_state(ids::FIND).checked);
    key(&mut h, Modifiers::COMMAND, Key::F);
    assert!(h.query_by_label(&tr("find-with")).is_none());
    // There is only one place on the right
    run(&mut h, ids::USED_FONTS);
    assert!(!shows(&h, &tr("find-word")) && shows(&h, &tr("font-panel-title")));
    run(&mut h, ids::FIND);
    assert!(shows(&h, &tr("find-word")) && !shows(&h, &tr("font-panel-title")));
    run(&mut h, ids::VIEW_PROPOSALS);
    assert!(!shows(&h, &tr("find-word")));
}

/// In a low window, it changes to a form where the whole list scrolls. After the change, typing still goes to
/// the box.
#[test]
fn a_low_window_keeps_typing_in_the_field() {
    let mut h = harness(sample());
    h.set_size(egui::vec2(640.0, 400.0));
    h.run_steps(3);
    run(&mut h, ids::REPLACE);
    write(&mut h, "図書館");
    assert_eq!(texts(&h)[0], sample().blocks()[0].text());
    count(&h, 1, 5);
    // The box being typed in stays where it can be seen
    let title = h.get_by_label(&tr("find-title")).rect().bottom();
    assert!(h.get_by_label(&tr("find-word")).rect().top() >= title);
}

#[test]
fn pages_are_searched_in_place_and_replacing_goes_back_to_writing() {
    for mode in [Mode::Yokogaki, Mode::Genko] {
        let line = "雨の音が遠くなる。窓ぎわの席で、読みかけの本を開いた。灯りがともるころ、また歩きだす。";
        let mut blocks = vec![(BlockKind::Paragraph, line); 80];
        blocks.push((BlockKind::Paragraph, "図書館"));
        let mut d = doc(&blocks);
        d.mode = mode;
        let mut h = harness(d);
        run(&mut h, ids::VIEW_PAGE);
        let ready = |h: &mut Harness<'_, App>| {
            for _ in 0..400 {
                h.run_steps(1);
                if h.state().pages_ready() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            panic!("ページができない");
        };
        ready(&mut h);
        assert_eq!(h.state().page_position().unwrap().0, 0);
        key(&mut h, Modifiers::COMMAND, Key::F);
        write(&mut h, "図書館");
        ready(&mut h);
        let (at, n) = h.state().page_position().unwrap();
        assert!(n > 1 && at == n - 1, "{mode:?}: {at}/{n}");
        assert!(h.state().page_view_open());
        key(&mut h, Modifiers::COMMAND, Key::H);
        assert!(!h.state().page_view_open(), "書く画面に移る");
        assert_eq!(selection(&h), (80, 0, 0));
        // The focus is still in the box
        write(&mut h, "図書");
        count(&h, 1, 1);
        assert_eq!(texts(&h)[80], "図書館");
    }
}
