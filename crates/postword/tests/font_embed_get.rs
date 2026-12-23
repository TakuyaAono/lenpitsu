//! For fonts whose version on this PC cannot be embedded, offers the Google Fonts version, and prefers it
//! once downloaded. No network access. There is one font location for the whole process, so this is separate
//! from the other tests.
#![cfg(windows)]

use std::path::PathBuf;

use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::{App, font_store, sample_document};
use pw_core::command::ids;
use pw_i18n::tr;

/// A copy of the BIZ UD fonts of Windows with only the embedding permission changed (passes for the
/// downloaded version).
fn installable(mut d: Vec<u8>) -> Vec<u8> {
    let n = |d: &[u8], at: usize| u32::from_be_bytes(d[at..at + 4].try_into().unwrap()) as usize;
    for i in 0..n(&d, 8) {
        let face = n(&d, 12 + 4 * i);
        let tables = usize::from(u16::from_be_bytes([d[face + 4], d[face + 5]]));
        let os2 = (0..tables).map(|t| face + 12 + 16 * t).find(|t| &d[*t..t + 4] == b"OS/2").unwrap();
        let at = n(&d, os2 + 8) + 8;
        d[at..at + 2].copy_from_slice(&[0, 0]);
    }
    d
}

#[test]
fn a_font_that_cannot_be_embedded_can_be_got() {
    let fonts = PathBuf::from(std::env::var("WINDIR").unwrap()).join("Fonts");
    let (Ok(mincho), Ok(gothic)) = (std::fs::read(fonts.join("BIZ-UDMinchoM.ttc")), std::fs::read(fonts.join("BIZ-UDGothicR.ttc"))) else {
        return;
    };
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let root = std::env::temp_dir().join(format!("pw-embed-get-{}", std::process::id()));
    let dir = root.join("fonts");
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new(sample_document(), None);
    app.set_autosave_root(None);
    app.set_font_dir(Some(dir.clone()));
    let mut h = Harness::builder()
        .with_size(Vec2::new(1280.0, 900.0))
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    h.run_steps(4);
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::USED_FONTS, &ctx);
    h.run_steps(4);
    h.get_by_label(&tr("font-embed-open")).click();
    h.run_steps(4);
    let hints = |h: &Harness<'_, App>| h.query_all_by_label(&tr("font-embed-get-hint")).count();
    assert_eq!(hints(&h), 2, "明朝とゴシック");
    h.get_all_by_label(&tr("font-embed-get")).next().unwrap().click();
    h.run_steps(4);
    // It can be downloaded even when it says "On this PC"
    h.get_by_label(&tr("font-get-google"));
    assert!(h.query_all_by_label(&tr("font-get")).count() >= 2);

    // Pretend it was downloaded
    for (id, data) in [("biz-ud-mincho", mincho), ("biz-ud-gothic", gothic)] {
        let e = font_store::CATALOG.iter().find(|e| e.id == id).unwrap();
        let to = dir.join(id);
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(to.join("OFL.txt"), "SIL OPEN FONT LICENSE").unwrap();
        let data = installable(data);
        for f in &e.files {
            std::fs::write(to.join(f.url.rsplit('/').next().unwrap()), &data).unwrap();
        }
    }
    h.state_mut().set_font_dir(Some(dir.clone()));
    h.run_steps(4);
    h.get_all_by_label(&tr("dialog-close")).last().unwrap().click();
    h.run_steps(6);
    // Back in the window for choosing, it can now be embedded and is selected
    assert_eq!(hints(&h), 0);
    assert!(h.query_by_label(&tr("font-embed-none")).is_none(), "入手したものが選ばれていない");
    h.get_all_by_label(&tr("doc-settings-apply")).last().unwrap().click();
    h.run_steps(3);
    assert_eq!(h.state().session().doc().embed_fonts, ["BIZ UDGothic", "BIZ UDMincho"]);
    let out = root.join("a.epub");
    h.state_mut().save_to(&out).unwrap();
    let z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
    assert!(z.file_names().filter(|n| n.as_ref().unwrap().starts_with("shared/fonts/")).count() > 2);
    std::fs::remove_dir_all(&root).ok();
}

/// The downloadable entry is found even by the name of a font in a set.
#[test]
fn catalog_entries_are_found_by_family() {
    let id = |n: &str| font_store::entry_for(n).map(|e| e.id.as_str());
    assert_eq!(id("BIZ UDPMincho"), Some("biz-ud-mincho"));
    assert_eq!(id("BIZ UDGothic"), Some("biz-ud-gothic"));
    assert_eq!(id("Yu Mincho"), None);
}
