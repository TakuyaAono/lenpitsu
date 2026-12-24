//! Turns the contents of layout and saving into a short value and prints it with the time taken. For checking
//! that the result is the same before and after speeding up the layout.
//!
//! `cargo run --release -p pw-export --example layout_digest -- [characters (default 300000)] [document language (default Japanese)] > before.txt`
//!
//! Repeating the same sentence would favor the caching of glyph shapes too much, so the text is generated
//! from fixed random numbers.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::time::Instant;

use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mark, MarkKind, Mode, ruby_mark};

fn digest(b: impl Hash) -> String {
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn document(want: usize) -> Document {
    let mut x = 88_172_645_463_325_252u64;
    let mut rnd = move |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    // About 2,000 characters from the range of common kanji
    let kanji: Vec<char> = "亜哀愛悪握圧扱安案暗以衣位囲医依委威為胃異移維緯域育一壱逸芋引印因姻員院陰飲隠韻右宇羽雨運雲営栄永泳英映衛詠鋭易疫益液駅悦越謁閲円延沿炎園煙遠鉛塩演縁汚王凹央応往押欧殴桜翁奥横屋億憶虞乙卸音恩温穏".chars().chain((0..1900).filter_map(|i| char::from_u32(0x4E00 + i * 7))).collect();
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let (mut blocks, mut chars) = (Vec::new(), 0);
    while chars < want {
        let i = blocks.len();
        let kind = match i % 25 {
            0 => BlockKind::Heading(1 + (i / 25 % 3) as u8),
            7 | 8 => BlockKind::ListItem { ordered: i % 2 == 0, depth: (i % 2) as u8 },
            _ => BlockKind::Paragraph,
        };
        let mut t: Vec<String> = Vec::new();
        let n = if matches!(kind, BlockKind::Paragraph) { 40 + rnd(140) } else { 8 + rnd(10) };
        while t.len() < n {
            match rnd(100) {
                0..=54 => t.push(char::from_u32(0x3042 + rnd(80) as u32).unwrap().into()),
                55..=62 => t.push(char::from_u32(0x30A2 + rnd(80) as u32).unwrap().into()),
                63..=88 => t.push(kanji[rnd(kanji.len())].into()),
                89..=94 => t.push(["、", "。", "「", "」", "（", "）", "・", "――", "……", "！"][rnd(10)].into()),
                95 => t.extend(["12", "3", "A", "2026", "é", "がき\u{3099}", "𠮷", "①"][rnd(8)].chars().map(String::from)),
                96 => t.push("\t".into()),
                // Characters handled differently by language (checks that Japanese did not change when the
                // definition for Chinese was added)
                97 => t.extend(["don’t", "·", "—", "——", "：", "；", "‘", "’", "“", "”", "？", "！！", "和/或", "〜", "％", "\u{3000}"][rnd(16)].chars().map(String::from)),
                _ => t.extend(["Lenpitsu", " office ", "AVATAR", "fi", "To"][rnd(5)].chars().map(String::from)),
            }
        }
        if i % 6 == 1 {
            t.insert(0, ["「", "（", "\u{3000}", "\t", "“"][rnd(5)].into());
        }
        let text = t.concat();
        let len = pw_model::text::graphemes(&text).len();
        let mut marks = Vec::new();
        if len > 30 {
            let mut add = |k: MarkKind, a: usize| marks.push(Mark::new(k, a..a + 3));
            match i % 9 {
                1 => add(MarkKind::Bold, 5),
                2 => add(MarkKind::Superscript, 5),
                3 => add(MarkKind::Font("Yu Gothic".into()), 5),
                4 => add(ruby_mark(&[], 5..8, "よみがな").kind, 5),
                5 => add(MarkKind::Italic, 5),
                _ => {}
            }
        }
        let mut b = m.new_block(BlockAttrs::new(kind), &text).with_marks(marks);
        if i % 31 == 5 {
            b = m.new_block(BlockAttrs::new(BlockKind::Paragraph), "式 \u{FFFC} の後").with_marks(vec![Mark::new(MarkKind::math("\\frac{a}{b}+\\sqrt{x}", false), 2..3)]);
        }
        chars += b.len();
        blocks.push(b);
    }
    Document::from_blocks(blocks, IdGen::fixed(2)).expect("文書")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let want: usize = std::env::args().nth(1).map_or(Ok(300_000), |a| a.parse())?;
    let mut doc = document(want);
    doc.meta.language = std::env::args().nth(2).unwrap_or_default();
    pw_export::fonts::book();
    for mode in [Mode::Yokogaki, Mode::Genko] {
        doc.mode = mode;
        let time = |f: &mut dyn FnMut()| {
            let mut v: Vec<f64> = (0..3)
                .map(|_| {
                    let t = Instant::now();
                    f();
                    t.elapsed().as_secs_f64()
                })
                .collect();
            v.sort_by(f64::total_cmp);
            v[1]
        };
        let mut made = None;
        let layout = time(&mut || made = Some(pw_export::layout::layout(&doc, "計測").expect("組版")));
        let made = made.expect("組版");
        let mut epub = Vec::new();
        let save = time(&mut || epub = pw_export::save(&mut doc.clone(), &Default::default()).expect("保存"));
        let mut pdf = Vec::new();
        let write = time(&mut || pdf = pw_export::layout::pdf(&doc, "計測").expect("PDF"));
        eprintln!("{mode:?} 組版 {layout:.2} 秒、2 版同梱の保存 {save:.2} 秒、PDF {write:.2} 秒（それぞれ 3 回の中央値）");
        println!("{mode:?} {} ページ", made.pages.len());
        for (i, p) in made.pages.iter().enumerate() {
            println!("ページ {i} {}", digest(format!("{p:?}")));
        }
        let docx = pw_export::docx::write(&doc, "計測").expect("docx");
        println!("docx {} {}", docx.len(), digest(&docx));
        println!("出せない字 {} PDF {} {}", made.missing, pdf.len(), digest(&pdf));
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(epub))?;
        for i in 0..z.len() {
            let mut f = z.by_index(i)?;
            let mut b = Vec::new();
            f.read_to_end(&mut b)?;
            println!("{} {} {}", f.name()?, b.len(), digest(&b));
        }
    }
    Ok(())
}
