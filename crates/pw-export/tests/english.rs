//! An English document comes out in fonts suited to English. Japanese mixed into it comes out too, in another
//! font.
#![cfg(windows)]

use pw_export::fonts;
use pw_export::layout::layout;
use pw_export::typeset::Typeset;
use pw_model::{BaseFonts, BlockAttrs, BlockKind, Document, IdGen, Mode};
use pw_page::Item;

fn doc(kind: BlockKind, text: &str, font: Option<&str>) -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let b = m.new_block(BlockAttrs::new(kind), text);
    let mut d = Document::from_blocks(vec![b], IdGen::fixed(2)).unwrap();
    d.meta.language = "en-US".into();
    d.fonts.body = font.map(String::from);
    d
}

fn has(names: &[&str]) -> bool {
    names.iter().all(|n| fonts::book().get(n, 400).is_some())
}

/// The characters drawn, with the name of their font and the glyph number.
fn glyphs(d: &Document) -> Vec<(String, String, u16)> {
    let l = layout(d, "x").unwrap();
    let runs = l.pages[0].items.iter().filter_map(|i| match i {
        Item::Glyphs(r) => Some(r),
        Item::Cell(c) => Some(&c.run),
        _ => None,
    });
    runs.flat_map(|r| r.glyphs.iter().map(|g| (g.text.clone(), l.fonts[r.font].family.clone(), g.id))).collect()
}

#[test]
fn automatic_fonts_suit_english() {
    if !has(&["Georgia", "Segoe UI", "BIZ UDMincho"]) {
        return;
    }
    let (b, t, auto) = (fonts::book(), Typeset::of("en-GB"), BaseFonts::default());
    let names = |f: &BaseFonts| [b.body(t, f, 400), b.heading(t, f)].map(|x| x.unwrap().0.font.family.clone());
    assert_eq!(names(&auto), ["Georgia", "Segoe UI"]);
    // The font chosen is used as it is, whether it has Latin letters only or is a Japanese one
    for n in ["Segoe UI", "BIZ UDMincho"] {
        assert_eq!(names(&BaseFonts { body: Some(n.into()), ..Default::default() })[0], n);
        assert!(b.family(n).unwrap().covers(t));
    }
    // In a Japanese document, a font with Latin letters only is not used for the body text
    let ja = Typeset::of("ja");
    let georgia = BaseFonts { body: Some("Georgia".into()), ..Default::default() };
    assert_eq!(b.body(ja, &georgia, 400).unwrap().0.font.family, b.body(ja, &auto, 400).unwrap().0.font.family);
}

#[test]
fn japanese_in_english_text_is_drawn() {
    if !has(&["Georgia", "BIZ UDMincho"]) {
        return;
    }
    for mode in [Mode::Yokogaki, Mode::Genko] {
        for font in [None, Some("Arial")] {
            let mut d = doc(BlockKind::Paragraph, "Spring、「春の図書室」 – don’t—x", font);
            d.set_mode(mode);
            let g = glyphs(&d);
            let of = |s: &str| g.iter().find(|x| x.0 == s).unwrap_or_else(|| panic!("{s} {mode:?}"));
            assert_eq!(of("S").1, font.unwrap_or("Georgia"));
            assert_eq!((of("春").1.as_str(), of("「").1.as_str()), ("BIZ UDMincho", "BIZ UDMincho"));
            assert!(g.iter().all(|x| x.0.trim().is_empty() || x.2 != 0), "{mode:?} {g:?}");
        }
    }
    // Bullets also use a character that the font has
    for depth in 0..3 {
        for font in [None, Some("Arial"), Some("Consolas")] {
            let g = glyphs(&doc(BlockKind::ListItem { ordered: false, depth }, "item", font));
            assert!(g.iter().all(|x| x.2 != 0), "{depth} {font:?} {g:?}");
        }
    }
}

/// An English document whose body text is set to a Japanese font is the same as before (the same glyphs as a
/// document in a language without rules).
#[test]
fn a_chosen_japanese_font_keeps_its_look() {
    if !has(&["BIZ UDMincho"]) {
        return;
    }
    let mut d = doc(BlockKind::Paragraph, "“Don’t” 1998–2004… 春の図書室", Some("BIZ UDMincho"));
    let en = layout(&d, "x").unwrap();
    d.meta.language = "fr".into();
    assert_eq!(en.pages, layout(&d, "x").unwrap().pages);
}

/// No space is added around the – of a range of years, or around ’.
#[test]
fn english_marks_have_no_added_space() {
    if !has(&["Georgia"]) {
        return;
    }
    let l = layout(&doc(BlockKind::Paragraph, "1998–2004 don’t", None), "x").unwrap();
    let runs: Vec<_> = l.pages[0].items.iter().filter_map(|i| if let Item::Glyphs(r) = i { Some(r) } else { None }).collect();
    let face = pw_page::Face::new(&l.fonts[runs[0].font].data, l.fonts[runs[0].font].index).unwrap();
    let all: Vec<_> = runs.iter().flat_map(|r| &r.glyphs).collect();
    for w in all[..9].windows(2) {
        let natural = face.advance(w[0].id) / face.units_per_em() * runs[0].size;
        assert!(w[1].x - w[0].x < natural + 0.5, "{} {}", w[0].text, w[1].text);
    }
}
