//! Checks from the screen that documents are not lost, and the permissions and approval of the AI (places
//! where a break used to go unnoticed).

mod common;

use std::path::{Path, PathBuf};

use egui::{ViewportCommand, ViewportEvent, ViewportId};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::ai::PanelAction;
use postword::{App, sample_document};
use pw_core::EditState::{self, Accepted as Y, Pending as W, Rejected as N, Reverted as R};
use pw_core::{AiPolicy, DeleteGuard, Edit, EditKind, ids};
use pw_i18n::tr;
use pw_model::{Coalesce, Transaction};

fn root(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pw-safety-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn app(root: &Path) -> App {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let mut doc = sample_document();
    // The font warning when saving is not checked here
    doc.embedding = pw_model::FontEmbedding::Never;
    let mut a = App::new(doc, None);
    a.set_autosave_root(Some(root.join("autosave")));
    a
}

/// Adds characters at the start of the first paragraph (makes an unsaved change).
fn type_one(a: &mut App, c: &str) {
    let (s, _) = a.session_and_ai();
    let op = s.doc().insert_text_op(&s.doc().blocks()[0].id.clone(), 0, c, &[]);
    s.commit(Transaction { ops: vec![op], ..Transaction::user() }, Coalesce::Never, 0).unwrap();
}

fn show<'a>(a: App) -> Harness<'a, App> {
    // A height at which the whole list on the right is visible without scrolling
    common::show(a, (1280.0, 1600.0), 0.25, 3)
}

fn run(h: &mut Harness<'_, App>, c: pw_core::CommandId) {
    let ctx = h.ctx.clone();
    h.state_mut().run(c, &ctx);
    h.run_steps(3);
}

fn click(h: &mut Harness<'_, App>, key: &str) {
    h.get_by_label(&tr(key)).click();
    h.run_steps(3);
}

fn shows(h: &Harness<'_, App>, key: &str) -> bool {
    h.query_all_by_label(&tr(key)).next().is_some()
}

fn first(a: &App) -> &str {
    a.session().doc().blocks()[0].text()
}

/// A document where 「あ」 was typed after saving. The folder, the file and the screen.
fn saved_and_changed(name: &str) -> (PathBuf, PathBuf, Harness<'static, App>) {
    let r = root(name);
    let p = r.join("x").join("a.epub");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let mut a = app(&r);
    assert!(a.save_as(&p, false));
    type_one(&mut a, "あ");
    (r, p, show(a))
}

/// Replaces the file with a folder so that it can no longer be saved.
fn block_saving(p: &Path) {
    std::fs::remove_file(p).unwrap();
    std::fs::create_dir(p).unwrap();
    std::fs::write(p.join("x"), b"x").unwrap();
}

/// Acts as if the close button was pressed, and looks at the request that comes back.
fn close(h: &mut Harness<'_, App>) -> Vec<ViewportCommand> {
    h.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.push(ViewportEvent::Close);
    h.step();
    let out = h.output().viewport_output[&ViewportId::ROOT].commands.clone();
    h.run_steps(2);
    out
}

/// If "save and make a new one" or "save and close" cannot save, the document is not discarded and nothing
/// closes.
#[test]
fn a_failed_save_keeps_the_document() {
    let (_, p, mut h) = saved_and_changed("fail");
    // It is no longer what was opened, so overwriting is confirmed first
    block_saving(&p);
    run(&mut h, ids::NEW);
    click(&mut h, "confirm-save-new");
    click(&mut h, "overwrite-anyway");
    assert!(first(h.state()).starts_with('あ') && h.state().is_dirty() && h.state().path() == Some(p.as_path()));
    // When the whole destination folder is gone (overwriting is not confirmed)
    std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    run(&mut h, ids::NEW);
    click(&mut h, "confirm-save-new");
    assert!(first(h.state()).starts_with('あ') && h.state().is_dirty());
    assert!(close(&mut h).contains(&ViewportCommand::CancelClose));
    click(&mut h, "confirm-save-close");
    let out = h.output().viewport_output[&ViewportId::ROOT].commands.clone();
    assert!(!out.contains(&ViewportCommand::Close), "{out:?}");
    assert!(close(&mut h).contains(&ViewportCommand::CancelClose), "まだ保存していない");
}

/// "Save and make a new one" goes on after saving. "Cancel" does nothing.
#[test]
fn saving_goes_on_only_after_the_file_is_written() {
    let (_, p, mut h) = saved_and_changed("ok");
    let old = std::fs::read(&p).unwrap();
    // Opening also confirms first
    for (c, save) in [(ids::OPEN, "confirm-save-open"), (ids::NEW, "confirm-save-new")] {
        run(&mut h, c);
        assert!(shows(&h, save));
        click(&mut h, "confirm-cancel");
        assert!(!shows(&h, save) && first(h.state()).starts_with('あ'));
    }
    assert_eq!(std::fs::read(&p).unwrap(), old);
    run(&mut h, ids::NEW);
    click(&mut h, "confirm-save-new");
    assert!(h.state().path().is_none() && !first(h.state()).starts_with('あ'));
    let l = pw_export::load(&std::fs::read(&p).unwrap()).unwrap();
    assert!(l.doc.blocks()[0].text().starts_with('あ'));
}

/// Whether overwriting a file changed elsewhere or a file with things that would be lost, it does not go on
/// if it cannot save.
#[test]
fn a_failed_overwrite_keeps_the_document() {
    let r = root("lossy");
    let p = r.join("a.epub");
    app(&r).save_to(&p).unwrap();
    let with_aside = common::rewrite_epub(&std::fs::read(&p).unwrap(), |name, s| {
        if name.ends_with("ch-001.xhtml") { s.replace("</body>", "<aside><p>注</p></aside></body>") } else { s }
    });
    std::fs::write(&p, with_aside).unwrap();
    let mut a = app(&r);
    a.open_path(&p);
    type_one(&mut a, "あ");
    let mut h = show(a);
    block_saving(&p);
    run(&mut h, ids::NEW);
    click(&mut h, "confirm-save-new");
    assert!(shows(&h, "overwrite-changed-title"));
    click(&mut h, "overwrite-anyway");
    assert!(shows(&h, "overwrite-title"));
    click(&mut h, "overwrite-anyway");
    assert!(!shows(&h, "overwrite-title"));
    assert!(first(h.state()).starts_with('あ') && h.state().is_dirty());
    // Leaves no half-written file
    let left: Vec<_> = std::fs::read_dir(&r).unwrap().flatten().map(|f| f.file_name()).filter(|n| n.to_string_lossy().ends_with(".tmp")).collect();
    assert!(left.is_empty(), "{left:?}");
}

/// The close button is stopped if there are unsaved changes or half-typed characters in the furigana window.
/// If there is nothing, it is not stopped.
#[test]
fn closing_is_stopped_while_something_would_be_lost() {
    let (_, p, mut h) = saved_and_changed("close");
    assert!(close(&mut h).contains(&ViewportCommand::CancelClose));
    assert!(shows(&h, "confirm-save-close"));
    click(&mut h, "confirm-cancel");
    assert!(h.state_mut().save_as(&p, false));
    assert!(!close(&mut h).contains(&ViewportCommand::CancelClose));

    let id = h.state().session().doc().blocks()[0].id.clone();
    let at = |o| pw_model::Position::new(id.clone(), o);
    let doc = h.state().session().doc().clone();
    h.state_mut().canvas_mut().set_selection(&doc, pw_model::Selection { anchor: at(0), focus: at(1) });
    run(&mut h, ids::INSERT_RUBY);
    h.event(egui::Event::Text("よみ".into()));
    h.run_steps(2);
    assert!(close(&mut h).contains(&ViewportCommand::CancelClose), "打ちかけのふりがな");
}

#[test]
fn an_unreadable_file_leaves_the_document() {
    let (r, p, mut h) = saved_and_changed("bad");
    let bad = r.join("bad.epub");
    std::fs::write(&bad, b"x").unwrap();
    h.state_mut().open_path(&bad);
    assert!(first(h.state()).starts_with('あ') && h.state().path() == Some(p.as_path()));
}

/// Writes to another file and then swaps it in, so that the original remains even if it ends while writing.
#[test]
fn saving_replaces_the_file_in_one_step() {
    let (r, p, mut h) = saved_and_changed("atomic");
    let old = std::fs::read(&p).unwrap();
    // Another name for the same contents. If the original were written directly, this would change too
    let twin = r.join("twin.epub");
    std::fs::hard_link(&p, &twin).unwrap();
    h.state_mut().save_to(&p).unwrap();
    assert_ne!(std::fs::read(&p).unwrap(), old);
    assert_eq!(std::fs::read(&twin).unwrap(), old);
}

/// Autosave works every 30 seconds just by running the screen.
#[test]
fn the_screen_starts_autosave() {
    let (r, _, mut h) = saved_and_changed("auto");
    let own = r.join("autosave").join(std::process::id().to_string());
    let files = |h: &mut Harness<'_, App>| {
        h.run_steps(2);
        h.state_mut().finish_autosave();
        std::fs::read_dir(&own).map(|d| d.flatten().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "epub"))).ok().flatten()
    };
    let text = |p: &Path| pw_export::load(&std::fs::read(p).unwrap()).unwrap().doc.blocks()[0].text().to_string();
    h.state_mut().pass_time(20.0);
    assert_eq!(files(&mut h), None, "まだ 30 秒たっていない");
    h.state_mut().pass_time(11.0);
    let f = files(&mut h).expect("30 秒たっても自動保存がない");
    assert!(text(&f).starts_with('あ'));
    // Even with continued typing, it does not write until the next 30 seconds
    type_one(h.state_mut(), "い");
    h.state_mut().pass_time(20.0);
    assert!(text(&files(&mut h).unwrap()).starts_with('あ'));
    h.state_mut().pass_time(11.0);
    assert!(text(&files(&mut h).unwrap()).starts_with("いあ"));
    // Also kept when only the paper was changed
    let page = h.state().session().doc().page_setup().rotated();
    h.state_mut().set_page_setup(page);
    h.state_mut().pass_time(31.0);
    let f = files(&mut h).unwrap();
    assert_eq!(pw_export::load(&std::fs::read(&f).unwrap()).unwrap().doc.page_setup(), page);
}

/// Even if you type and switch to another window at once (nothing would be drawn if nothing happens), it is
/// drawn when it is time to autosave.
#[test]
fn autosave_comes_without_the_focus() {
    let (_, _, mut h) = saved_and_changed("away");
    h.input_mut().focused = false;
    h.event(egui::Event::WindowFocused(false));
    h.state_mut().pass_time(20.0);
    h.run_steps(3);
    let next = h.output().viewport_output[&ViewportId::ROOT].repaint_delay;
    assert!((5.0..=10.0).contains(&next.as_secs_f64()), "{next:?}");
}

/// A setting changed with the check box of "Save as" goes back if the document could not be saved.
#[test]
fn the_check_is_undone_when_not_saved() {
    let (r, _, mut h) = saved_and_changed("check");
    let was = h.state().session().doc().embedding;
    h.state_mut().choose_embedding(was == pw_model::FontEmbedding::Never);
    assert_ne!(h.state().session().doc().embedding, was);
    h.state_mut().save_checked(r.join("no/such/a.epub"), false, None);
    h.run_steps(3);
    assert_eq!(h.state().session().doc().embedding, was);
}

/// Even if the close button is pressed while the window confirming an overwrite is shown, the setting changed
/// with the check box of the save dialog goes back.
#[test]
fn the_check_is_undone_when_closing_instead() {
    let (_, p, mut h) = saved_and_changed("check-close");
    let was = h.state().session().doc().embedding;
    h.state_mut().take_font_check(false, was == pw_model::FontEmbedding::Never);
    assert_ne!(h.state().session().doc().embedding, was);
    std::fs::write(&p, b"other").unwrap();
    h.state_mut().save_checked(p.clone(), false, None);
    h.run_steps(3);
    assert!(shows(&h, "overwrite-changed-title"));
    assert!(close(&mut h).contains(&ViewportCommand::CancelClose));
    click(&mut h, "confirm-cancel");
    assert_eq!(h.state().session().doc().embedding, was);
    assert!(!shows(&h, "overwrite-changed-title"));
}

/// Pressing the close button while the "Add fonts" window is open leaves only the confirmation window.
#[test]
fn closing_puts_away_the_font_window() {
    let (r, _, mut h) = saved_and_changed("font-window");
    h.state_mut().set_font_dir(Some(r.join("fonts")));
    h.state_mut().open_font_get();
    h.run_steps(3);
    assert!(shows(&h, "font-get-title"));
    close(&mut h);
    assert!(shows(&h, "confirm-save-close"));
    click(&mut h, "confirm-cancel");
    assert!(!shows(&h, "font-get-title"));
}

/// If a setting was changed, autosaved and changed back before closing, no autosaved file stays. If it is
/// still changed, the file stays, also while asking.
#[test]
fn autosave_goes_when_closing_an_unchanged_document() {
    let r = root("undone");
    let p = r.join("a.epub");
    let mut a = app(&r);
    assert!(a.save_as(&p, false));
    let mut h = show(a);
    let own = r.join("autosave").join(std::process::id().to_string());
    let was = h.state().session().doc().page_setup();
    h.state_mut().set_page_setup(was.rotated());
    let file = h.state_mut().autosave_now().unwrap();
    assert!(close(&mut h).contains(&ViewportCommand::CancelClose));
    assert!(file.is_file(), "まだ保存していない");
    click(&mut h, "confirm-cancel");
    assert!(file.is_file());
    h.state_mut().set_page_setup(was);
    assert!(!h.state().is_dirty());
    assert!(!close(&mut h).contains(&ViewportCommand::CancelClose));
    assert!(!own.exists());
}

/// Makes an autosave left by a Lenpitsu that crashed earlier. `n` is the number of a process that is no
/// longer running.
fn left(root: &Path, n: u32, c: &str, saved: Option<&Path>) -> PathBuf {
    let mut a = app(root);
    if let Some(p) = saved {
        a.open_path(p);
    }
    type_one(&mut a, c);
    let f = a.autosave_now().unwrap();
    let dead = root.join("autosave").join(n.to_string());
    std::fs::rename(f.parent().unwrap(), &dead).unwrap();
    dead.join(f.file_name().unwrap())
}

#[test]
fn recovery_does_not_replace_unsaved_work() {
    let r = root("dirty");
    let f = left(&r, 4_000_000_009, "い", None);
    let mut b = app(&r);
    type_one(&mut b, "あ");
    assert_eq!(b.find_recoverable(), 1);
    assert!(b.recover(0).is_err());
    assert!(first(&b).starts_with('あ') && f.is_file());
}

/// An autosaved file left by an earlier Lenpitsu with the same number is neither deleted nor overwritten when
/// the same document is opened and "Later" is chosen. Recovery does not delete it either when the new copy
/// cannot be written.
#[test]
fn leftovers_under_our_own_number_are_safe() {
    let r = root("same-number");
    let p = r.join("a.epub");
    assert!(app(&r).save_as(&p, false));
    let own = r.join("autosave").join(std::process::id().to_string());
    let old = left(&r, 4_000_000_009, "い", Some(&p));
    std::fs::create_dir_all(&own).unwrap();
    // With the same name as a place it wrote itself it would look like its own, so use a copy with the number
    // of another document
    let text = std::fs::read(&old).unwrap();
    let id = "00000000-0000-4000-8000-00000000000a";
    let made = common::rewrite_epub(&text, |_, s| s.replace(old.file_stem().unwrap().to_str().unwrap(), id));
    let file = own.join(format!("{id}.epub"));
    std::fs::write(&file, &made).unwrap();
    std::fs::write(file.with_extension("path"), p.to_str().unwrap()).unwrap();
    std::fs::remove_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&p, common::rewrite_epub(&std::fs::read(&p).unwrap(), |_, s| s.replace(old.file_stem().unwrap().to_str().unwrap(), id))).unwrap();

    let mut b = app(&r);
    b.open_path(&p);
    assert_eq!(b.find_recoverable(), 1);
    // After "Later", write, autosave and save
    type_one(&mut b, "う");
    let now = b.autosave_now().unwrap();
    assert_ne!(now, file);
    assert_eq!(std::fs::read(&file).unwrap(), made);
    assert_eq!(b.autosave_now().unwrap(), now, "自分のものは上書きする");
    assert!(b.save_as(&p, false));
    assert!(!now.exists());
    assert_eq!(std::fs::read(&file).unwrap(), made);
    assert_eq!(b.find_recoverable(), 1, "次に探しても見つかる");
    // Recovery writes a copy before deleting
    let mut c = app(&r);
    c.open_path(&p);
    c.find_recoverable();
    c.recover(0).unwrap();
    assert!(first(&c).starts_with('い'), "{}", first(&c));
    assert!(!file.exists() && c.autosave_now().unwrap().is_file());
}

/// Even if the clock of the PC went back, the autosaved files of a running Lenpitsu do not count as left by a
/// crash. Those of another program with the same number are found.
#[test]
fn a_running_lenpitsu_is_not_taken_for_a_crash() {
    let r = root("clock");
    let sleep = |mut c: std::process::Command| c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
    let mut same = std::process::Command::new(std::env::current_exe().unwrap());
    same.args(["--ignored", "--exact", "wait_for_a_while"]);
    let mut other = std::process::Command::new(if cfg!(windows) { "ping" } else { "sleep" });
    if cfg!(windows) {
        other.args(["-n", "30", "127.0.0.1"]);
    } else {
        other.arg("30");
    }
    for (c, found) in [(same, 0), (other, 1)] {
        let mut child = sleep(c);
        let f = left(&r, child.id(), "い", None);
        // As if written 1 hour before the start
        let t = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::File::options().write(true).open(&f).unwrap().set_modified(t).unwrap();
        let n = app(&r).find_recoverable();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(n, found);
        assert_eq!(app(&r).find_recoverable(), 1, "終われば見つかる");
        std::fs::remove_dir_all(f.parent().unwrap()).unwrap();
    }
}

/// Used by the test above in place of a running Lenpitsu.
#[test]
#[ignore = "待つだけ"]
fn wait_for_a_while() {
    std::thread::sleep(std::time::Duration::from_secs(30));
}

/// With two of them, recovers or discards the one on the row that was pressed. The other is not deleted.
#[test]
fn the_recovery_window_acts_on_the_row_you_press() {
    for discard in [false, true] {
        let r = root(if discard { "rows-discard" } else { "rows" });
        let files = [left(&r, 4_000_000_009, "い", None), left(&r, 4_000_000_008, "う", None)];
        let mut b = app(&r);
        assert_eq!(b.find_recoverable(), 2);
        let second = b.recoverable()[1].file.clone();
        let (c, other) = if second == files[0] { ('い', &files[1]) } else { ('う', &files[0]) };
        let mut h = show(b);
        let press = |h: &mut Harness<'_, App>, key: &str| {
            let mut at: Vec<_> = h.query_all_by_label(&tr(key)).map(|n| n.rect().center()).collect();
            at.sort_by(|a, b| a.y.total_cmp(&b.y));
            let p = *at.last().unwrap();
            h.hover_at(p);
            h.run_steps(1);
            h.drag_at(p);
            h.run_steps(1);
            h.drop_at(p);
            h.run_steps(3);
        };
        if discard {
            press(&mut h, "recover-discard");
            assert!(second.is_file(), "確かめるまで消さない");
            press(&mut h, "recover-discard");
            assert!(!second.exists() && other.is_file());
            assert_eq!(h.state().recoverable().len(), 1);
        } else {
            press(&mut h, "recover-restore");
            assert!(first(h.state()).starts_with(c), "{}", first(h.state()));
            assert!(other.is_file(), "残りは次に起動したときに知らせる");
        }
    }
}

/// In a recovered document too, what would be lost by overwriting the original file is confirmed.
#[test]
fn recovery_still_warns_about_what_an_overwrite_loses() {
    let r = root("recover-lossy");
    let p = r.join("a.epub");
    app(&r).save_to(&p).unwrap();
    let foreign = common::rewrite_epub(&std::fs::read(&p).unwrap(), |name, s| {
        if name.ends_with("ch-001.xhtml") { s.replace("</body>", "<aside><p>注</p></aside></body>") } else { s }
    });
    std::fs::write(&p, &foreign).unwrap();
    left(&r, 4_000_000_009, "い", Some(&p));
    let mut b = app(&r);
    assert_eq!(b.find_recoverable(), 1);
    b.recover(0).unwrap();
    let mut h = show(b);
    h.state_mut().save_checked(p.clone(), false, None);
    h.run_steps(3);
    assert!(shows(&h, "overwrite-title"));
    assert_eq!(std::fs::read(&p).unwrap(), foreign);
}

/// The overwrite confirmation lists what would be lost by kind.
#[test]
fn an_overwrite_names_what_is_lost() {
    let r = root("names");
    let p = r.join("a.epub");
    app(&r).save_to(&p).unwrap();
    let bytes = std::fs::read(&p).unwrap();
    // Math that cannot be read, and a second paragraph in a list item
    let cases = [
        ("loss-math", "<p>x<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mi>x</mi></math></p>"),
        ("loss-format", "<ul><li><p>一</p><p>二</p></li></ul>"),
    ];
    for (key, add) in cases {
        let made = common::rewrite_epub(&bytes, |name, s| if name.ends_with("ch-001.xhtml") { s.replace("</body>", &format!("{add}</body>")) } else { s });
        assert_named(&r, &p, &made, key);
    }
    // Appearance settings added by other software
    let item = "<item id=\"extra\" href=\"css/extra.css\" media-type=\"text/css\"/></manifest>";
    let styled = common::rewrite_epub(&bytes, |name, s| if name == "flow/package.xml" { s.replace("</manifest>", item) } else { s });
    assert_named(&r, &p, &styled, "loss-style");
}

fn assert_named(r: &Path, p: &Path, made: &[u8], key: &str) {
    std::fs::write(p, made).unwrap();
    let mut a = app(r);
    a.open_path(p);
    let mut h = show(a);
    h.state_mut().save_checked(p.to_path_buf(), false, None);
    h.run_steps(3);
    assert!(h.query_by_label(&format!("・ {}", tr(key))).is_some(), "{key}: {:?}", h.state().message());
}

/// Automatic approval is trusted only for the very document it was chosen for on this PC. Another document
/// put in the same place is not trusted.
#[test]
fn trust_belongs_to_the_document_and_the_place() {
    let r = root("trust");
    let (p, q) = (r.join("a.epub"), r.join("b.epub"));
    let mut a = app(&r);
    a.ai_mut().policy = AiPolicy::Auto;
    a.save_to(&p).unwrap();
    let mut other = app(&r);
    other.ai_mut().policy = AiPolicy::Auto;
    other.save_to(&q).unwrap();
    let opened = |from: &Path| {
        let mut a = app(&r);
        a.open_path(from);
        a.ai().policy
    };
    assert_eq!((opened(&p), opened(&q)), (AiPolicy::Auto, AiPolicy::Auto));
    std::fs::copy(&q, &p).unwrap();
    assert_eq!(opened(&p), AiPolicy::Approval, "別の文書");
    let moved = r.join("c.epub");
    std::fs::copy(&q, &moved).unwrap();
    assert_eq!(opened(&moved), AiPolicy::Approval, "別の場所");
}

/// Two proposals: the first is a replacement and a deletion, the second a replacement.
fn proposals(name: &str) -> App {
    let mut a = app(&root(name));
    let (s, ai) = a.session_and_ai();
    let b: Vec<_> = s.doc().blocks().iter().map(|b| b.id.clone()).collect();
    let rev = s.doc().rev();
    let mut put = |e| {
        ai.queue.propose(s, AiPolicy::Approval, DeleteGuard::default(), "c", rev, e, "", "", 0).unwrap();
    };
    put(vec![Edit::block(b[0].clone(), EditKind::Replace, "一"), Edit::block(b[1].clone(), EditKind::Delete, "")]);
    put(vec![Edit::block(b[2].clone(), EditKind::Replace, "二")]);
    a.ai_mut().arrived = true;
    a
}

fn states(a: &App) -> Vec<EditState> {
    a.ai().queue.proposals().iter().flat_map(|p| p.edits.iter().map(|e| e.state.clone())).collect()
}

/// Presses the `nth` button from the top with `key` in the list on the right (newer proposals are at the
/// top).
fn press(h: &mut Harness<'_, App>, key: &str, nth: usize) {
    let mut at: Vec<_> = h.query_all_by_label(&tr(key)).map(|n| n.rect()).filter(|r| r.left() > 900.0).collect();
    at.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let p = at[nth].center();
    h.hover_at(p);
    h.run_steps(1);
    h.drag_at(p);
    h.run_steps(1);
    h.drop_at(p);
    h.run_steps(3);
}

#[test]
fn accepting_all_but_deletes_leaves_the_delete_waiting() {
    let mut h = show(proposals("but"));
    let before = h.state().session().doc().blocks()[1].text().to_string();
    click(&mut h, "panel-accept-all-but-delete");
    assert_eq!(states(h.state()), [Y, W, Y]);
    assert_eq!(h.state().session().doc().blocks()[1].text(), before);
}

#[test]
fn rejecting_all_changes_nothing() {
    let mut h = show(proposals("rej"));
    let before = h.state().session().doc().plain_text();
    let last = h.query_all_by_label(&tr("panel-reject-all")).count() - 1;
    press(&mut h, "panel-reject-all", last);
    assert_eq!(states(h.state()), [N, N, N]);
    assert_eq!(h.state().session().doc().plain_text(), before);
}

/// After accepting two proposals, takes back just one.
#[test]
fn reverting_touches_only_that_proposal() {
    let mut a = proposals("rev");
    let (s, ai) = a.session_and_ai();
    ai.apply(&PanelAction::AcceptAllButDelete, s, 0).unwrap();
    let mut h = show(a);
    press(&mut h, "panel-revert", 0);
    assert_eq!(states(h.state()), [Y, W, R]);
    assert_eq!(first(h.state()), "一");
    assert_ne!(h.state().session().doc().blocks()[2].text(), "二");
}

/// A button on a card acts on that one change only. The button for a whole proposal acts on that proposal
/// only.
#[test]
fn card_buttons_act_on_their_own_edit() {
    for (key, nth, want) in [
        ("accept", 1, [Y, W, W]),
        ("reject", 2, [W, N, W]),
        ("panel-accept-proposal", 0, [Y, Y, W]),
        ("panel-reject-all", 0, [N, N, W]),
    ] {
        let mut h = show(proposals("card"));
        press(&mut h, key, nth);
        assert_eq!(states(h.state()), want, "{key}");
    }
}

/// "Reject" and "Accept" in the side-by-side window.
#[test]
fn the_compare_window_rejects_and_accepts() {
    for (key, want) in [("reject", N), ("accept", Y)] {
        let mut a = app(&root("compare"));
        let (s, ai) = a.session_and_ai();
        let (b, rev) = (s.doc().blocks()[2].id.clone(), s.doc().rev());
        let e = vec![Edit::block(b, EditKind::Replace, "まったく違う長い文章に、すべてを書き換えてしまう提案です。元の字はどこにも残りません。")];
        ai.queue.propose(s, AiPolicy::Approval, DeleteGuard::default(), "c", rev, e, "", "", 0).unwrap();
        a.ai_mut().arrived = true;
        let mut h = show(a);
        press(&mut h, "panel-compare", 0);
        assert!(shows(&h, "compare-title"));
        // The window is in front, so it is the lowest button
        let p = h.query_all_by_label(&tr(key)).map(|n| n.rect().center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        h.hover_at(p);
        h.run_steps(1);
        h.drag_at(p);
        h.run_steps(1);
        h.drop_at(p);
        h.run_steps(3);
        assert_eq!(states(h.state()), [want], "{key}");
    }
}

/// Undoing and redoing also returns the proposal to the state after it was accepted.
#[test]
fn redo_restores_the_state_of_a_proposal() {
    let mut a = proposals("redo");
    let (s, ai) = a.session_and_ai();
    ai.apply(&PanelAction::Accept(ai.queue.proposals()[1].id.clone(), None), s, 0).unwrap();
    let mut h = show(a);
    run(&mut h, ids::UNDO);
    assert_eq!(states(h.state()), [W, W, W]);
    run(&mut h, ids::REDO);
    assert_eq!(states(h.state()), [W, W, Y]);
}

/// If an accepted change could not be put in, says so (doing nothing silently would look as if it went in).
#[test]
fn a_change_that_cannot_go_in_is_reported() {
    let mut a = proposals("fail-accept");
    let before = a.session().doc().plain_text();
    a.ai_action(PanelAction::Accept("pr_99".into(), None));
    assert!(a.message().is_some_and(|m| m.starts_with("提案を入れられない")), "{:?}", a.message());
    assert_eq!(a.session().doc().plain_text(), before);
}
