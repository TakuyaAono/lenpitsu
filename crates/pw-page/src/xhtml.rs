//! Converts to fixed-layout XHTML (frame-xhtml), and prepares the fonts to embed.

use frame_xhtml as fx;

use crate::{Document, Font, GlyphRun, Item, glyph_advance};

const PX: f32 = 4.0 / 3.0;

fn px(v: f32) -> f64 {
    f64::from(v * PX)
}

fn font_ref(font: &Font) -> fx::FontRef {
    fx::FontRef { family: font.family.clone(), weight: font.weight, italic: false }
}

struct SvgOutline<'a> {
    d: &'a mut String,
    x: f32,
    y: f32,
    sx: f32,
    sy: f32,
}

impl SvgOutline<'_> {
    fn p(&self, x: f32, y: f32) -> String {
        format!("{} {}", fx::num(f64::from((self.x + x * self.sx) * PX)), fx::num(f64::from((self.y - y * self.sy) * PX)))
    }
}

impl ttf_parser::OutlineBuilder for SvgOutline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.d.push_str(&format!("M{p}"));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.d.push_str(&format!("L{p}"));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b) = (self.p(x1, y1), self.p(x, y));
        self.d.push_str(&format!("Q{a} {b}"));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, c) = (self.p(x1, y1), self.p(x2, y2), self.p(x, y));
        self.d.push_str(&format!("C{a} {b} {c}"));
    }
    fn close(&mut self) {
        self.d.push('Z');
    }
}

/// Turns the outline of a glyph into an SVG path.
fn run_paths(doc: &Document, run: &GlyphRun, out: &mut Vec<fx::Item>) {
    let Some(face) = doc.fonts[run.font].face() else { return };
    let s = run.size / f32::from(face.units_per_em());
    let mut d = String::new();
    for g in &run.glyphs {
        let mut o = SvgOutline { d: &mut d, x: g.x, y: run.baseline, sx: s * run.hscale, sy: s };
        face.outline_glyph(ttf_parser::GlyphId(g.id), &mut o);
    }
    if !d.is_empty() {
        out.push(fx::Item::Path(fx::Path { d, fill: Some(run.color.css()), stroke: None, stroke_width: 0.0 }));
    }
}

/// Splits a run of glyphs into strings with constant character spacing (reproduced with CSS letter-spacing).
fn run_texts(doc: &Document, run: &GlyphRun, out: &mut Vec<fx::Item>) {
    let font = &doc.fonts[run.font];
    if font.outline_in_xhtml {
        return run_paths(doc, run, out);
    }
    let Some(face) = font.face() else { return };
    struct Chunk {
        x: f32,
        text: String,
        adv: f32,
        count: usize,
        delta: Option<f32>,
        last_end: f32,
    }
    let mut chunks: Vec<Chunk> = Vec::new();
    for g in &run.glyphs {
        let adv = glyph_advance(&face, g.id, run.size) * run.hscale;
        if g.text.is_empty() {
            // The 2nd and later glyphs when one character became several (the first glyph has the character)
            if let Some(c) = chunks.last_mut() {
                c.last_end = c.last_end.max(g.x + adv);
            }
            continue;
        }
        if let Some(c) = chunks.last_mut() {
            let gap = g.x - c.last_end;
            let ok = match c.delta {
                None => gap.abs() < run.size * 2.0,
                Some(d) => (gap - d).abs() < 0.01,
            };
            if ok {
                c.delta.get_or_insert(gap);
                c.text.push_str(&g.text);
                c.adv += adv;
                c.count += 1;
                c.last_end = g.x + adv;
                continue;
            }
        }
        chunks.push(Chunk { x: g.x, text: g.text.clone(), adv, count: 1, delta: None, last_end: g.x + adv });
    }
    for c in chunks {
        let d = c.delta.unwrap_or(0.0);
        out.push(fx::Item::Text(fx::Text {
            x: px(c.x),
            baseline: px(run.baseline),
            size: px(run.size),
            font: font_ref(font),
            color: run.color.css(),
            text: c.text,
            letter_spacing: px(d),
            width: px(c.adv + d * c.count as f32),
        }));
    }
}

/// Turns the pages of a document into frame-xhtml pages.
pub fn to_frame_pages(doc: &Document) -> Vec<fx::Page> {
    doc.pages
        .iter()
        .map(|p| {
            let mut fp = fx::Page { width: px(p.width), height: px(p.height), src_ids: p.block_ids.clone(), ..fx::Page::default() };
            for item in &p.items {
                match item {
                    Item::Glyphs(r) => run_texts(doc, r, &mut fp.items),
                    Item::Cell(c) => fp.items.push(fx::Item::Cell(fx::Cell {
                        x: px(c.x),
                        y: px(c.y),
                        size: px(c.size),
                        font_size: px(c.run.size),
                        font: font_ref(&doc.fonts[c.run.font]),
                        color: c.run.color.css(),
                        text: c.text.clone(),
                        tcy: c.tcy,
                    })),
                    Item::Line { x1, y1, x2, y2, width, color } => fp.items.push(fx::Item::Path(fx::Path {
                        d: format!("M{} {}L{} {}", fx::num(px(*x1)), fx::num(px(*y1)), fx::num(px(*x2)), fx::num(px(*y2))),
                        fill: None,
                        stroke: Some(color.css()),
                        stroke_width: px(*width),
                    })),
                    Item::Rect { x, y, w, h, stroke, fill } => fp.items.push(fx::Item::Path(fx::Path {
                        d: format!(
                            "M{} {}h{}v{}h{}Z",
                            fx::num(px(*x)),
                            fx::num(px(*y)),
                            fx::num(px(*w)),
                            fx::num(px(*h)),
                            fx::num(-px(*w))
                        ),
                        fill: fill.map(|c| c.css()),
                        stroke: stroke.map(|(c, _)| c.css()),
                        stroke_width: stroke.map(|(_, w)| px(w)).unwrap_or(0.0),
                    })),
                }
            }
            fp
        })
        .collect()
}

/// A font to put in the EPUB.
#[derive(Debug, Clone)]
pub struct EmbeddedFont {
    pub face: fx::FontFace,
    pub file_name: String,
    pub data: Vec<u8>,
}

/// Turns the fonts used in the document into standalone font files that can go into an EPUB.
///
/// `href_prefix` is put before the relative path from the CSS to the font files.
/// There is no subsetting to reduce glyphs yet (it needs to keep the cmap; to be handled in M3).
pub fn embedded_fonts(doc: &Document, href_prefix: &str) -> Vec<EmbeddedFont> {
    let mut out: Vec<EmbeddedFont> = Vec::new();
    for (i, f) in doc.fonts.iter().enumerate() {
        if f.outline_in_xhtml || out.iter().any(|e| e.face.family == f.family && e.face.weight == f.weight.to_string()) {
            continue;
        }
        let Some(data) = font_file(f) else { continue };
        let file_name = format!("f{}.ttf", i + 1);
        out.push(EmbeddedFont {
            face: fx::FontFace {
                family: f.family.clone(),
                href: format!("{href_prefix}{file_name}"),
                weight: f.weight.to_string(),
                italic: false,
            },
            file_name,
            data,
        });
    }
    out
}

/// Turns a font into a standalone file (extracts one face from a .ttc).
pub fn font_file(font: &Font) -> Option<Vec<u8>> {
    let d = font.data.as_slice();
    if d.get(0..4)? != b"ttcf" {
        return Some(d.to_vec());
    }
    let be32 = |o: usize| -> Option<u32> { Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?)) };
    let be16 = |o: usize| -> Option<u16> { Some(u16::from_be_bytes(d.get(o..o + 2)?.try_into().ok()?)) };
    let num = be32(8)? as usize;
    if font.index as usize >= num {
        return None;
    }
    let off = be32(12 + 4 * font.index as usize)? as usize;
    let n = usize::from(be16(off + 4)?);
    let mut out = d.get(off..off + 12)?.to_vec();
    let mut tables = Vec::new();
    let mut pos = 12 + 16 * n;
    for i in 0..n {
        let r = off + 12 + 16 * i;
        let (t_off, t_len) = (be32(r + 8)? as usize, be32(r + 12)? as usize);
        tables.push((d.get(r..r + 8)?.to_vec(), pos, d.get(t_off..t_off + t_len)?));
        pos += t_len.div_ceil(4) * 4;
    }
    for (head, p, data) in &tables {
        out.extend_from_slice(head);
        out.extend_from_slice(&(*p as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    }
    for (_, _, data) in &tables {
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(4) * 4, 0);
    }
    Some(out)
}
