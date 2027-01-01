//! Shared parts of the UI tests.

use egui::Vec2;
use egui_kittest::Harness;
use postword::App;

/// Runs the application without showing it. `dt` is the seconds per step, `steps` the number of initial
/// steps.
pub fn show<'a>(app: App, (width, height): (f32, f32), dt: f32, steps: usize) -> Harness<'a, App> {
    let mut h = Harness::builder()
        .with_size(Vec2::new(width, height))
        .with_step_dt(dt)
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    h.run_steps(steps);
    h
}

/// Rewrites a file inside the EPUB with `edit` (stands in for a file edited with another tool).
#[allow(dead_code)]
pub fn rewrite_epub(bytes: &[u8], edit: impl Fn(&str, String) -> String) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let mut from = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..from.len() {
        let mut f = from.by_index(i).unwrap();
        let name = f.name().unwrap().to_string();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        let data = String::from_utf8(data).map_or_else(|e| e.into_bytes(), |s| edit(&name, s).into_bytes());
        to.start_file(name, zip::write::SimpleFileOptions::default().compression_method(f.compression())).unwrap();
        to.write_all(&data).unwrap();
    }
    to.finish().unwrap().into_inner()
}

/// After [`rewrite_epub`], adds one file.
#[allow(dead_code)]
pub fn add_to_epub(bytes: &[u8], name: &str, data: &[u8], edit: impl Fn(&str, String) -> String) -> Vec<u8> {
    use std::io::{Cursor, Write};
    let mut to = zip::ZipWriter::new_append(Cursor::new(rewrite_epub(bytes, edit))).unwrap();
    to.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
    to.write_all(data).unwrap();
    to.finish().unwrap().into_inner()
}

/// A document with paragraphs only. The paragraph numbers from the 2nd on start at `p_1`.
#[allow(dead_code)]
pub fn paragraphs(texts: &[&str]) -> pw_model::Document {
    use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Document, Op, Transaction};
    let mut doc = Document::new();
    let mut after = doc.blocks()[0].id.clone();
    let mut ops = vec![Op::InsertText { block: after.clone(), at: 0, text: texts[0].into(), marks: vec![] }];
    for (i, t) in texts.iter().enumerate().skip(1) {
        let id = BlockId::new(format!("p_{i}")).unwrap();
        ops.push(Op::InsertBlock { after: Some(after), block: Block::new(id.clone(), BlockAttrs::new(BlockKind::Paragraph), t) });
        after = id;
    }
    doc.apply(Transaction { ops, ..Transaction::user() }).unwrap();
    doc
}

/// A document of one paragraph, made from the notation shown to the AI (furigana, math and footnotes written
/// as text).
#[allow(dead_code)]
pub fn with_source(src: &str) -> pw_model::Document {
    use pw_model::{BlockAttrs, BlockKind, Document, IdGen};
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let (t, marks) = pw_model::read_source(src);
    let b = m.new_block(BlockAttrs::new(BlockKind::Paragraph), &t).with_marks(marks);
    Document::from_blocks(vec![b], IdGen::fixed(2)).unwrap()
}

/// A copy of the BIZ UD fonts of Windows with only the embedding permission changed (passes for the
/// downloaded version).
#[allow(dead_code)]
pub fn installable(mut d: Vec<u8>) -> Vec<u8> {
    let n = |d: &[u8], at: usize| u32::from_be_bytes(d[at..at + 4].try_into().unwrap()) as usize;
    for i in 0..n(&d, 8) {
        let face = n(&d, 12 + 4 * i);
        let tables = usize::from(u16::from_be_bytes([d[face + 4], d[face + 5]]));
        let os2 = (0..tables).map(|t| face + 12 + 16 * t).find(|t| &d[*t..t + 4] == b"OS/2").unwrap();
        let at = n(&d, os2 + 8) + 8;
        d[at..at + 2].copy_from_slice(&[0, 0]);
    }
    d
}
