//! Checks printing. Prints to "Microsoft Print to PDF", not to paper.
//!
//! `cargo run -p postword --example print_check -- out/print [EPUB to open]`

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use std::sync::Arc;

    use postword::print::win::WinPrinter;
    use postword::print::{Placing, Printer, Sizes, Work, dmm};
    use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mode, PAPERS};

    let mut args = std::env::args().skip(1).peekable();
    // Checks only the Windows print dialog (it comes to the front, so run it while the PC is not in use)
    if args.peek().is_some_and(|a| a == "--dialog") {
        let r = postword::print::win::pick(postword::print::Ask { sheet: (dmm(2970.0), dmm(2100.0)), hwnd: None });
        match r {
            postword::print::Picked::Printer(p) => println!("選んだ: {:?}", p.paper()),
            postword::print::Picked::Cancelled => println!("やめた"),
            postword::print::Picked::NoPrinter => println!("プリンターがない"),
            postword::print::Picked::Failed(e) => println!("失敗: {e}"),
        }
        return;
    }
    let dir = std::path::PathBuf::from(args.next().unwrap_or_else(|| "out/print".into()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::path::absolute(&dir).unwrap();
    let text = "夏休みの前には、一人五冊まで本を借りられます。借りる本は、図書館の入り口の台で受け付けます。混み合うのは昼休みなので、急がない人は放課後に来てください。";
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let blocks = (0..60)
        .map(|i| if i % 6 == 0 { m.new_block(BlockAttrs::new(BlockKind::Heading(1)), &format!("見出し {}", i / 6 + 1)) } else { m.new_block(BlockAttrs::new(BlockKind::Paragraph), text) })
        .collect();
    let mut plain = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
    if let Some(p) = args.next() {
        plain = pw_export::load(&std::fs::read(p).unwrap()).unwrap().doc;
    }
    let mut genko = plain.clone();
    genko.mode = Mode::Genko;
    for (name, doc, paper, placing) in [
        ("same", &plain, None, Placing::Actual),
        ("a5-a4-two", &plain, Some("A4"), Placing::TwoUp),
        ("a5-a4-fit", &plain, Some("A4"), Placing::Fit),
        ("a5-a4-actual", &plain, Some("A4"), Placing::Actual),
        ("genko-same", &genko, None, Placing::Actual),
        ("genko-a4", &genko, Some("A4"), Placing::Fit),
    ] {
        let laid = pw_export::layout::layout(doc, name).unwrap();
        let page = (laid.pages[0].width, laid.pages[0].height);
        let size = paper.map_or(page, |n| PAPERS.iter().find(|p| p.0 == n).map(|p| (dmm(p.1.into()), dmm(p.2.into()))).unwrap());
        let sizes = Sizes { page, paper: size, vertical: doc.mode == Mode::Genko };
        // Make it an odd number, to see the blank on the last sheet too
        let n = laid.pages.len().min(5);
        let mut laid = laid;
        let pages: Vec<_> = std::mem::take(&mut laid.pages).into_iter().map(Arc::new).collect();
        let sheet = if paper.is_some() { sizes.sheet(placing) } else { page };
        let file = dir.join(format!("{name}.pdf"));
        let _ = std::fs::remove_file(&file);
        let mut p = WinPrinter::named("Microsoft Print to PDF", sheet, Some(file.display().to_string())).unwrap();
        let (w, h, edges) = p.paper().unwrap();
        let list: Vec<usize> = (0..n).collect();
        let work = Work { title: name.into(), head: Arc::new(laid), pages, sheets: sizes.sheets_on(&list, placing, w, h) };
        let start = std::time::Instant::now();
        assert!(p.start(name).unwrap());
        assert!(p.print(&work, &mut |_| true).unwrap());
        println!("{name}: 頼んだ紙 {sheet:.0?} 紙 {w:.0}×{h:.0} 端 {edges:.1?} {} 枚 倍率 {:.3} {:?}", work.sheets.len(), work.sheets[0].spots[0].scale, start.elapsed());
    }
}
