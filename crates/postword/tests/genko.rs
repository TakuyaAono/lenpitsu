//! Switching between horizontal and manuscript paper, and "Layout" in "Document settings". Tests of the grid
//! layout itself are in `layout.rs` of pw-export.
#![cfg(windows)]

mod common;

use egui::accesskit::Role;
use egui::{Event, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::App;
use pw_core::command::ids;
use pw_i18n::{t, tr};
use pw_model::{Block, BlockAttrs, BlockId, BlockKind, BodyText, Cell, Document, GridSetup, IdGen, ImageData, Mark, MarkKind, Mode, PageSetup, Picture};

fn block(id: &str, kind: BlockKind, text: &str) -> Block {
    Block::new(BlockId::new(id).unwrap(), BlockAttrs::new(kind), text)
}

fn plain() -> Document {
    Document::from_blocks(vec![block("p", BlockKind::Paragraph, "夏の図書室だより")], IdGen::new()).unwrap()
}

/// Two tables (in a row), two formulas, one picture without a description, and furigana.
fn mixed() -> Document {
    let cell = |table, col| BlockKind::Cell(Cell { table, row: 0, col, header: false, rows: 1, cols: 1 });
    let math = |at: usize| Mark::new(MarkKind::Math { latex: "x+1".into(), display: false }, at..at + 1);
    let ruby = Mark::new(MarkKind::Ruby { text: "としょ".into(), alt: false }, 0..2);
    let mut picture = block("g", BlockKind::Picture, "");
    picture.attrs.picture = Some(Picture::new(ImageData::new("a.png", "image/png", vec![1], Some((10, 10))), 500));
    let blocks = vec![
        block("p", BlockKind::Paragraph, "図書室の本").with_marks([ruby]),
        picture,
        block("a", cell(1, 0), "左"),
        block("b", cell(1, 1), "右"),
        block("c", cell(2, 0), "別の表"),
        block("d", cell(2, 1), ""),
        block("m", BlockKind::Paragraph, "式\u{fffc}と\u{fffc}").with_marks([math(1), math(3)]),
    ];
    Document::from_blocks(blocks, IdGen::new()).unwrap()
}

fn harness<'a>(doc: Document) -> Harness<'a, App> {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let mut app = App::new(Document::new(), None);
    app.set_autosave_root(None);
    app.replace_document(doc, None);
    common::show(app, (1280.0, 800.0), 1.0 / 60.0, 4)
}

fn run(h: &mut Harness<'_, App>, c: pw_core::CommandId) {
    let ctx = h.ctx.clone();
    h.state_mut().run(c, &ctx);
    h.run_steps(4);
}

fn click(h: &mut Harness<'_, App>, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(4);
}

fn shows(h: &Harness<'_, App>, text: &str) -> bool {
    h.query_all_by_label(text).next().is_some()
}

fn doc<'a>(h: &'a Harness<'_, App>) -> &'a Document {
    h.state().session().doc()
}

fn grid(h: &Harness<'_, App>) -> GridSetup {
    doc(h).grid_setup()
}

/// What is selected in the list of grids.
fn chosen(h: &Harness<'_, App>) -> String {
    h.get_by_role_and_label(Role::ComboBox, "マス目").accesskit_node().value().unwrap()
}

/// Clicks a number box and types. Stays in the box.
fn number(h: &mut Harness<'_, App>, name: &str, text: &str) {
    let at = h.query_all_by_label(name).find(|n| n.accesskit_node().role() == Role::SpinButton).unwrap().rect().center();
    h.hover_at(at);
    h.run_steps(1);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(2);
    // If it was already in the box, clicking only places the caret where it was clicked
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.run_steps(1);
    for c in text.chars() {
        h.event(Event::Text(c.to_string()));
        h.run_steps(2);
    }
}

/// Leaves the box.
fn leave(h: &mut Harness<'_, App>) {
    h.key_press(Key::Tab);
    h.run_steps(3);
}

fn wait(h: &mut Harness<'_, App>) {
    for _ in 0..1000 {
        h.run_steps(2);
        if h.state().pages_ready() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("ページができない");
}

#[test]
fn switching_shows_the_pages_and_back() {
    let mut h = harness(plain());
    let saved = std::env::temp_dir().join(format!("lenpitsu-genko-{}.epub", std::process::id()));
    h.state_mut().save_to(&saved).unwrap();
    let checked = |h: &Harness<'_, App>| [ids::YOKOGAKI, ids::GENKO].map(|c| h.state().cmd_state(c).checked);
    assert_eq!(checked(&h), [true, false]);
    let grid = h.state().cmd_state(ids::GRID);
    assert_eq!((grid.enabled, grid.why), (false, Some("only-in-genko")));

    // It only opens with it chosen. Nothing changes until it is confirmed
    run(&mut h, ids::GENKO);
    assert!(shows(&h, &tr("grid-fit")));
    click(&mut h, "やめる");
    assert_eq!(doc(&h).mode, Mode::Yokogaki);
    assert!(!h.state().is_dirty() && !h.state().page_view_open());

    run(&mut h, ids::GENKO);
    click(&mut h, "決定");
    assert_eq!(doc(&h).mode, Mode::Genko);
    assert_eq!(checked(&h), [false, true]);
    assert!(h.state().cmd_state(ids::GRID).enabled && h.state().is_dirty());
    // Becomes a grid while staying in the writing view
    assert!(!h.state().page_view_open() && h.state().canvas().is_vertical());
    assert!(shows(&h, &tr("status-mode-genko")));
    run(&mut h, ids::VIEW_PAGE);
    wait(&mut h);
    assert!(shows(&h, &tr("status-mode-pages-genko")));
    run(&mut h, ids::VIEW_EDIT);
    run(&mut h, ids::GRID);
    number(&mut h, "1 枚", "10");
    click(&mut h, "決定");
    assert_eq!(self::grid(&h), GridSetup { lines: 10, ..GridSetup::default() });
    assert!(!h.state().page_view_open());

    // Going back to horizontal is immediate, without a window
    run(&mut h, ids::YOKOGAKI);
    assert_eq!(doc(&h).mode, Mode::Yokogaki);
    assert_eq!(h.state().message(), Some(tr("page-now-yokogaki").as_str()));
    assert!(shows(&h, &tr("status-mode-yokogaki")));
    // Opens with the previous grid
    run(&mut h, ids::GENKO);
    assert_eq!(chosen(&h), t!("grid-preset", count = 200, chars = 20, lines = 10));
    let _ = std::fs::remove_file(&saved);
}

/// Changing the layout keeps the text, and the paper, margins and text size are kept for each layout.
#[test]
fn each_direction_keeps_its_own_paper() {
    let mut h = harness(mixed());
    let blocks = doc(&h).blocks().to_vec();
    let mine = PageSetup { top: 300, ..PageSetup::default_for(Mode::Yokogaki) };
    let text = BodyText { size: 120, pitch: 200 };
    h.state_mut().set_page_setup(mine);
    h.state_mut().set_body_text(text);
    run(&mut h, ids::GENKO);
    click(&mut h, "用紙と余白");
    // There is only one margin
    assert!(!shows(&h, "上"));
    number(&mut h, "まわり", "20");
    click(&mut h, "決定");
    let genko = PageSetup { top: 200, bottom: 200, left: 200, right: 200, ..PageSetup::default_for(Mode::Genko) };
    assert_eq!(doc(&h).page_setup(), genko);
    assert_eq!(doc(&h).page_for(Mode::Yokogaki), mine);
    let g = GridSetup { chars: 30, lines: 15, size: Some(105), ruled: false, hang: false, strict: true };
    h.state_mut().set_grid(g);

    // After saving and reopening, both settings remain, and so does what was shown as text only
    let path = std::env::temp_dir().join(format!("lenpitsu-genko-both-{}.epub", std::process::id()));
    h.state_mut().save_to(&path).unwrap();
    h.state_mut().replace_document(Document::new(), None);
    assert_eq!((doc(&h).mode, doc(&h).other_page, doc(&h).grid), (Mode::Yokogaki, None, None));
    h.state_mut().open_path(&path);
    let _ = std::fs::remove_file(&path);
    assert!(!h.state().is_dirty());
    assert_eq!((doc(&h).mode, doc(&h).page_setup(), grid(&h)), (Mode::Genko, genko, g));
    run(&mut h, ids::YOKOGAKI);
    assert!(h.state().is_dirty());
    assert_eq!((doc(&h).page_setup(), doc(&h).body_text), (mine, Some(text)));
    let shape = |b: &Block| (b.kind(), b.text().to_string(), b.marks().iter().cloned().collect::<Vec<_>>(), b.picture().is_some());
    assert_eq!(doc(&h).blocks().iter().map(shape).collect::<Vec<_>>(), blocks.iter().map(shape).collect::<Vec<_>>());
    assert_eq!(doc(&h).page_for(Mode::Genko), genko);
}

#[test]
fn things_shown_as_text_are_told() {
    let mut h = harness(mixed());
    run(&mut h, ids::PAPER);
    click(&mut h, "組み方");
    let note = "表 2 個は中の文字だけ、数式 2 個は式の文字、画像 1 枚は説明の文で出ます。文書からは消えず、横書きに戻すと元どおりです。";
    assert!(!shows(&h, note));
    click(&mut h, "原稿用紙（縦書き）");
    assert!(shows(&h, note));
    click(&mut h, "決定");
    run(&mut h, ids::VIEW_PAGE);
    wait(&mut h);
    assert!(shows(&h, &t!("page-view-as-text", count = 5)));
    run(&mut h, ids::YOKOGAKI);
    wait(&mut h);
    assert!(!shows(&h, &t!("page-view-as-text", count = 5)));
    // Not shown if there is nothing
    let mut h = harness(plain());
    run(&mut h, ids::GENKO);
    assert!(h.query_by_label_contains("横書きに戻すと元どおり").is_none());
}

/// "Go to the first" moves to the first place with characters in the writing view.
#[test]
fn going_to_the_first_thing_shown_as_text() {
    let mut blocks: Vec<Block> = (0..60).map(|i| block(&format!("n{i}"), BlockKind::Paragraph, &"長い文。".repeat(10))).collect();
    let mut picture = block("g", BlockKind::Picture, "");
    picture.attrs.picture = Some(Picture::new(ImageData::new("a.png", "image/png", vec![1], Some((10, 10))), 500));
    blocks.push(picture);
    let cell = BlockKind::Cell(Cell { table: 1, row: 0, col: 0, header: false, rows: 1, cols: 1 });
    blocks.push(block("c", cell, "表"));
    let mut h = harness(Document::from_blocks(blocks, IdGen::new()).unwrap());
    run(&mut h, ids::GENKO);
    click(&mut h, "決定");
    run(&mut h, ids::VIEW_PAGE);
    wait(&mut h);
    let (at, all) = h.state().page_position().unwrap();
    assert!(at == 0 && all > 3, "{at} / {all}");
    click(&mut h, "最初の場所へ");
    assert!(!h.state().page_view_open());
    assert_eq!(h.state().canvas().selection().focus, pw_model::Position::new(BlockId::new("c").unwrap(), 0));
    assert_eq!(h.state().canvas().sheet_counts(doc(&h)).unwrap().2 as usize, all);
    // Opens at the page where the caret is
    run(&mut h, ids::VIEW_PAGE);
    wait(&mut h);
    assert_eq!(h.state().page_position().unwrap().0, all - 1);
    // A grid changed while viewing pages shows on the pages too
    h.state_mut().set_grid(GridSetup { chars: 40, lines: 40, ..GridSetup::default() });
    wait(&mut h);
    assert!(h.state().page_position().unwrap().1 < all);
}

#[test]
fn a_grid_of_your_own() {
    let mut h = harness(plain());
    run(&mut h, ids::GENKO);
    // While the box is checked, the current size is shown in gray
    let size = |h: &Harness<'_, App>| h.query_all_by_label("文字の大きさ").find(|n| n.accesskit_node().role() == Role::SpinButton).unwrap().accesskit_node().is_disabled();
    assert!(size(&h));
    click(&mut h, "用紙いっぱいに合わせる");
    assert!(!size(&h));
    // The text size is not corrected while the characters per line are being typed
    number(&mut h, "文字の大きさ", "10");
    leave(&mut h);
    number(&mut h, "1 行", "60");
    number(&mut h, "1 行", "20");
    leave(&mut h);
    let value = |h: &Harness<'_, App>| h.query_all_by_label("文字の大きさ").find(|n| n.accesskit_node().role() == Role::SpinButton).unwrap().accesskit_node().numeric_value();
    assert_eq!(value(&h), Some(10.0));
    number(&mut h, "1 行", "30");
    number(&mut h, "1 枚", "15");
    leave(&mut h);
    assert_eq!(chosen(&h), "自由な字数");
    assert!(shows(&h, &t!("page-capacity", chars = 30, lines = 15)));
    // A size that does not fit the paper is corrected on leaving the box
    let largest = pw_export::genko::max_size(PageSetup::default_for(Mode::Genko), GridSetup { chars: 30, lines: 15, ..GridSetup::default() });
    let warn = t!("grid-too-large", max = f64::from(largest) / 10.0);
    number(&mut h, "文字の大きさ", "10");
    leave(&mut h);
    assert!(!shows(&h, &warn));
    number(&mut h, "文字の大きさ", "99");
    assert!(shows(&h, &warn));
    leave(&mut h);
    assert!(shows(&h, &warn));
    for name in ["線を出す", "「、」「。」を行の外に出す", "「っ」「ー」も行の頭に置かない"] {
        click(&mut h, name);
    }
    click(&mut h, "決定");
    assert_eq!(grid(&h), GridSetup { chars: 30, lines: 15, size: Some(largest), ruled: false, hang: false, strict: true });

    // When it no longer fits because the paper was made smaller, it is corrected by the time "Layout" is
    // opened
    run(&mut h, ids::PAPER);
    h.get_by_label("用紙の大きさ").click();
    h.run_steps(3);
    h.get_by_label_contains("A5（").click();
    h.run_steps(3);
    click(&mut h, "決定");
    let small = pw_export::genko::max_size(doc(&h).page_setup(), grid(&h));
    assert!(small < largest);
    assert_eq!(grid(&h).size, Some(small));
    // The limits of the characters per line. If too small it says so, but it can be confirmed
    run(&mut h, ids::GRID);
    number(&mut h, "1 行", "99");
    number(&mut h, "1 枚", "60");
    leave(&mut h);
    assert!(shows(&h, &tr("grid-too-small")));
    // It is hidden below when the note appears, so it is pressed with a key
    h.get_by_label("既定に戻す").focus();
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(4);
    assert!(!shows(&h, &tr("grid-too-small")));
    click(&mut h, "決定");
    assert_eq!(doc(&h).grid, None);
}
