//! Footnotes: adding, editing, removing, renumbering, AI proposals and manuscript paper.

mod common;

use egui::{Key, Modifiers, Pos2, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_core::command::ids;
use pw_core::{DeleteGuard, Edit, EditKind};
use pw_i18n::{t, tr};
use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mode, Position, Selection};

fn harness<'a>(blocks: &[(BlockKind, &str)], mode: Mode) -> Harness<'a, App> {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let blocks = blocks
        .iter()
        .map(|(k, s)| {
            let (t, marks) = pw_model::read_source(s);
            m.new_block(BlockAttrs::new(*k), &t).with_marks(marks)
        })
        .collect();
    let mut doc = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
    doc.mode = mode;
    let mut app = App::new(doc, None);
    app.set_autosave_root(None);
    common::show(app, (1280.0, 800.0), 1.0 / 60.0, 4)
}

fn plain<'a>(s: &str) -> Harness<'a, App> {
    harness(&[(BlockKind::Paragraph, s)], Mode::Yokogaki)
}

fn select(h: &mut Harness<'_, App>, block: usize, a: usize, z: usize) {
    let doc = h.state().session().doc().clone();
    let p = |o| Position::new(doc.blocks()[block].id.clone(), o);
    h.state_mut().canvas_mut().set_selection(&doc, Selection { anchor: p(a), focus: p(z) });
    h.state_mut().canvas_mut().focus();
    h.run_steps(2);
}

fn open(h: &mut Harness<'_, App>) {
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::INSERT_FOOTNOTE, &ctx);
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

fn undo(h: &mut Harness<'_, App>) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(3);
}

fn source(h: &Harness<'_, App>, i: usize) -> String {
    h.state().session().doc().blocks()[i].source()
}

fn caret(h: &Harness<'_, App>) -> usize {
    let s = h.state().canvas().selection();
    assert!(s.is_caret(), "{s:?}");
    s.focus.offset
}

fn click(h: &mut Harness<'_, App>, p: Pos2) {
    h.hover_at(p);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(4);
}

fn rect(h: &Harness<'_, App>, block: usize, at: usize) -> Rect {
    let doc = h.state().session().doc();
    h.state().canvas().range_rect(doc, &doc.blocks()[block].id, at..at + 1).unwrap()
}

/// The center of the number (character rectangles have the height of the line, so toward its top).
fn number(h: &Harness<'_, App>, block: usize, at: usize) -> Pos2 {
    let r = rect(h, block, at);
    egui::pos2(r.center().x, r.top() + r.height() * 0.4)
}

/// Changes a paragraph from outside, like an AI change.
fn change(h: &mut Harness<'_, App>, f: impl Fn(&Document) -> pw_model::Op) {
    let (s, _) = h.state_mut().session_and_ai();
    let op = f(s.doc());
    s.commit(pw_model::Transaction { ops: vec![op], ..pw_model::Transaction::user() }, pw_model::Coalesce::Never, 0).unwrap();
    h.run_steps(3);
}

/// Unfinished text does not disappear even if the paragraph changes while writing.
#[test]
fn a_draft_survives_changes_to_its_paragraph() {
    let id = |d: &Document, i: usize| d.blocks()[i].id.clone();
    let start = || {
        let mut h = harness(&[(BlockKind::Paragraph, "吾輩は猫である。"), (BlockKind::Paragraph, "名前は無い。")], Mode::Yokogaki);
        select(&mut h, 0, 4, 4);
        open(&mut h);
        typed(&mut h, "書きかけ");
        h
    };
    let place = tr("footnote-place-changed");
    // Characters are inserted before it: the place only shifts
    let mut h = start();
    change(&mut h, |d| d.insert_text_op(&id(d, 0), 0, "実は", &[]));
    assert!(h.state().footnote_open() && h.query_by_label(&place).is_none());
    key(&mut h, Key::Enter);
    assert_eq!(source(&h, 0), "実は吾輩は猫<footnote>書きかけ</footnote>である。");
    // The part around the place was deleted: gives a notice
    let mut h = start();
    change(&mut h, |d| d.delete_text_op(&id(d, 0), 2..6).unwrap());
    assert!(h.state().footnote_open() && h.query_by_label(&place).is_some());
    key(&mut h, Key::Enter);
    assert_eq!(source(&h, 0), "吾輩<footnote>書きかけ</footnote>る。");
    // The whole paragraph is gone
    let mut h = start();
    change(&mut h, |d| pw_model::Op::DeleteBlock { after: None, block: d.blocks()[0].clone() });
    assert!(h.state().footnote_open());
    key(&mut h, Key::Enter);
    assert!(source(&h, 0).contains("<footnote>書きかけ</footnote>"));
    // Closes if nothing has been written
    let mut h = plain("吾輩は猫である。");
    select(&mut h, 0, 4, 4);
    open(&mut h);
    change(&mut h, |d| d.insert_text_op(&id(d, 0), 0, "実は", &[]));
    assert!(!h.state().footnote_open());

    // A footnote being edited: the same one is edited even if it shifts. If it is gone, it is added as a new
    // one
    for (cut, want) in [(0..2, "は猫<footnote>注。</footnote>である。"), (3..5, "吾輩は<footnote>注。</footnote>である。")] {
        let mut h = plain("吾輩は猫<footnote>注</footnote>である。");
        select(&mut h, 0, 5, 5);
        open(&mut h);
        typed(&mut h, "。");
        change(&mut h, |d| d.delete_text_op(&id(d, 0), cut.clone()).unwrap());
        key(&mut h, Key::Enter);
        assert_eq!(source(&h, 0), want);
    }
}

#[test]
fn a_note_is_added_edited_and_removed() {
    let mut h = plain("吾輩は猫である。");
    // The selected characters are not deleted, and the footnote goes after them
    select(&mut h, 0, 3, 4);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::F);
    h.run_steps(4);
    assert!(h.state().footnote_open());
    assert!(h.query_all_by_label(&tr("footnote-title")).next().is_some());
    // It cannot be confirmed while empty
    key(&mut h, Key::Enter);
    typed(&mut h, "  ");
    key(&mut h, Key::Enter);
    assert!(h.state().footnote_open());
    h.event(egui::Event::Paste("名前は\r\nまだ無い".into()));
    h.run_steps(2);
    key(&mut h, Key::Enter);
    assert!(!h.state().footnote_open());
    assert_eq!(source(&h, 0), "吾輩は猫<footnote>名前は まだ無い</footnote>である。");
    assert_eq!(caret(&h), 5);
    // Characters typed next do not become part of the footnote
    typed(&mut h, "ね");
    assert_eq!(source(&h, 0), "吾輩は猫<footnote>名前は まだ無い</footnote>ねである。");
    undo(&mut h);

    // Right after a number, the edit window opens
    select(&mut h, 0, 5, 5);
    open(&mut h);
    assert!(h.query_all_by_label(&t!("footnote-edit-title", n = 1)).next().is_some());
    typed(&mut h, "。");
    key(&mut h, Key::Enter);
    assert_eq!(source(&h, 0), "吾輩は猫<footnote>名前は まだ無い。</footnote>である。");
    undo(&mut h);
    assert_eq!(source(&h, 0), "吾輩は猫<footnote>名前は まだ無い</footnote>である。");

    // Clicking the number once also opens it for editing
    let p = number(&h, 0, 4);
    click(&mut h, p);
    assert!(h.state().footnote_open());
    h.get_by_label(&tr("footnote-remove")).click();
    h.run_steps(4);
    assert_eq!((source(&h, 0).as_str(), caret(&h)), ("吾輩は猫である。", 4));
    assert!(h.query_by_label(&tr("footnote-removed")).is_some());
    undo(&mut h);
    assert_eq!(source(&h, 0), "吾輩は猫<footnote>名前は まだ無い</footnote>である。");
}

#[test]
fn closing_and_places() {
    let mut h = plain("この<ruby>図書館<rt>としょかん</rt></ruby>は");
    // In the middle of furigana, it goes after it
    select(&mut h, 0, 3, 3);
    open(&mut h);
    typed(&mut h, "注");
    // If there is unfinished text, pressing outside does not close it
    click(&mut h, egui::pos2(1200.0, 700.0));
    assert!(h.state().footnote_open());
    key(&mut h, Key::Escape);
    assert!(!h.state().footnote_open());
    assert_eq!(caret(&h), 3);
    open(&mut h);
    click(&mut h, egui::pos2(1200.0, 700.0));
    assert!(!h.state().footnote_open());
    select(&mut h, 0, 3, 3);
    open(&mut h);
    typed(&mut h, "注");
    key(&mut h, Key::Enter);
    assert_eq!(source(&h, 0), "この<ruby>図書館<rt>としょかん</rt></ruby><footnote>注</footnote>は");
    // Footnotes cannot be added to display math
    let mut h = plain("$$x^2$$");
    select(&mut h, 0, 0, 1);
    let st = h.state().cmd_state(ids::INSERT_FOOTNOTE);
    assert_eq!((st.enabled, st.why), (false, Some("footnote-need-text")));
}

/// Counted in headings and lists too, and renumbered when one is added in between. Removing with Backspace
/// gives a notice; removing with a selection does not.
#[test]
fn numbers_follow_the_text() {
    let li = BlockKind::ListItem { ordered: false, depth: 0 };
    let mut h = harness(
        &[(BlockKind::Heading(1), "題<footnote>甲</footnote>"), (li, "点"), (BlockKind::Paragraph, "字<footnote>同じ</footnote><footnote>同じ</footnote>")],
        Mode::Yokogaki,
    );
    select(&mut h, 1, 1, 1);
    open(&mut h);
    typed(&mut h, "乙");
    key(&mut h, Key::Enter);
    let number_of = |h: &mut Harness<'_, App>, block: usize, at: usize, n: usize| {
        let p = number(h, block, at);
        click(h, p);
        assert!(h.query_all_by_label(&t!("footnote-edit-title", n = n)).next().is_some(), "{block} {at} {n}");
        key(h, Key::Escape);
    };
    number_of(&mut h, 0, 1, 1);
    number_of(&mut h, 1, 1, 2);
    number_of(&mut h, 2, 1, 3);
    number_of(&mut h, 2, 2, 4);
    // Even with the same text side by side, one of them can be edited alone
    select(&mut h, 2, 2, 2);
    open(&mut h);
    typed(&mut h, "!");
    key(&mut h, Key::Enter);
    assert_eq!(source(&h, 2), "字<footnote>同じ!</footnote><footnote>同じ</footnote>");
    // Removing one closes up the numbers after it
    select(&mut h, 1, 2, 2);
    key(&mut h, Key::Backspace);
    assert_eq!(source(&h, 1), "点");
    assert!(h.query_by_label(&tr("footnote-removed")).is_some());
    number_of(&mut h, 2, 1, 2);
    // Only characters of the main text are counted
    assert!(h.query_by_label(&t!("status-chars", count = 3)).is_some());

    let mut h = plain("字<footnote>注</footnote>");
    select(&mut h, 0, 0, 2);
    key(&mut h, Key::Delete);
    assert_eq!(source(&h, 0), "");
    assert!(h.query_by_label(&tr("footnote-removed")).is_none());
}

/// The AI adds one, edits only its text, and removes it. The text is shown in a readable form in the proposal
/// box.
#[test]
fn the_ai_can_propose_notes() {
    let mut h = plain("一つ<footnote>古い</footnote>、二つ。");
    let id = h.state().session().doc().blocks()[0].id.clone();
    let propose = |h: &mut Harness<'_, App>, text: &str| {
        let (session, ai) = h.state_mut().session_and_ai();
        let rev = session.doc().rev();
        ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, vec![Edit::block(id.clone(), EditKind::Replace, text)], "", "", 0).map(|_| ())
    };
    for bad in ["一つ<footnote></footnote>", "一つ<footnote>甲<footnote>乙</footnote></footnote>"] {
        assert!(propose(&mut h, bad).is_err(), "{bad}");
    }
    for (text, words) in [
        ("一つ<footnote>新しい</footnote>、二つ。", "新しい"),
        ("一つ<footnote>新しい</footnote>、二つ<footnote>足した注</footnote>。", "（脚注: 足した注）"),
        ("一つ、二つ<footnote>足した注</footnote>。", ""),
    ] {
        propose(&mut h, text).unwrap();
        h.run_steps(5);
        let s = h.state().canvas().suggestions()[0].clone();
        let after: String = s.after.iter().map(|a| a.0.as_str()).collect();
        assert!(after.contains(words) && !after.contains("<footnote>"), "{after}");
        h.get_by_label("承認").click();
        h.run_steps(5);
        assert_eq!(source(&h, 0), text);
    }
}

/// Manuscript paper: numbers use no cell, and the notes line up after the text with one empty line between.
/// Clicking either opens the edit window.
#[test]
fn notes_on_the_squares() {
    let mut h = harness(&[(BlockKind::Paragraph, "吾輩は<footnote>注の文</footnote>猫である。")], Mode::Genko);
    select(&mut h, 0, 0, 0);
    let (a, b) = (rect(&h, 0, 2), rect(&h, 0, 4));
    assert!((b.top() - a.bottom()).abs() < a.height() * 0.2, "番号はマスを使わない {a:?} {b:?}");
    let edit = t!("footnote-edit-title", n = 1);
    // The line right after the text is empty, and the notes come next
    let pitch = {
        let mut two = harness(&[(BlockKind::Paragraph, "あ"), (BlockKind::Paragraph, "い")], Mode::Genko);
        two.run_steps(2);
        rect(&two, 0, 0).left() - rect(&two, 1, 0).left()
    };
    let first = rect(&h, 0, 0).center();
    click(&mut h, first - egui::vec2(pitch * 2.0, 0.0));
    assert!(h.query_all_by_label(&edit).next().is_some());
    // It appears to the right or left so as not to cover it
    key(&mut h, Key::Escape);
    click(&mut h, egui::pos2(a.right() + a.width() * 0.2, a.bottom() - a.height() * 0.15));
    assert!(h.query_all_by_label(&edit).next().is_some());
    typed(&mut h, "！");
    key(&mut h, Key::Enter);
    assert_eq!(source(&h, 0), "吾輩は<footnote>注の文！</footnote>猫である。");
    // The lines of footnotes cannot be typed in
    typed(&mut h, "と");
    assert_eq!(h.state().session().doc().blocks().len(), 1);
}

/// When the pointer is on a number, a long note is shown at a width of 320 and up to 3 lines.
#[test]
fn a_long_note_wraps_in_its_tip() {
    let long = "人に付けられた呼び名のこと。".repeat(20);
    let mut h = plain(&format!("名前<footnote>{long}</footnote>はまだ無い。"));
    let p = number(&h, 0, 2);
    h.hover_at(p);
    for _ in 0..90 {
        h.run_steps(1);
    }
    let tip = h.get_all_by_label_contains("人に付けられた呼び名のこと。人に").map(|n| n.rect()).filter(|r| r.height() < 90.0 && r.top() > p.y).max_by(|a, b| a.width().total_cmp(&b.width())).unwrap();
    assert!(tip.width() <= 321.0 && tip.height() > 40.0, "{tip:?}");
}
