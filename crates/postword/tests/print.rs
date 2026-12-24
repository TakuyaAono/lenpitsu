//! Printing: choices in the window, layout on paper, remembered paper, paper edges, stopping and failure. The
//! printer is a fake; nothing is sent to a real one.

mod common;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use postword::print::{Ask, Edges, Picked, Printer, Sheet, Work, dmm};
use pw_core::ids;
use pw_i18n::t;
use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mode, Position, Selection};

const TEXT: &str = "夏休みの前には、一人五冊まで本を借りられます。借りる本は、図書館の入り口の台で受け付けます。混み合うのは昼休みなので、急がない人は放課後に来てください。";

fn doc() -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let blocks = (0..40).map(|_| m.new_block(BlockAttrs::new(BlockKind::Paragraph), TEXT)).collect();
    Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
}

/// What happened to the fake printer.
#[derive(Default)]
struct Seen {
    asked: Vec<(f32, f32)>,
    sheets: Vec<Sheet>,
    title: String,
}

#[derive(Clone)]
struct Fake {
    seen: Arc<Mutex<Seen>>,
    /// Returns paper different from what was requested.
    paper: Option<(f32, f32)>,
    edge: f32,
    /// Time per sheet.
    slow: Duration,
    error: Option<&'static str>,
    cancel: bool,
}

struct FakePrinter(Fake, (f32, f32));

impl Printer for FakePrinter {
    fn paper(&self) -> Result<(f32, f32, Edges), String> {
        let e = self.0.edge;
        let (w, h) = self.0.paper.unwrap_or(self.1);
        Ok((w, h, Edges { left: e, top: e, right: e, bottom: e }))
    }
    fn start(&mut self, title: &str) -> Result<bool, String> {
        self.0.seen.lock().unwrap().title = title.into();
        Ok(!self.0.cancel)
    }
    fn print(&mut self, work: &Work, step: &mut dyn FnMut(usize) -> bool) -> Result<bool, String> {
        if let Some(e) = self.0.error {
            return Err(e.into());
        }
        for (i, sheet) in work.sheets.iter().enumerate() {
            if !step(i) {
                return Ok(false);
            }
            std::thread::sleep(self.0.slow);
            self.0.seen.lock().unwrap().sheets.push(sheet.clone());
        }
        step(work.sheets.len());
        Ok(true)
    }
}

fn fake() -> Fake {
    Fake { seen: Default::default(), paper: None, edge: 0.0, slow: Duration::ZERO, error: None, cancel: false }
}

fn harness<'a>(doc: Document, f: &Fake) -> Harness<'a, App> {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let mut app = App::new(doc, None);
    app.set_autosave_root(None);
    let f = f.clone();
    app.set_printer_picker(move |a: Ask| {
        f.seen.lock().unwrap().asked.push(a.sheet);
        Picked::Printer(Box::new(FakePrinter(f.clone(), a.sheet)))
    });
    common::show(app, (1280.0, 800.0), 1.0 / 60.0, 4)
}

fn until(h: &mut Harness<'_, App>, what: &str, ok: impl Fn(&Harness<'_, App>) -> bool) {
    for _ in 0..1500 {
        h.run_steps(1);
        if ok(h) {
            h.run_steps(2);
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("待っても来ない: {what}");
}

fn open(h: &mut Harness<'_, App>) {
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::PRINT, &ctx);
    until(h, "見本", |h| h.state().print_ready());
}

fn click(h: &mut Harness<'_, App>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

fn pick_paper(h: &mut Harness<'_, App>, item: &str) {
    click(h, &t!("print-paper-name"));
    click(h, item);
    until(h, "見本", |h| h.state().print_ready());
}

const A4: &str = "A4（210 × 297 mm）";

fn sent(h: &mut Harness<'_, App>) {
    until(h, "送り終わり", |h| h.state().message().is_some_and(|m| m.contains("印刷")));
}

fn mm(v: f32) -> f32 {
    dmm(v * 10.0)
}

#[test]
fn prints_every_page_at_actual_size() {
    let f = fake();
    let mut h = harness(doc(), &f);
    open(&mut h);
    let n = f.seen.lock().unwrap().sheets.len();
    assert_eq!(n, 0);
    // Enter presses "Choose printer…"
    h.key_press(Key::Enter);
    sent(&mut h);
    let s = f.seen.lock().unwrap();
    assert!((s.asked[0].0 - mm(148.0)).abs() < 1.0 && (s.asked[0].1 - mm(210.0)).abs() < 1.0, "{:?}", s.asked);
    assert!(s.sheets.len() > 2);
    assert!(s.sheets.iter().enumerate().all(|(i, x)| x.spots.len() == 1 && x.spots[0].page == i && x.spots[0].scale == 1.0));
    assert_eq!(h.state().message(), Some(t!("print-sent", count = s.sheets.len()).as_str()));
    assert!(h.query_by_label(&t!("print-go")).is_none(), "窓は閉じる");
}

#[test]
fn chosen_pages_and_mistakes() {
    let f = fake();
    let mut h = harness(doc(), &f);
    open(&mut h);
    h.get_by_label(&t!("print-choose-name")).focus();
    h.run_steps(2);
    h.get_by_label(&t!("print-choose-name")).type_text("３、1〜2");
    h.run_steps(3);
    assert!(h.query_by_label(&t!("print-sheet-of", sheet = 1, count = 3)).is_some(), "3 枚");
    h.get_by_label(&t!("print-choose-name")).type_text(", 99");
    h.run_steps(3);
    assert!(h.query_by_label_contains("1-3, 5 のように").is_some());
    click(&mut h, &t!("print-go"));
    assert!(f.seen.lock().unwrap().asked.is_empty(), "誤りがある間は進めない");
    h.get_by_label(&t!("print-choose-name")).focus();
    h.run_steps(2);
    h.key_press(Key::End);
    for _ in 0..4 {
        h.key_press(Key::Backspace);
    }
    h.run_steps(3);
    assert!(h.query_by_label_contains("1-3, 5 のように").is_none());
    click(&mut h, &t!("print-go"));
    sent(&mut h);
    let s = f.seen.lock().unwrap();
    assert_eq!(s.sheets.iter().map(|x| x.spots[0].page).collect::<Vec<_>>(), [2, 0, 1]);
}

#[test]
fn the_page_with_the_caret_is_this_page() {
    let f = fake();
    let d = doc();
    let last = d.blocks()[39].id.clone();
    let mut h = harness(d, &f);
    let d = h.state().session().doc().clone();
    h.state_mut().canvas_mut().set_selection(&d, Selection::caret(Position::new(last, 0)));
    h.run_steps(2);
    open(&mut h);
    h.get_by_label_contains("いまのページ（").click();
    h.run_steps(3);
    click(&mut h, &t!("print-go"));
    sent(&mut h);
    let s = f.seen.lock().unwrap();
    assert_eq!(s.sheets.len(), 1);
    assert!(s.sheets[0].spots[0].page >= 2, "{:?}", s.sheets);
}

#[test]
fn two_on_a_sheet_and_the_paper_is_remembered() {
    let dir = std::env::temp_dir().join(format!("pw-print-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let settings = dir.join("settings.toml");
    let _ = std::fs::remove_file(&settings);
    let f = fake();
    let mut h = harness(doc(), &f);
    h.state_mut().set_settings_path(Some(settings.clone()));
    open(&mut h);
    pick_paper(&mut h, A4);
    // They fit at the original size, so 2 pages per sheet is selected at first
    h.key_press(Key::PageDown);
    h.run_steps(3);
    assert!(h.query_by_label_contains("2 / ").is_some());
    click(&mut h, &t!("print-go"));
    sent(&mut h);
    {
        let s = f.seen.lock().unwrap();
        assert!(s.asked[0].0 > s.asked[0].1, "紙は横");
        assert_eq!(s.sheets[0].spots.iter().map(|x| x.page).collect::<Vec<_>>(), [0, 1]);
        assert!(s.sheets[0].spots.iter().all(|x| x.scale == 1.0));
    }
    // The same paper and placement after reopening. It can be changed to another placement too
    let mut h = harness(doc(), &f);
    h.state_mut().set_settings_path(Some(settings.clone()));
    open(&mut h);
    assert!(h.query_by_label_contains("2 つ並ぶ").is_some());
    click(&mut h, &t!("print-larger"));
    f.seen.lock().unwrap().sheets.clear();
    click(&mut h, &t!("print-go"));
    sent(&mut h);
    let k = f.seen.lock().unwrap().sheets[0].spots[0].scale;
    assert!((k - 1.414).abs() < 0.01, "{k}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn manuscript_paper_is_shrunk_to_a4() {
    let f = fake();
    let mut d = doc();
    d.mode = Mode::Genko;
    let mut h = harness(d, &f);
    open(&mut h);
    pick_paper(&mut h, A4);
    assert!(h.query_by_label(&t!("print-smaller")).is_some() && h.query_by_label("81 %").is_some());
    assert!(h.query_by_label(&t!("print-two")).is_none());
    // It would overflow, so it cannot be chosen
    click(&mut h, &t!("print-centre"));
    click(&mut h, &t!("print-go"));
    sent(&mut h);
    let s = f.seen.lock().unwrap();
    assert!(s.sheets[0].width > s.sheets[0].height && (s.sheets[0].spots[0].scale - 0.816).abs() < 0.01);
}

#[test]
fn a_different_paper_chosen_in_windows() {
    let mut f = fake();
    f.paper = Some((mm(105.0), mm(148.0)));
    let mut h = harness(doc(), &f);
    open(&mut h);
    click(&mut h, &t!("print-go"));
    sent(&mut h);
    let s = f.seen.lock().unwrap();
    assert!((s.sheets[0].width - mm(105.0)).abs() < 0.1 && s.sheets[0].spots[0].scale < 0.72, "縮めて収める: {:?}", s.sheets[0]);
}

#[test]
fn cut_edges_are_asked_about() {
    let mut f = fake();
    // It does not ask when only the margins are affected
    f.edge = mm(5.0);
    let mut h = harness(doc(), &f);
    open(&mut h);
    click(&mut h, &t!("print-go"));
    sent(&mut h);
    // When text is affected
    f.edge = mm(30.0);
    f.seen.lock().unwrap().sheets.clear();
    let mut h = harness(doc(), &f);
    open(&mut h);
    click(&mut h, &t!("print-go"));
    until(&mut h, "紙の端の窓", |h| h.query_by_label_contains("紙の端の 30 mm").is_some());
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label(&t!("print-go")).is_some(), "やめると印刷の窓に戻る");
    click(&mut h, &t!("print-go"));
    until(&mut h, "紙の端の窓", |h| h.query_by_label(&t!("print-cut-smaller")).is_some());
    click(&mut h, &t!("print-cut-smaller"));
    sent(&mut h);
    let s = f.seen.lock().unwrap();
    assert!(s.sheets[0].spots[0].scale < 0.75 && s.sheets[0].spots[0].x >= mm(29.9));
}

#[test]
fn long_jobs_can_be_stopped() {
    let mut f = fake();
    f.slow = Duration::from_millis(700);
    let mut h = harness(doc(), &f);
    open(&mut h);
    click(&mut h, &t!("print-go"));
    assert!(h.query_by_label(&t!("print-stop")).is_none(), "1 秒までは出さない");
    until(&mut h, "進み具合の窓", |h| h.query_by_label(&t!("print-stop")).is_some());
    // Does not close while sending (the remaining pages would not be printed)
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    h.step();
    let asked = &h.output().viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(asked.contains(&egui::ViewportCommand::CancelClose), "{asked:?}");
    click(&mut h, &t!("print-stop"));
    until(&mut h, "止めた知らせ", |h| h.state().message() == Some(t!("print-stopped").as_str()));
    assert!(f.seen.lock().unwrap().sheets.len() <= 3);
}

#[test]
fn cancelling_failing_and_having_no_printer() {
    let mut f = fake();
    f.cancel = true;
    let mut h = harness(doc(), &f);
    open(&mut h);
    click(&mut h, &t!("print-go"));
    assert!(h.query_by_label(&t!("print-go")).is_some() && h.state().message().is_none());
    f.cancel = false;
    f.error = Some("紙がありません");
    let mut h = harness(doc(), &f);
    open(&mut h);
    click(&mut h, &t!("print-go"));
    until(&mut h, "失敗の窓", |h| h.query_by_label_contains("紙がありません").is_some());
    click(&mut h, &t!("print-back"));
    assert!(h.query_by_label(&t!("print-go")).is_some());
    // No printer. Cancelling in the Windows dialog stays in the print window
    let calls = Rc::new(RefCell::new(0));
    let c = calls.clone();
    h.state_mut().set_printer_picker(move |_| {
        *c.borrow_mut() += 1;
        if *c.borrow() == 1 { Picked::Cancelled } else { Picked::NoPrinter }
    });
    click(&mut h, &t!("print-go"));
    assert!(h.query_by_label(&t!("print-go")).is_some());
    click(&mut h, &t!("print-go"));
    assert!(h.query_by_label(&t!("print-pdf")).is_some());
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label(&t!("print-pdf")).is_none() && h.query_by_label(&t!("print-go")).is_none());
    assert_eq!(*calls.borrow(), 2);
}
