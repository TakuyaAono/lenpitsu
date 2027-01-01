//! Permissions and autosave when opening, replacing and recovering documents.

mod common;

use std::path::{Path, PathBuf};

use egui_kittest::kittest::Queryable;
use postword::{App, sample_document};
use pw_core::{AiPolicy, Edit, EditKind};
use pw_model::{Coalesce, Transaction};

struct Tmp(PathBuf);

impl Tmp {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("pw-documents-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn app(root: &Path) -> App {
    postword::lang::set("ja");
    let mut a = App::new(sample_document(), None);
    a.set_autosave_root(Some(root.join("autosave")));
    a
}

/// A person types one character.
fn type_one(a: &mut App) {
    let (s, _) = a.session_and_ai();
    let op = s.doc().insert_text_op(&s.doc().blocks()[0].id.clone(), 0, "あ", &[]);
    s.commit(Transaction { ops: vec![op], ..Transaction::user() }, Coalesce::Never, 0).unwrap();
}

fn set_policy(a: &mut App, id: pw_core::CommandId) {
    a.run(id, &egui::Context::default());
}

#[test]
fn permission_belongs_to_the_document() {
    let t = Tmp::new("policy");
    let (approval, auto) = (t.0.join("承認.epub"), t.0.join("自動.epub"));
    let mut a = app(&t.0);
    a.save_to(&approval).unwrap();
    // Changing only the permission makes an unsaved change too
    set_policy(&mut a, pw_core::ids::AI_AUTO);
    assert!(a.is_dirty());
    a.save_to(&auto).unwrap();
    assert!(!a.is_dirty());
    // It does not carry over to the next document
    a.open_path(&approval);
    assert_eq!(a.ai().policy, AiPolicy::Approval);
    // A file given automatic approval on this PC opens with automatic approval
    a.open_path(&auto);
    assert_eq!(a.ai().policy, AiPolicy::Auto);
    a.replace_document(sample_document(), None);
    assert_eq!(a.ai().policy, AiPolicy::Approval);
    // In the same situation as a file from another PC (no record, or a different location), it opens with
    // approval required and says so
    let moved = t.0.join("もらった.epub");
    std::fs::copy(&auto, &moved).unwrap();
    a.open_path(&moved);
    assert_eq!(a.ai().policy, AiPolicy::Approval);
    assert!(a.message().unwrap().contains("自動承認"), "{:?}", a.message());
    // Permissions that restrict are taken as they are
    set_policy(&mut a, pw_core::ids::AI_READ_ONLY);
    a.save_to(&moved).unwrap();
    a.open_path(&approval);
    a.open_path(&moved);
    assert_eq!(a.ai().policy, AiPolicy::ReadOnly);
    // Turning automatic approval off and saving removes the record too
    a.open_path(&auto);
    set_policy(&mut a, pw_core::ids::AI_APPROVAL);
    a.save_to(&auto).unwrap();
    std::fs::copy(&auto, t.0.join("x.epub")).unwrap();
    assert!(!std::fs::read_to_string(t.0.join("autosave").join("auto-approve.txt")).unwrap_or_default().contains("自動.epub"));
}

/// Moves the location, to pass for the autosave of an ended process.
fn leave_behind(root: &Path, file: &Path) -> PathBuf {
    let dead = root.join("autosave").join("4000000009");
    std::fs::create_dir_all(&dead).unwrap();
    let to = dead.join(file.file_name().unwrap());
    std::fs::rename(file, &to).unwrap();
    to
}

#[test]
fn recovery_keeps_the_only_copy_and_the_permission() {
    let t = Tmp::new("recover");
    let mut a = app(&t.0);
    set_policy(&mut a, pw_core::ids::AI_READ_ONLY);
    type_one(&mut a);
    let file = a.autosave_now().unwrap();
    let left = leave_behind(&t.0, &file);
    let mut b = app(&t.0);
    assert_eq!(b.find_recoverable(), 1);
    // A new copy cannot be written (there is a file with the name of the folder)
    let own = t.0.join("autosave").join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&own);
    std::fs::write(&own, b"x").unwrap();
    b.recover(0).unwrap();
    assert!(b.session().doc().blocks()[0].text().starts_with('あ'));
    assert!(left.is_file(), "ただ 1 つの写しを消した");
    assert_eq!(b.ai().policy, AiPolicy::ReadOnly);
}

/// A recovered document remembers its name, the chosen form of saving and where it was saved.
#[test]
fn recovery_remembers_the_name_the_form_and_the_place() {
    let t = Tmp::new("recover-name");
    let p = t.0.join("手紙.epub");
    let mut a = app(&t.0);
    assert!(a.save_as(&p, true));
    type_one(&mut a);
    let file = a.autosave_now().unwrap();
    let dead = leave_behind(&t.0, &file);
    std::fs::rename(file.with_extension("path"), dead.with_extension("path")).unwrap();
    let mut b = app(&t.0);
    assert_eq!(b.find_recoverable(), 1);
    assert_eq!(b.recoverable()[0].original.as_deref(), Some(p.as_path()));
    b.recover(0).unwrap();
    assert!(b.reflow_only() && b.is_dirty());
    // Where to save is not decided for the user (the original file is not overwritten silently)
    assert_eq!(b.path(), None);
    let h = common::show(b, (1280.0, 800.0), 0.25, 3);
    assert!(h.query_by_label("手紙").is_some(), "題名の帯に、元の名前を出す");
}

/// A recovered document also keeps embedded fonts that are not on this PC when saved again.
#[test]
#[cfg(windows)] // Uses Yu Mincho
fn recovery_keeps_fonts_missing_from_this_pc() {
    use std::io::{Cursor, Read, Write};
    let t = Tmp::new("recover-fonts");
    let (real, missing) = ("Yu Mincho", "Lenpitsu No Such Font");
    let mut a = app(&t.0);
    let d = a.session_and_ai().0.doc_for_ops();
    d.fonts.body = Some(real.into());
    d.embedding = pw_model::FontEmbedding::Chosen;
    d.embed_fonts = vec![real.into()];
    let bytes = pw_export::epub::save(d, &Default::default()).unwrap();
    // Rename a font to get a document with a font that is not on this PC
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let mut data = Vec::new();
        e.read_to_end(&mut data).unwrap();
        if let Ok(s) = std::str::from_utf8(&data) {
            data = s.replace(real, missing).into_bytes();
        }
        w.start_file(e.name().unwrap(), zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
        w.write_all(&data).unwrap();
    }
    let path = t.0.join("a.epub");
    std::fs::write(&path, w.finish().unwrap().into_inner()).unwrap();
    let fonts = |p: &Path| {
        let z = zip::ZipArchive::new(std::fs::File::open(p).unwrap()).unwrap();
        z.file_names().filter(|n| n.as_ref().unwrap().starts_with("shared/fonts/")).count()
    };
    assert!(fonts(&path) > 0);
    a.open_path(&path);
    assert_eq!(a.session().doc().embed_fonts, [missing]);
    type_one(&mut a);
    let file = a.autosave_now().unwrap();
    assert!(fonts(&file) > 0, "自動保存に入っていない");
    leave_behind(&t.0, &file);
    let mut b = app(&t.0);
    assert_eq!(b.find_recoverable(), 1);
    b.recover(0).unwrap();
    let out = t.0.join("b.epub");
    b.save_to(&out).unwrap();
    assert!(fonts(&out) > 0, "復元して保存すると消えた");
}

#[test]
fn failed_autosave_is_tried_again() {
    let t = Tmp::new("autosave");
    let mut a = app(&t.0);
    type_one(&mut a);
    let own = t.0.join("autosave").join(std::process::id().to_string());
    std::fs::create_dir_all(own.parent().unwrap()).unwrap();
    std::fs::write(&own, b"x").unwrap();
    a.autosave_at(100.0);
    a.finish_autosave();
    assert!(a.message().is_some_and(|m| m.contains("自動保存")), "{:?}", a.message());
    // Once it can be written, it is written even without an edit
    std::fs::remove_file(&own).unwrap();
    a.autosave_at(200.0);
    a.finish_autosave();
    assert_eq!(std::fs::read_dir(&own).unwrap().count(), 1);
}

/// Autosave writes on another thread. Saving while it is being written leaves no autosave behind.
#[test]
fn autosave_in_the_background_leaves_nothing_after_saving() {
    let t = Tmp::new("autosave-thread");
    let mut a = app(&t.0);
    type_one(&mut a);
    let own = t.0.join("autosave").join(std::process::id().to_string());
    a.autosave_at(100.0);
    a.save_to(&t.0.join("a.epub")).unwrap();
    assert!(!own.exists(), "保存したあとに自動保存が残った");
    // What was edited while writing is written at the next interval
    type_one(&mut a);
    a.autosave_at(200.0);
    type_one(&mut a);
    a.finish_autosave();
    let file = std::fs::read_dir(&own).unwrap().next().unwrap().unwrap().path();
    let text = |p: &Path| pw_export::load(&std::fs::read(p).unwrap()).unwrap().doc.blocks()[0].text().to_string();
    let first = text(&file);
    a.autosave_at(300.0);
    a.finish_autosave();
    assert_eq!(text(&file), format!("あ{first}"));
}

#[test]
fn proposals_from_another_document_are_refused() {
    let t = Tmp::new("docid");
    let file = t.0.join("a.epub");
    let mut a = app(&t.0);
    a.save_to(&file).unwrap();
    let first = a.ai().doc_id().to_string();
    let block = a.session().doc().blocks()[0].id.clone();
    let propose = |a: &mut App| {
        let (s, ai) = a.session_and_ai();
        let e = vec![Edit::block(block.clone(), EditKind::Replace, "書き換え")];
        let rev = s.doc().rev();
        ai.queue.propose(s, AiPolicy::Approval, Default::default(), "c", rev, e, "", "", 0).unwrap().id().to_string()
    };
    let old = propose(&mut a);
    a.ai_mut().editing = Some((old.clone(), 0, "下書き".into()));
    a.ai_mut().comparing = Some((old.clone(), 0));
    a.open_path(&file);
    assert_ne!(a.ai().doc_id(), first);
    assert!(a.ai().editing.is_none() && a.ai().comparing.is_none());
    assert_ne!(propose(&mut a), old);
}

/// A file changed elsewhere after it was opened or saved is overwritten only after asking.
#[test]
fn a_file_changed_elsewhere_is_not_overwritten_silently() {
    use egui_kittest::kittest::Queryable;
    let t = Tmp::new("changed");
    let file = t.0.join("本.epub");
    app(&t.0).save_to(&file).unwrap();
    let mut a = app(&t.0);
    a.open_path(&file);
    let mut h = egui_kittest::Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), a);
    let save = |h: &mut egui_kittest::Harness<'_, App>| {
        h.state_mut().save_checked(file.clone(), false, None);
        h.run_steps(3);
    };
    let asked = |h: &egui_kittest::Harness<'_, App>| h.query_all_by_label(&pw_i18n::tr("overwrite-changed-title")).next().is_some();
    // If nothing changed, it does not ask. Nor after our own save
    for _ in 0..2 {
        type_one(h.state_mut());
        save(&mut h);
        assert!(!asked(&h));
    }
    // Changed elsewhere
    let mut other = app(&t.0);
    type_one(&mut other);
    other.save_to(&file).unwrap();
    let theirs = std::fs::read(&file).unwrap();
    type_one(h.state_mut());
    save(&mut h);
    assert!(asked(&h));
    assert_eq!(std::fs::read(&file).unwrap(), theirs);
    h.get_by_label(&pw_i18n::tr("confirm-cancel")).click();
    h.run_steps(3);
    assert!(!asked(&h) && h.state().is_dirty());
    assert_eq!(std::fs::read(&file).unwrap(), theirs);
    save(&mut h);
    h.get_by_label(&pw_i18n::tr("overwrite-anyway")).click();
    h.run_steps(3);
    assert_ne!(std::fs::read(&file).unwrap(), theirs);
    assert!(!h.state().is_dirty());
    save(&mut h);
    assert!(!asked(&h));
    // If the file is gone, just write
    std::fs::remove_file(&file).unwrap();
    save(&mut h);
    assert!(!asked(&h) && file.is_file());
}

/// When saving with only the reflowable version, clearing the check box includes no fonts. If it is left
/// checked, nothing changes.
#[test]
fn the_check_also_counts_for_reflow_only() {
    use pw_model::FontEmbedding::{Auto, Chosen, Never};
    let mut a = App::new(pw_model::Document::new(), None);
    a.set_autosave_root(None);
    for (was, on, now) in [(Chosen, false, Never), (Chosen, true, Chosen), (Auto, false, Never), (Auto, true, Auto), (Never, false, Never), (Never, true, Never)] {
        a.session_and_ai().0.doc_for_ops().embedding = was;
        a.take_font_check(true, on);
        assert_eq!(a.session().doc().embedding, now, "{was:?} {on}");
    }
}

/// The check box of "Save as" becomes the setting of the document and stays. What the user chose does not
/// change if it is left checked.
#[test]
fn the_save_dialog_decides_whether_fonts_go_in() {
    use pw_model::FontEmbedding::{Auto, Chosen, Never};
    let mut a = App::new(pw_model::Document::new(), None);
    a.set_autosave_root(None);
    let to = std::env::temp_dir().join(format!("pw-save-check-{}.epub", std::process::id()));
    // On PCs with many fonts, saving takes time and is moved to the next frame
    let save = |a: &mut App| {
        a.set_last_save_secs(0.0);
        a.save_checked(to.clone(), false, None);
    };
    for (was, on, now) in [(Auto, true, Auto), (Auto, false, Never), (Never, false, Never), (Never, true, Auto), (Chosen, true, Chosen), (Chosen, false, Never)] {
        a.session_and_ai().0.doc_for_ops().embedding = was;
        a.embed_on_save(on);
        save(&mut a);
        let doc = pw_export::load(&std::fs::read(&to).unwrap()).unwrap().doc;
        assert_eq!(doc.embedding, now, "{was:?} {on}");
    }
    std::fs::remove_file(&to).unwrap();
}
