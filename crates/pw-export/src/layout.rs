//! Layout of the author's layout version: lays out the text (a `pw-model` document) into pages of the common
//! page format (`pw-page`).
//!
//! - Horizontal: `yokogumi`. Character size and line spacing of the body text follow the document settings
//!   (default 10pt, 17.5pt). Headings in Gothic, body in Mincho. Paper and margins follow the document
//!   settings (default A5)
//! - Manuscript paper: `genko-grid`. 400 characters per sheet (20 characters × 20 lines). The paper follows
//!   the document settings (default B4 landscape)
//!
//! Uses the fonts of the running system (the product bundles no fonts). Bold and italic are made by
//! emboldening and slanting the same face (since many Japanese Mincho fonts have no bold or italic faces).
//! Character marks are not reflected on manuscript paper yet.

use std::sync::{Arc, OnceLock};

use genko_grid::geometry::{Geometry, Paper};
use genko_grid::{GridSpec, SlotPosition, UnitKind};
use pw_model::{Block, BlockKind, BodyText, Document, Grid, MarkKind, Mode, PageSetup, table_range};
use pw_page::system_fonts::{SystemFont, SystemFonts};
use yokogumi as yk;

/// Name and version of the layout engine (`layout_engine` of `postword/manifest.json`).
pub fn engine_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Yokogaki => "yokogumi 0.2.0",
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
    let mut out = match doc.mode {
        Mode::Yokogaki => yokogaki(doc, fonts, title),
        Mode::Genko => genko(doc, fonts, title),
    };
    out.author = doc.meta.author.clone();
    Ok(out)
}

fn mm(v: f32) -> f32 {
    v * 72.0 / 25.4
}

/// A length in units of 0.1mm to pt.
fn dmm(v: u16) -> f32 {
    mm(f32::from(v) / 10.0)
}

/// Turns a document into PDF (from the same layout result as the author's layout version).
pub fn pdf(doc: &Document, title: &str) -> Result<Vec<u8>, String> {
    pw_page::write_pdf(&layout(doc, title)?)
}

/// Character size and line spacing of the body text (pt).
fn body_pt(t: BodyText) -> (f32, f32) {
    (f32::from(t.size) / 10.0, f32::from(t.pitch) / 10.0)
}

/// Characters per line and lines per page for horizontal writing (body text only).
pub fn yokogaki_capacity(p: PageSetup, t: BodyText) -> (u32, u32) {
    let (size, line) = body_pt(t);
    let w = dmm(p.width) - dmm(p.left) - dmm(p.right);
    let h = dmm(p.height) - dmm(p.top) - dmm(p.bottom);
    ((((w + 0.01) / size) as u32).max(1), (((h + 0.01) / line) as u32).max(1))
}

/// Line spacing of horizontal body text (mm). Used for the paper preview.
pub fn yokogaki_pitch_mm(t: BodyText) -> f32 {
    body_pt(t).1 * 25.4 / 72.0
}

/// The grid of the manuscript paper (400 characters), and its placement decided by paper and margins.
fn genko_geometry(p: PageSetup) -> Geometry {
    // The grid is centered on the paper, so match the margin to the widest side
    let mm10 = |v: u16| f64::from(v) / 10.0;
    let paper = Paper { width_mm: mm10(p.width), height_mm: mm10(p.height) };
    let margin = mm10(p.top.max(p.bottom).max(p.left).max(p.right).min(p.width.min(p.height) / 3));
    Geometry::fit(&GridSpec::default(), paper, margin, 0.4)
}

/// The frame of each line of the manuscript paper (x, y, width, height; mm). Used for the paper preview.
pub fn genko_columns_mm(p: PageSetup) -> Vec<[f32; 4]> {
    let spec = GridSpec::default();
    let geo = genko_geometry(p);
    let cell = geo.cell_mm as f32;
    (0..u32::from(spec.lines_per_page))
        .map(|l| {
            let (x, y) = geo.cell_origin(l, 0);
            [x as f32, y as f32, cell, cell * f32::from(spec.chars_per_line)]
        })
        .collect()
}

/// Text area. Makes the width a whole multiple of the character advance and adds half of the rest to the left
/// and right margins.
fn page_spec(p: PageSetup, t: BodyText) -> yk::PageSpec {
    let (left, right) = (dmm(p.left), dmm(p.right));
    let rest = dmm(p.width) - left - right - yokogaki_capacity(p, t).0 as f32 * body_pt(t).0;
    yk::PageSpec {
        width: dmm(p.width),
        height: dmm(p.height),
        margin_top: dmm(p.top),
        margin_bottom: dmm(p.bottom),
        margin_left: left + rest / 2.0,
        margin_right: right + rest / 2.0,
    }
}

/// Decoration of characters (what does not affect the width in the layout). The tag in `yokogumi` is the
/// number in the list + 1.
#[derive(Clone, Debug, Default, PartialEq)]
struct Deco {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    link: Option<String>,
    /// Character size of the paragraph (basis for the position and thickness of underlines; not changed by
    /// superscript and subscript).
    size: f32,
}

const LINK_COLOR: pw_page::Color = pw_page::Color(0x2f, 0x43, 0xa3);

/// Size of superscript and subscript, and how far they are raised or lowered (relative to the original
/// character size).
const SCRIPT_SCALE: f32 = 0.65;
const SUPER_RISE: f32 = 0.38;
const SUB_DROP: f32 = 0.14;

/// Turns ranges with marks into layout ranges (size, raising and lowering) and decorations.
fn spans(b: &Block, base: yk::TextStyle, decos: &mut Vec<Deco>) -> Vec<yk::Span> {
    let mut out = Vec::new();
    let mut at = 0;
    for seg in crate::flow::segments(b) {
        let range = at..at + seg.text.len();
        at = range.end;
        if seg.kinds.is_empty() || range.is_empty() {
            continue;
        }
        let mut d = Deco { size: base.size, ..Deco::default() };
        let mut style = base;
        let mut shift = 0.0;
        for k in seg.kinds {
            match k {
                MarkKind::Bold => d.bold = true,
                MarkKind::Italic => d.italic = true,
                MarkKind::Underline => d.underline = true,
                MarkKind::Strike => d.strike = true,
                MarkKind::Superscript | MarkKind::Subscript => {
                    style.size = base.size * SCRIPT_SCALE;
                    shift = base.size * if *k == MarkKind::Superscript { SUPER_RISE } else { -SUB_DROP };
                }
                MarkKind::Link(u) => d.link = Some(u.clone()),
            }
        }
        let tag = match decos.iter().position(|x| *x == d) {
            Some(i) => i,
            None => {
                decos.push(d);
                decos.len() - 1
            }
        } as u32 + 1;
        out.push(yk::Span { range, style, shift, tag });
    }
    out
}

/// Whether the target may be written as an external link (relative targets within the document cannot be
/// reached from the page files).
fn is_external(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    ["https://", "http://", "mailto:"].iter().any(|p| u.starts_with(p))
}

/// Puts laid-out glyphs into the form placed on the page. Also makes the ranges of underlines, strikethroughs
/// and links.
fn place_runs(runs: Vec<yk::GlyphRun>, decos: &[Deco], fonts: &[pw_page::Font], out: &mut Vec<pw_page::Item>) {
    let deco = |r: &yk::GlyphRun| r.tag.checked_sub(1).and_then(|i| decos.get(i as usize));
    for (i, r) in runs.iter().enumerate() {
        let Some(d) = deco(r) else { continue };
        let (Some(first), Some(last)) = (r.glyphs.first(), r.glyphs.last()) else { continue };
        // Baseline of the line (before raising and lowering)
        let base = r.baseline + r.shift;
        let next = runs.get(i + 1).filter(|n| (n.baseline + n.shift - base).abs() < 0.01);
        let next_x = next.and_then(|n| n.glyphs.first()).map(|g| g.x);
        // If the same decoration continues, up to the next character (so that it is not broken by the space
        // between Japanese and Latin text); otherwise, up to where it does not touch the next character
        let end = |same: bool| match next_x {
            Some(x) if same => x,
            Some(x) => x.min(last.x + last.advance),
            None => last.x + last.advance,
        };
        let next_deco = next.and_then(deco);
        let x1 = first.x;
        let color = if d.link.is_some() { LINK_COLOR } else { pw_page::Color::BLACK };
        let width = d.size * 0.05;
        if d.underline || d.link.is_some() {
            let x2 = end(next_deco.is_some_and(|n| n.underline || n.link.is_some()));
            let y = base + d.size * 0.17;
            out.push(pw_page::Item::Line { x1, y1: y, x2, y2: y, width, color });
        }
        if d.strike {
            let x2 = end(next_deco.is_some_and(|n| n.strike));
            let y = r.baseline - r.size * 0.36;
            out.push(pw_page::Item::Line { x1, y1: y, x2, y2: y, width, color });
        }
        if let Some(url) = d.link.as_ref().filter(|u| is_external(u)) {
            let x2 = end(next_deco.is_some_and(|n| n.link.as_ref() == Some(url)));
            out.push(pw_page::Item::Link { x: x1, y: base - d.size * 0.88, w: x2 - x1, h: d.size * 1.1, url: url.clone() });
        }
    }
    for r in runs {
        let d = deco(&r).cloned().unwrap_or_default();
        out.push(pw_page::Item::Glyphs(pw_page::GlyphRun {
            font: r.font,
            size: r.size,
            color: if d.link.is_some() { LINK_COLOR } else { pw_page::Color::BLACK },
            baseline: r.baseline,
            hscale: 1.0,
            // Do not embolden faces that are already bold, as in headings
            bold: d.bold && fonts[r.font].weight < 600,
            italic: d.italic,
            glyphs: r.glyphs.into_iter().map(|g| pw_page::Glyph { id: g.id, x: g.x, text: g.text }).collect(),
        }));
    }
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

/// Table rules, and the background of heading cells.
const TABLE_RULE: pw_page::Color = pw_page::Color(0x8a, 0x86, 0x7c);
const TABLE_HEAD: pw_page::Color = pw_page::Color(0xf0, 0xee, 0xe8);

/// Gathers the table cells in a sequence of paragraphs into tables.
fn flow(blocks: &[Block], paras: Vec<yk::Paragraph>, k: f32) -> Vec<yk::Flow> {
    let mut paras = paras.into_iter();
    let mut out = Vec::new();
    let mut i = 0;
    while i < blocks.len() {
        let Some(r) = table_range(blocks, i) else {
            out.extend(paras.next().map(yk::Flow::Paragraph));
            i += 1;
            continue;
        };
        let part = &blocks[r.clone()];
        let grid = Grid::of(part);
        let numeric = grid.numeric_cols(part);
        let mut inner: Vec<Option<yk::Paragraph>> = paras.by_ref().take(r.len()).map(Some).collect();
        let cells = grid
            .cells
            .iter()
            .map(|c| yk::TableCell {
                row: c.cell.row.into(),
                col: c.cell.col.into(),
                rows: c.cell.rows.into(),
                cols: c.cell.cols.into(),
                header: c.cell.header,
                align_right: c.cell.cols == 1 && numeric[usize::from(c.cell.col)],
                paragraphs: inner[c.blocks.clone()].iter_mut().filter_map(Option::take).collect(),
            })
            .collect();
        out.push(yk::Flow::Table(yk::Table {
            cells,
            padding: (5.0 * k, 3.0 * k),
            space_before: 4.0 * k,
            space_after: 8.0 * k,
        }));
        i = r.end;
    }
    out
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

    let body_text = doc.body_text.unwrap_or_default();
    let (body_size, body_line) = body_pt(body_text);
    // Heading sizes and the space between paragraphs are proportional to the size of the body text (the
    // values below are for 10pt body text)
    let k = body_size / 10.0;
    let body = yk::ParaStyle {
        text: yk::TextStyle { cjk_font: mincho, latin_font: mincho_p, size: body_size },
        line_height: body_line,
        space_before: 0.0,
        space_after: 4.0 * k,
        left_indent: 0.0,
        justify: true,
        keep_with_next: false,
    };
    let heading = |size: f32, line: f32, before: f32, after: f32| yk::ParaStyle {
        text: yk::TextStyle { cjk_font: gothic, latin_font: gothic_p, size: size * k },
        line_height: line * k,
        space_before: before * k,
        space_after: after * k,
        justify: false,
        keep_with_next: true,
        ..body.clone()
    };
    let marks = markers(doc.blocks());
    let mut decos = Vec::new();
    let paras = doc
        .blocks()
        .iter()
        .zip(marks)
        .map(|(b, marker)| {
            let style = match b.attrs.kind {
                BlockKind::Heading(1) => heading(16.0, 24.0, 12.0, 10.0),
                BlockKind::Heading(2) => heading(13.0, 20.0, 10.0, 6.0),
                BlockKind::Heading(_) => heading(11.0, 17.5, 8.0, 4.0),
                BlockKind::ListItem { depth, .. } => {
                    yk::ParaStyle { left_indent: 15.0 * k * f32::from(depth + 1), space_after: 2.0 * k, ..body.clone() }
                }
                BlockKind::Paragraph => body.clone(),
                // Heading cells are bold (Gothic). Lines are closer together than in body text
                BlockKind::Cell(c) => yk::ParaStyle {
                    text: if c.header { yk::TextStyle { cjk_font: gothic, latin_font: gothic_p, ..body.text } } else { body.text },
                    line_height: body_line.min(body_size * 1.5),
                    space_after: 0.0,
                    justify: false,
                    ..body.clone()
                },
            };
            yk::Paragraph {
                id: Some(b.id.to_string()),
                // An empty paragraph takes the height of one line too
                spans: spans(b, style.text, &mut decos),
                text: if b.text().is_empty() { "\u{3000}".into() } else { b.text().replace('\n', " ") },
                ruby: Vec::new(),
                objects: Vec::new(),
                marker,
                style,
            }
        })
        .collect();
    let flow = flow(doc.blocks(), paras, k);
    let spec = page_spec(doc.page_setup(), body_text);
    let opts = yk::Options::default();
    let pages = yk::layout_flow(&set, &flow, &spec, &opts);
    // Page numbers are 10pt whatever the size of the body text
    let nombre = yk::ParaStyle { text: yk::TextStyle { size: 10.0, ..body.text }, line_height: 10.0, justify: false, ..body.clone() };
    let mut out = pw_page::Document { title, fonts: page_fonts, ..Default::default() };
    for (i, p) in pages.into_iter().enumerate() {
        let mut pg = pw_page::Page { width: p.width, height: p.height, block_ids: p.block_ids, items: Vec::new() };
        for c in p.cells {
            pg.items.push(pw_page::Item::Rect {
                x: c.x,
                y: c.y,
                w: c.width,
                h: c.height,
                stroke: Some((TABLE_RULE, 0.5)),
                fill: c.header.then_some(TABLE_HEAD),
            });
        }
        place_runs(p.runs, &decos, &out.fonts, &mut pg.items);
        // Page number (bottom center)
        let np = yk::Paragraph { id: None, text: (i + 1).to_string(), spans: vec![], ruby: vec![], objects: vec![], marker: None, style: nombre.clone() };
        if let Some(l) = yk::layout_paragraph(&set, &np, f32::MAX / 4.0, &opts).first() {
            let x = (spec.width - l.width) / 2.0;
            // Keep it on the paper even when the bottom margin is small
            let y = (spec.height - spec.margin_bottom + 14.0).min(spec.height - 14.0);
            place_runs(yk::place_line(&set, l, &nombre, &opts, x, y, false).runs, &decos, &out.fonts, &mut pg.items);
        }
        out.pages.push(pg);
    }
    out
}

fn genko(doc: &Document, f: &Fonts, title: String) -> pw_page::Document {
    let spec = GridSpec::default();
    let paras: Vec<genko_grid::Paragraph> = doc
        .blocks()
        .iter()
        .map(|b| genko_grid::Paragraph::new(b.text().replace('\n', "")))
        .collect();
    let laid = genko_grid::layout(&spec, &paras);
    let geo = genko_geometry(doc.page_setup());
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
    fn tables_run_over_pages() {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let mut rows = vec![vec!["月".to_string(), "数".into()]];
        // One cell in the middle is too long to fit on one page
        rows.extend((0..40).map(|i| vec![if i == 20 { "長い文。".repeat(300) } else { format!("{i} 番") }, "7".into()]));
        let blocks = pw_model::table_blocks(&mut m, 1, &rows, 2, true);
        let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        let p = layout(&d, "T").unwrap();
        assert!(p.pages.len() >= 4, "{} ページ", p.pages.len());
        let head = d.blocks()[0].id.to_string();
        let bottom = p.pages[0].height - page_spec(d.page_setup(), BodyText::default()).margin_bottom;
        let mut long = String::new();
        for pg in &p.pages {
            assert_eq!(pg.block_ids[0], head, "どのページも見出しの行から始まる");
            for i in &pg.items {
                match i {
                    pw_page::Item::Rect { y, h, .. } => assert!(y + h < bottom + 0.1, "{y} {h}"),
                    pw_page::Item::Glyphs(r) => long.extend(r.glyphs.iter().map(|g| g.text.as_str())),
                    _ => {}
                }
            }
        }
        assert_eq!(long.matches("長い文。").count(), 300, "切れ目で行が落ちたり重なったりしない");
        // Columns of numbers are right-aligned
        let right = p.pages[0].items.iter().find_map(|i| match i {
            pw_page::Item::Glyphs(r) if r.glyphs[0].text == "7" => r.glyphs.last().map(|g| g.x),
            _ => None,
        });
        assert!(right.unwrap() > p.pages[0].width * 0.8, "{right:?}");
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

    #[cfg(windows)]
    #[test]
    fn decorations_reach_the_page() {
        use pw_model::Mark;
        let mut d = doc(&[(BlockKind::Paragraph, "太字と斜めとABC下線とH2Oとリンク")]);
        let b = d.blocks()[0].clone().with_marks([
            Mark::new(MarkKind::Bold, 0..2),
            Mark::new(MarkKind::Italic, 3..5),
            Mark::new(MarkKind::Underline, 6..11),
            Mark::new(MarkKind::Subscript, 13..14),
            Mark::new(MarkKind::Link("https://example.com/".into()), 16..19),
        ]);
        d = Document::from_blocks(vec![b], IdGen::fixed(2)).unwrap();
        let p = layout(&d, "T").unwrap();
        let items = &p.pages[0].items;
        let find = |s: &str| {
            items
                .iter()
                .find_map(|i| match i {
                    pw_page::Item::Glyphs(r) if r.glyphs.iter().map(|g| g.text.as_str()).collect::<String>() == s => Some(r),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{s} がない"))
        };
        assert!(find("太字").bold && !find("太字").italic);
        assert!(find("斜め").italic && !find("斜め").bold);
        let (two, h) = (find("2"), find("H"));
        assert!(two.size < h.size && two.baseline > h.baseline, "下付きは小さく、下げる");
        // Underlines are unbroken even where Latin and Japanese text are separate glyph runs (even with a
        // quarter-em space between them)
        let lines: Vec<(f32, f32)> = items
            .iter()
            .filter_map(|i| match i {
                pw_page::Item::Line { x1, x2, color, .. } if *color == pw_page::Color::BLACK => Some((*x1, *x2)),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!((lines[0].1 - lines[1].0).abs() < 0.01, "{lines:?}");
        assert!(items.iter().any(|i| matches!(i, pw_page::Item::Link { url, .. } if url == "https://example.com/")));
        // Links go into the PDF too
        let pdf = pdf(&d, "T").unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(pdf.windows(20).any(|w| w == b"https://example.com/"));
    }

    #[cfg(windows)]
    #[test]
    fn body_text_changes_size_and_pitch() {
        let mut d = doc(&[(BlockKind::Heading(1), "見出し"), (BlockKind::Paragraph, &"本文".repeat(40))]);
        let runs = |d: &Document| -> Vec<(f32, f32)> {
            let p = layout(d, "T").unwrap();
            let glyphs = p.pages[0].items.iter().filter_map(|i| match i {
                pw_page::Item::Glyphs(r) => Some((r.size, r.baseline)),
                _ => None,
            });
            glyphs.collect()
        };
        let before = runs(&d);
        assert_eq!((before[0].0, before[1].0), (16.0, 10.0));
        d.body_text = Some(BodyText { size: 150, pitch: 300 });
        let after = runs(&d);
        assert_eq!((after[0].0, after[1].0), (24.0, 15.0));
        assert!((after[2].1 - after[1].1 - 30.0).abs() < 0.01, "{after:?}");
        // The size of page numbers does not change
        assert_eq!(after.last().unwrap().0, 10.0);
        assert_eq!(yokogaki_capacity(d.page_setup(), d.body_text.unwrap()).0, 22);
    }

    #[cfg(windows)]
    #[test]
    fn page_setup_changes_paper() {
        let mut d = doc(&[(BlockKind::Paragraph, "本文")]);
        // The default is A5, 33 characters
        assert_eq!(yokogaki_capacity(d.page_setup(), BodyText::default()).0, 33);
        let size = |d: &Document| {
            let p = layout(d, "T").unwrap();
            ((p.pages[0].width / 72.0 * 25.4).round(), (p.pages[0].height / 72.0 * 25.4).round())
        };
        assert_eq!(size(&d), (148.0, 210.0));
        d.page = Some(d.page_setup().with_paper("A4").rotated());
        assert_eq!(size(&d), (297.0, 210.0));
        d.mode = Mode::Genko;
        assert_eq!(size(&d), (297.0, 210.0));
        d.page = None;
        assert_eq!(size(&d), (364.0, 257.0));
    }
}
