//! Measures the time "See as pages" takes for a large document (layout, and rendering one page).
//!
//! `cargo run --release -p pw-export --example measure_pages -- [characters (default 300000)] [genko]`

use std::time::Instant;

use pw_model::{BlockAttrs, BlockKind, Document, IdGen};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let want: usize = std::env::args().nth(1).map_or(Ok(300_000), |a| a.parse())?;
    let text = "夏休みの前には、一人五冊まで本を借りられます。借りる本は、図書館の入り口の台で受け付けます。混み合うのは昼休みなので、急がない人は放課後に来てください。EPUBやPDFの資料も、カウンターで相談できます。";
    let mut maker = Document::with_id_gen(IdGen::fixed(1));
    let (mut blocks, mut chars) = (Vec::new(), 0);
    while chars < want {
        let b = if blocks.len() % 20 == 0 {
            maker.new_block(BlockAttrs::new(BlockKind::Heading(2)), &format!("第 {} 節", blocks.len() / 20 + 1))
        } else {
            maker.new_block(BlockAttrs::new(BlockKind::Paragraph), text)
        };
        chars += b.len();
        blocks.push(b);
    }
    let doc = Document::from_blocks(blocks, IdGen::fixed(2)).map_err(|e| format!("{e:?}"))?;
    println!("{chars} 字、{} 段落", doc.blocks().len());
    let genko = std::env::args().nth(2).is_some_and(|a| a == "genko");
    let mut doc = doc;
    if genko {
        doc.mode = pw_model::Mode::Genko;
    }
    for i in 1..=3 {
        let t = Instant::now();
        let mut first = None;
        pw_export::layout::layout_each(&doc, "計測", &mut |s| {
            if let pw_export::layout::Step::Page(_) = s {
                first = Some(t.elapsed().as_secs_f64());
            }
            first.is_none()
        })?;
        let first = first.ok_or("ページがない")?;
        let t = Instant::now();
        let made = pw_export::layout::layout(&doc, "計測")?;
        let all = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let pm = pw_page::render_page(&made, 1, 150.0).ok_or("絵にできない")?;
        println!("{i} 回目: 最初のページまで {first:.2} 秒、組む {all:.2} 秒（{} ページ）、絵 {:.0} ミリ秒（{}×{}）", made.pages.len(), t.elapsed().as_secs_f64() * 1000.0, pm.width(), pm.height());
    }
    Ok(())
}
