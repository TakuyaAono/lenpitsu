//! Pictures: inserting, selecting and editing, deleting, descriptions, replacing, dragging, pasting and
//! exporting.

mod common;

use std::path::{Path, PathBuf};

use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use pw_canvas::picture::Place;
use pw_i18n::{t, tr};
use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mode, Picture, Position, Selection};

fn png(w: u32, h: u32) -> Vec<u8> {
    let rgba = (0..w * h).flat_map(|i| [(i % 251) as u8, 120, 90, 255]).collect();
    pw_image::Pixels { width: w, height: h, rgba }.to_png().unwrap()
}

/// Writes files into an empty folder for each test.
fn files(name: &str, list: &[(&str, Vec<u8>)]) -> (PathBuf, Vec<PathBuf>) {
    let dir = std::env::temp_dir().join(format!("lenpitsu-picture-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let paths = list
        .iter()
        .map(|(n, b)| {
            let p = dir.join(n);
            std::fs::write(&p, b).unwrap();
            p
        })
        .collect();
    (dir, paths)
}

fn doc(paras: &[&str]) -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let blocks = paras.iter().map(|t| m.new_block(BlockAttrs::new(BlockKind::Paragraph), t)).collect();
    Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
}

fn harness<'a>(doc: Document) -> Harness<'a, App> {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let mut app = App::new(doc, None);
    app.set_autosave_root(None);
    common::show(app, (1280.0, 800.0), 1.0 / 60.0, 4)
}

fn caret(h: &mut Harness<'_, App>, block: usize, at: usize) {
    let doc = h.state().session().doc().clone();
    let sel = Selection::caret(Position::new(doc.blocks()[block].id.clone(), at));
    h.state_mut().canvas_mut().set_selection(&doc, sel);
    h.run_steps(2);
}

fn insert(h: &mut Harness<'_, App>, paths: &[PathBuf]) {
    h.state_mut().insert_picture_files(paths, Place::Caret);
    h.run_steps(6);
}

/// The sequence of paragraphs (pictures are the file name prefixed with `#`).
fn shown(h: &Harness<'_, App>) -> String {
    let doc = h.state().session().doc();
    doc.blocks().iter().map(|b| b.picture().map_or(b.text().to_string(), |p| format!("#{}", p.image.name()))).collect::<Vec<_>>().join("/")
}

fn picture(h: &Harness<'_, App>, i: usize) -> Picture {
    h.state().session().doc().blocks()[i].picture().unwrap().clone()
}

fn key(h: &mut Harness<'_, App>, k: Key) {
    h.key_press_modifiers(Modifiers::NONE, k);
    h.run_steps(3);
}

fn undo(h: &mut Harness<'_, App>) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(3);
}

fn button(h: &mut Harness<'_, App>, p: Pos2, pressed: bool) {
    h.event(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(1);
}

fn move_to(h: &mut Harness<'_, App>, p: Pos2) {
    h.event(Event::PointerMoved(p));
    h.run_steps(1);
}

fn rect(h: &Harness<'_, App>, i: usize) -> egui::Rect {
    let id = h.state().session().doc().blocks()[i].id.clone();
    h.state().canvas().picture_rect(&id).unwrap()
}

#[test]
fn several_files_go_in_name_order_and_undo_at_once() {
    let (dir, paths) = files("many", &[("写真10.png", png(40, 20)), ("写真2.png", png(40, 20)), ("壊れ.png", png(40, 20)[..60].to_vec()), ("絵.heic", b"ftypheic".to_vec())]);
    let mut h = harness(doc(&["前", "後"]));
    caret(&mut h, 0, 1);
    insert(&mut h, &paths);
    assert_eq!(shown(&h), "前/#写真2.png/#写真10.png/後");
    assert_eq!(h.state().message(), Some(t!("picture-some-failed", total = 4, failed = 2, files = "壊れ.png、絵.heic").as_str()));
    let id = &h.state().session().doc().blocks()[2].id;
    assert_eq!(&h.state().canvas().selection().focus.block, id, "最後の画像を選ぶ");
    h.get_by_label(&tr("picture-replace"));
    undo(&mut h);
    assert_eq!(shown(&h), "前/後");
    // With only one file, show the reason
    insert(&mut h, &paths[3..]);
    assert_eq!(h.state().message(), Some(t!("picture-unsupported", file = "絵.heic").as_str()));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Even with a picture taller than one step of paging, PageDown goes to the next paragraph and PageUp to the
/// picture. They do not jump to the end or the start of the document.
#[test]
fn pages_past_a_tall_picture() {
    let (dir, paths) = files("tall", &[("a.png", png(400, 1600))]);
    let mut h = harness(doc(&["頭", "前", "後", "中", "終わり"]));
    caret(&mut h, 1, 1);
    insert(&mut h, &paths);
    let at = |h: &Harness<'_, App>| h.state().session().doc().index_of(&h.state().canvas().selection().focus.block).unwrap();
    for (from, k, want) in [(2, Key::PageDown, 3), (3, Key::PageUp, 2)] {
        caret(&mut h, from, 0);
        assert!(rect(&h, 2).height() > 600.0, "{:?}", rect(&h, 2));
        key(&mut h, k);
        assert_eq!(at(&h), want, "{k:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn keys_around_a_picture() {
    let (dir, paths) = files("keys", &[("a.png", png(400, 200))]);
    let mut h = harness(doc(&["前", "後"]));
    caret(&mut h, 0, 1);
    insert(&mut h, &paths);
    let at = |h: &Harness<'_, App>| {
        let s = h.state().canvas().selection().focus.clone();
        (h.state().session().doc().index_of(&s.block).unwrap(), s.offset)
    };
    for (k, want) in [(Key::ArrowLeft, (0, 1)), (Key::ArrowRight, (1, 0)), (Key::ArrowRight, (2, 0)), (Key::ArrowUp, (1, 0)), (Key::ArrowUp, (0, 0)), (Key::ArrowDown, (1, 0)), (Key::ArrowDown, (2, 0)), (Key::ArrowLeft, (1, 0)), (Key::Escape, (2, 0))] {
        key(&mut h, k);
        assert_eq!(at(&h), want, "{k:?}");
    }
    // Typed text goes into the paragraph below, Enter adds a paragraph below, Delete deletes the picture
    key(&mut h, Key::ArrowLeft);
    h.event(Event::Text("字".into()));
    h.run_steps(3);
    assert_eq!(shown(&h), "前/#a.png/字後");
    caret(&mut h, 1, 0);
    key(&mut h, Key::Enter);
    assert_eq!((shown(&h).as_str(), at(&h)), ("前/#a.png//字後", (2, 0)));
    caret(&mut h, 1, 0);
    key(&mut h, Key::Delete);
    assert_eq!((shown(&h).as_str(), at(&h)), ("前//字後", (0, 1)));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dragging_a_corner_resizes_once() {
    let (dir, paths) = files("resize", &[("a.png", png(300, 100))]);
    let mut h = harness(doc(&["前", "後"]));
    insert(&mut h, &paths);
    let before = picture(&h, 1).width;
    let r = rect(&h, 1);
    let text_w = r.width() / f32::from(before) * 1000.0;
    // Drag the bottom right corner to where the width is 62 %
    let to = pos2(r.center().x + text_w * 0.31, r.bottom() + 40.0);
    move_to(&mut h, r.right_bottom());
    button(&mut h, r.right_bottom(), true);
    move_to(&mut h, r.right_bottom() + vec2(10.0, 0.0));
    move_to(&mut h, to);
    assert_eq!(h.state().canvas().resizing(), Some(620));
    assert_eq!(picture(&h, 1).width, before, "離すまでは文書を変えない");
    // It snaps near 75 %
    move_to(&mut h, pos2(r.center().x + text_w * 0.38, to.y));
    assert_eq!(h.state().canvas().resizing(), Some(750));
    move_to(&mut h, to);
    button(&mut h, to, false);
    h.run_steps(2);
    assert_eq!(picture(&h, 1).width, 620);
    let now = rect(&h, 1);
    assert!((now.width() / now.height() - 3.0).abs() < 0.01 && (now.center().x - r.center().x).abs() < 0.5, "{now:?}");
    undo(&mut h);
    assert_eq!(picture(&h, 1).width, before);
    // After cancelling with Esc, releasing changes nothing and the picture stays selected
    let r = rect(&h, 1);
    move_to(&mut h, r.left_top());
    button(&mut h, r.left_top(), true);
    move_to(&mut h, r.left_top() - vec2(60.0, 0.0));
    h.run_steps(1);
    key(&mut h, Key::Escape);
    button(&mut h, r.left_top() - vec2(60.0, 0.0), false);
    h.run_steps(2);
    assert_eq!(picture(&h, 1).width, before);
    h.get_by_label(&tr("picture-replace"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_bar_changes_width_replaces_and_deletes() {
    let (dir, paths) = files("bar", &[("a.png", png(300, 100)), ("b.png", png(3000, 1000))]);
    let mut h = harness(doc(&["前", "後"]));
    insert(&mut h, &paths[..1]);
    h.get_by_label(&tr("picture-large")).click();
    h.run_steps(3);
    assert_eq!(picture(&h, 1).width, 800);
    h.get_by_label(&tr("picture-coarse"));
    let id = h.state().session().doc().blocks()[1].id.clone();
    h.state_mut().replace_picture(&id, &paths[1]);
    h.run_steps(3);
    assert_eq!((picture(&h, 1).width, picture(&h, 1).image.name()), (800, "b.png"));
    assert!(h.query_by_label(&tr("picture-coarse")).is_none());
    h.get_by_label(&tr("picture-delete")).click();
    h.run_steps(3);
    assert_eq!(shown(&h), "前/後");
    assert!(h.query_by_label(&tr("picture-delete")).is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_description_is_written_and_kept_while_decorative() {
    let (dir, paths) = files("note", &[("a.png", png(300, 100))]);
    let mut h = harness(doc(&["前", "後"]));
    insert(&mut h, &paths);
    // Open with a double-click
    let c = rect(&h, 1).center();
    move_to(&mut h, c);
    for _ in 0..2 {
        button(&mut h, c, true);
        button(&mut h, c, false);
    }
    h.run_steps(8);
    h.event(Event::Text("窓の 絵".into()));
    h.run_steps(2);
    h.get_by_label(&tr("picture-decorative")).click();
    h.run_steps(3);
    h.get_by_label(&tr("picture-decorative")).click();
    h.run_steps(4);
    key(&mut h, Key::Enter);
    assert_eq!((picture(&h, 1).alt.as_str(), picture(&h, 1).decorative), ("窓の 絵", false));
    assert!(h.query_by_label(&tr("picture-note")).is_none());
    // Open it again; cancelling changes nothing
    h.get_by_label(&tr("picture-edit-description")).click();
    h.run_steps(8);
    h.event(Event::Text("ほか".into()));
    h.run_steps(2);
    key(&mut h, Key::Escape);
    assert_eq!(picture(&h, 1).alt, "窓の 絵");
    std::fs::remove_dir_all(dir).unwrap();
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn files_are_dropped_between_paragraphs() {
    let (dir, paths) = files("drop", &[("a.png", png(300, 100))]);
    let mut h = harness(doc(&["一", "二", "三"]));
    caret(&mut h, 2, 0);
    // Between 「一」 and 「二」
    let first = h.state().session().doc().blocks()[0].id.clone();
    let y = h.state().canvas().range_rect(h.state().session().doc(), &first, 0..1).unwrap().bottom() + 4.0;
    move_to(&mut h, pos2(640.0, y));
    h.input_mut().hovered_files = vec![egui::HoveredFile { path: Some(paths[0].clone()), ..Default::default() }];
    h.run_steps(2);
    h.input_mut().hovered_files.clear();
    h.input_mut().dropped_files = vec![std::sync::Arc::new(Dropped(paths[0].clone()))];
    h.run_steps(1);
    h.input_mut().dropped_files.clear();
    h.run_steps(3);
    assert_eq!(shown(&h), "一/#a.png/二/三");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn copied_pictures_are_pasted() {
    let mut h = harness(doc(&["前", "後"]));
    let image = egui::ColorImage::filled([30, 20], egui::Color32::from_rgb(10, 20, 30));
    h.event(Event::PasteImage(std::sync::Arc::new(image)));
    h.run_steps(4);
    assert_eq!(shown(&h), "前/#image.png/後");
    let p = picture(&h, 1);
    assert_eq!((p.image.media_type(), p.image.size()), ("image/png", Some((30, 20))));
    // A selected picture can be copied and pasted within Lenpitsu
    h.event(Event::Copy);
    h.run_steps(2);
    let copied = h.output().platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    });
    caret(&mut h, 2, 1);
    h.event(Event::Paste(copied.unwrap_or_else(|| "image.png".into())));
    h.run_steps(3);
    assert_eq!(shown(&h), "前/#image.png/後/#image.png");
}

#[test]
fn pictures_are_refused_in_tables_and_on_manuscript_paper() {
    let (dir, paths) = files("refuse", &[("a.png", png(30, 10))]);
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let rows = vec![vec!["あ".to_string(), "い".into()]];
    let d = Document::from_blocks(pw_model::table_blocks(&mut m, 1, &rows, 2, false), IdGen::fixed(2)).unwrap();
    let mut h = harness(d);
    insert(&mut h, &paths);
    assert_eq!(h.state().message(), Some(tr("picture-not-in-table").as_str()));
    let mut d = doc(&["前"]);
    d.mode = Mode::Genko;
    let mut h = harness(d);
    insert(&mut h, &paths);
    assert_eq!((h.state().message(), shown(&h).as_str()), (Some(tr("picture-not-in-genko").as_str()), "前"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn markdown_export_writes_the_picture_folder() {
    let (dir, paths) = files("md", &[("a.png", png(30, 10))]);
    let mut h = harness(doc(&["前"]));
    insert(&mut h, &paths);
    let out = dir.join("本.md");
    h.state_mut().export(postword::Export::Markdown, &out).unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("![](<本_images/a.png>)"), "{text}");
    assert!(dir.join("本_images").join("a.png").is_file());
    std::fs::remove_dir_all(dir).unwrap();
}

/// If the export destination has a picture of the same name with different contents, it is not overwritten;
/// another name is used.
#[test]
fn markdown_export_keeps_other_files_in_the_picture_folder() {
    let (dir, paths) = files("md-keep", &[("a.png", png(30, 10))]);
    let mut h = harness(doc(&["前"]));
    insert(&mut h, &paths);
    let folder = dir.join("本_images");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a.png"), b"mine").unwrap();
    let out = dir.join("本.md");
    // Exporting twice adds only one
    for _ in 0..2 {
        h.state_mut().export(postword::Export::Markdown, &out).unwrap();
        assert_eq!(std::fs::read(folder.join("a.png")).unwrap(), b"mine");
        let text = std::fs::read_to_string(&out).unwrap();
        let name = text.split("本_images/").nth(1).unwrap().split('>').next().unwrap().to_string();
        assert_ne!(name, "a.png");
        assert_eq!(std::fs::read(folder.join(&name)).unwrap(), std::fs::read(&paths[0]).unwrap());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
