//! The layout always finishes. If it does not, saving does not finish either, and what was written is lost.

#![cfg(windows)]

use pw_export::layout::layout;
use pw_model::{BlockAttrs, BlockKind, BodyText, Document, GridSetup, IdGen, Mode, PageSetup, table_blocks};

/// A table whose heading row is `head` lines high, with a long footnote in the next row. The bottom margin is
/// `bottom` (in units of 0.1 mm).
fn document(head: usize, bottom: u16) -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let rows = vec![vec!["見出しの文字。".repeat(head * 4)], vec!["一".into()], vec!["本文の文字。".repeat(200)], vec!["終".into()]];
    let mut blocks = table_blocks(&mut m, 1, &rows, 1, true);
    let note = "長い注の文。".repeat(300);
    let (t, marks) = pw_model::read_source(&format!("始<footnote>{note}</footnote>{}", "本文の文字。".repeat(200)));
    blocks[2] = m.new_block(blocks[2].attrs.clone(), &t).with_marks(marks);
    let mut d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
    d.page = Some(PageSetup { bottom, ..d.page_setup() });
    d
}

/// A table with a tall heading row and a long footnote.
#[test]
fn tall_headers_with_long_notes() {
    for head in 5..=11 {
        for bottom in (150..260).step_by(2) {
            let d = document(head, bottom);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || drop(tx.send(layout(&d, "T").unwrap())));
            let Ok(p) = rx.recv_timeout(std::time::Duration::from_secs(20)) else {
                eprintln!("終わらない: {head} {bottom}");
                // Stops before the thread that keeps laying out uses up the memory
                std::process::exit(1);
            };
            let count = |c: &str| -> usize {
                let glyphs = p.pages.iter().flat_map(|p| &p.items).filter_map(|i| if let pw_page::Item::Glyphs(g) = i { Some(&g.glyphs) } else { None });
                glyphs.flatten().map(|g| g.text.matches(c).count()).sum()
            };
            assert_eq!((count("始"), count("本"), count("長")), (1, 200, 300), "字が落ちたり、2 回出たりしない: {head} {bottom}");
        }
    }
}

/// Even with the smallest paper and the largest text, the safeguard (the number of pages) does not stop the
/// layout.
#[test]
fn many_pages_are_not_taken_for_a_loop() {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let mut blocks = Vec::new();
    let note = "i<footnote>iiiiiiiiiiiiiiiiiiii</footnote>";
    let kinds = [BlockKind::Heading(1), BlockKind::ListItem { ordered: true, depth: 3 }, BlockKind::Paragraph];
    for i in 0..600 {
        let (t, marks) = pw_model::read_source(&[note.to_string(), "漢 ".repeat(20), "$$x$$".into(), String::new()][i % 4]);
        let mut b = m.new_block(BlockAttrs::new(kinds[i % 3]), &t).with_marks(marks);
        b.attrs.break_before = true;
        blocks.push(b);
    }
    blocks.extend(table_blocks(&mut m, 1, &vec![vec!["i".repeat(9); 8]; 300], 8, true));
    let mut d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
    d.page = Some(PageSetup { width: 0, height: 0, ..d.page_setup() }.normalized());
    d.body_text = Some(BodyText { size: 400, pitch: 1600 }.normalized());
    let p = layout(&d, "T").unwrap();
    assert!(p.pages.len() > 2000, "{}", p.pages.len());
    d.mode = Mode::Genko;
    d.grid = Some(GridSetup { chars: 0, lines: 0, ..Default::default() }.normalized());
    assert!(layout(&d, "T").unwrap().pages.len() > 600);
}

/// Reading a random formula always finishes.
#[test]
fn any_formula_ends() {
    const PARTS: [&str; 30] = [
        "\\frac", "\\sqrt", "[", "]", "{", "}", "^", "_", "\\left", "\\right", "(", ")", "\\begin{matrix}", "\\end{matrix}", "&", "\\\\", "x", "1", "\\text{", "\\sum", "\\", " ",
        "あ", "'", "\\begin{cases}", "\\end{cases}", "\\begin{", "%", "$", "/",
    ];
    let mut x = 88_172_645_463_325_252u64;
    let mut roll = move |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as usize % n
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..200_000 {
            let s: String = (0..1 + roll(14)).map(|_| PARTS[roll(PARTS.len())]).collect();
            if tx.send(s.clone()).is_err() {
                return;
            }
            let _ = suushiki::parse(&s);
            let _ = (suushiki::simple_to_latex(&s), suushiki::latex_to_simple(&s));
        }
    });
    let mut last = String::new();
    loop {
        match rx.recv_timeout(std::time::Duration::from_secs(20)) {
            Ok(s) => last = s,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {
                eprintln!("終わらない式: {last}");
                std::process::exit(1);
            }
        }
    }
}
