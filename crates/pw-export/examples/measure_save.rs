//! Measures the time to save and export a large document (the file is only read, never written).
//!
//! `cargo run --release -p pw-export --example measure_save -- <EPUB>`

use std::time::Instant;

use pw_export::{LayoutCache, SaveOptions, load, save_with};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read(std::env::args().nth(1).ok_or("EPUB を指定してください")?)?;
    let t = Instant::now();
    let mut doc = load(&bytes)?.doc;
    let chars: usize = doc.blocks().iter().map(|b| b.len()).sum();
    println!("読み込み: {:.2} 秒（{chars} 字、{} 段落）", t.elapsed().as_secs_f64(), doc.blocks().len());
    for i in 1..=3 {
        let (reflow, both) = (SaveOptions { reflow_only: true, ..Default::default() }, SaveOptions::default());
        let mut cache = LayoutCache::default();
        let t = Instant::now();
        save_with(&mut doc, &reflow, &mut cache)?;
        let reflow_time = t.elapsed().as_secs_f64();
        let t = Instant::now();
        save_with(&mut doc, &both, &mut cache)?;
        let first = t.elapsed().as_secs_f64();
        let t = Instant::now();
        save_with(&mut doc, &both, &mut cache)?;
        let again = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let pdf = pw_export::layout::pdf(&doc, "計測")?.len();
        println!(
            "{i} 回目: リフロー版だけ {reflow_time:.2} 秒、2 版同梱 {first:.2} 秒（{} ページ）、変更なしで保存し直し {again:.2} 秒、PDF {:.2} 秒（{} KB）",
            cache.pages().unwrap_or(0),
            t.elapsed().as_secs_f64(),
            pdf / 1024
        );
    }
    Ok(())
}
