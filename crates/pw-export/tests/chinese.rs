//! Simplified Chinese documents come out with Chinese rules and fonts. Japanese documents stay as before.

use std::io::{Cursor, Read};

use pw_export::fonts;
use pw_export::typeset::Typeset;
use pw_model::{BaseFonts, Block, BlockAttrs, BlockKind, Document, IdGen, Mode};

const TEXT: &str = "他说：“你好。”——们don’t";

fn doc(language: &str, mode: Mode) -> Document {
    let mut ids = Document::with_id_gen(IdGen::fixed(1));
    let kinds = [BlockKind::Heading(1), BlockKind::Paragraph, BlockKind::ListItem { ordered: false, depth: 0 }];
    let blocks = kinds.map(|k| Block::new(ids.new_id(k), BlockAttrs::new(k), TEXT)).to_vec();
    let mut d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
    d.meta.language = language.into();
    d.set_mode(mode);
    d
}

fn family(language: &str) -> [String; 2] {
    let (t, f, b) = (Typeset::of(language), BaseFonts::default(), fonts::book());
    [b.body(t, &f, 400), b.heading(t, &f)].map(|x| x.expect("フォント").0.font.family.clone())
}

/// Whether this PC has the Chinese fonts that come with Windows.
fn has_fonts() -> bool {
    ["SimSun", "Microsoft YaHei"].iter().all(|n| fonts::book().get(n, 400).is_some())
}

fn read(zip: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(zip)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

#[test]
fn fonts_follow_the_document_language() {
    if !has_fonts() {
        return;
    }
    for tag in ["zh-Hans", "zh-CN"] {
        assert_eq!(family(tag), ["SimSun", "Microsoft YaHei"].map(String::from));
    }
    assert_ne!(family("ja"), family("zh-Hans"));
    // A language without rules of its own is the same as Japanese
    assert_eq!(family("ja"), family("fr"));
    // A Chinese document set to a Japanese font is the same as "Automatic" (「们」 alone does not get mixed in
    // with another typeface)
    let (b, zh) = (fonts::book(), Typeset::of("zh-Hans"));
    let ja = family("ja");
    if !b.get(&ja[0], 400).unwrap().covers(zh) {
        let named = BaseFonts { body: Some(ja[0].clone()), ..Default::default() };
        assert_eq!(b.body(zh, &named, 400).unwrap().0.font.family, "SimSun");
    }
}

#[test]
fn pages_use_chinese_marks_and_keep_the_text() {
    if !has_fonts() {
        return;
    }
    let text = |d: &Document| -> String {
        let l = pw_export::layout::layout(d, "x").unwrap();
        format!("{:?}", l.pages)
    };
    let (zh, ja) = (text(&doc("zh-Hans", Mode::Yokogaki)), text(&doc("ja", Mode::Yokogaki)));
    assert!(zh.contains("\"•\"") && !zh.contains("\"・\""));
    assert!(ja.contains("\"・\"") && !ja.contains("\"•\""));
    // Even when drawn with the shapes for vertical writing, the characters themselves stay the same
    let genko = text(&doc("zh-Hans", Mode::Genko));
    assert!(genko.contains('“') && !genko.contains('﹃') && !genko.contains('︱'));
}

/// When a Japanese document is opened on the Chinese screen, the notice text on the pages and sheets has no
/// missing characters either (characters missing from the Japanese font are drawn with another font).
#[test]
fn notes_in_the_screen_language_are_drawn_in_japanese_documents() {
    if !has_fonts() {
        return;
    }
    let cat = pw_i18n::Catalog::embedded();
    let _g = pw_i18n::override_for_thread(cat.localizer("zh-Hans"));
    let mut ids = Document::with_id_gen(IdGen::fixed(1));
    let picture = pw_model::Picture::new(pw_model::ImageData::new("map.svg", "image/svg+xml", b"<svg/>".to_vec(), None), 600);
    let b = ids.new_block(BlockAttrs::picture(picture), "");
    let mut d = Document::from_blocks(vec![b], IdGen::fixed(2)).unwrap();
    d.meta.language = "ja".into();
    let l = pw_export::layout::layout(&d, "x").unwrap();
    let pw_page::Item::Image { instead, .. } = l.pages[0].items.iter().find(|i| matches!(i, pw_page::Item::Image { .. })).unwrap() else { unreachable!() };
    assert!(!instead.is_empty());
    assert!(instead.iter().flat_map(|r| &r.glyphs).all(|g| g.id != 0), "{instead:?}");

    let mut f = pw_export::genko::GridFonts::new(&d).unwrap();
    for c in pw_i18n::tr("sheet-picture-no-alt").chars() {
        let font = f.pick_char(c);
        let made = f.cell(font, (0.0, 0.0, 20.0), 16.0, &c.to_string(), false);
        assert!(made.run.glyphs.iter().all(|g| g.id != 0), "{c}");
    }
}

/// On manuscript paper, the ’ in an English word keeps its horizontal shape. The ’ of a quotation gets the
/// vertical shape.
#[test]
fn apostrophes_stay_upright_in_the_grid() {
    let d = doc("zh-Hans", Mode::Genko);
    for (language, want) in [("zh-Hans", true), ("ja", false)] {
        let t = Typeset::of(language);
        let spec = pw_export::genko::grid_spec(d.grid_setup(), t);
        let g = pw_export::genko::ParaGrid::new(&d.blocks()[1], &spec, t);
        let upright: Vec<&str> = g.cells.iter().filter(|c| c.tcy).map(|c| g.char(c)).collect();
        assert_eq!(upright, if want { vec!["’"] } else { vec![] }, "{language}");
    }
}

#[test]
fn docx_and_css_name_chinese_fonts() {
    for (language, lang, serif, sans, dot) in [("zh-Hans", "zh-CN", "SimSun", "Microsoft YaHei", "•"), ("ja", "ja-JP", "Yu Mincho", "Yu Gothic", "・")] {
        let mut d = doc(language, Mode::Yokogaki);
        let docx = pw_export::docx::write(&d, "x").unwrap();
        let styles = read(&docx, "word/styles.xml");
        assert!(styles.contains(&format!("w:val=\"{lang}\" w:eastAsia=\"{lang}\"")), "{styles}");
        assert!(styles.contains(&format!("w:eastAsia=\"{serif}\"")) && styles.contains(&format!("w:eastAsia=\"{sans}\"")));
        assert!(read(&docx, "word/numbering.xml").contains(&format!("w:lvlText w:val=\"{dot}\"")));
        let epub = pw_export::save(&mut d, &Default::default()).unwrap();
        let css = read(&epub, "flow/css/theme.css");
        assert!(css.contains(&format!("\"{serif}\"")) && css.contains(&format!("\"{sans}\"")), "{css}");
    }
    // The language of an English document stays as written
    let styles = read(&pw_export::docx::write(&doc("en", Mode::Yokogaki), "x").unwrap(), "word/styles.xml");
    assert!(styles.contains("w:val=\"en\" w:eastAsia=\"ja-JP\""));
}

/// "—" (U+2014) on Japanese manuscript paper is a vertical line even in a font without a vertical glyph for
/// it (BIZ UD Mincho). The character is not replaced.
#[test]
fn em_dashes_stand_in_the_japanese_grid() {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let b = m.new_block(BlockAttrs::new(BlockKind::Paragraph), "は――と——だ");
    let mut d = Document::from_blocks(vec![b], IdGen::fixed(2)).unwrap();
    d.meta.language = "ja".into();
    d.fonts.body = Some("BIZ UDMincho".into());
    d.set_mode(Mode::Genko);
    let l = pw_export::layout::layout(&d, "x").unwrap();
    let cells: Vec<_> = l.pages[0].items.iter().filter_map(|i| if let pw_page::Item::Cell(c) = i { Some(c) } else { None }).collect();
    assert_eq!(cells.iter().map(|c| c.text.as_str()).collect::<String>(), "は――と——だ");
    assert_eq!(cells[4].run.glyphs[0].id, cells[1].run.glyphs[0].id, "「―」と同じ縦の字形");
    assert_eq!(cells.iter().map(|c| c.stand_in).collect::<Vec<_>>(), [false, false, false, false, true, true, false]);
    // Both are connected across the squares
    assert_eq!(l.pages[0].items.iter().filter(|i| matches!(i, pw_page::Item::Rect { fill: Some(_), .. })).count(), 2);
    // In EPUB it is drawn as a line, with the character to be copied laid over it in an invisible color
    let page = read(&pw_export::save(&mut d, &Default::default()).unwrap(), "layout/page-0001.xhtml");
    assert_eq!(page.lines().filter(|l| l.contains("color:transparent") && l.contains(">—<")).count(), 2);
    assert_eq!(page.matches(">―<").count(), 2);
}
