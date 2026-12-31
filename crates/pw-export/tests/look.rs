//! Puts the look (theme, colors, form of the headings) into pages, the reflowable version and docx.

use pw_export::{SaveOptions, load, save};
use pw_model::{Block, BlockAttrs, BlockKind, BodyText, Cell, Document, IdGen, Look, Mark, MarkKind, Mode};

fn doc(look: Option<Look>) -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let mut b = |k, t: &str| m.new_block(BlockAttrs::new(k), t);
    let blocks: Vec<Block> = vec![
        b(BlockKind::Heading(1), "大見出し").with_marks([Mark::new(MarkKind::Ruby { text: "だいみ".into(), alt: false }, 0..2), Mark::new(MarkKind::Link("https://example.com/".into()), 3..4)]),
        b(BlockKind::Paragraph, "本文の文。"),
        b(BlockKind::Heading(2), "中見出し"),
        b(BlockKind::Paragraph, "次の文。"),
        b(BlockKind::Heading(3), "小見出し"),
        b(BlockKind::Heading(5), "深い見出し"),
        b(BlockKind::Cell(Cell::new(1, 0, 0, true)), "表の見出し"),
        b(BlockKind::Cell(Cell::new(1, 1, 0, false)), "値"),
    ];
    let mut d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
    d.look = look;
    d
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name(name).unwrap(), &mut s).unwrap();
    s
}

fn css(d: &Document) -> String {
    let bytes = save(&mut d.clone(), &SaveOptions::default()).unwrap();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
    let name = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).find(|n| n.ends_with("theme.css")).unwrap();
    part(&bytes, &name)
}

#[test]
fn every_theme_survives_a_save() {
    for t in Look::THEMES {
        for mode in [Mode::Yokogaki, Mode::Genko] {
            let mut d = doc(Look::themed(t).unwrap().normalized());
            d.mode = mode;
            let back = load(&save(&mut d.clone(), &SaveOptions::default()).unwrap()).unwrap().doc;
            assert_eq!(back.look, d.look, "{t}");
            assert_eq!(back.blocks().iter().map(Block::text).collect::<Vec<_>>(), d.blocks().iter().map(Block::text).collect::<Vec<_>>());
        }
    }
}

#[test]
fn reflow_css_only_when_chosen() {
    let plain = css(&doc(None));
    assert!(!plain.contains("prefers-color-scheme"));
    let report = css(&doc(Look::themed("report")));
    assert!(report.starts_with(&plain) || report.contains("color: #1f3a6e"), "{report}");
    for want in ["h1 { font-size: 1.6em; font-weight: bold;", "h3, h4, h5, h6 {", "color: #3e5c96;", "th { background: #e9eef6; }", "h1, h2, h3, h4, h5, h6 { color: inherit; }", "th { background: transparent; }"] {
        assert!(report.contains(want), "{want}\n{report}");
    }
    // With only black, nothing is written about colors
    let letter = css(&doc(Look::themed("letter")));
    assert!(letter.contains("text-align: center") && !letter.contains("prefers-color-scheme"), "{letter}");
    // The reader decides the size of the text
    let mut large = doc(Look::themed("large"));
    large.body_text = Some(BodyText { size: 140, pitch: 245 });
    assert!(!css(&large).contains("14pt"));
}

#[test]
fn docx_styles() {
    let styles = |l| part(&pw_export::docx::write(&doc(l), "T").unwrap(), "word/styles.xml");
    let plain = styles(None);
    assert!(!plain.contains("<w:color"));
    let report = styles(Look::themed("report"));
    assert!(report.contains("<w:color w:val=\"1F3A6E\"/>") && report.contains("<w:color w:val=\"3E5C96\"/>"), "{report}");
    let letter = styles(Look::themed("letter"));
    assert_eq!(letter.matches("<w:jc w:val=\"center\"/>").count(), 1);
}

#[cfg(windows)]
mod pages {
    use super::*;
    use pw_model::Colors;
    use pw_page::{Color, GlyphRun, Item};

    fn runs(d: &Document) -> Vec<GlyphRun> {
        let p = pw_export::layout::layout(d, "T").unwrap();
        p.pages.iter().flat_map(|p| &p.items).filter_map(|i| match i {
            Item::Glyphs(g) => Some(g.clone()),
            Item::Cell(c) => Some(c.run.clone()),
            _ => None,
        }).collect()
    }

    fn color_of(all: &[GlyphRun], c: char) -> Color {
        all.iter().find(|r| r.glyphs.iter().any(|g| g.text.contains(c))).unwrap_or_else(|| panic!("{c}")).color
    }

    /// The text and ruby of headings get the color, and the text, the text in tables and links do not change.
    /// The same on manuscript paper.
    #[test]
    fn colors() {
        for mode in [Mode::Yokogaki, Mode::Genko] {
            let mut d = doc(Some(Look::default().with_colors(Colors::named("green").unwrap())));
            d.mode = mode;
            let all = runs(&d);
            let (dark, light) = (Color(0x1E, 0x5A, 0x3C), Color(0x3A, 0x73, 0x56));
            for (c, want) in [('大', dark), ('だ', dark), ('中', dark), ('小', light), ('深', light), ('本', Color::BLACK), ('値', Color::BLACK)] {
                assert_eq!(color_of(&all, c), want, "{mode:?} {c}");
            }
            d.look = None;
            for c in "大だ中小深本値".chars() {
                assert_eq!(color_of(&runs(&d), c), Color::BLACK);
            }
        }
    }

    /// A heading with the weight "Normal" is laid out with a really light face. The size is in proportion to
    /// the text.
    #[test]
    fn weight_and_size() {
        let mut d = doc(Look::themed("novel"));
        let find = |d: &Document, c: char| {
            let p = pw_export::layout::layout(d, "T").unwrap();
            let r = runs(d).into_iter().find(|r| r.glyphs.iter().any(|g| g.text.contains(c))).unwrap();
            (r.size, p.fonts[r.font].weight, r.bold)
        };
        let (size, weight, bold) = find(&d, '大');
        assert!((size - 15.0).abs() < 0.01 && weight < 600 && !bold, "{size} {weight} {bold}");
        let (_, weight, bold) = find(&d, '小');
        assert!(weight >= 600 || bold, "小見出しは太字");
        d.body_text = Some(BodyText { size: 200, pitch: 350 });
        assert!((find(&d, '大').0 - 30.0).abs() < 0.01);
    }

    /// The number and size of the squares on manuscript paper do not change.
    #[test]
    fn manuscript_squares_stay() {
        let squares = |l| {
            let mut d = doc(l);
            d.mode = Mode::Genko;
            let p = pw_export::layout::layout(&d, "T").unwrap();
            p.pages.iter().flat_map(|p| &p.items).filter_map(|i| if let Item::Rect { x, y, w, h, stroke: Some(_), .. } = i { Some([*x, *y, *w, *h]) } else { None }).collect::<Vec<_>>()
        };
        assert_eq!(squares(None), squares(Look::themed("novel")));
    }
}
