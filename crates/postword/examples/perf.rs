//! Measures how fast typing is in a large document (nothing is shown on screen).
//!
//! `cargo run --release -p postword --example perf -- [number of paragraphs (default 1000)] [plain (no headings)]`
//!
//! Taking one A4 page as about 1,200 characters (40 characters × 30 lines), it builds a document of 100 pages
//! (about 120,000 characters, 1,000 paragraphs) and measures the time of one frame while typing single
//! characters into a paragraph near the end. The design goal is within 16ms.

use std::time::Instant;

use egui::{Event, Vec2};
use egui_kittest::Harness;
use postword::App;
use pw_model::{BlockAttrs, BlockKind, Document, Op, Position, Selection, Transaction};

fn big_document(paragraphs: usize, plain: bool) -> Document {
    let mut d = Document::new();
    let first = d.blocks()[0].id.clone();
    let mut ops = vec![d.delete_block_op(&first).expect("最初の段落")];
    let mut after = None;
    let body = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。吾輩はここで始めて人間というものを見た。";
    for i in 0..paragraphs {
        let kind = if i % 20 == 0 && !plain {
            BlockKind::Heading(2)
        } else {
            BlockKind::Paragraph
        };
        let text = if kind == BlockKind::Paragraph {
            body
        } else {
            "見出し"
        };
        let b = d.new_block(BlockAttrs::new(kind), text);
        let id = b.id.clone();
        ops.push(Op::InsertBlock { after, block: b });
        after = Some(id);
    }
    d.apply(Transaction {
        ops,
        ..Transaction::user()
    })
    .expect("文書");
    d
}

fn main() {
    let paragraphs: usize = std::env::args().nth(1).map_or(1000, |a| a.parse().expect("段落の数"));
    let doc = big_document(paragraphs, std::env::args().nth(2).is_some());
    let chars: usize = doc.blocks().iter().map(|b| b.len()).sum();
    let target = doc.blocks()[paragraphs - 10].id.clone();
    let mut app = App::new(doc.clone(), None);
    app.canvas_mut().set_selection(
        &doc,
        Selection::caret(Position::new(target, 10)),
    );
    let t_build = Instant::now();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1280.0, 800.0))
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    let build_ms = t_build.elapsed().as_secs_f64() * 1000.0;
    let mut startup = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        h.run_steps(1);
        startup.push(format!("{:.1}", t.elapsed().as_secs_f64() * 1000.0));
    }
    let mut times = Vec::new();
    for _ in 0..50 {
        h.event(Event::Text("あ".into()));
        let t = Instant::now();
        h.run_steps(1);
        times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let mut idle = Vec::new();
    for _ in 0..20 {
        let t = Instant::now();
        h.run_steps(1);
        idle.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let typed = h.state().session().doc().blocks()[paragraphs - 10].text().matches('あ').count();
    times.sort_by(f64::total_cmp);
    idle.sort_by(f64::total_cmp);
    let med = |v: &[f64]| v[v.len() / 2];
    println!("文書: {paragraphs} 段落、{chars} 字");
    println!("起動（最初のフレームで全段落を配置）: {build_ms:.0} ms");
    println!("入力された「あ」: {typed} 字（50 字のはず。元の本文にあった分を含む）");
    println!("その後の 5 フレーム（ms）: {}", startup.join(", "));
    let caret = h.state_mut().canvas_mut().caret_rect();
    println!("キャレットの位置（画面座標）: {caret:?}");
    println!(
        "1 字入力したフレーム: 中央値 {:.2} ms、最大 {:.2} ms（50 回）",
        med(&times),
        times.last().copied().unwrap_or(0.0)
    );
    println!("入力のないフレーム: 中央値 {:.2} ms", med(&idle));
    // Press PageDown repeatedly
    let mut pages = Vec::new();
    for _ in 0..30 {
        let t = Instant::now();
        h.key_press(egui::Key::PageDown);
        h.run_steps(1);
        pages.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    pages.sort_by(f64::total_cmp);
    println!("PageDown のフレーム: 中央値 {:.2} ms、最大 {:.2} ms（30 回）", med(&pages), pages.last().copied().unwrap_or(0.0));
    // With everything selected (when headings are mixed in, checking the kinds of paragraphs ends early)
    let doc = h.state().session().doc().clone();
    let at = |i: usize| Position::new(doc.blocks()[i].id.clone(), 0);
    h.state_mut().canvas_mut().set_selection(&doc, Selection { anchor: at(0), focus: at(paragraphs - 1) });
    h.run_steps(3);
    let mut all = Vec::new();
    for _ in 0..10 {
        let t = Instant::now();
        h.run_steps(1);
        all.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    all.sort_by(f64::total_cmp);
    println!("全部選んだままのフレーム: 中央値 {:.2} ms", med(&all));
}
