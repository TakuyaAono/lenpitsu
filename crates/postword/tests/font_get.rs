//! The "Add fonts" window. No network access (downloading itself is covered by the unit tests of
//! `font_store`).
#![cfg(windows)]

use std::path::PathBuf;

use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_core::command::ids;
use pw_i18n::tr;
use pw_model::Document;

fn wait(h: &mut Harness<'_, App>, what: &str, ok: impl Fn(&Harness<'_, App>) -> bool) {
    let t = std::time::Instant::now();
    while !ok(h) {
        assert!(t.elapsed().as_secs() < 30, "{what}");
        std::thread::sleep(std::time::Duration::from_millis(30));
        h.run_steps(2);
    }
}

/// Adding from a file makes the font available in the list and the text without a restart, and "Remove"
/// removes it from Lenpitsu only.
#[test]
fn a_font_file_can_be_added_used_and_removed() {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let root = std::env::temp_dir().join(format!("pw-font-get-{}", std::process::id()));
    let dir = root.join("fonts");
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new(Document::new(), None);
    app.set_autosave_root(None);
    app.set_font_dir(Some(dir.clone()));
    let mut h = Harness::builder()
        .with_size(Vec2::new(1280.0, 900.0))
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    h.run_steps(4);

    // Open the window from the bottom of the list of the box
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::HOME_FONT, &ctx);
    h.run_steps(4);
    h.get_by_label(&tr("font-add")).click();
    h.run_steps(4);
    h.get_by_label(&tr("font-get-google"));

    // Add a copy of a font Windows also has
    let src = PathBuf::from(std::env::var("WINDIR").unwrap()).join("Fonts/consola.ttf");
    let copy = root.join("My Font.ttf");
    std::fs::copy(&src, &copy).unwrap();
    let bad = root.join("bad.ttf");
    std::fs::write(&bad, "x").unwrap();
    h.state_mut().add_font_files(&[copy, bad], &ctx);
    h.run_steps(2);
    assert!(h.state().message().unwrap().contains("Consolas"));
    let to = dir.join("files/My Font.ttf");
    assert!(to.is_file());
    wait(&mut h, "足したものが読まれない", |h| h.query_by_label(&tr("font-remove")).is_some());
    assert!(pw_export::fonts::book().added_files().contains(&to));
    // Let the canvas read it too before removing (it must be removable while in use)
    h.run_steps(4);
    h.get_by_label(&tr("font-remove")).click();
    h.run_steps(2);
    assert!(!to.exists(), "{:?}", h.state().message());
    wait(&mut h, "消えない", |h| h.query_by_label(&tr("font-remove")).is_none());
    assert!(src.is_file(), "Windows のフォントには触らない");
    // Press after the list has shrunk and the window size has settled
    h.run_steps(8);
    h.get_all_by_label(&tr("dialog-close")).last().unwrap().click();
    h.run_steps(3);
    assert!(h.query_by_label(&tr("font-get-google")).is_none());
    std::fs::remove_dir_all(&root).ok();
}
