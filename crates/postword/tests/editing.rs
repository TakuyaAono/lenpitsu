//! Sends key input without showing the UI and checks how editing behaves (egui_kittest).

use egui::{Event, Key, Modifiers, Vec2};
use egui_kittest::Harness;
use postword::App;
use pw_model::{BlockKind, Document, MarkKind};

fn harness() -> Harness<'static, App> {
    let mut h = Harness::builder()
        .with_size(Vec2::new(1000.0, 700.0))
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), App::new(Document::new(), None));
    h.run_steps(2);
    h
}

fn key(h: &mut Harness<'static, App>, k: Key, m: Modifiers) {
    h.key_press_modifiers(m, k);
    h.run_steps(1);
}

fn text(h: &mut Harness<'static, App>, s: &str) {
    h.event(Event::Text(s.into()));
    h.run_steps(1);
}

fn plain(h: &Harness<'static, App>) -> String {
    h.state().session().doc().plain_text()
}

#[test]
fn type_enter_backspace_undo() {
    let mut h = harness();
    text(&mut h, "吾輩は");
    text(&mut h, "猫である");
    assert_eq!(plain(&h), "吾輩は猫である");
    // Line break after the 3rd character
    for _ in 0..4 {
        key(&mut h, Key::ArrowLeft, Modifiers::NONE);
    }
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(plain(&h), "吾輩は\n猫である");
    key(&mut h, Key::Backspace, Modifiers::NONE);
    assert_eq!(plain(&h), "吾輩は猫である");
    // Undo restores the line break, and once more removes it too
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(plain(&h), "吾輩は\n猫である");
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(plain(&h), "吾輩は猫である");
    // Characters typed in a row are undone together
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(plain(&h), "");
    key(&mut h, Key::Y, Modifiers::COMMAND);
    assert_eq!(plain(&h), "吾輩は猫である");
}

#[test]
fn shortcuts_bold_and_heading() {
    let mut h = harness();
    text(&mut h, "見出し");
    key(&mut h, Key::Num1, Modifiers::COMMAND | Modifiers::ALT);
    assert_eq!(h.state().session().doc().blocks()[0].kind(), BlockKind::Heading(1));
    key(&mut h, Key::Enter, Modifiers::NONE);
    // After a heading comes body text
    assert_eq!(h.state().session().doc().blocks()[1].kind(), BlockKind::Paragraph);
    // Characters typed after Ctrl+B are bold
    key(&mut h, Key::B, Modifiers::COMMAND);
    text(&mut h, "太い");
    key(&mut h, Key::B, Modifiers::COMMAND);
    text(&mut h, "細い");
    let b = &h.state().session().doc().blocks()[1];
    assert_eq!(b.text(), "太い細い");
    assert_eq!(b.marks().ranges_of(&MarkKind::Bold), vec![0..2]);
    // Select all, then Ctrl+I
    key(&mut h, Key::A, Modifiers::COMMAND);
    key(&mut h, Key::I, Modifiers::COMMAND);
    let doc = h.state().session().doc();
    assert_eq!(doc.blocks()[0].marks().ranges_of(&MarkKind::Italic), vec![0..3]);
    assert_eq!(doc.blocks()[1].marks().ranges_of(&MarkKind::Italic), vec![0..4]);
}

#[test]
fn selection_with_shift_and_delete() {
    let mut h = harness();
    text(&mut h, "あいうえお");
    key(&mut h, Key::Home, Modifiers::NONE);
    key(&mut h, Key::ArrowRight, Modifiers::NONE);
    key(&mut h, Key::ArrowRight, Modifiers::SHIFT);
    key(&mut h, Key::ArrowRight, Modifiers::SHIFT);
    key(&mut h, Key::Delete, Modifiers::NONE);
    assert_eq!(plain(&h), "あえお");
    // Pasting several lines
    h.event(Event::Paste("一\n二".into()));
    h.run_steps(1);
    assert_eq!(plain(&h), "あ一\n二えお");
}

#[test]
fn ribbon_search_runs_command() {
    let mut h = harness();
    text(&mut h, "項目");
    h.state_mut().ribbon_mut().focus_search();
    h.run_steps(2);
    // Look up by the name used in Word, then Enter
    h.event(Event::Text("段落番号".into()));
    h.run_steps(1);
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(1);
    assert!(matches!(
        h.state().session().doc().blocks()[0].kind(),
        BlockKind::ListItem { ordered: true, .. }
    ));
    // The focus returns to the text, and typing continues
    text(&mut h, "です");
    assert_eq!(plain(&h), "項目です");
}

#[test]
fn alt_q_moves_to_search_without_typing_q() {
    let mut h = harness();
    text(&mut h, "本文");
    // On Windows, the text input "q" arrives together with the Alt+Q key (sent in the same order as on a real
    // PC)
    let key = |pressed| Event::Key {
        key: Key::Q,
        pressed,
        modifiers: Modifiers::ALT,
        repeat: false,
        physical_key: None,
    };
    h.event(Event::ModifiersChanged(Modifiers::ALT));
    h.event(key(true));
    h.event(Event::Text("q".into()));
    h.event(key(false));
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(2);
    assert!(!h.state_mut().canvas_mut().is_focused());
    text(&mut h, "太字");
    // The focus is in the search box and "q" does not go in. It does not go into the text either
    assert_eq!(h.state_mut().ribbon_mut().search_text(), "太字");
    assert_eq!(plain(&h), "本文");
}

/// The tree for screen readers (AccessKit) has the text and the positions of the caret and the selection.
#[test]
fn accesskit_exposes_text_and_selection() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let mut h = harness();
    text(&mut h, "吾輩は猫である");
    key(&mut h, Key::Enter, Modifiers::NONE);
    text(&mut h, "名前はまだ無い");
    h.run_steps(1);
    {
        let node = h.get_by_role(egui::Role::MultilineTextInput);
        let ak = node.accesskit_node();
        assert_eq!(ak.document_range().text(), "吾輩は猫である\n名前はまだ無い\n");
        let sel = ak.text_selection().expect("キャレット");
        assert!(sel.is_degenerate());
    }
    // Select 2 characters from the start of the 2nd paragraph
    key(&mut h, Key::Home, Modifiers::NONE);
    key(&mut h, Key::ArrowRight, Modifiers::SHIFT);
    key(&mut h, Key::ArrowRight, Modifiers::SHIFT);
    h.run_steps(1);
    let node = h.get_by_role(egui::Role::MultilineTextInput);
    let ak = node.accesskit_node();
    let sel = ak.text_selection().expect("選択");
    assert_eq!(sel.text(), "名前");
}

/// A wrapped paragraph reads as one continuous string even though it is split into a node per line.
#[test]
fn accesskit_wrapped_paragraph_reads_continuously() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let doc = postword::sample_document();
    let expected: String = doc
        .blocks()
        .iter()
        .map(|b| format!("{}\n", b.text()))
        .collect();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1000.0, 2000.0))
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), App::new(doc, None));
    h.run_steps(3);
    let node = h.get_by_role(egui::Role::MultilineTextInput);
    let ak = node.accesskit_node();
    assert_eq!(ak.document_range().text(), expected);
    // Because of wrapping there are more line nodes than paragraphs
    let runs = h.query_all_by_role(egui::Role::TextRun).count();
    assert!(runs > h.state().session().doc().blocks().len(), "行のノード {runs}");
}

/// Pressing Esc does not take the focus from the text, and typing continues.
#[test]
fn escape_keeps_focus_in_body() {
    let mut h = harness();
    text(&mut h, "あ");
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(1);
    assert!(h.state_mut().canvas_mut().is_focused());
    text(&mut h, "い");
    assert_eq!(plain(&h), "あい");
}
