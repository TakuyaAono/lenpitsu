//! Sends key input without showing the UI and checks how editing behaves (egui_kittest).

use egui::{Event, Key, Modifiers, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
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

#[test]
fn save_and_open_round_trip() {
    let dir = std::env::temp_dir().join(format!("lenpitsu-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("保存の確認.epub");
    let mut h = harness();
    text(&mut h, "保存して開き直す");
    key(&mut h, Key::B, Modifiers::COMMAND);
    text(&mut h, "太字");
    assert!(h.state().is_dirty());
    h.state_mut().save_to(&path).unwrap();
    h.run_steps(1);
    assert!(!h.state().is_dirty());
    // Switch to a new document, then open it again
    h.state_mut().replace_document(Document::new(), None);
    h.run_steps(1);
    assert_eq!(plain(&h), "");
    h.state_mut().open_path(&path);
    h.run_steps(2);
    assert_eq!(plain(&h), "保存して開き直す太字");
    assert!(!h.state().is_dirty());
    assert_eq!(h.state().path(), Some(path.as_path()));
    let b = &h.state().session().doc().blocks()[0];
    assert_eq!(b.marks().ranges_of(&MarkKind::Bold), vec![8..10]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_document_asks_to_save_changes() {
    let mut h = harness();
    text(&mut h, "まだ保存していない");
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::NEW, &ctx);
    h.run_steps(2);
    // The confirmation window appears, and the text is still there
    h.get_by_label("保存しない");
    assert_eq!(plain(&h), "まだ保存していない");
    h.get_by_label("やめる").click();
    h.run_steps(2);
    assert_eq!(plain(&h), "まだ保存していない");
    h.state_mut().run(pw_core::ids::NEW, &ctx);
    h.run_steps(2);
    h.get_by_label("保存しない").click();
    h.run_steps(2);
    assert_eq!(plain(&h), "");
    assert!(!h.state().is_dirty());
}

#[test]
fn unsaved_document_is_recovered_after_crash() {
    let root = std::env::temp_dir().join(format!("pw-recover-it-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    // Suppose a previous Lenpitsu (an ended process) left an autosave
    let mut h = harness();
    h.state_mut().set_autosave_root(Some(root.clone()));
    h.state_mut().canvas_mut().focus();
    h.run_steps(1);
    h.event(egui::Event::Text("復元の確認".into()));
    h.run_steps(1);
    let file = h.state_mut().autosave_now().unwrap();
    let dead = root.join("4000000002");
    std::fs::create_dir_all(&dead).unwrap();
    let moved = dead.join(file.file_name().unwrap());
    std::fs::rename(&file, &moved).unwrap();
    let text = h.state().session().doc().plain_text();
    drop(h);

    let mut h = harness();
    h.state_mut().set_autosave_root(Some(root.clone()));
    assert_eq!(h.state_mut().find_recoverable(), 1);
    h.run_steps(2);
    h.get_by_label("復元する").click();
    h.run_steps(2);
    assert_eq!(h.state().session().doc().plain_text(), text);
    assert!(h.state().is_dirty(), "保存するまでは未保存のまま");
    assert!(!dead.exists(), "前のプロセスの置き場所は片付ける");
    // It has moved to the folder of this process
    let own = root.join(std::process::id().to_string());
    assert!(std::fs::read_dir(&own).unwrap().count() >= 1);
    let _ = std::fs::remove_dir_all(&root);
}

/// From a screen reader (UI Automation), the tabs, commands and command search box of the ribbon are found by
/// name and can be pressed.
#[test]
fn ribbon_is_named_for_screen_readers() {
    let mut h = harness();
    let tab = h.get_by_label("ファイル");
    assert_eq!(tab.accesskit_node().role(), egui::Role::Tab);
    tab.click();
    h.run_steps(2);
    // The commands of the File tab are found by their display names as buttons (the description is in the
    // tooltip)
    let save = h.get_by_label("保存する");
    assert_eq!(save.accesskit_node().role(), egui::Role::Button);
    assert!(save.accesskit_node().description().is_some_and(|d| d.contains("Ctrl+S")));
    let search = h.get_by_label("コマンドを探す");
    assert_eq!(search.accesskit_node().role(), egui::Role::TextInput);
    // The active tab is reported as selected
    assert_eq!(h.get_by_label("ファイル").accesskit_node().toggled(), Some(egui::accesskit::Toggled::True));
    assert_eq!(h.get_by_label("ホーム").accesskit_node().toggled(), Some(egui::accesskit::Toggled::False));
}
