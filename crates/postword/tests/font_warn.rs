//! The warning about fonts that could not be included when saving. There is one font list for the whole
//! process, so there is only one test.

#![cfg(windows)]

use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::app::App;
use postword::font_catalog::{Catalog, set_catalog};
use pw_i18n::tr;
use pw_model::{BaseFonts, FontEmbedding};

fn app(settings: Option<PathBuf>) -> App {
    let mut doc = postword::lang::new_document();
    doc.fonts = BaseFonts { body: Some("Yu Mincho".into()), heading: Some("Yu Gothic".into()), math: None };
    let id = doc.blocks()[0].id.clone();
    doc.apply_op(&pw_model::Op::InsertText { block: id, at: 0, text: "本文だけの文書。".into(), marks: Default::default() }).unwrap();
    let mut a = App::new(doc, None);
    a.set_autosave_root(None);
    a.set_settings_path(settings);
    a
}

fn window(a: App) -> Harness<'static, App> {
    let mut h = Harness::builder().with_size(egui::vec2(1000.0, 700.0)).with_context_setup(|c| {
        App::setup_context(c);
    }).build_ui_state(|ui, a: &mut App| a.ui(ui), a);
    h.run_steps(3);
    h
}

fn save(h: &mut Harness<'static, App>, to: &Path) {
    h.state_mut().save_checked(to.to_path_buf(), false, None);
    h.run_steps(4);
    assert!(to.is_file());
}

fn shown(h: &Harness<'static, App>) -> bool {
    h.query_by_label(&tr("embed-leave")).is_some()
}

fn press(h: &mut Harness<'static, App>, key: &str) {
    h.get_by_label(&tr(key)).click();
    h.run_steps(5);
}

/// Puts an .otf into the form in which Lenpitsu up to 2027.01.01.02 included it (`CFF` with shifted numbers,
/// empty names), and gives the font a name that is not on this PC.
fn cut_by_older_version(from: &Path, to: &Path) {
    use std::io::{Read, Write};
    let mut from = zip::ZipArchive::new(std::fs::File::open(from).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    for i in 0..from.len() {
        let mut e = from.by_index(i).unwrap();
        let name = e.name().unwrap().to_string();
        let mut b = Vec::new();
        e.read_to_end(&mut b).unwrap();
        if name.starts_with("shared/fonts/") {
            let mut t = pw_page::tables(&b).unwrap();
            t.retain(|(t, _)| t != b"loca");
            for (t, d) in &mut t {
                match &t[..] {
                    b"glyf" => *t = *b"CFF ",
                    b"name" => *d = vec![0, 0, 0, 0, 0, 6],
                    _ => {}
                }
            }
            b = pw_page::from_tables(0x4F54_544F, t);
        } else if let Ok(s) = std::str::from_utf8(&b) {
            b = s.replace("Yu Mincho", "No Such Mincho").into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default().compression_method(e.compression())).unwrap();
        out.write_all(&b).unwrap();
    }
    out.finish().unwrap();
}

#[test]
fn left_out_fonts_are_told_once() {
    postword::lang::set("ja");
    let book = pw_export::fonts::book();
    if ["Yu Mincho", "Yu Gothic"].iter().any(|n| book.get(n, 400).is_none()) {
        return;
    }
    let root = std::env::temp_dir().join(format!("pw-font-warn-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let (settings, file) = (root.join("settings.toml"), root.join("a.epub"));
    let mut h = window(app(Some(settings.clone())));

    // No warning if it could not be written
    h.state_mut().save_checked(root.join("no/such/a.epub"), false, None);
    h.run_steps(3);
    assert!(!shown(&h));

    // When the window appears, the document is already saved. The first choice is "Leave as is"
    save(&mut h, &file);
    assert!(shown(&h));
    assert_eq!(h.state().session().doc().embedding, FontEmbedding::Auto);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(!shown(&h));
    // It does not appear the second time the file is saved over. With another name it appears once more
    save(&mut h, &file);
    assert!(!shown(&h));
    save(&mut h, &root.join("b.epub"));
    assert!(shown(&h));

    // "Do not show for this document". It does not appear with another name, with other fonts, or after
    // opening again
    press(&mut h, "embed-quiet");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(!shown(&h) && h.state().font_warnings_off());
    h.state_mut().session_and_ai().0.doc_for_ops().fonts.body = Some("Yu Gothic".into());
    save(&mut h, &root.join("c.epub"));
    assert!(!shown(&h));
    // Exporting a fixed EPUB tells only in the bottom bar (no window)
    assert!(h.state_mut().export(postword::app::Export::EpubFixed, &root.join("fixed.epub")).is_ok());
    h.run_steps(3);
    assert!(!shown(&h));
    // The font names come before the path (after a long path they would be cut off in the bar and could not
    // be read)
    let told = h.state().exported(postword::app::Export::EpubFixed, &root.join("fixed.epub"), &[]);
    assert!(told.find("游ゴシック").unwrap() < told.find("fixed.epub").unwrap(), "{told}");
    let open = |settings: Option<PathBuf>, file: &Path| {
        let mut a = app(settings);
        a.open_path(file);
        window(a)
    };
    let mut again = open(Some(settings.clone()), &root.join("c.epub"));
    save(&mut again, &root.join("d.epub"));
    assert!(!shown(&again));
    // It is not written in the document. On another PC the warning appears
    let mut other = open(Some(root.join("other.toml")), &root.join("c.epub"));
    save(&mut other, &root.join("e.epub"));
    assert!(shown(&other) && !other.state().font_warnings_off());
    // After clearing the check mark, it appears the next time the document is saved
    again.state_mut().set_font_warnings_off(false);
    save(&mut again, &root.join("d.epub"));
    assert!(shown(&again));

    // "Choose": canceling changes nothing. OK includes the fonts and saves again
    press(&mut again, "embed-pick");
    press(&mut again, "doc-settings-cancel");
    assert_eq!(again.state().session().doc().embedding, FontEmbedding::Auto);
    save(&mut again, &root.join("f.epub"));
    press(&mut again, "embed-pick");
    press(&mut again, "font-embed-all");
    press(&mut again, "doc-settings-apply");
    assert!(!shown(&again));
    assert_eq!(again.state().session().doc().embedding, FontEmbedding::Chosen);
    let saved = pw_export::load(&std::fs::read(root.join("f.epub")).unwrap()).unwrap();
    assert_eq!(saved.doc.embed_fonts, ["Yu Gothic"]);
    save(&mut again, &root.join("g.epub"));
    assert!(!shown(&again), "選んで入れたものは知らせない");

    // It does not appear with "None" or with only the reflowable version
    let mut a = app(None);
    a.session_and_ai().0.doc_for_ops().embedding = FontEmbedding::Never;
    let mut h = window(a);
    save(&mut h, &root.join("never.epub"));
    assert!(!shown(&h));
    let mut h = window(app(None));
    h.state_mut().save_checked(root.join("flow.epub"), true, None);
    h.run_steps(4);
    assert!(!shown(&h));

    // An .otf included by an earlier version shows other characters, so it is left out. If the original font
    // is not on this PC, say that it cannot be made again
    let mut h = window(app(None));
    h.state_mut().session_and_ai().0.doc_for_ops().fonts.heading = Some("Yu Mincho".into());
    h.state_mut().session_and_ai().0.doc_for_ops().embed_fonts = vec!["Yu Mincho".into()];
    h.state_mut().session_and_ai().0.doc_for_ops().embedding = FontEmbedding::Chosen;
    save(&mut h, &root.join("good.epub"));
    assert!(!shown(&h));
    cut_by_older_version(&root.join("good.epub"), &root.join("cut.epub"));
    let mut h = open(None, &root.join("cut.epub"));
    save(&mut h, &root.join("cut2.epub"));
    assert!(shown(&h));
    h.get_by_label("No Such Mincho");
    h.get_by_label(&tr("font-embed-missing"));
    // It is reported even if the document refers to the font by another name, or has only the reflow version
    for reflow in [false, true] {
        let mut h = open(None, &root.join("cut.epub"));
        h.state_mut().session_and_ai().0.doc_for_ops().fonts.heading = Some("ないフォント".into());
        h.state_mut().save_checked(root.join("alias.epub"), reflow, None);
        h.run_steps(4);
        assert!(shown(&h), "{reflow}");
        h.get_by_label("No Such Mincho");
    }

    // When there is a version that can be downloaded: stopping goes back to the first window, and if it
    // fails, the reason is shown and it can be tried again
    let list = r#"
format = 1
[sources.x]
name = "例の配布元"
site = "https://example.invalid/"
[[fonts]]
id = "example-yu"
name = "游明朝"
families = ["Yu Mincho"]
source = "x"
kind = "mincho"
languages = ["ja"]
license = "OFL-1.1"
base = "https://example.invalid/"
license_file = "OFL.txt"
files = [{ path = "a.ttf", bytes = 4200000, sha256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" }]
"#;
    let c = Catalog::read(Some(list), None);
    assert!(c.problems.is_empty(), "{:?}", c.problems);
    set_catalog(c);
    let mut a = app(None);
    a.set_font_dir(Some(root.join("fonts")));
    let mut h = window(a);
    save(&mut h, &root.join("get.epub"));
    assert!(h.query_by_label_contains("例の配布元 の版なら入れられます").is_some());
    press(&mut h, "embed-get");
    for _ in 0..200 {
        if h.query_by_label(&tr("font-get-again")).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        h.run_steps(1);
    }
    h.run_steps(4);
    h.get_by_label(&tr("font-get-again"));
    assert!(root.join("get.epub").is_file());
    press(&mut h, "embed-leave");
    assert!(!shown(&h));
    h.state_mut().set_font_dir(None);
    drop((h, again, other));
    std::fs::remove_dir_all(&root).unwrap();
}
