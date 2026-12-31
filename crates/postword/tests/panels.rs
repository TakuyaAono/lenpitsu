//! Widths of the side panels, and the confirmation when overwriting a file with things that would be lost.

mod common;

use std::path::PathBuf;

use egui::{Pos2, Vec2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::settings::Settings;
use postword::{App, sample_document};

fn harness<'a>(app: App, width: f32) -> Harness<'a, App> {
    postword::lang::set("ja");
    // Advance at the speed of the real UI, so that double-clicks can be tested
    common::show(app, (width, 800.0), 1.0 / 60.0, 6)
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pw-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Center of the place to grab the border (4 px left of the border).
fn edge(h: &Harness<'_, App>) -> Pos2 {
    h.get_by_label(&pw_i18n::tr("outline-edge")).rect().center()
}

fn drag(h: &mut Harness<'_, App>, from: Pos2, to: f32) {
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    h.hover_at(pos2((from.x + to) / 2.0, from.y));
    h.run_steps(1);
    h.hover_at(pos2(to, from.y));
    h.run_steps(1);
    h.drop_at(pos2(to, from.y));
    h.run_steps(3);
}

/// A dragged width is kept in the settings and used at the next startup. While the window is narrow, only the
/// shown width is limited. A double-click goes back to the computed width.
#[test]
fn dragged_outline_width_is_kept() {
    let dir = temp("panel-width");
    let file = dir.join("settings.toml");
    std::fs::write(&file, "language = \"ja\"\n").unwrap();
    let start = || {
        let mut app = App::new(sample_document(), None);
        app.set_settings_path(Some(file.clone()));
        app
    };
    let mut h = harness(start(), 1280.0);
    let auto = edge(&h);
    // If untouched, nothing is remembered
    assert_eq!(Settings::load_from(&file).panels.outline, None);
    drag(&mut h, auto, 400.0);
    assert!((edge(&h).x - 400.0).abs() < 2.0, "{:?}", edge(&h));
    let s = Settings::load_from(&file);
    assert!((s.panels.outline.unwrap() - 400.0).abs() < 5.0, "{s:?}");
    assert_eq!(s.language.as_deref(), Some("ja"));
    // Changing the language does not change it (nor does the language setting erase the widths)
    h.state_mut().set_language(Some("ja".into())).unwrap();
    assert_eq!(Settings::load_from(&file).panels, s.panels);
    drop(h);

    let h = harness(start(), 640.0);
    assert!(edge(&h).x <= 360.0, "{:?}", edge(&h));
    assert_eq!(Settings::load_from(&file).panels, s.panels);
    drop(h);

    let mut h = harness(start(), 1280.0);
    let at = edge(&h);
    assert!((at.x - 400.0).abs() < 2.0);
    for _ in 0..2 {
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(1);
    }
    h.run_steps(3);
    assert!((edge(&h).x - auto.x).abs() < 1.0, "{:?}", edge(&h));
    assert_eq!(Settings::load_from(&file).panels.outline, None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Shortening headings and then lengthening them, the computed width follows (the shrunken width is not
/// remembered).
#[test]
fn outline_width_follows_the_headings() {
    let doc = |t: &str| {
        let kind = pw_model::BlockKind::Heading(1);
        let mut ids = pw_model::IdGen::new();
        let id = ids.next(kind, |_| false);
        let b = pw_model::Block::new(id, pw_model::BlockAttrs::new(kind), t);
        pw_model::Document::from_blocks(vec![b], ids).unwrap()
    };
    let mut h = harness(App::new(doc("とても長い見出しの文字列"), None), 1280.0);
    let long = edge(&h).x;
    h.state_mut().replace_document(doc("短い"), None);
    h.run_steps(4);
    assert!(edge(&h).x < long);
    h.state_mut().replace_document(doc("とても長い見出しの文字列"), None);
    h.run_steps(4);
    assert_eq!(edge(&h).x, long);
}

/// A heading with only spaces also appears in the list, as "(Empty heading)" (not as a blank row that cannot
/// be pressed).
#[test]
fn blank_headings_are_named_in_the_outline() {
    for text in ["", " ", "\u{3000}"] {
        let kind = pw_model::BlockKind::Heading(1);
        let mut ids = pw_model::IdGen::new();
        let id = ids.next(kind, |_| false);
        let b = pw_model::Block::new(id, pw_model::BlockAttrs::new(kind), text);
        let h = harness(App::new(pw_model::Document::from_blocks(vec![b], ids).unwrap(), None), 1280.0);
        assert!(h.query_by_label(&pw_i18n::tr("outline-empty-heading")).is_some(), "{text:?}");
    }
}

/// Even with many headings, the list can be scrolled to press the lower ones.
#[test]
fn a_long_outline_scrolls() {
    let kind = pw_model::BlockKind::Heading(1);
    let mut ids = pw_model::IdGen::new();
    let blocks: Vec<_> = (0..80)
        .map(|i| {
            let id = ids.next(kind, |_| false);
            pw_model::Block::new(id, pw_model::BlockAttrs::new(kind), &format!("見出し {i}"))
        })
        .collect();
    let mut h = harness(App::new(pw_model::Document::from_blocks(blocks, ids).unwrap(), None), 1280.0);
    let shown = |h: &Harness<'_, App>, i: usize| h.get_by_label(&format!("見出し {i}")).rect();
    let top = shown(&h, 0).top();
    assert!(shown(&h, 79).top() > 800.0, "初めは画面の外");
    h.hover_at(pos2(40.0, 500.0));
    h.run_steps(2);
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -5000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(60);
    let last = shown(&h, 79);
    assert!(last.bottom() < 790.0, "{last:?}");
    assert!(shown(&h, 0).top() < top - 500.0);
    h.get_by_label("見出し 79").click();
    h.run_steps(4);
    let doc = h.state().session().doc();
    assert_eq!(doc.index_of(&h.state().canvas().selection().focus.block), Some(79));
}

/// Pressing a heading shows it near the top of the text (so that the text that follows can be read).
#[test]
fn a_heading_is_shown_near_the_top() {
    use pw_model::BlockKind;
    let mut ids = pw_model::IdGen::new();
    let blocks: Vec<_> = (0..200)
        .map(|i| {
            let kind = if i % 10 == 0 { BlockKind::Heading(1) } else { BlockKind::Paragraph };
            pw_model::Block::new(ids.next(kind, |_| false), pw_model::BlockAttrs::new(kind), &format!("段落 {i}"))
        })
        .collect();
    let mut h = harness(App::new(pw_model::Document::from_blocks(blocks, ids).unwrap(), None), 1280.0);
    let first = h.state().canvas().caret_rect().unwrap().top();
    for i in [150, 30, 100] {
        h.get_by_label(&format!("段落 {i}")).click();
        h.run_steps(10);
        let doc = h.state().session().doc();
        assert_eq!(doc.index_of(&h.state().canvas().selection().focus.block), Some(i));
        let top = h.state().canvas().caret_rect().unwrap().top();
        assert!((first - 100.0..first + 5.0).contains(&top), "段落 {i}: {top}（文書の先頭は {first}）");
    }
}

/// A file with things Lenpitsu cannot handle is overwritten only after asking.
#[test]
fn overwriting_a_file_with_unreadable_parts_asks_first() {
    let dir = temp("overwrite");
    let file = dir.join("ほかのソフト.epub");
    // Replace a chapter of a Lenpitsu EPUB with one that has a table and notes, to pass for a file made by
    // other software
    let mut doc = sample_document();
    doc.meta.title = "本".into();
    let plain = pw_export::save(&mut doc, &pw_export::SaveOptions::default()).unwrap();
    std::fs::write(&file, with_foreign_parts(&plain)).unwrap();
    let original = std::fs::read(&file).unwrap();

    let mut app = App::new(pw_model::Document::new(), None);
    app.set_autosave_root(None);
    app.open_path(&file);
    let mut h = harness(app, 1280.0);
    h.state_mut().save_checked(file.clone(), true, None);
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::AlertDialog, "上書き保存すると、消えるものがあります");
    assert!(h.query_by_label("・ 表").is_none(), "表は読める");
    h.get_by_label("・ 注・囲み");
    assert!(h.query_by_label("・ 数式").is_none());
    assert_eq!(std::fs::read(&file).unwrap(), original);
    h.get_by_label("やめる").click();
    h.run_steps(3);
    assert!(h.query_by_label("・ 注・囲み").is_none());
    assert_eq!(std::fs::read(&file).unwrap(), original);

    // It does not ask for another name. If the original file is overwritten after that, it does ask
    h.state_mut().save_checked(dir.join("別.epub"), true, None);
    h.run_steps(2);
    assert!(dir.join("別.epub").is_file());
    h.state_mut().save_checked(file.clone(), true, None);
    h.run_steps(3);
    h.get_by_label("上書き保存する").click();
    h.run_steps(3);
    assert_ne!(std::fs::read(&file).unwrap(), original);
    // From the 2nd time on it does not ask
    h.state_mut().save_checked(file.clone(), true, None);
    h.run_steps(3);
    assert!(h.query_by_label("・ 注・囲み").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Adds a table and notes to the end of the chapter.
fn with_foreign_parts(epub: &[u8]) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let mut from = zip::ZipArchive::new(Cursor::new(epub)).unwrap();
    let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..from.len() {
        let mut f = from.by_index(i).unwrap();
        let name = f.name().unwrap().to_string();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        if name.ends_with("ch-001.xhtml") {
            let s = String::from_utf8(data).unwrap();
            let add = "<table><tr><td>甲</td></tr></table><aside><p>注</p></aside></body>";
            data = s.replace("</body>", add).into_bytes();
        }
        let o = zip::write::SimpleFileOptions::default().compression_method(f.compression());
        to.start_file(name, o).unwrap();
        to.write_all(&data).unwrap();
    }
    to.finish().unwrap().into_inner()
}
