//! The look of the writing view (theme, colors, styles).

use egui::Color32;
use pw_model::{Block, BlockAttrs, BlockKind, Cell, Colors, Document, Look, Mark, MarkKind, Toc};

use crate::canvas::testing;

fn doc() -> Document {
    let mut m = Document::with_id_gen(pw_model::IdGen::fixed(1));
    let mut b = |k, t: &str| m.new_block(BlockAttrs::new(k), t);
    let ruby = b(BlockKind::Heading(1), "見出し").with_marks([Mark::new(MarkKind::Ruby { text: "みだ".into(), alt: false }, 0..2)]);
    let blocks: Vec<Block> = vec![
        ruby,
        b(BlockKind::Heading(2), "中"),
        b(BlockKind::Heading(3), "小"),
        b(BlockKind::Heading(5), "深い"),
        b(BlockKind::Paragraph, "本文"),
        b(BlockKind::Cell(Cell::new(1, 0, 0, true)), "表"),
        b(BlockKind::Toc(Toc { depth: 3, title: true }), ""),
    ];
    Document::from_blocks(blocks, pw_model::IdGen::fixed(2)).unwrap()
}

#[test]
fn sizes_follow_the_ratio_to_standard() {
    let mut d = doc();
    let was = testing::styles(&d);
    // The same if the values are those of standard, even if there are values
    d.look = Some(Look::default());
    assert_eq!(testing::styles(&d), was);
    d.look = Look::themed("large");
    let now = testing::styles(&d);
    assert!((now[0].0 - 26.0 * 150.0 / 160.0).abs() < 0.01, "{now:?}");
    assert_eq!((now[2].0, now[3].0), (18.0, 16.0));
    assert_eq!(now[4].0, 16.0);
    // Light headings, centered
    d.look = Look::themed("letter");
    let now = testing::styles(&d);
    assert_eq!(now.iter().map(|s| s.1).collect::<Vec<_>>(), [400.0, 400.0, 700.0, 700.0, 400.0, 700.0, 400.0]);
}

#[test]
fn colors_reach_the_letters_and_readings() {
    let mut d = doc();
    let ink = crate::canvas::INK;
    assert!(testing::inks(&d).iter().all(|c| *c == [ink; 2]));
    d.look = Some(Look::default().with_colors(Colors::named("crimson").unwrap()));
    let (dark, light) = (Color32::from_rgb(0x7E, 0x24, 0x36), Color32::from_rgb(0x9C, 0x43, 0x54));
    // For paragraphs without ruby, the second one is the same as the color of the text
    assert_eq!(testing::inks(&d), [[dark; 2], [dark; 2], [light; 2], [light; 2], [ink; 2], [ink; 2]]);
}
