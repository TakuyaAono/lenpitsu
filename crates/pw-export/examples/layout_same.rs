//! Lays out random documents with many kinds of things in them, and prints short digests of the contents of
//! the pages, the PDF and the fixed-layout EPUB. For comparing before and after rewriting the layout, to make
//! sure that nothing has changed anywhere (for a long document, `layout_digest`).
//!
//! `cargo run --release -p pw-export --example layout_same -- [number of documents (300 if omitted)] > before.txt`

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;

use pw_model::{Block, BlockAttrs, BlockKind, BodyText, Document, IdGen, Look, PageSetup, Picture, Toc};

fn digest(b: impl Hash) -> String {
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    format!("{:016x}", h.finish())
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }

    fn text(&mut self, most: usize) -> String {
        const PARTS: [&str; 16] = [
            "吾輩は猫である。",
            "名前はまだ無い。",
            "「どこで生れたか」と、",
            "Lenpitsu は Rust で書く。",
            "<ruby>図書館<rt>としょかん</rt></ruby>で",
            "**太い字**と*斜めの字*、",
            "式 $\\frac{a}{b}+x^2$ と",
            "注のある文<footnote>短い注。</footnote>。",
            "注<footnote>長い注の文。長い注の文。長い注の文。長い注の文。長い注の文。長い注の文。長い注の文。</footnote>",
            "[リンク](https://example.com/)と",
            "한글と😀と、",
            "这是简体字。",
            "それから――「（二重）」……、",
            "a long English sentence with several words, ",
            "2026年12月31日",
            "\u{3000}",
        ];
        (0..self.roll(most + 1)).map(|_| PARTS[self.roll(PARTS.len())]).collect()
    }
}

fn png(w: u32, h: u32) -> pw_model::ImageData {
    let rgba = vec![200; (w * h * 4) as usize];
    pw_export::images::image_data("a.png", None, pw_image::Pixels { width: w, height: h, rgba }.to_png().expect("PNG"))
}

fn document(seed: u64) -> Document {
    let mut d = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut m = Document::with_id_gen(IdGen::fixed(seed));
    let mut blocks: Vec<Block> = Vec::new();
    let toc_at = d.roll(12);
    for i in 0..10 + d.roll(60) {
        if i == toc_at {
            blocks.push(m.new_block(BlockAttrs::new(BlockKind::Toc(Toc { depth: 1 + d.roll(3) as u8, title: d.roll(2) == 0 })), ""));
        }
        let mut b = match d.roll(16) {
            0 | 1 => m.new_block(BlockAttrs::new(BlockKind::Heading(1 + d.roll(4) as u8)), &["章の名前", "とても長い見出しなので、二行に折り返すことになるはずの見出し", "Title"][d.roll(3)]),
            2 | 3 => {
                let (t, k) = pw_model::read_source(&d.text(6));
                m.new_block(BlockAttrs::new(BlockKind::ListItem { ordered: d.roll(2) == 0, depth: d.roll(3) as u8 }), &t).with_marks(k)
            }
            4 => {
                let (w, h) = (10 + d.roll(40) as u32, 10 + d.roll(90) as u32);
                m.new_block(BlockAttrs::picture(Picture::new(png(w, h), 200 + d.roll(800) as u16)), "")
            }
            5 => {
                let cols = 1 + d.roll(5);
                let rows: Vec<Vec<String>> = (0..1 + d.roll(12)).map(|_| (0..cols).map(|_| if d.roll(9) == 0 { d.text(60) } else { d.roll(999).to_string() }).collect()).collect();
                let made = pw_model::table_blocks(&mut m, 100 + i as u32, &rows, cols, d.roll(2) == 0);
                blocks.extend(made.into_iter().map(|b| {
                    let (t, k) = pw_model::read_source(&b.text());
                    m.new_block(b.attrs.clone(), &t).with_marks(k)
                }));
                continue;
            }
            6 => {
                let (t, k) = pw_model::read_source("$$\\int_0^1 \\frac{x}{y}dx = \\sqrt{z}$$");
                m.new_block(BlockAttrs::new(BlockKind::Paragraph), &t).with_marks(k)
            }
            _ => {
                let (t, k) = pw_model::read_source(&d.text(25));
                m.new_block(BlockAttrs::new(BlockKind::Paragraph), &t).with_marks(k)
            }
        };
        b.attrs.break_before = d.roll(15) == 0;
        blocks.push(b);
    }
    let mut doc = Document::from_blocks(blocks, IdGen::fixed(seed + 1)).expect("文書");
    doc.meta.language = ["ja", "ja", "ja", "en", "zh-Hans"][d.roll(5)].into();
    let themes: Vec<_> = Look::THEMES.into_iter().collect();
    if d.roll(3) > 0 {
        doc.look = Look::themed(themes[d.roll(themes.len())]).and_then(|l| l.normalized());
    }
    let paper = |width, height, m| PageSetup { width, height, top: m, bottom: m, left: m, right: m };
    match d.roll(6) {
        0 => doc.page = Some(paper(2970, 2100, 200)),
        1 => doc.page = Some(paper(1280, 1820, 150)),
        2 => doc.page = Some(paper(1480, 2100, 0)),
        _ => {}
    }
    match d.roll(8) {
        0 => doc.body_text = Some(BodyText { size: 50, pitch: 80 }),
        1 => doc.body_text = Some(BodyText { size: 400, pitch: 700 }),
        2 => doc.body_text = Some(BodyText { size: 120, pitch: 240 }),
        _ => {}
    }
    doc
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let n: u64 = std::env::args().nth(1).map_or(Ok(300), |a| a.parse())?;
    for seed in 1..=n {
        let mut doc = document(seed);
        let mut pages = 0;
        pw_export::layout::layout_each(&doc, "題", &mut |s| {
            pages += usize::from(matches!(s, pw_export::layout::Step::Page(_)));
            pages < 3000
        })?;
        if pages >= 3000 {
            println!("{seed}: 終わらない {:?} {:?}", doc.page, doc.body_text);
            continue;
        }
        let made = pw_export::layout::layout(&doc, "題")?;
        println!("{seed}: {} ページ 出せない字 {} 画像 {}", made.pages.len(), made.missing, made.images.len());
        for (i, p) in made.pages.iter().enumerate() {
            println!("  ページ {i} {}", digest(format!("{p:?}")));
        }
        if seed % 10 == 0 {
            println!("  PDF {}", digest(pw_export::layout::pdf(&doc, "題")?));
            let epub = pw_export::save_fixed(&mut doc, &Default::default())?;
            let mut z = zip::ZipArchive::new(std::io::Cursor::new(epub))?;
            for i in 0..z.len() {
                let mut f = z.by_index(i)?;
                let mut b = Vec::new();
                f.read_to_end(&mut b)?;
                println!("  {} {} {}", f.name()?, b.len(), digest(&b));
            }
        }
    }
    Ok(())
}
