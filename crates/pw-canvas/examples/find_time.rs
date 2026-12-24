//! Measures the time finding and replacing take in a long document
//! (`cargo run --release -p pw-canvas --example find_time`).

use std::collections::HashSet;
use std::time::Instant;

use pw_canvas::find::{Finder, Options, replace};
use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Document, IdGen, Position, Selection, Session};

fn main() {
    let line = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。";
    let n = 310_000 / line.chars().count();
    let block = |i| Block::new(BlockId::new(format!("p{i}")).unwrap(), BlockAttrs::new(BlockKind::Paragraph), line);
    let doc = Document::from_blocks((0..n).map(block).collect(), IdGen::new()).unwrap();
    let first = doc.blocks()[0].id.clone();
    let mut s = Session::new(doc);
    let time = |name: &str, f: &mut dyn FnMut() -> usize| {
        let t = Instant::now();
        let n = f();
        println!("{name}: {n} 件、{:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    };
    let mut f = Finder::default();
    for w in ["猫", "名前", "見つからない言葉", "ニャー"] {
        time(&format!("「{w}」を初めて探す"), &mut || f.find(s.doc(), w, Options::default()).len());
    }
    time("変わらないまま探し直す", &mut || f.find(s.doc(), "ニャー", Options::default()).len());
    let hits = f.find(s.doc(), "名前", Options::default());
    let sel = Selection::caret(Position::new(first, 0));
    time("すべて置き換える", &mut || replace(&mut s, &sel, &hits, "名まえ", &HashSet::new(), 0).unwrap().count);
    time("取り消す", &mut || usize::from(s.undo().is_some()));
}
