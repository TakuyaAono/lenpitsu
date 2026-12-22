//! Layout of the author's layout version: lays out the text (a `pw-model` document) into pages of the common
//! page format (`pw-page`).
//!
//! - Horizontal: `yokogumi`. A5, body text 10pt. Headings in Gothic, body in Mincho
//! - Manuscript paper: `genko-grid`. 400 characters per sheet (20 characters × 20 lines), B4 landscape
//!
//! Uses the fonts of the running system (the product bundles no fonts).
//! Character marks (bold, italic, underline and so on) are not reflected in the author's layout version yet.

use std::sync::{Arc, OnceLock};

use genko_grid::geometry::{Geometry, Paper};
use genko_grid::{GridSpec, SlotPosition, UnitKind};
use pw_model::{Block, BlockKind, Document, Mode};
use pw_page::system_fonts::{SystemFont, SystemFonts};
use yokogumi as yk;

/// Name and version of the layout engine (`layout_engine` of `postword/manifest.json`).
pub fn engine_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Yokogaki => "yokogumi 0.1.0",
        Mode::Genko => "genko-grid 0.1.0",
    }
}

/// Candidates for Mincho (body), tried from the first.
const MINCHO: &[&str] = &["BIZ UDMincho", "BIZ UDMincho Medium", "Yu Mincho", "游明朝", "MS Mincho", "Noto Serif JP", "IPAexMincho"];
/// Candidates for Latin text with Mincho (proportional). Without one, the Mincho body font is used.
const MINCHO_P: &[&str] = &["BIZ UDPMincho", "BIZ UDPMincho Medium", "MS PMincho"];
/// Candidates for Gothic (headings).
const GOTHIC: &[&str] = &["BIZ UDGothic", "Yu Gothic", "游ゴシック", "MS Gothic", "Noto Sans JP", "IPAexGothic"];
const GOTHIC_P: &[&str] = &["BIZ UDPGothic", "MS PGothic"];

struct Loaded {
    font: SystemFont,
    data: Arc<Vec<u8>>,
}

/// Fonts used for the layout (found and read only once, then reused).
struct Fonts {
    mincho: Loaded,
    mincho_p: Option<Loaded>,
    gothic: Loaded,
    gothic_p: Option<Loaded>,
}

fn fonts() -> Result<&'static Fonts, String> {
    static FONTS: OnceLock<Result<Fonts, String>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let sys = SystemFonts::load();
            let load = |cands: &[&str], weight: u16| -> Option<Loaded> {
                let font = sys.find_weight(cands, weight)?;
                let data = Arc::new(font.read().ok()?);
                Some(Loaded { font, data })
            };
            let mincho = load(MINCHO, 400).ok_or_else(|| pw_i18n::tr("export-no-mincho"))?;
            let gothic = load(GOTHIC, 700).ok_or_else(|| pw_i18n::tr("export-no-gothic"))?;
            Ok(Fonts { mincho_p: load(MINCHO_P, 400), gothic_p: load(GOTHIC_P, 700), mincho, gothic })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// A pw-page font. `family` is the name used for CSS `font-family`.
fn page_font(l: &Loaded, weight: u16, generic: &str) -> pw_page::Font {
    pw_page::Font {
        data: l.data.clone(),
        index: l.font.index,
        family: l.font.family.clone(),
        weight,
        generic: Some(generic.into()),
        outline_in_xhtml: false,
    }
}

/// Lays out a document. `title` is the title of the pages (PDF information and so on; for a document without
/// a title, the substitute title used when saving).
pub fn layout(doc: &Document, title: &str) -> Result<pw_page::Document, String> {
    let fonts = fonts()?;
    let title = title.to_string();
    match doc.mode {
        Mode::Yokogaki => Ok(yokogaki(doc, fonts, title)),
        Mode::Genko => Ok(genko(doc, fonts, title)),
    }
}

fn mm(v: f32) -> f32 {
    v * 72.0 / 25.4
}

/// List marks (numbered lists count from 1 over consecutive items of the same depth).
fn markers(blocks: &[Block]) -> Vec<Option<String>> {
    let mut counters: Vec<u32> = Vec::new();
    blocks
        .iter()
        .map(|b| match b.attrs.kind {
            BlockKind::ListItem { ordered, depth } => {
                let d = depth as usize;
                counters.truncate(d + 1);
                counters.resize(d + 1, 0);
                if ordered {
                    counters[d] += 1;
                    Some(format!("{}.", counters[d]))
                } else {
                    counters[d] = 0;
                    Some(if d == 0 { "・".into() } else { "◦".into() })
                }
            }
            _ => {
                counters.clear();
                None
            }
        })
        .collect()
}

fn yokogaki(doc: &Document, f: &Fonts, title: String) -> pw_page::Document {
    // Register fonts in the same order as in the pw-page document (so that the numbers match)
    let mut set = yk::FontSet::default();
    let mut page_fonts = Vec::new();
    let mut add = |l: &Loaded, weight: u16, generic: &str| -> usize {
        let id = set.add(yk::Font::new(l.data.clone(), l.font.index).expect("フォントを読めない"));
        page_fonts.push(page_font(l, weight, generic));
        id
    };
    let mincho = add(&f.mincho, 400, "serif");
    let mincho_p = f.mincho_p.as_ref().map_or(mincho, |l| add(l, 400, "serif"));
    let gothic = add(&f.gothic, 700, "sans-serif");
    let gothic_p = f.gothic_p.as_ref().map_or(gothic, |l| add(l, 700, "sans-serif"));

    let body = yk::ParaStyle {
        text: yk::TextStyle { cjk_font: mincho, latin_font: mincho_p, size: 10.0 },
        line_height: 17.5,
        space_before: 0.0,
        space_after: 4.0,
        left_indent: 0.0,
        justify: true,
        keep_with_next: false,
    };
    let heading = |size: f32, line: f32, before: f32, after: f32| yk::ParaStyle {
        text: yk::TextStyle { cjk_font: gothic, latin_font: gothic_p, size },
        line_height: line,
        space_before: before,
        space_after: after,
        justify: false,
        keep_with_next: true,
        ..body.clone()
    };
    let marks = markers(doc.blocks());
    let paras: Vec<yk::Paragraph> = doc
        .blocks()
        .iter()
        .zip(marks)
        .map(|(b, marker)| {
            let style = match b.attrs.kind {
                BlockKind::Heading(1) => heading(16.0, 24.0, 12.0, 10.0),
                BlockKind::Heading(2) => heading(13.0, 20.0, 10.0, 6.0),
                BlockKind::Heading(_) => heading(11.0, 17.5, 8.0, 4.0),
                BlockKind::ListItem { depth, .. } => {
                    yk::ParaStyle { left_indent: 15.0 * f32::from(depth + 1), space_after: 2.0, ..body.clone() }
                }
                BlockKind::Paragraph => body.clone(),
            };
            yk::Paragraph {
                id: Some(b.id.to_string()),
                // An empty paragraph takes the height of one line too
                text: if b.text().is_empty() { "\u{3000}".into() } else { b.text().replace('\n', " ") },
                ruby: Vec::new(),
                objects: Vec::new(),
                marker,
                style,
            }
        })
        .collect();
    // Make the width of the text area a whole multiple (33 characters) of the character advance (10pt)
    let spec = yk::PageSpec {
        width: mm(148.0),
        height: mm(210.0),
        margin_top: mm(18.0),
        margin_bottom: mm(18.0),
        margin_left: (mm(148.0) - 330.0) / 2.0,
        margin_right: (mm(148.0) - 330.0) / 2.0,
    };
    let opts = yk::Options::default();
    let pages = yk::layout(&set, &paras, &spec, &opts);
    let nombre = yk::ParaStyle { line_height: 10.0, justify: false, ..body.clone() };
    let mut out = pw_page::Document { title, fonts: page_fonts, pages: Vec::new() };
    for (i, p) in pages.into_iter().enumerate() {
        let mut pg = pw_page::Page { width: p.width, height: p.height, block_ids: p.block_ids, items: Vec::new() };
        pg.items.extend(p.runs.into_iter().map(run));
        // Page number (bottom center)
        let np = yk::Paragraph { id: None, text: (i + 1).to_string(), ruby: vec![], objects: vec![], marker: None, style: nombre.clone() };
        if let Some(l) = yk::layout_paragraph(&set, &np, f32::MAX / 4.0, &opts).first() {
            let x = (spec.width - l.width) / 2.0;
            let y = spec.height - spec.margin_bottom + 14.0;
            pg.items.extend(yk::place_line(&set, l, &nombre, &opts, x, y, false).runs.into_iter().map(run));
        }
        out.pages.push(pg);
    }
    out
}

fn run(r: yk::GlyphRun) -> pw_page::Item {
    pw_page::Item::Glyphs(pw_page::GlyphRun {
        font: r.font,
        size: r.size,
        color: pw_page::Color::BLACK,
        baseline: r.baseline,
        hscale: 1.0,
        glyphs: r.glyphs.into_iter().map(|g| pw_page::Glyph { id: g.id, x: g.x, text: g.text }).collect(),
    })
}

fn genko(doc: &Document, f: &Fonts, title: String) -> pw_page::Document {
    let spec = GridSpec::default();
    let paras: Vec<genko_grid::Paragraph> = doc
        .blocks()
        .iter()
        .map(|b| genko_grid::Paragraph::new(b.text().replace('\n', "")))
        .collect();
    let laid = genko_grid::layout(&spec, &paras);
    let geo = Geometry::fit(&spec, Paper::B4_LANDSCAPE, 12.0, 0.4);
    let pt = |mm: f64| (mm * 72.0 / 25.4) as f32;
    let font_pt = geo.auto_font_size_pt() as f32;
    let mut out = pw_page::Document { title, ..Default::default() };
    let fid = out.add_font(page_font(&f.mincho, 400, "serif"));
    let grid = pw_page::Color(0xc8, 0x55, 0x3d);
    let c = pt(geo.cell_mm);
    for page in 0..laid.page_count {
        let mut pg = pw_page::Page { width: pt(geo.paper.width_mm), height: pt(geo.paper.height_mm), ..Default::default() };
        for line in 0..u32::from(spec.lines_per_page) {
            for slot in 0..spec.chars_per_line {
                let (x, y) = geo.cell_origin(line, slot);
                pg.items.push(pw_page::Item::Rect { x: pt(x), y: pt(y), w: c, h: c, stroke: Some((grid, 0.45)), fill: None });
            }
        }
        for p in laid.placements.iter().filter(|p| p.page == page) {
            let id = doc.blocks()[p.para].id.to_string();
            if pg.block_ids.last() != Some(&id) {
                pg.block_ids.push(id);
            }
            let (x, y, _, _) = geo.placement_rect(p);
            let cells: Vec<(String, f64)> = if p.kind == UnitKind::Pair {
                p.text.chars().enumerate().map(|(i, ch)| (ch.to_string(), y + geo.cell_mm * i as f64)).collect()
            } else {
                // Place a shared one toward the bottom of the last cell
                let y = if p.position == SlotPosition::Shared { y + geo.cell_mm * 0.35 } else { y };
                vec![(p.text.clone(), y)]
            };
            for (text, y) in cells {
                let tcy = p.kind == UnitKind::Tcy;
                let fs = if tcy { font_pt * 0.9 } else { font_pt };
                pg.items.push(pw_page::Item::Cell(pw_page::cell(fid, &out.fonts[fid], (pt(x), pt(y), c), fs, &text, tcy)));
            }
        }
        out.pages.push(pg);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_model::{BlockAttrs, IdGen};

    fn doc(lines: &[(BlockKind, &str)]) -> Document {
        let mut maker = Document::with_id_gen(IdGen::fixed(1));
        let blocks = lines.iter().map(|(k, t)| maker.new_block(BlockAttrs::new(*k), t)).collect();
        Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
    }

    #[test]
    fn list_markers_count_per_depth() {
        let d = doc(&[
            (BlockKind::ListItem { ordered: true, depth: 0 }, "一"),
            (BlockKind::ListItem { ordered: false, depth: 1 }, "あ"),
            (BlockKind::ListItem { ordered: true, depth: 0 }, "二"),
            (BlockKind::Paragraph, "本文"),
            (BlockKind::ListItem { ordered: true, depth: 0 }, "また一"),
        ]);
        let m = markers(d.blocks());
        let m: Vec<Option<&str>> = m.iter().map(|s| s.as_deref()).collect();
        assert_eq!(m, [Some("1."), Some("◦"), Some("2."), None, Some("1.")]);
    }

    #[cfg(windows)]
    #[test]
    fn yokogaki_pages_carry_block_ids() {
        let mut lines = vec![(BlockKind::Heading(1), "第一章"), (BlockKind::Paragraph, "")];
        let long = "吾輩は猫である。名前はまだ無い。".repeat(30);
        for _ in 0..6 {
            lines.push((BlockKind::Paragraph, long.as_str()));
        }
        let d = doc(&lines);
        let p = layout(&d, "T").unwrap();
        assert!(p.pages.len() >= 2, "{} ページ", p.pages.len());
        assert_eq!(p.pages[0].block_ids[0], d.blocks()[0].id.to_string());
        // Every block appears on some page
        for b in d.blocks() {
            assert!(p.pages.iter().any(|pg| pg.block_ids.contains(&b.id.to_string())), "{}", b.id);
        }
        // Print the fonts found (for checking)
        let f = fonts().unwrap();
        eprintln!("明朝 {} / {:?}、ゴシック {} / {:?}", f.mincho.font.family, f.mincho_p.as_ref().map(|l| &l.font.family), f.gothic.font.family, f.gothic_p.as_ref().map(|l| &l.font.family));
    }

    #[cfg(windows)]
    #[test]
    fn genko_uses_grid() {
        let mut d = doc(&[(BlockKind::Paragraph, "　吾輩は猫である。名前はまだ無い。")]);
        d.mode = Mode::Genko;
        let p = layout(&d, "T").unwrap();
        assert_eq!(p.pages.len(), 1);
        let cells = p.pages[0].items.iter().filter(|i| matches!(i, pw_page::Item::Cell(_))).count();
        assert_eq!(cells, "　吾輩は猫である。名前はまだ無い。".chars().count());
    }
}
