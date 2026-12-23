//! Permissions and autosave when opening, replacing and recovering documents.

use std::path::{Path, PathBuf};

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

#[test]
fn failed_autosave_is_tried_again() {
    let t = Tmp::new("autosave");
    let mut a = app(&t.0);
    type_one(&mut a);
    let own = t.0.join("autosave").join(std::process::id().to_string());
    std::fs::create_dir_all(own.parent().unwrap()).unwrap();
    std::fs::write(&own, b"x").unwrap();
    a.autosave_at(100.0);
    assert!(a.message().is_some_and(|m| m.contains("自動保存")), "{:?}", a.message());
    // Once it can be written, it is written even without an edit
    std::fs::remove_file(&own).unwrap();
    a.autosave_at(200.0);
    assert_eq!(std::fs::read_dir(&own).unwrap().count(), 1);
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
