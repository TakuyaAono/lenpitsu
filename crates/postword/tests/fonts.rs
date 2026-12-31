//! Fonts: the list of fonts in use and replacing them, base fonts, and fonts not on this PC.
#![cfg(windows)]

mod common;

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_core::command::ids;
use pw_i18n::{t, tr};
use pw_model::{BaseFonts, BlockKind, Document, MarkKind, Session};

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

/// 1 heading and 2 paragraphs. 「例の明朝 Pro」 (not on this PC) in 3 places, 2 of them in the same paragraph.
fn sample() -> Document {
    let mut s = Session::new(Document::new());
    let sel = pw_canvas::edit::select_all(s.doc());
    pw_canvas::edit::insert_text(&mut s, &sel, "春の図書室\n窓ぎわの席で、読みかけの本を開いた。\n雨の音が遠くなる。", &[], 0).unwrap();
    let ids: Vec<_> = s.doc().blocks().iter().map(|b| b.id.clone()).collect();
    let first = pw_model::Selection::caret(pw_model::Position::new(ids[0].clone(), 0));
    pw_canvas::edit::set_kind(&mut s, &first, BlockKind::Heading(1), 0).unwrap();
    let mut d = s.doc().clone();
    for (i, r) in [(1, 0..3), (1, 7..10), (2, 0..1)] {
        let op = d.set_mark_op(&ids[i], r, MarkKind::Font("例の明朝 Pro".into()), true).unwrap();
        d.apply_op(&op).unwrap();
    }
    d
}

fn marked(h: &Harness<'_, App>, name: &str) -> usize {
    let k = MarkKind::Font(name.into());
    h.state().session().doc().blocks().iter().flat_map(|b| b.marks().iter()).filter(|m| m.kind == k).count()
}

/// Reports a font not on this PC, replaces every use from the list, and reverts in one undo.
#[test]
fn missing_font_is_reported_and_replaced_in_one_undo() {
    let mut h = harness(sample());
    h.get_by_label(&tr("font-notice-open")).click();
    h.run_steps(4);
    assert!(h.query_by_label(&tr("font-notice-open")).is_none(), "お知らせは消える");
    // Open the row of the font not on this PC
    h.get_by_label("例の明朝 Pro");
    h.get_by_label(&t!("font-use-text", count = 3));
    h.get_all_by_label(&tr("font-replace")).nth(2).unwrap().click();
    h.run_steps(4);
    h.get_by_label(&t!("font-place", at = 1, count = 3));
    h.get_by_label(&tr("font-place-next")).click();
    h.run_steps(3);
    h.get_by_label(&t!("font-place", at = 2, count = 3));
    // The cursor moves to that place
    assert_eq!(h.state().canvas().selection().focus.offset, 7);
    // Choose the replacement
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, &tr("font-replace-with")).click();
    h.run_steps(4);
    h.event(egui::Event::Text("yu min".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    h.get_by_label(&t!("font-replace-count", count = 3)).click();
    h.run_steps(4);
    assert_eq!((marked(&h, "例の明朝 Pro"), marked(&h, "Yu Mincho")), (0, 3));
    assert!(h.state().message().unwrap().contains("3 か所"), "{:?}", h.state().message());
    run(&mut h, ids::UNDO);
    assert_eq!((marked(&h, "例の明朝 Pro"), marked(&h, "Yu Mincho")), (3, 0));
}

/// Replacing a base font changes the document settings, and undo reverts both together.
#[test]
fn replacing_a_base_font_changes_the_document_setting() {
    let mut h = harness(sample());
    run(&mut h, ids::USED_FONTS);
    h.get_all_by_label(&tr("font-replace")).next().unwrap().click();
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, &tr("font-replace-with")).click();
    h.run_steps(4);
    h.event(egui::Event::Text("yu min".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    // It has the same name as "Replace" on the ribbon, so press the later one
    h.get_all_by_label(&tr("font-replace-all")).last().unwrap().click();
    h.run_steps(4);
    assert_eq!(h.state().session().doc().fonts, BaseFonts { body: Some("Yu Mincho".into()), ..Default::default() });
    assert!(h.state().is_dirty());
    run(&mut h, ids::UNDO);
    assert_eq!(h.state().session().doc().fonts, BaseFonts::default());
    assert_eq!(marked(&h, "例の明朝 Pro"), 3);
}

/// Only one of this and "AI proposals" is shown.
#[test]
fn fonts_and_proposals_share_the_right_side() {
    let mut h = harness(sample());
    run(&mut h, ids::VIEW_PROPOSALS);
    assert!(h.query_by_label(&tr("font-panel-title")).is_none());
    run(&mut h, ids::USED_FONTS);
    h.get_by_label(&tr("font-panel-title"));
    assert!(h.query_by_label(&tr("panel-empty")).is_none());
    run(&mut h, ids::VIEW_PROPOSALS);
    h.get_by_label(&tr("panel-empty"));
    assert!(h.query_by_label(&tr("font-panel-title")).is_none());
}

/// "Fonts" in the document settings. Esc in the list does not close the window; "OK" puts it into the
/// document, and it survives saving and reopening.
#[test]
fn base_fonts_are_set_in_the_document_settings() {
    let mut h = harness(Document::new());
    let dir = std::env::temp_dir().join(format!("pw-fonts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.epub");
    h.state_mut().save_to(&path).unwrap();
    let open = |h: &mut Harness<'_, App>| {
        h.get_by_role_and_label(egui::accesskit::Role::ComboBox, &tr("doc-fonts-body")).click();
        h.run_steps(4);
    };
    run(&mut h, ids::FONTS);
    open(&mut h);
    h.key_press(Key::Escape);
    h.run_steps(3);
    open(&mut h);
    h.event(egui::Event::Text("游ゴ".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().session().doc().fonts, BaseFonts::default(), "まだ入らない");
    h.get_by_label(&tr("doc-settings-apply")).click();
    h.run_steps(4);
    let want = BaseFonts { body: Some("Yu Gothic".into()), ..Default::default() };
    assert_eq!(h.state().session().doc().fonts, want);
    assert!(h.state().is_dirty());
    let before = std::fs::read(&path).unwrap();
    h.state_mut().save_to(&path).unwrap();
    assert_ne!(before, std::fs::read(&path).unwrap());
    h.state_mut().open_path(&path);
    h.run_steps(3);
    assert_eq!(h.state().session().doc().fonts, want);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// "Choose fonts to include". A font not on this PC is replaced and embedded together; "Cancel" changes
/// nothing.
#[test]
fn fonts_to_embed_are_chosen_and_replaced_together() {
    let mut h = harness(sample());
    let before = h.state().session().doc().clone();
    let pick = |h: &mut Harness<'_, App>| {
        run(h, ids::USED_FONTS);
        h.get_by_label(&tr("font-embed-open")).click();
        h.run_steps(4);
        h.get_by_label(&tr("font-embed-none"));
        h.get_by_label(&tr("font-embed-missing"));
        // "Replace…" in the window (the list behind has the same name)
        h.get_all_by_label(&tr("font-replace")).last().unwrap().click();
        h.run_steps(4);
        h.event(egui::Event::Text("Yu Min".into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(4);
        h.get_by_label(&tr("font-embed-part-replace"));
    };
    pick(&mut h);
    h.get_all_by_label(&tr("doc-settings-cancel")).last().unwrap().click();
    h.run_steps(3);
    assert_eq!(marked(&h, "例の明朝 Pro"), 3);
    assert!(!h.state().is_dirty());
    run(&mut h, ids::USED_FONTS);

    pick(&mut h);
    h.get_by_label(&tr("doc-settings-apply")).click();
    h.run_steps(4);
    assert!(h.query_by_label(&tr("font-embed-title")).is_none());
    let doc = h.state().session().doc();
    assert_eq!(doc.embed_fonts, ["Yu Mincho"]);
    assert_eq!(marked(&h, "例の明朝 Pro"), 0);
    assert_eq!(marked(&h, "Yu Mincho"), 3);
    assert!(h.state().is_dirty());
    run(&mut h, ids::UNDO);
    assert_eq!(h.state().session().doc().blocks(), before.blocks());
}

/// The row tells that the font for Latin letters and digits paired by "Automatic" is included too. A font
/// chosen by name has no pair.
#[test]
fn the_latin_partner_is_named_beside_the_body_font() {
    let book = pw_export::fonts::book();
    let doc = common::paragraphs(&["本文 abc 123。"]);
    let Some((a, b)) = book.body(pw_export::typeset::Typeset::of_doc(&doc), &doc.fonts, 400) else { return };
    if a.font.family == b.font.family {
        return;
    }
    let named = book.family(&b.font.family).unwrap().names.last().unwrap().clone();
    let count = |doc: Document| {
        let mut h = harness(doc);
        run(&mut h, ids::USED_FONTS);
        h.get_by_label(&tr("font-embed-open")).click();
        h.run_steps(4);
        let texts = [t!("font-embed-with", font = named.as_str()), t!("font-embed-with-same", font = named.as_str())];
        texts.iter().map(|x| h.query_all_by_label(x).count()).sum::<usize>()
    };
    assert_eq!(count(doc.clone()), 1, "{named}");
    let mut doc = doc;
    doc.fonts.body = Some(a.font.family.clone());
    assert_eq!(count(doc), 0);
}

/// When opened from the document settings, nothing reaches the document until "OK" in the settings window.
#[test]
fn embedding_from_the_document_settings_waits_for_apply() {
    let mut doc = sample();
    doc.fonts.body = Some("Yu Mincho".into());
    let mut h = harness(doc);
    let choose = |h: &mut Harness<'_, App>| {
        run(h, ids::FONTS);
        for key in ["embed-change", "embed-choose", "font-embed-open"] {
            h.get_by_label(&tr(key)).click();
            h.run_steps(4);
        }
        h.get_by_label(&tr("font-embed-all")).click();
        h.run_steps(2);
        h.get_all_by_label(&tr("doc-settings-apply")).last().unwrap().click();
        h.run_steps(4);
        assert!(h.query_by_label(&tr("font-embed-title")).is_none());
        assert!(h.query_by_label(&tr("font-embed-none")).is_none());
        assert!(h.state().session().doc().embed_fonts.is_empty(), "まだ入らない");
    };
    choose(&mut h);
    h.get_by_label(&tr("doc-settings-cancel")).click();
    h.run_steps(3);
    assert!(h.state().session().doc().embed_fonts.is_empty());
    choose(&mut h);
    h.get_by_label(&tr("doc-settings-apply")).click();
    h.run_steps(3);
    assert!(!h.state().session().doc().embed_fonts.is_empty());
    assert!(h.state().is_dirty());
}

/// A title and author that changed while the window was open are not reverted when the user did not touch
/// them.
#[test]
fn settings_do_not_put_back_a_title_changed_meanwhile() {
    let mut h = harness(Document::new());
    h.state_mut().set_document_title("前の題名");
    run(&mut h, ids::FONTS);
    h.state_mut().set_document_title("AI の題名");
    h.state_mut().set_document_author("新しい作者");
    h.run_steps(2);
    h.get_by_label(&tr("doc-settings-apply")).click();
    h.run_steps(4);
    let m = &h.state().session().doc().meta;
    assert_eq!((m.title.as_str(), m.author.as_str()), ("AI の題名", "新しい作者"));
}

/// In English documents, fonts with Latin letters only can be chosen as the base font too. "Automatic" picks
/// one suited to English.
#[test]
fn english_documents_can_use_latin_fonts() {
    if pw_export::fonts::book().get("Georgia", 400).is_none() {
        return;
    }
    let mut d = sample();
    d.meta.language = "en".into();
    let mut h = harness(d);
    run(&mut h, ids::FONTS);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, &tr("doc-fonts-body")).click();
    h.run_steps(4);
    h.event(egui::Event::Text("Georgia".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    h.get_by_label(&tr("doc-settings-apply")).click();
    h.run_steps(4);
    assert_eq!(h.state().session().doc().fonts.body.as_deref(), Some("Georgia"));
}
