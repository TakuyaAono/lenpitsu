//! Writes the sample document in every export format (to check by eye and to open in other software).
//!
//! `cargo run -p pw-export --example export_all -- <folder> [picture files…]`

use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mark, MarkKind, Mode};

/// A sample picture with changing colors.
fn sample(w: u32, h: u32, clear: bool) -> Vec<u8> {
    let rgba = (0..h).flat_map(|y| (0..w).flat_map(move |x| [(x * 255 / w) as u8, (y * 255 / h) as u8, 160, if clear { (x * 255 / w) as u8 } else { 255 }])).collect();
    pw_image::Pixels { width: w, height: h, rgba }.to_png().expect("PNG")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).ok_or("フォルダを指定してください")?);
    std::fs::create_dir_all(&dir)?;
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let mut block = |k, parts: &[(&str, &[MarkKind])]| {
        let (mut text, mut marks, mut at) = (String::new(), Vec::new(), 0);
        for (t, kinds) in parts {
            let n = pw_model::text::graphemes(t).len();
            marks.extend(kinds.iter().map(|k| Mark::new(k.clone(), at..at + n)));
            text.push_str(t);
            at += n;
        }
        m.new_block(BlockAttrs::new(k), &text).with_marks(marks)
    };
    use MarkKind::*;
    let li = |ordered, depth| BlockKind::ListItem { ordered, depth };
    let link = Link("https://example.com/".into());
    let blocks = vec![
        block(BlockKind::Heading(1), &[("書き出しの見本", &[])]),
        block(
            BlockKind::Paragraph,
            &[
                ("　段落の中で", &[]),
                ("太字", &[Bold]),
                ("、", &[]),
                ("斜体", &[Italic]),
                ("、", &[]),
                ("太い斜体 Bold Italic", &[Bold, Italic]),
                ("、", &[]),
                ("下線 with Latin と続く", &[Underline]),
                ("、", &[]),
                ("取り消し線", &[Strike]),
                ("を使える。水は H", &[]),
                ("2", &[Subscript]),
                ("O、面積は 10 m", &[]),
                ("2", &[Superscript]),
                ("。くわしくは", &[]),
                ("見本のページ", &[link]),
                ("を見る。行の終わりで折り返しても、飾りが次の行に正しく続くことを確かめるために", &[]),
                ("長い下線を引いて、二行にわたるところまで文字を並べておく", &[Underline]),
                ("。", &[]),
            ],
        ),
        block(BlockKind::Heading(2), &[("見出しの中の", &[]), ("飾り", &[Underline])]),
        block(li(true, 0), &[("一つめ", &[Bold])]),
        block(li(false, 1), &[("内側の点", &[])]),
        block(li(true, 0), &[("二つめ", &[])]),
        block(BlockKind::Paragraph, &[("数式 ", &[]), ("\u{FFFC}", &[MarkKind::math("\\frac{a}{b}", false)]), (" と ", &[]), ("例の書体", &[Font("Yu Gothic".into())])]),
        block(BlockKind::Paragraph, &[("「", &[]), ("「太字」", &[Bold]), ("」で終わる。", &[])]),
    ];
    let mut blocks = blocks;
    // Pictures: a transparent PNG (with a description), a decorative PNG, an SVG that cannot be shown, and
    // the given files
    let mut pictures = vec![
        ("mado.png".to_string(), sample(480, 270, true), 600, "色の\"見本\" <1> & 半分は透ける", false),
        ("飾り.png".to_string(), sample(400, 40, false), 1000, "", true),
        ("map.svg".to_string(), b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9\" height=\"9\"/>".to_vec(), 400, "地図", false),
    ];
    for p in std::env::args().skip(2) {
        let name = std::path::Path::new(&p).file_name().ok_or("名前がありません")?.to_string_lossy().to_string();
        let bytes = pw_image::import(&std::fs::read(&p)?).map_err(|e| format!("{p}: {e:?}"))?.bytes;
        pictures.push((name, bytes, 700, "", false));
    }
    for (name, bytes, width, alt, decorative) in pictures {
        let image = pw_export::images::image_data(&name, None, bytes);
        let p = pw_model::Picture { alt: alt.into(), decorative, ..pw_model::Picture::new(image, width) };
        blocks.push(m.new_block(BlockAttrs::picture(p), ""));
    }
    blocks.push(m.new_block(BlockAttrs::new(BlockKind::Paragraph), "画像の後の段落。"));
    let mut doc = Document::from_blocks(blocks, IdGen::fixed(2))?;
    doc.meta.title = "書き出しの見本".into();
    doc.meta.language = "ja".into();
    for (name, mode) in [("yoko", Mode::Yokogaki), ("genko", Mode::Genko)] {
        doc.mode = mode;
        let w = |ext: &str, b: &[u8]| std::fs::write(dir.join(format!("{name}.{ext}")), b);
        let page = pw_export::layout::layout(&doc, &doc.meta.title)?;
        w("png", &pw_page::render_png(&page, 0, 144.0).ok_or("画像にできません")?)?;
        w("pdf", &pw_export::layout::pdf(&doc, &doc.meta.title)?)?;
        w("docx", &pw_export::docx::write(&doc, &doc.meta.title)?)?;
        w("md", pw_export::markdown::write(&doc, "images").as_bytes())?;
        w("fixed.epub", &pw_export::save_fixed(&mut doc.clone(), &Default::default())?)?;
        let mut with = doc.clone();
        with.fonts.body = Some("Yu Mincho".into());
        with.embedding = pw_model::FontEmbedding::Chosen;
        with.embed_fonts = ["Yu Mincho", "Yu Gothic", "Cambria Math"].map(String::from).to_vec();
        w("fonts.epub", &pw_export::save(&mut with.clone(), &Default::default())?)?;
        w("fonts-fixed.epub", &pw_export::save_fixed(&mut with, &Default::default())?)?;
        w("both.epub", &pw_export::save(&mut doc.clone(), &Default::default())?)?;
    }
    Ok(())
}
