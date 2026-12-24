//! Saving and page view work even on a PC without Japanese Mincho or Gothic fonts (English Windows and so
//! on). The fonts in use are changed for the whole process, so this file is separate from the other tests,
//! and one test checks everything in order.
#![cfg(windows)]

mod common;

use std::path::PathBuf;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_core::command::ids;
use pw_i18n::tr;
use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mode};

fn sample(mode: Mode) -> Document {
    let mut m = Document::new();
    let blocks = vec![
        m.new_block(BlockAttrs::new(BlockKind::Heading(1)), "春の図書室"),
        m.new_block(BlockAttrs::new(BlockKind::Paragraph), "窓ぎわの席で、The quick brown fox を読んだ。"),
    ];
    let mut d = Document::from_blocks(blocks, IdGen::new()).unwrap();
    d.mode = mode;
    d
}

fn harness<'a>(doc: Document) -> Harness<'a, App> {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let mut app = App::new(Document::new(), None);
    app.set_autosave_root(None);
    app.replace_document(doc, None);
    common::show(app, (1280.0, 800.0), 0.25, 4)
}

#[test]
fn saves_and_shows_pages_without_japanese_fonts() {
    let font = |n: &str| PathBuf::from(std::env::var("WINDIR").unwrap()).join("Fonts").join(n);
    let (gothic, latin) = (font("msgothic.ttc"), font("segoeui.ttf"));
    if !gothic.is_file() || !latin.is_file() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("pw-few-fonts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A PC without Mincho, and a PC without any Japanese font
    for (name, files) in [("no-mincho", vec![gothic, latin.clone()]), ("latin", vec![latin])] {
        pw_export::fonts::use_only(Some(files));
        for mode in [Mode::Yokogaki, Mode::Genko] {
            let d = sample(mode);
            let mut h = harness(d.clone());
            let path = dir.join(format!("{name}-{mode:?}.epub"));
            assert_eq!(h.state_mut().save_to(&path), Ok(()), "{name} {mode:?}");
            // Both versions are in the file, and the manuscript comes back as it was
            let back = pw_export::load(&std::fs::read(&path).unwrap()).unwrap();
            assert!(back.has_fixed, "{name} {mode:?}");
            let texts = |d: &Document| d.blocks().iter().map(|b| b.text().to_string()).collect::<Vec<_>>();
            assert_eq!(texts(&back.doc), texts(&d));
            pw_export::layout::pdf(&d, "").unwrap();
            // The notice appears, and pages can be seen too
            let told = h.query_by_label_contains(if name == "latin" { "日本語のフォントがない" } else { "日本語の明朝のフォントがない" });
            assert!(told.is_some(), "{name} {mode:?}");
            let ctx = h.ctx.clone();
            h.state_mut().run(ids::VIEW_PAGE, &ctx);
            for _ in 0..200 {
                h.run_steps(1);
                if h.state().pages_ready() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!(h.state().page_position(), Some((0, 1)), "{name} {mode:?}");
        }
    }
    // The notice can be closed, and does not come back when another document is opened
    let mut h = harness(sample(Mode::Yokogaki));
    h.get_by_label(&tr("dialog-close")).click();
    h.run_steps(4);
    h.state_mut().replace_document(sample(Mode::Yokogaki), None);
    h.run_steps(4);
    assert!(h.query_by_label_contains("日本語のフォントがない").is_none());
    // The button of the notice opens the window for adding fonts
    let mut h = harness(sample(Mode::Yokogaki));
    h.get_by_label(&tr("font-add")).click();
    h.run_steps(4);
    assert!(h.query_all_by_label(&tr("font-get-title")).count() > 0);
    // The notice goes away when more fonts become available (a PC where Yu Mincho was added)
    let mincho = font("yumin.ttf");
    if mincho.is_file() {
        pw_export::fonts::use_only(Some(vec![mincho]));
        let h = harness(sample(Mode::Yokogaki));
        assert!(h.query_by_label(&tr("font-add")).is_none());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
