//! Sends key input without showing the UI and checks how editing behaves (egui_kittest).

mod common;

use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::{App, Export};
use pw_model::{BlockKind, Document, MarkKind};

fn harness() -> Harness<'static, App> {
    let mut a = App::new(Document::new(), None);
    a.set_autosave_root(None);
    common::show(a, (1000.0, 700.0), 0.25, 2)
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
    let h = common::show(App::new(doc, None), (1000.0, 2000.0), 0.25, 3);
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

/// Pressing a ribbon tab, blank space, a disabled button or the one-row toggle still lets typing continue in
/// the text. After moving to the search box, input does not go into the text.
#[test]
fn typing_continues_after_clicking_the_ribbon() {
    let mut h = harness();
    text(&mut h, "あ");
    let press = |h: &mut Harness<'static, App>, pos: egui::Pos2| {
        for pressed in [true, false] {
            h.event(Event::PointerMoved(pos));
            h.event(Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.run_steps(1);
            assert!(h.state_mut().canvas_mut().is_focused(), "押した・離したフレームでも外れない {pos:?}");
        }
        h.run_steps(1);
    };
    let mut want = String::from("あ");
    for tab in ["挿入", "表示", "ホーム"] {
        let at = h.get_by_role_and_label(egui::accesskit::Role::Tab, tab).rect().center();
        press(&mut h, at);
        text(&mut h, tab);
        want += tab;
        assert_eq!(plain(&h), want);
    }
    // A disabled button ("Find", which does not work yet), the blank space below the ribbon, and the bottom
    // bar
    let find = h.query_all_by_role(egui::accesskit::Role::Button).find(|n| n.accesskit_node().is_disabled());
    let mut spots = vec![egui::pos2(990.0, 690.0), egui::pos2(985.0, 130.0)];
    spots.extend(find.map(|n| n.rect().center()));
    for (i, at) in spots.into_iter().enumerate() {
        press(&mut h, at);
        text(&mut h, &i.to_string());
        want += &i.to_string();
        assert_eq!(plain(&h), want);
    }
    let fold = h.get_by_label_contains("1 行にする").rect().center();
    press(&mut h, fold);
    text(&mut h, "ん");
    want += "ん";
    assert_eq!(plain(&h), want);
    // Pressing the search box enters it. Leaving with Esc returns to the text
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "コマンドを探す").click();
    h.run_steps(3);
    text(&mut h, "表");
    assert_eq!(plain(&h), want);
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(2);
    text(&mut h, "尾");
    assert_eq!(plain(&h), want + "尾");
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

/// A document set by the user to the reflowable version only is saved that way, and keeps the same form after
/// reopening.
#[test]
fn reflow_only_choice_is_saved_and_kept() {
    let dir = std::env::temp_dir().join(format!("lenpitsu-reflow-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("リフロー.epub");
    let mut h = harness();
    text(&mut h, "リフロー版だけで保存する");
    assert!(!h.state().reflow_only(), "既定は 2 版同梱");
    // Choose in the "Document settings" window
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::DOCUMENT_FORMAT, &ctx);
    h.run_steps(2);
    h.get_by_label_contains("リフロー 読む画面").click();
    h.run_steps(2);
    assert!(!h.state().reflow_only(), "決定するまで変えない");
    h.get_by_label("決定").click();
    h.run_steps(2);
    assert!(h.state().reflow_only());
    h.state_mut().save_to(&path).unwrap();
    let l = pw_export::load(&std::fs::read(&path).unwrap()).unwrap();
    assert!(l.manifest.as_ref().unwrap().reflow_only);
    assert!(l.manifest.as_ref().unwrap().layout_built_from.is_empty(), "筆者レイアウト版を入れない");
    assert!(!l.layout.is_loaded());
    // The chosen format is remembered after reopening. A new document goes back to the default
    h.state_mut().replace_document(Document::new(), None);
    assert!(!h.state().reflow_only());
    h.state_mut().open_path(&path);
    h.run_steps(1);
    assert!(h.state().reflow_only());
    assert_eq!(plain(&h), "リフロー版だけで保存する");
    // Switching to fixed and saving gives both versions
    h.state_mut().run(pw_core::ids::DOCUMENT_FORMAT, &ctx);
    h.run_steps(2);
    h.get_by_label_contains("固定 ページの体裁").click();
    h.run_steps(2);
    h.get_by_label("決定").click();
    h.run_steps(2);
    assert!(!h.state().reflow_only());
    h.state_mut().save_to(&path).unwrap();
    let l = pw_export::load(&std::fs::read(&path).unwrap()).unwrap();
    assert!(!l.manifest.unwrap().reflow_only);
    assert!(l.layout.is_loaded(), "筆者レイアウト版も入る");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Removes the files matching `drop` from the zip of an EPUB and rewrites contents with `edit` (stands in for
/// an EPUB made by another tool).
fn rewrite_epub(bytes: &[u8], drop: &str, edit: impl Fn(&str, String) -> String) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let mut src = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..src.len() {
        let mut f = src.by_index(i).unwrap();
        let name = f.name().unwrap().to_string();
        if name == drop {
            continue;
        }
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        // Fonts and pictures are copied as they are
        let data = String::from_utf8(data).map_or_else(|e| e.into_bytes(), |s| edit(&name, s).into_bytes());
        let method = if name == "mimetype" { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        out.start_file(&name, zip::write::SimpleFileOptions::default().compression_method(method)).unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// An EPUB with only a reflowable version stays reflowable even if another tool made it (no record by
/// Lenpitsu). The fixed version goes in only when the user switches to fixed and saves.
#[test]
fn foreign_reflow_epub_stays_reflow() {
    let root = std::env::temp_dir().join(format!("lenpitsu-foreign-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("よそ.epub");
    let mut d = Document::new();
    d.meta.title = "よそ".into();
    let opts = pw_export::SaveOptions { reflow_only: true, ..Default::default() };
    let bytes = pw_export::save(&mut d, &opts).unwrap();
    std::fs::write(&path, rewrite_epub(&bytes, "postword/manifest.json", |_, t| t)).unwrap();
    let load = || pw_export::load(&std::fs::read(&path).unwrap()).unwrap();
    assert!(load().manifest.is_none());

    let mut h = harness();
    h.state_mut().set_autosave_root(Some(root.join("autosave")));
    h.state_mut().open_path(&path);
    h.run_steps(1);
    assert!(h.state().reflow_only());
    assert!(!h.state().is_dirty(), "開いただけでは変更にならない");
    text(&mut h, "書き足し");
    // Autosaving does not change the chosen format
    let auto = h.state_mut().autosave_now().unwrap();
    assert!(pw_export::load(&std::fs::read(&auto).unwrap()).unwrap().manifest.unwrap().reflow_only);
    assert!(h.state().reflow_only());
    // The form is kept through open → save → reopen
    h.state_mut().save_to(&path).unwrap();
    assert!(!load().has_fixed);
    h.state_mut().open_path(&path);
    assert!(h.state().reflow_only());
    // Only switching to fixed and saving gives both versions
    h.state_mut().set_reflow_only(false);
    assert!(h.state().is_dirty(), "形を変えたら保存していない変更");
    assert!(!load().has_fixed, "保存するまでファイルは変わらない");
    h.state_mut().save_to(&path).unwrap();
    assert!(!h.state().is_dirty());
    assert!(load().has_fixed);
    h.state_mut().open_path(&path);
    assert!(!h.state().reflow_only());
    let _ = std::fs::remove_dir_all(&root);
}

/// The format chosen in the save dialog also goes into the document format settings. Unchanged if saving
/// fails.
#[test]
fn save_as_choice_updates_document_format() {
    let dir = std::env::temp_dir().join(format!("lenpitsu-saveas-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("別名.epub");
    let mut h = harness();
    text(&mut h, "形を選ぶ");
    assert!(!h.state_mut().save_as(&dir.join("ないフォルダ").join("x.epub"), true));
    assert!(!h.state().reflow_only(), "保存できなければ設定も変えない");
    assert!(h.state().is_dirty());
    assert!(h.state_mut().save_as(&path, true));
    assert!(h.state().format().reflow_only);
    assert!(!h.state().is_dirty());
    assert!(!pw_export::load(&std::fs::read(&path).unwrap()).unwrap().has_fixed);
    assert!(h.state_mut().save_as(&path, false));
    assert!(!h.state().format().reflow_only);
    assert!(pw_export::load(&std::fs::read(&path).unwrap()).unwrap().has_fixed);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The language of an opened document is `dc:language`, or else that of the OS locale. It can be changed in
/// the document format settings and saved.
#[test]
fn document_language_is_kept_and_can_be_changed() {
    let dir = std::env::temp_dir().join(format!("lenpitsu-language-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("言語.epub");
    let mut d = Document::new();
    d.meta.title = "言語".into();
    d.meta.language = "fr".into();
    let bytes = pw_export::save(&mut d, &Default::default()).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let mut h = harness();
    h.state_mut().open_path(&path);
    assert_eq!(h.state().format().language, "fr");
    assert!(!h.state_mut().set_document_language("言語"), "言語タグでないものは受けない");
    assert!(!h.state().is_dirty());
    assert!(h.state_mut().set_document_language("EN"));
    assert!(h.state().is_dirty());
    h.state_mut().save_to(&path).unwrap();
    let saved = std::fs::read(&path).unwrap();
    assert_eq!(pw_export::load(&saved).unwrap().doc.meta.language, "en");
    // The author's layout version is laid out again in the new language too
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&saved[..])).unwrap();
    let mut page = String::new();
    std::io::Read::read_to_string(&mut z.by_name("layout/page-0001.xhtml").unwrap(), &mut page).unwrap();
    assert!(page.contains("lang=\"en\""), "{page}");
    // If not specified, the language of the OS locale
    let none = rewrite_epub(&bytes, "", |_, t| t.replace("<dc:language>fr</dc:language>", ""));
    std::fs::write(&path, none).unwrap();
    h.state_mut().open_path(&path);
    assert_eq!(h.state().format().language, postword::lang::default_document_language());
    assert!(!h.state().is_dirty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Export makes only the copy reflowable. The destination, format and saved state of the current document do
/// not change.
#[test]
fn export_reflow_writes_a_copy() {
    let dir = std::env::temp_dir().join(format!("lenpitsu-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("本体.epub");
    let copy = dir.join("写し.epub");
    let mut h = harness();
    text(&mut h, "書き出しの確認");
    h.state_mut().save_to(&path).unwrap();
    // A document without a title takes the file name as its title on the first save ("NewDocument" is not
    // written)
    assert_eq!(pw_export::load(&std::fs::read(&path).unwrap()).unwrap().doc.meta.title, "本体");
    h.state_mut().open_path(&path);
    h.run_steps(1);
    text(&mut h, "。");
    assert!(h.state().is_dirty());
    h.state_mut().export(Export::EpubReflow, &copy).unwrap();
    let l = pw_export::load(&std::fs::read(&copy).unwrap()).unwrap();
    assert!(l.manifest.unwrap().reflow_only);
    assert!(!l.layout.is_loaded());
    assert_eq!(l.doc.plain_text(), "。書き出しの確認", "保存していない変更も写しに入る（開き直すとキャレットは先頭）");
    assert_eq!(l.doc.meta.title, "本体", "題名は文書の題名（ファイル名）のまま");
    assert_eq!(h.state().path(), Some(path.as_path()));
    assert!(h.state().is_dirty(), "書き出しは保存ではない");
    assert!(!h.state().reflow_only());
    // The main file still has both versions
    assert!(pw_export::load(&std::fs::read(&path).unwrap()).unwrap().layout.is_loaded());
    // It does not export over the main file
    assert!(h.state_mut().export(Export::EpubReflow, &path).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// An autosave always has only the reflowable version, but does not count as the user's choice (saving after
/// recovery goes back to both versions).
#[test]
fn autosave_does_not_count_as_choosing_reflow() {
    let root = std::env::temp_dir().join(format!("pw-autosave-form-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut h = harness();
    h.state_mut().set_autosave_root(Some(root.clone()));
    text(&mut h, "下書き");
    let file = h.state_mut().autosave_now().unwrap();
    let l = pw_export::load(&std::fs::read(&file).unwrap()).unwrap();
    assert!(!l.layout.is_loaded(), "自動保存は組版しない");
    assert!(!l.manifest.unwrap().reflow_only);
    h.state_mut().set_reflow_only(true);
    let file = h.state_mut().autosave_now().unwrap();
    assert!(pw_export::load(&std::fs::read(&file).unwrap()).unwrap().manifest.unwrap().reflow_only);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn new_document_asks_to_save_changes() {
    let mut h = harness();
    text(&mut h, "まだ保存していない");
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::NEW, &ctx);
    h.run_steps(2);
    // The confirmation window appears, and the text is still there
    h.get_by_label("保存せずに新しく作る");
    assert_eq!(plain(&h), "まだ保存していない");
    h.get_by_label("やめる").click();
    h.run_steps(2);
    assert_eq!(plain(&h), "まだ保存していない");
    h.state_mut().run(pw_core::ids::NEW, &ctx);
    h.run_steps(2);
    h.get_by_label("保存せずに新しく作る").click();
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
    // If antivirus software or the like is touching it, an empty folder may stay for a while (it is removed
    // at the next search)
    assert!(std::fs::read_dir(&dead).map_or(0, |d| d.count()) == 0, "前のプロセスの置き場所は片付ける");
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

fn title_of(path: &std::path::Path) -> String {
    pw_export::load(&std::fs::read(path).unwrap()).unwrap().doc.meta.title
}

/// For a document whose title the author did not set, the title follows the file name every time it is saved
/// under another name.
#[test]
fn title_follows_file_name_until_the_author_sets_one() {
    let dir = std::env::temp_dir().join(format!("lenpitsu-title-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b, c) = (dir.join("初稿.epub"), dir.join("第二稿.epub"), dir.join("第三稿.epub"));
    let mut h = harness();
    text(&mut h, "本文");
    assert!(h.state_mut().save_as(&a, false));
    assert_eq!(title_of(&a), "初稿");
    assert!(h.state_mut().save_as(&b, false));
    assert_eq!(title_of(&b), "第二稿");
    // The title of the author's layout version changes too
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(std::fs::read(&b).unwrap())).unwrap();
    let mut opf = String::new();
    std::io::Read::read_to_string(&mut z.by_name("layout/package.opf").unwrap(), &mut opf).unwrap();
    assert!(opf.contains("第二稿") && !opf.contains("初稿"), "{opf}");
    // If saving fails, the title stays as it was
    assert!(!h.state_mut().save_as(&dir.join("ない").join("x.epub"), false));
    assert_eq!(h.state().session().doc().meta.title, "第二稿");
    // After reopening, it remembers that the title came from the file name
    h.state_mut().open_path(&b);
    assert!(h.state_mut().save_as(&c, true));
    assert_eq!(title_of(&c), "第三稿");
    // For files of older Lenpitsu versions without a record, a title equal to the file name counts as coming
    // from the file name
    let old = |bytes: &[u8]| {
        rewrite_epub(bytes, "", |name, t| {
            if name != "postword/manifest.json" {
                return t;
            }
            let mut m: serde_json::Value = serde_json::from_str(&t).unwrap();
            assert!(m.as_object_mut().unwrap().remove("title_from_file").is_some());
            m.to_string()
        })
    };
    let bytes = old(&std::fs::read(&c).unwrap());
    std::fs::write(&c, &bytes).unwrap();
    h.state_mut().open_path(&c);
    assert!(h.state_mut().save_as(&a, true));
    assert_eq!(title_of(&a), "初稿");
    // If the title differs from the file name, it is kept as set by the author
    let other = dir.join("別.epub");
    std::fs::write(&other, &bytes).unwrap();
    h.state_mut().open_path(&other);
    assert!(h.state_mut().save_as(&a, true));
    assert_eq!(title_of(&a), "第三稿");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A title set by the author (including the title of an EPUB made by another tool) does not change when
/// saving under another name.
#[test]
fn authors_title_is_kept() {
    let dir = std::env::temp_dir().join(format!("lenpitsu-own-title-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("book.epub");
    let mut d = Document::new();
    d.meta.title = "吾輩は猫である".into();
    let bytes = pw_export::save(&mut d, &Default::default()).unwrap();
    std::fs::write(&path, rewrite_epub(&bytes, "postword/manifest.json", |_, t| t)).unwrap();
    let mut h = harness();
    h.state_mut().open_path(&path);
    for name in ["写し.epub", "写し 2.epub"] {
        let to = dir.join(name);
        assert!(h.state_mut().save_as(&to, false));
        assert_eq!(title_of(&to), "吾輩は猫である");
        h.state_mut().open_path(&to);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A document that ended before being saved and was recovered does not keep the temporary "NewDocument" as
/// its title.
#[test]
fn recovered_untitled_document_takes_file_name() {
    let root = std::env::temp_dir().join(format!("lenpitsu-title-recover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut h = harness();
    h.state_mut().set_autosave_root(Some(root.join("autosave")));
    text(&mut h, "下書き");
    let file = h.state_mut().autosave_now().unwrap();
    let dead = root.join("autosave").join("4000000003");
    std::fs::create_dir_all(&dead).unwrap();
    std::fs::rename(&file, dead.join(file.file_name().unwrap())).unwrap();
    drop(h);
    let mut h = harness();
    h.state_mut().set_autosave_root(Some(root.join("autosave")));
    assert_eq!(h.state_mut().find_recoverable(), 1);
    h.state_mut().recover(0).unwrap();
    assert_eq!(h.state().session().doc().meta.title, "");
    let path = root.join("復元後.epub");
    assert!(h.state_mut().save_as(&path, true));
    assert_eq!(title_of(&path), "復元後");
    let _ = std::fs::remove_dir_all(&root);
}

/// Paper and margins are saved per document, and changing them makes an unsaved change.
#[test]
fn page_setup_is_kept_in_the_document() {
    let dir = std::env::temp_dir().join(format!("lenpitsu-page-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("用紙.epub");
    let mut h = harness();
    text(&mut h, "用紙");
    h.state_mut().save_to(&path).unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::PAPER, &ctx);
    h.run_steps(2);
    h.get_by_label("横長").click();
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().is_dirty(), "やめれば何も変わらない");
    h.state_mut().run(pw_core::ids::PAPER, &ctx);
    h.run_steps(2);
    h.get_by_label("横長").click();
    h.run_steps(2);
    h.get_by_label("決定").click();
    h.run_steps(2);
    let p = h.state().session().doc().page_setup();
    assert_eq!((p.width, p.height), (2100, 1480));
    assert!(h.state().is_dirty());
    // Changing back leaves no change
    h.state_mut().run(pw_core::ids::ORIENTATION, &ctx);
    assert!(!h.state().is_dirty());
    h.state_mut().set_page_setup(p.with_paper("B5"));
    h.state_mut().save_to(&path).unwrap();
    h.state_mut().replace_document(Document::new(), None);
    assert_eq!(h.state().session().doc().page, None, "新しい文書は既定の用紙");
    h.state_mut().open_path(&path);
    let p = h.state().session().doc().page_setup();
    assert_eq!((p.paper_name(), p.is_landscape()), (Some("B5"), true));
    assert!(!h.state().is_dirty());
    // Character size and line spacing of the body text
    let t = pw_model::BodyText { size: 120, pitch: 200 };
    h.state_mut().set_body_text(t);
    assert!(h.state().is_dirty());
    h.state_mut().save_to(&path).unwrap();
    h.state_mut().open_path(&path);
    assert_eq!(h.state().session().doc().body_text, Some(t));
    h.state_mut().set_body_text(pw_model::BodyText::default());
    assert_eq!(h.state().session().doc().body_text, None);
    h.state_mut().set_body_text(t);
    assert!(!h.state().is_dirty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// No export format changes the destination or the saved state of the current document.
#[test]
fn exports_leave_the_document_alone() {
    let dir = std::env::temp_dir().join(format!("lenpitsu-exports-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness();
    text(&mut h, "書き出し");
    for (form, name, head) in [
        (Export::Pdf, "a.pdf", &b"%PDF-"[..]),
        (Export::Docx, "a.docx", b"PK"),
        (Export::Markdown, "a.md", "書き出し\n".as_bytes()),
        (Export::EpubFixed, "a.epub", b"PK"),
    ] {
        let p = dir.join(name);
        h.state_mut().export(form, &p).unwrap();
        assert!(std::fs::read(&p).unwrap().starts_with(head), "{name}");
        assert_eq!(h.state().path(), None);
        assert!(h.state().is_dirty());
        assert_eq!(h.state().session().doc().meta.title, "", "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// While the confirmation window is open, keys reach only the window. Esc is the same as "Cancel", and after
/// closing typing continues in the text.
#[test]
fn confirm_dialog_takes_the_keyboard() {
    let mut h = harness();
    text(&mut h, "本文");
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::NEW, &ctx);
    h.run_steps(3);
    // For screen readers it appears as a window with a title
    h.get_by_role_and_label(egui::accesskit::Role::AlertDialog, "「NewDocument」を保存しますか");
    assert!(h.get_by_label("保存して新しく作る").accesskit_node().is_focused(), "初めの選択は主なボタン");
    text(&mut h, "漏れ");
    key(&mut h, Key::Backspace, Modifiers::NONE);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    key(&mut h, Key::B, Modifiers::COMMAND);
    assert_eq!(plain(&h), "本文");
    // Tab moves only within the window
    for name in ["保存せずに新しく作る", "やめる", "保存して新しく作る"] {
        key(&mut h, Key::Tab, Modifiers::NONE);
        h.run_steps(1);
        assert!(h.get_by_label(name).accesskit_node().is_focused(), "{name}");
    }
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("やめる").count(), 0);
    assert_eq!(plain(&h), "本文");
    text(&mut h, "の続き");
    assert_eq!(plain(&h), "本文の続き");
    // Choose "New without saving" using only the keyboard
    h.state_mut().run(pw_core::ids::NEW, &ctx);
    h.run_steps(3);
    key(&mut h, Key::Tab, Modifiers::NONE);
    h.run_steps(1);
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(plain(&h), "");
}

/// "Discard" in the recovery window asks once more on that row before deleting.
#[test]
fn discarding_a_recoverable_document_asks_first() {
    let root = std::env::temp_dir().join(format!("lenpitsu-discard-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dead = root.join("4000000005");
    std::fs::create_dir_all(&dead).unwrap();
    let file = dead.join("a.epub");
    std::fs::write(&file, b"broken").unwrap();
    let mut h = harness();
    h.state_mut().set_autosave_root(Some(root.clone()));
    let open = |h: &mut Harness<'static, App>| {
        assert_eq!(h.state_mut().find_recoverable(), 1);
        h.run_steps(3);
    };
    open(&mut h);
    assert!(h.get_by_label("復元する").accesskit_node().is_focused());
    h.get_by_label("捨てる").click();
    h.run_steps(3);
    assert!(file.exists(), "1 回押しただけでは消さない");
    h.get_by_label("捨てると元に戻せません。");
    assert!(h.get_by_label("残す").accesskit_node().is_focused(), "初めの選択は消さないほう");
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert!(file.exists());
    // If it cannot be recovered, show the reason in the window
    h.get_by_label("復元する").click();
    h.run_steps(3);
    assert_eq!(h.state().recoverable().len(), 1);
    assert!(h.query_all_by_label_contains("復元できません").count() >= 1);
    // Esc is the same as "Decide later". The file remains and is shown again at the next startup
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("復元する").count(), 0);
    assert!(file.exists());
    open(&mut h);
    h.get_by_label("捨てる").click();
    h.run_steps(3);
    h.get_by_label("捨てる").click();
    h.run_steps(2);
    assert!(!file.exists());
    assert_eq!(h.query_all_by_label("あとで決める").count(), 0, "なくなれば窓も閉じる");
    let _ = std::fs::remove_dir_all(&root);
}

/// The title and author are set in "Document settings". A title that was set does not change when saving
/// under another name, and making it empty goes back to the file name.
#[test]
fn title_and_author_are_set_in_the_dialog() {
    let dir = std::env::temp_dir().join(format!("lenpitsu-meta-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b, c) = (dir.join("甲.epub"), dir.join("乙.epub"), dir.join("丙.epub"));
    let meta = |p: &std::path::Path| {
        let bytes = std::fs::read(p).unwrap();
        // The package documents of both versions have the same author
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
        let mut packages = String::new();
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            let name = f.name().unwrap().to_string();
            if name.ends_with(".opf") || name.ends_with("package.xml") {
                std::io::Read::read_to_string(&mut f, &mut packages).unwrap();
            }
        }
        let m = pw_export::load(&bytes).unwrap().doc.meta;
        (m.title, m.author, packages)
    };
    let mut h = harness();
    text(&mut h, "本文");
    h.state_mut().save_to(&a).unwrap();
    h.state_mut().open_path(&a);
    let ctx = h.ctx.clone();
    let fill = |h: &mut Harness<'static, App>, name: &str, s: &str| {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, name).focus();
        h.run_steps(2);
        key(h, Key::A, Modifiers::COMMAND);
        if s.is_empty() {
            key(h, Key::Delete, Modifiers::NONE);
        } else {
            text(h, s);
        }
        h.run_steps(1);
    };
    let open = |h: &mut Harness<'static, App>| {
        h.state_mut().run(pw_core::ids::DOCUMENT_FORMAT, &ctx);
        h.run_steps(2);
        h.get_by_label("題名と作者").click();
        h.run_steps(2);
    };
    open(&mut h);
    fill(&mut h, "題名", "吾輩は猫である");
    fill(&mut h, "作者", "夏目漱石");
    assert_eq!(h.state().session().doc().meta.title, "甲", "決定するまで変えない");
    // Pressing "×" while something is changed neither closes the window nor loses the input
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    h.run_steps(1);
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.clear();
    h.run_steps(1);
    // Enter in an input box is "OK"
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("決定").count(), 0);
    assert_eq!(plain(&h), "本文", "窓に打った字と Enter は本文に入らない");
    assert!(h.state().is_dirty());
    h.state_mut().save_to(&b).unwrap();
    let (title, author, packages) = meta(&b);
    assert_eq!((title.as_str(), author.as_str()), ("吾輩は猫である", "夏目漱石"));
    assert_eq!(packages.matches("夏目漱石").count(), 2, "{packages}");
    // Changing only the author goes into both versions too
    h.state_mut().set_document_author("漱石");
    h.state_mut().save_to(&b).unwrap();
    assert_eq!(meta(&b).2.matches(">漱石<").count(), 2);
    let pdf = dir.join("a.pdf");
    h.state_mut().export(Export::Pdf, &pdf).unwrap();
    let raw = String::from_utf8_lossy(&std::fs::read(&pdf).unwrap()).to_string();
    assert!(raw.contains("/Author"));
    // After reopening, it appears as a title set by the author
    h.state_mut().open_path(&b);
    open(&mut h);
    fill(&mut h, "題名", "");
    h.get_by_label("決定").click();
    h.run_steps(2);
    assert_eq!(h.state().session().doc().meta.title, "乙");
    h.state_mut().save_to(&c).unwrap();
    assert_eq!(meta(&c).0, "丙");
    let _ = std::fs::remove_dir_all(&dir);
}

/// "OK" is not possible with an unreadable language tag. A document in a language not in the list opens with
/// the language tag box.
#[test]
fn unlisted_language_uses_the_tag_field() {
    let mut h = harness();
    assert!(h.state_mut().set_document_language("pt-BR"));
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::DOCUMENT_FORMAT, &ctx);
    h.run_steps(2);
    let field = |h: &Harness<'static, App>| {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "言語タグ").focus();
    };
    field(&h);
    h.run_steps(2);
    key(&mut h, Key::A, Modifiers::COMMAND);
    text(&mut h, "日本");
    h.run_steps(1);
    h.get_by_label_contains("言語タグとして読めません");
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(h.state().format().language, "pt-BR");
    h.get_by_label("決定");
    field(&h);
    h.run_steps(2);
    key(&mut h, Key::A, Modifiers::COMMAND);
    text(&mut h, "nl");
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(h.state().format().language, "nl");
}

/// Initial file name for saving and exporting. "NewDocument" for a document without a name; the EPUB of a
/// named document gets a mark of its form.
#[test]
fn first_file_names() {
    let dir = std::env::temp_dir().join(format!("lenpitsu-names-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness();
    text(&mut h, "本文");
    let names = |h: &Harness<'static, App>| {
        [Export::Pdf, Export::Docx, Export::Markdown, Export::EpubFixed, Export::EpubReflow].map(|f| h.state().export_name(f))
    };
    assert_eq!(names(&h), ["NewDocument.pdf", "NewDocument.docx", "NewDocument.md", "NewDocument.epub", "NewDocument.epub"]);
    // The copy of a document without a name takes the name of the exported file as its title
    for (form, name) in [(Export::EpubFixed, "固定の写し"), (Export::EpubReflow, "流し込みの写し")] {
        let p = dir.join(format!("{name}.epub"));
        h.state_mut().export(form, &p).unwrap();
        assert_eq!(title_of(&p), name);
    }
    assert_eq!(h.state().session().doc().meta.title, "", "書き出しは文書の題名を変えない");
    assert!(h.state_mut().save_as(&dir.join("乙.epub"), false));
    assert_eq!(names(&h), ["乙.pdf", "乙.docx", "乙.md", "乙-fixed.epub", "乙-reflow.epub"]);
    let _ = std::fs::remove_dir_all(&dir);
}

fn table_cells(h: &Harness<'static, App>) -> Vec<(u16, u16, bool, String)> {
    let blocks = h.state().session().doc().blocks();
    blocks.iter().filter_map(|b| b.kind().cell().map(|c| (c.row, c.col, c.header, b.text().to_string()))).collect()
}

fn size(h: &Harness<'static, App>) -> (u16, u16) {
    let cells = table_cells(h);
    (cells.iter().map(|c| c.0 + 1).max().unwrap_or(0), cells.iter().map(|c| c.1 + 1).max().unwrap_or(0))
}

/// "Insert" → "Add a table" → choose the size with the arrow keys and press Enter. Typing continues in the
/// cell, Tab moves on, and in the last cell it adds a row.
#[test]
fn insert_table_with_the_keyboard() {
    let mut h = harness();
    text(&mut h, "前");
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "挿入").click();
    h.run_steps(2);
    h.get_by_label("表を入れる").click();
    h.run_steps(3);
    assert!(h.query_all_by_label("3 列 × 3 行").next().is_some());
    key(&mut h, Key::ArrowRight, Modifiers::NONE);
    key(&mut h, Key::ArrowUp, Modifiers::NONE);
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(3);
    assert_eq!(size(&h), (2, 4));
    assert!(table_cells(&h).iter().all(|c| c.2 == (c.0 == 0)));
    text(&mut h, "月");
    key(&mut h, Key::Tab, Modifiers::NONE);
    text(&mut h, "数");
    assert_eq!(table_cells(&h)[0].3, "月");
    assert_eq!(table_cells(&h)[1].3, "数");
    // Up and down arrows go to the neighboring row in the same column
    key(&mut h, Key::ArrowDown, Modifiers::NONE);
    text(&mut h, "下");
    assert_eq!(table_cells(&h)[5].3, "下");
    key(&mut h, Key::ArrowUp, Modifiers::NONE);
    text(&mut h, "上");
    assert!(table_cells(&h)[1].3.contains('上'), "{:?}", table_cells(&h));
    // It can also leave the table
    key(&mut h, Key::ArrowUp, Modifiers::NONE);
    text(&mut h, "文");
    assert!(h.state().session().doc().blocks()[0].text().contains('文'));
    for _ in 0..3 {
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
    }
    text(&mut h, "後");
    assert_eq!(h.state().session().doc().blocks().last().unwrap().text(), "後");
    // Closing with Esc inserts nothing
    let before = plain(&h);
    h.get_by_label("表を入れる").click();
    h.run_steps(3);
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(2);
    assert!(h.query_all_by_label("3 列 × 3 行").next().is_none());
    assert_eq!(plain(&h), before);
}

/// Pasting an Excel table makes a table, and "Paste as text" appears only right after.
#[test]
fn paste_table_and_paste_again_as_text() {
    let mut h = harness();
    let src = "月\t貸出\r\n4 月\t412\r\n";
    h.event(Event::Paste(src.into()));
    h.run_steps(3);
    assert_eq!(size(&h), (2, 2));
    h.get_by_label("文字として貼り直す").click();
    h.run_steps(3);
    assert_eq!(size(&h), (0, 0));
    assert!(plain(&h).starts_with("月\t貸出\n4 月\t412"), "{:?}", plain(&h));
    key(&mut h, Key::A, Modifiers::COMMAND);
    key(&mut h, Key::Delete, Modifiers::NONE);
    h.event(Event::Paste(src.into()));
    h.run_steps(3);
    text(&mut h, "x");
    h.run_steps(2);
    assert!(h.query_by_label("文字として貼り直す").is_none());
    // Operations of the bar
    h.get_by_label("行と列").click();
    h.run_steps(3);
    h.get_by_label("右に列を足す").click();
    h.run_steps(3);
    assert_eq!(size(&h), (2, 3));
    h.get_by_label("1 行目を見出しにする").click();
    h.run_steps(3);
    assert!(table_cells(&h).iter().all(|c| !c.2));
    text(&mut h, "y");
    assert!(table_cells(&h).iter().any(|c| c.3 == "y"), "操作のあとも続けて打てる");
    // A table that cannot be read is inserted as text, with a message
    key(&mut h, Key::End, Modifiers::COMMAND);
    h.event(Event::Paste("a\tb\nc".into()));
    h.run_steps(3);
    assert!(h.query_by_label("表として読めなかったので、文字として貼り付けました").is_some());
    assert!(plain(&h).ends_with("a\tb\nc"));
}

/// "Add a table" cannot be pressed on manuscript paper.
#[test]
fn no_tables_on_manuscript_paper() {
    let mut d = Document::new();
    d.mode = pw_model::Mode::Genko;
    let app = App::new(d, None);
    assert!(!app.cmd_state(pw_core::command::ids::INSERT_TABLE).enabled);
}

fn button(h: &mut Harness<'static, App>, pos: egui::Pos2, pressed: bool) {
    h.event(Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
}

/// A dragged range is selected from where the button was pressed to where it was released, not from where the
/// drag was recognized.
#[test]
fn dragging_selects_from_where_it_was_pressed() {
    let mut h = harness();
    text(&mut h, "あいうえおかきくけこさしすせそ");
    h.run_steps(2);
    // Character boundary (slightly right of the left edge of character at)
    let at = |h: &Harness<'static, App>, i: usize| {
        let doc = h.state().session().doc();
        let r = h.state().canvas().range_rect(doc, &doc.blocks()[0].id, i..i + 1).unwrap();
        egui::pos2(r.left() + 1.0, r.center().y)
    };
    let picked = |h: &Harness<'static, App>| {
        let s = h.state().canvas().selection();
        (s.anchor.offset, s.focus.offset)
    };
    // Fast: moves 6 characters in 1 frame
    let (a, b) = (at(&h, 1), at(&h, 7));
    h.event(Event::PointerMoved(a));
    h.run_steps(1);
    button(&mut h, a, true);
    h.run_steps(1);
    h.event(Event::PointerMoved(b));
    h.run_steps(1);
    assert_eq!(picked(&h), (1, 7));
    // Even when the last move and the release come in the same frame, up to where it was released
    let c = at(&h, 9);
    h.event(Event::PointerMoved(c));
    button(&mut h, c, false);
    h.run_steps(2);
    assert_eq!(picked(&h), (1, 9));
    // Slow: moves left by 1 at a time
    let (a, b) = (at(&h, 12), at(&h, 3));
    h.event(Event::PointerMoved(a));
    h.run_steps(40);
    button(&mut h, a, true);
    h.run_steps(1);
    let mut p = a;
    while p.x > b.x {
        p.x = (p.x - 1.0).max(b.x);
        h.event(Event::PointerMoved(p));
        h.run_steps(1);
    }
    button(&mut h, b, false);
    h.run_steps(2);
    assert_eq!(picked(&h), (12, 3));
}

/// A tab after "Paste as text" looks like a blank about 2 characters wide.
#[test]
fn a_tab_is_shown_as_a_gap() {
    let mut h = harness();
    text(&mut h, "月\t貸出");
    h.run_steps(2);
    let doc = h.state().session().doc();
    let width = |i: usize| h.state().canvas().range_rect(doc, &doc.blocks()[0].id, i..i + 1).unwrap().width();
    assert!(width(1) > width(0) * 1.5 && width(1) < width(0) * 2.5, "{} {}", width(1), width(0));
}

/// Even with momentum left from the wheel, Ctrl+End goes to the end of the document. PageDown follows without
/// delay.
#[test]
fn keys_win_over_the_rest_of_the_wheel() {
    let mut m = Document::new();
    let blocks = (0..300).map(|i| m.new_block(pw_model::BlockAttrs::new(BlockKind::Paragraph), &format!("段落 {i}"))).collect();
    let doc = Document::from_blocks(blocks, pw_model::IdGen::new()).unwrap();
    let mut h = common::show(App::new(doc, None), (1000.0, 700.0), 1.0 / 60.0, 4);
    let seen = |h: &Harness<'_, App>| h.state().canvas().caret_rect().is_some_and(|r| r.top() > 150.0 && r.bottom() < 690.0);
    let wheel = |h: &mut Harness<'_, App>| {
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -600.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        });
    };
    h.hover_at(egui::pos2(500.0, 400.0));
    h.run_steps(2);
    wheel(&mut h);
    h.run_steps(2);
    key(&mut h, Key::End, Modifiers::COMMAND);
    h.run_steps(60);
    assert_eq!(h.state().session().doc().index_of(&h.state().canvas().selection().focus.block), Some(299));
    assert!(seen(&h), "{:?}", h.state().canvas().caret_rect());
    // The wheel works normally after that
    let before = h.state().canvas().caret_rect().unwrap().top();
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 600.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(60);
    assert!(h.state().canvas().caret_rect().unwrap().top() > before + 400.0);
    key(&mut h, Key::Home, Modifiers::COMMAND);
    h.run_steps(60);
    for i in 0..8 {
        key(&mut h, Key::PageDown, Modifiers::NONE);
        h.run_steps(2);
        assert!(seen(&h), "{i}: {:?}", h.state().canvas().caret_rect());
    }
}

/// Even with the same process number as a Lenpitsu that crashed, the document it left is found and can be
/// recovered, and the copy is not deleted either.
#[test]
fn recovers_files_left_under_the_same_process_number() {
    let root = std::env::temp_dir().join(format!("lenpitsu-same-pid-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut h = harness();
    h.state_mut().set_autosave_root(Some(root.clone()));
    text(&mut h, "書きかけ");
    let made = h.state_mut().autosave_now().unwrap();
    // Use a name this test does not remember writing, to stand for something left by an earlier Lenpitsu
    let file = made.with_file_name("left.epub");
    std::fs::rename(&made, &file).unwrap();
    drop(h);
    let mut h = harness();
    h.state_mut().set_autosave_root(Some(root.clone()));
    assert_eq!(h.state_mut().find_recoverable(), 1);
    h.state_mut().recover(0).unwrap();
    assert_eq!(h.state().session().doc().plain_text(), "書きかけ");
    assert!(!file.exists());
    assert_eq!(std::fs::read_dir(made.parent().unwrap()).unwrap().count(), 1, "復元したあとの、ただ 1 つの写し");
    let _ = std::fs::remove_dir_all(&root);
}

/// Saves after waiting, even if another app holds the file for a short time.
#[cfg(windows)]
#[test]
fn saves_after_waiting_for_a_busy_file() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::temp_dir().join(format!("lenpitsu-busy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("文書.epub");
    std::fs::write(&path, b"old").unwrap();
    let held = std::fs::File::options().read(true).share_mode(1).open(&path).unwrap();
    let mut h = harness();
    h.state_mut().set_autosave_root(None);
    text(&mut h, "新しい文");
    assert!(h.state_mut().save_to(&path).is_err(), "つかんだままなら、置き換えられない");
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "途中のファイルを残さない");
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        drop(held);
    });
    h.state_mut().save_to(&path).unwrap();
    t.join().unwrap();
    assert_eq!(pw_export::load(&std::fs::read(&path).unwrap()).unwrap().doc.plain_text(), "新しい文");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pressing Down (Page Down) repeatedly on the last line stays at the end of the document. It does not go
/// back into the middle of the line.
#[test]
fn down_on_the_last_line_stays_at_the_end() {
    for k in [Key::ArrowDown, Key::PageDown] {
        let mut h = harness();
        text(&mut h, "上の短い行");
        key(&mut h, Key::Enter, Modifiers::NONE);
        text(&mut h, "下の行はもっと長い");
        key(&mut h, Key::Home, Modifiers::COMMAND);
        key(&mut h, Key::ArrowRight, Modifiers::NONE);
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(h.state().canvas().selection().focus.offset, 1);
        for _ in 0..4 {
            key(&mut h, k, Modifiers::NONE);
            assert_eq!(h.state().canvas().selection().focus.offset, 9, "{k:?}");
        }
    }
}

/// Pressing End on a wrapped line, or clicking the space to its right, puts the cursor at the end of that
/// line. Pressing End again does not move on to the next line.
#[test]
fn the_end_of_a_wrapped_line_stays_on_the_line() {
    for t in ["あいうえおかきくけこさしすせそたちつてとなにぬねの".repeat(5), "The quick brown fox jumps over the lazy dog. ".repeat(8)] {
        let mut h = harness();
        text(&mut h, &t);
        let at = |h: &Harness<'static, App>| (h.state().canvas().selection().focus.offset, h.state().canvas().caret_rect().unwrap());
        key(&mut h, Key::Home, Modifiers::COMMAND);
        h.run_steps(3);
        let (_, start) = at(&h);
        for _ in 0..2 {
            key(&mut h, Key::End, Modifiers::NONE);
            let (n, r) = at(&h);
            assert!(n > 20 && (r.top() - start.top()).abs() < 1.0 && r.left() > start.left() + 300.0, "{n} {r:?}");
        }
        let (end, right) = at(&h);
        // To the end of the lower line, and from there to the end of the upper line
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
        assert!((at(&h).1.top() - right.bottom()).abs() < 2.0, "{:?}", at(&h));
        key(&mut h, Key::ArrowUp, Modifiers::NONE);
        assert!((at(&h).1.top() - start.top()).abs() < 1.0, "{:?}", at(&h));
        key(&mut h, Key::End, Modifiers::NONE);
        key(&mut h, Key::Home, Modifiers::NONE);
        assert_eq!(at(&h).0, 0);
        // Moving left and right from the start of a line gives the start of the next line
        key(&mut h, Key::End, Modifiers::NONE);
        key(&mut h, Key::ArrowLeft, Modifiers::NONE);
        key(&mut h, Key::ArrowRight, Modifiers::NONE);
        assert_eq!(at(&h).0, end);
        assert!((at(&h).1.left() - start.left()).abs() < 1.0);
        // The space to the right of the line
        let p = egui::pos2(right.right() + 20.0, start.center().y);
        h.event(Event::PointerMoved(p));
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
        h.run_steps(3);
        assert_eq!(at(&h).0, end);
        assert!((at(&h).1.top() - start.top()).abs() < 1.0);
        // Typed characters go there
        text(&mut h, "x");
        assert_eq!(at(&h).0, end + 1);
    }
}

/// In a table, moving up or down from a cell with fewer lines than its neighbor also goes to the cell in the
/// next row. It does not jump to the end of the document.
#[test]
fn arrows_in_a_short_cell_go_to_the_next_row() {
    let long = "とても長い文".repeat(30);
    let start = |after: bool| {
        let mut h = harness();
        text(&mut h, "前");
        key(&mut h, Key::Enter, Modifiers::NONE);
        h.event(Event::Paste(format!("短\t{long}\r\n二\t{long}\r\n三\t{long}\r\n")));
        h.run_steps(3);
        if after {
            key(&mut h, Key::End, Modifiers::COMMAND);
            text(&mut h, "大事な後ろの文");
        }
        assert_eq!(size(&h), (3, 2));
        // To the start of the top left cell of the table
        key(&mut h, Key::Home, Modifiers::COMMAND);
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
        h
    };
    let at = |h: &Harness<'static, App>| {
        let s = h.state();
        let f = s.canvas().selection().focus.clone();
        let doc = s.session().doc();
        doc.block(&f.block).unwrap().text().chars().take(3).collect::<String>()
    };
    let mut h = start(true);
    for want in ["短", "二", "三", "大事な"] {
        assert_eq!(at(&h), want);
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
    }
    for want in ["三", "二", "短", "前"] {
        key(&mut h, Key::ArrowUp, Modifiers::NONE);
        assert_eq!(at(&h), want);
    }
    // While selecting, too, it goes only to the next row. Typing after that does not delete the text that
    // follows
    let mut h = start(true);
    key(&mut h, Key::ArrowDown, Modifiers::SHIFT);
    assert_eq!(at(&h), "二");
    text(&mut h, "x");
    assert!(plain(&h).ends_with("大事な後ろの文"), "{}", plain(&h));
    // Moving by pages does not jump from the middle of a table to the end of the document either
    let mut h = start(true);
    key(&mut h, Key::PageDown, Modifiers::NONE);
    assert!(at(&h) != "短" && at(&h) != "大事な", "{}", at(&h));
    // If the table is the last thing in the document, it stays in the cell of the last row
    let mut h = start(false);
    if h.state().session().doc().blocks().last().unwrap().kind().cell().is_some() {
        for _ in 0..5 {
            key(&mut h, Key::ArrowDown, Modifiers::NONE);
        }
        assert_eq!(at(&h), "三");
    }
}

/// Even when a key that joins paragraphs and an Up or Down key arrive in the same frame, the cursor moves to
/// the neighboring line.
#[test]
fn keys_in_one_frame_use_the_new_lines() {
    use pw_model::{Block, BlockAttrs, IdGen, Position, Selection};
    for (key, want) in [(Key::ArrowDown, 2), (Key::ArrowUp, 0), (Key::End, 1)] {
        for mode in [pw_model::Mode::Yokogaki, pw_model::Mode::Genko] {
            let mut m = Document::with_id_gen(IdGen::fixed(1));
            let blocks: Vec<Block> = ["一行目の文", "二行目の文", "三行目の文", "四行目の文"].iter().map(|t| m.new_block(BlockAttrs::new(BlockKind::Paragraph), t)).collect();
            let at = Selection::caret(Position::new(blocks[2].id.clone(), 0));
            let mut d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
            d.mode = mode;
            let mut a = App::new(d.clone(), None);
            a.set_autosave_root(None);
            let mut h = common::show(a, (1000.0, 700.0), 0.25, 2);
            h.state_mut().canvas_mut().set_selection(&d, at);
            h.run_steps(2);
            // In vertical writing, the next line is to the left
            let key = match (mode, key) {
                (pw_model::Mode::Genko, Key::ArrowDown) => Key::ArrowLeft,
                (pw_model::Mode::Genko, Key::ArrowUp) => Key::ArrowRight,
                _ => key,
            };
            // Joins the third line to the second. The lines are then 一, 二三, 四
            for k in [Key::Backspace, key] {
                h.input_mut().events.push(Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
            }
            h.input_mut().events.push(Event::Text("字".into()));
            h.run_steps(3);
            let blocks = h.state().session().doc().blocks();
            assert_eq!(blocks.len(), 3);
            let n = blocks.iter().position(|b| b.text().contains('字')).unwrap();
            assert_eq!(n, want, "{mode:?} {key:?}");
            assert!(!blocks[n].text().starts_with('字'), "{mode:?} {key:?}: {}", blocks[n].text());
        }
    }
}
