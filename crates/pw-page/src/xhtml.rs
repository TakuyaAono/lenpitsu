//! Converts to fixed-layout XHTML (frame-xhtml), and prepares `@font-face`.

use frame_xhtml as fx;

use crate::{Document, EMBOLDEN, Font, Glyph, GlyphRun, Item, SLANT, glyph_advance};

const PX: f32 = 4.0 / 3.0;

fn px(v: f32) -> f64 {
    f64::from(v * PX)
}

fn font_ref(font: &Font) -> fx::FontRef {
    fx::FontRef { family: font.family.clone(), weight: font.weight, italic: false, synthetic_bold: false, generic: font.generic.clone() }
}

fn run_font(font: &Font, run: &GlyphRun) -> fx::FontRef {
    fx::FontRef { italic: run.italic, synthetic_bold: run.bold, ..font_ref(font) }
}

struct SvgOutline<'a> {
    d: &'a mut String,
    x: f32,
    y: f32,
    sx: f32,
    sy: f32,
    slant: f32,
}

impl SvgOutline<'_> {
    fn p(&self, x: f32, y: f32) -> String {
        format!("{} {}", fx::num(f64::from((self.x + x * self.sx + y * self.slant) * PX)), fx::num(f64::from((self.y - y * self.sy) * PX)))
    }
}

impl skrifa::outline::OutlinePen for SvgOutline<'_> {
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
    let s = run.size / face.units_per_em();
    let mut d = String::new();
    for g in &run.glyphs {
        let mut o = SvgOutline { d: &mut d, x: g.x, y: run.baseline, sx: s * run.hscale, sy: s, slant: if run.italic { s * SLANT } else { 0.0 } };
        face.outline(g.id, &mut o);
    }
    if !d.is_empty() {
        let stroke = run.bold.then(|| run.color.css());
        out.push(fx::Item::Path(fx::Path { d, fill: Some(run.color.css()), stroke, stroke_width: px(run.size * EMBOLDEN) }));
    }
}

/// When the one character `text` is typeset, the offset of its first glyph and the whole advance (in font
/// units). `None` if it does not become `parts` glyphs.
fn cluster_advance(font: &Font, text: &str, parts: usize) -> Option<(f32, f32)> {
    let data: std::sync::Arc<dyn AsRef<[u8]> + Send + Sync> = font.data.clone();
    let shaper = harfrust::Font::new(data, font.index)?;
    let mut buf = harfrust::Buffer::new();
    buf.push_str(text);
    buf.guess_segment_properties();
    harfrust::shape(&harfrust::ShaperFont::new(&shaper), &mut buf, harfrust::ShapeOptions::new()).ok()?;
    let all = buf.glyph_positions();
    (all.len() == parts).then(|| (all[0].x_offset as f32, all.iter().map(|p| p.x_advance as f32).sum()))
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
    for (i, g) in run.glyphs.iter().enumerate() {
        if g.text.is_empty() {
            // The 2nd and later glyphs when one character became several (the first glyph has the character)
            continue;
        }
        let parts = 1 + run.glyphs[i + 1..].iter().take_while(|g| g.text.is_empty()).count();
        // The width by which the reader moves on for the character. With several glyphs (such as family
        // emoji) there are overlaps and offsets, so typeset it once more to find it
        let (x, adv) = match if parts > 1 { cluster_advance(font, &g.text, parts) } else { None } {
            Some((off, adv)) => {
                let s = run.size / face.units_per_em() * run.hscale;
                (g.x - off * s, adv * s)
            }
            None => {
                let end = |g: &Glyph| g.x + glyph_advance(&face, g.id, run.size) * run.hscale;
                (g.x, run.glyphs[i..i + parts].iter().map(end).fold(g.x, f32::max) - g.x)
            }
        };
        if let Some(c) = chunks.last_mut() {
            let gap = x - c.last_end;
            let ok = match c.delta {
                None => gap.abs() < run.size * 2.0,
                Some(d) => (gap - d).abs() < 0.01,
            };
            if ok {
                c.delta.get_or_insert(gap);
                c.text.push_str(&g.text);
                c.adv += adv;
                c.count += 1;
                c.last_end = x + adv;
                continue;
            }
        }
        chunks.push(Chunk { x, text: g.text.clone(), adv, count: 1, delta: None, last_end: x + adv });
    }
    for c in chunks {
        let d = c.delta.unwrap_or(0.0);
        out.push(fx::Item::Text(fx::Text {
            x: px(c.x),
            baseline: px(run.baseline),
            size: px(run.size),
            font: run_font(font, run),
            color: run.color.css(),
            text: c.text,
            letter_spacing: px(d),
            width: px(c.adv + d * c.count as f32),
            line: run.line.map(|l| fx::Line { para: l.para, index: l.index, baseline: px(l.baseline), part: l.part }),
        }));
    }
}

/// Turns the pages of a document into frame-xhtml pages.
///
/// `image` returns the place of an image (number in [`Document::images`]) as seen from the XHTML of the page.
/// `None` for an image without a file.
pub fn to_frame_pages(doc: &Document, image: &dyn Fn(usize) -> Option<String>) -> Vec<fx::Page> {
    doc.pages
        .iter()
        .map(|p| {
            let mut fp = fx::Page { width: px(p.width), height: px(p.height), src_ids: p.block_ids.clone(), ..fx::Page::default() };
            for item in &p.items {
                match item {
                    Item::Glyphs(r) => run_texts(doc, r, &mut fp.items),
                    Item::Cell(c) => {
                        // Characters that a reader would show sideways are drawn as lines, with the character
                        // to be copied laid over them in an invisible color
                        if c.stand_in {
                            run_paths(doc, &c.run, &mut fp.items);
                        }
                        fp.items.push(fx::Item::Cell(fx::Cell {
                        x: px(c.x),
                        y: px(c.y),
                        size: px(c.size),
                        font_size: px(c.run.size),
                        font: font_ref(&doc.fonts[c.run.font]),
                        color: if c.stand_in { "transparent".into() } else { c.run.color.css() },
                        text: c.text.clone(),
                        tcy: c.tcy,
                        }));
                    }
                    Item::Line { x1, y1, x2, y2, width, color } => fp.items.push(fx::Item::Path(fx::Path {
                        d: format!("M{} {}L{} {}", fx::num(px(*x1)), fx::num(px(*y1)), fx::num(px(*x2)), fx::num(px(*y2))),
                        fill: None,
                        stroke: Some(color.css()),
                        stroke_width: px(*width),
                    })),
                    Item::Image { x, y, w, h, image: i, instead } => match image(*i) {
                        Some(href) => fp.items.push(fx::Item::Image(fx::Image {
                            x: px(*x),
                            y: px(*y),
                            width: px(*w),
                            height: px(*h),
                            href,
                            alt: doc.images[*i].alt.clone(),
                            decorative: doc.images[*i].decorative,
                        })),
                        None => instead.iter().for_each(|r| run_texts(doc, r, &mut fp.items)),
                    },
                    Item::Dots { x1, x2, y, size, step, color } => {
                        let mut d = String::new();
                        for x in crate::dots(*x1, *x2, *size, *step) {
                            let s = fx::num(px(*size));
                            d.push_str(&format!("M{} {}h{s}v{s}h-{s}Z", fx::num(px(x)), fx::num(px(y - size / 2.0))));
                        }
                        fp.items.push(fx::Item::Path(fx::Path { d, fill: Some(color.css()), stroke: None, stroke_width: 0.0 }));
                    }
                    Item::Goto { x, y, w, h, page, label } => fp.items.push(fx::Item::Link(fx::Link {
                        x: px(*x),
                        y: px(*y),
                        width: px(*w),
                        height: px(*h),
                        href: crate::page_file(*page),
                        label: Some(label.clone()),
                    })),
                    Item::Link { x, y, w, h, url } => fp.items.push(fx::Item::Link(fx::Link {
                        x: px(*x),
                        y: px(*y),
                        width: px(*w),
                        height: px(*h),
                        href: url.clone(),
                        label: None,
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

/// Makes the `@font-face` rules for the fonts used in the document.
///
/// By default no fonts are embedded, and the fonts of the reading device are referred to by name (`local()`).
/// If the device lacks them, the substitute font of the reader is used (character positions stay the same,
/// but the look changes). For fonts for which `embedded` returns the place of an embedded file (relative path
/// from the CSS), that file is used. Fonts drawn as outlines ([`Font::outline_in_xhtml`], math fonts) are not
/// included.
pub fn epub_fonts(doc: &Document, embedded: &dyn Fn(&Font) -> Option<String>) -> Vec<fx::FontFace> {
    let mut out: Vec<fx::FontFace> = Vec::new();
    for f in &doc.fonts {
        if f.outline_in_xhtml || out.iter().any(|e| e.family == f.family && e.weight == f.weight.to_string()) {
            continue;
        }
        let sources = match embedded(f) {
            Some(url) => vec![fx::FontSource::Url(url)],
            None => local_names(f).into_iter().map(fx::FontSource::Local).collect(),
        };
        out.push(fx::FontFace { family: f.family.clone(), sources, weight: f.weight.to_string(), italic: false });
    }
    out
}

/// A font with only the characters in use (the character map, and the tables for glyph substitution such as
/// for vertical writing, are kept). `None` if it cannot be extracted.
pub fn font_subset(font: &Font, chars: &std::collections::BTreeSet<char>) -> Option<Vec<u8>> {
    let data = without_bitmaps(&font_file(font)?)?;
    let list: Vec<u32> = chars.iter().map(|c| u32::from(*c)).collect();
    // The subsetter keeps CFF glyphs (most .otf files) under their original numbers. Other characters would
    // appear, so do not take a subset
    if !face_tables(&data, 0)?.iter().any(|(t, _)| t == b"glyf") {
        return None;
    }
    let cut = |d: &[u8]| std::panic::catch_unwind(|| fontcull::subset_font_data_unicode(d, &list, &[])).ok()?.ok();
    let mut tables = face_tables(&cut(&data)?, 0)?;
    tables.retain(|(t, _)| KEPT.contains(&t));
    // The subsetter keeps the vertical advances for the original number of glyphs. Left like that, browsers
    // do not use the font at all (2027-01-01). Put them in the place of the horizontal advances, take the
    // subset once more, and match the glyph numbers
    tables.retain(|(t, _)| !matches!(t, b"vhea" | b"vmtx"));
    let mut source = face_tables(&data, 0)?;
    if [b"vhea", b"vmtx"].iter().all(|v| source.iter().any(|(t, _)| t == *v)) {
        source.retain(|(t, _)| !matches!(t, b"hhea" | b"hmtx" | b"GPOS"));
        for (t, _) in &mut source {
            if t == b"vhea" {
                *t = *b"hhea";
            } else if t == b"vmtx" {
                *t = *b"hmtx";
            }
        }
        for (t, d) in face_tables(&cut(&join_tables(version(&data)?, source))?, 0)? {
            match &t {
                b"hhea" => tables.push((*b"vhea", d)),
                b"hmtx" => tables.push((*b"vmtx", d)),
                _ => {}
            }
        }
    }
    // Keep the names and the copyright notice as they are (the subsetter empties them)
    if let Some(name) = face_tables(&data, 0)?.into_iter().find(|(t, _)| t == b"name") {
        tables.retain(|(t, _)| t != b"name");
        tables.push(name);
    }
    let out = join_tables(version(&data)?, tables);
    // Use it only after checking that every character in the original is still there
    let (old, new) = (crate::Face::new(&data, 0)?, crate::Face::new(&out, 0)?);
    chars.iter().all(|c| old.has_char(*c) == new.has_char(*c)).then_some(out)
}

/// Whether it is a font taken out by Lenpitsu up to 2027.01.01.02 that still has tables whose numbers do not
/// match (browsers do not use it, other characters appear, and so on).
///
/// The number of vertical advances does not match the number of glyphs, or it was taken out (its name table
/// is empty) and still has glyphs that cannot be taken out (CFF) or `kern`.
pub fn has_broken_tables(data: &[u8]) -> bool {
    use skrifa::raw::TableProvider;
    let Ok(f) = skrifa::FontRef::new(data) else { return false };
    let has = |t: &[u8; 4]| f.data_for_tag(skrifa::Tag::new(t)).is_some();
    was_cut(&f) && (has(b"CFF ") || has(b"kern")) || !vertical_fits(&f)
}

/// Whether the name table is empty (the way fonts were taken out up to 2027.01.01.02 leaves it empty).
fn was_cut(f: &skrifa::FontRef) -> bool {
    use skrifa::raw::TableProvider;
    f.name().is_ok_and(|n| n.count() == 0)
}

/// Whether the number of vertical advances matches the number of glyphs (true if there are none).
fn vertical_fits(f: &skrifa::FontRef) -> bool {
    use skrifa::raw::TableProvider;
    let (Ok(v), Ok(m)) = (f.vhea(), f.maxp()) else { return true };
    let (long, count) = (usize::from(v.number_of_long_ver_metrics()), usize::from(m.num_glyphs()));
    // In fonts where many glyphs have the same advance, the count is smaller than the number of glyphs, but
    // the data is still there for all the original glyphs
    let len = f.data_for_tag(skrifa::Tag::new(b"vmtx")).map_or(0, |d| d.as_bytes().len());
    long <= count && !(was_cut(f) && len > (long * 4 + (count - long) * 2).next_multiple_of(4))
}

/// Removes the tables whose numbers do not match, to make the font usable (for when the original font is not
/// at hand). Fonts whose glyph numbers are shifted, so that other characters appear (CFF), cannot be fixed
/// and give `None`.
pub fn without_broken_tables(data: &[u8]) -> Option<Vec<u8>> {
    let f = skrifa::FontRef::new(data).ok()?;
    let (cut, fits) = (was_cut(&f), vertical_fits(&f));
    let mut tables = face_tables(data, 0)?;
    if cut && !tables.iter().any(|(t, _)| t == b"glyf") {
        return None;
    }
    tables.retain(|(t, _)| (fits || !matches!(t, b"vhea" | b"vmtx")) && (!cut || KEPT.contains(&t) || matches!(t, b"name" | b"vhea" | b"vmtx")));
    Some(join_tables(version(data)?, tables))
}

/// The tables to keep in a font with only the characters in use. Other tables (such as `kern`, `LTSH` and
/// `DSIG`) keep the original glyph numbers after taking a subset, so their contents would no longer match.
const KEPT: [&[u8; 4]; 31] = [
    b"BASE", b"CBDT", b"CBLC", b"COLR", b"CPAL", b"GDEF", b"GPOS", b"GSUB", b"HVAR", b"MVAR", b"OS/2", b"STAT", b"VORG", b"VVAR", b"avar",
    b"cmap", b"cvar", b"cvt ", b"fpgm", b"fvar", b"gasp", b"glyf", b"gvar", b"head", b"hhea", b"hmtx", b"loca", b"maxp", b"post", b"prep",
    b"sbix",
];

/// The format mark at the start of the file.
fn version(d: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(..4)?.try_into().ok()?))
}

/// Names referred to by `local()` (full names and PostScript names in the name table; all languages, no
/// duplicates).
pub fn local_names(font: &Font) -> Vec<String> {
    let Some(face) = font.face() else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    for id in [skrifa::string::StringId::FULL_NAME, skrifa::string::StringId::POSTSCRIPT_NAME] {
        for s in face.names(id) {
            if !s.is_empty() && !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

/// Turns a font into a standalone file (extracts one face from a .ttc).
pub fn font_file(font: &Font) -> Option<Vec<u8>> {
    let d = font.data.as_slice();
    if d.get(0..4)? != b"ttcf" {
        return Some(d.to_vec());
    }
    let version = u32::from_be_bytes(d.get(face_offset(d, font.index)?..)?.get(..4)?.try_into().ok()?);
    Some(join_tables(version, face_tables(d, font.index)?))
}

/// The location of the list of tables of face `index`.
fn face_offset(d: &[u8], index: u32) -> Option<usize> {
    let be32 = |o: usize| -> Option<u32> { Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?)) };
    if d.get(0..4)? != b"ttcf" {
        return (index == 0).then_some(0);
    }
    if index >= be32(8)? { None } else { be32(12 + 4 * index as usize).map(|o| o as usize) }
}

/// The tables of a font (name and contents).
type Tables = Vec<([u8; 4], Vec<u8>)>;

/// All the tables of the first font (for tests).
#[doc(hidden)]
pub fn face_zero_tables(d: &[u8]) -> Option<Vec<([u8; 4], Vec<u8>)>> {
    face_tables(d, 0)
}

/// All the tables of face `index`.
pub(crate) fn face_tables(d: &[u8], index: u32) -> Option<Tables> {
    let be32 = |o: usize| -> Option<usize> { Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize) };
    let off = face_offset(d, index)?;
    let n = usize::from(u16::from_be_bytes(d.get(off + 4..off + 6)?.try_into().ok()?));
    (0..n)
        .map(|i| {
            let r = off + 12 + 16 * i;
            let (at, len) = (be32(r + 8)?, be32(r + 12)?);
            Some((d.get(r..r + 4)?.try_into().ok()?, d.get(at..at.checked_add(len)?)?.to_vec()))
        })
        .collect()
}

/// Puts tables together into a font file.
pub fn join_tables(version: u32, mut tables: Tables) -> Vec<u8> {
    tables.sort_by_key(|t| t.0);
    let sum = |d: &[u8]| {
        d.chunks(4).fold(0u32, |s, c| {
            let mut w = [0; 4];
            w[..c.len()].copy_from_slice(c);
            s.wrapping_add(u32::from_be_bytes(w))
        })
    };
    let n = tables.len() as u16;
    let log = n.max(1).ilog2() as u16;
    let mut out = version.to_be_bytes().to_vec();
    for v in [n, 16 << log, log, 16 * n - (16 << log)] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    let mut pos = 12 + 16 * tables.len();
    let mut head = None;
    for (tag, d) in &mut tables {
        if tag == b"head" && d.len() >= 12 {
            d[8..12].fill(0);
            head = Some(pos);
        }
        out.extend_from_slice(tag);
        for v in [sum(d), pos as u32, d.len() as u32] {
            out.extend_from_slice(&v.to_be_bytes());
        }
        pos += d.len().next_multiple_of(4);
    }
    for (_, d) in &tables {
        out.extend_from_slice(d);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    if let Some(h) = head {
        let all = 0xB1B0_AFBAu32.wrapping_sub(sum(&out));
        out[h + 8..h + 12].copy_from_slice(&all.to_be_bytes());
    }
    out
}

/// Removes the bitmap tables for small text (they do not shrink on subsetting and are not used in EPUB; 2.4
/// MB in MS Gothic).
fn without_bitmaps(d: &[u8]) -> Option<Vec<u8>> {
    let be32 = |o: usize| -> Option<usize> { Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize) };
    let n = usize::from(u16::from_be_bytes(d.get(4..6)?.try_into().ok()?));
    let mut tables = Vec::new();
    for r in (0..n).map(|i| 12 + 16 * i) {
        if !matches!(d.get(r..r + 4)?, b"EBDT" | b"EBLC" | b"EBSC") {
            let off = be32(r + 8)?;
            tables.push((d.get(r..r + 8)?, d.get(off..off + be32(r + 12)?)?));
        }
    }
    if tables.len() == n {
        return Some(d.to_vec());
    }
    let count = tables.len() as u16;
    let log = count.checked_ilog2()? as u16;
    let range = 16u16 << log;
    let mut out = d.get(0..4)?.to_vec();
    for v in [count, range, log, count * 16 - range] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    let mut pos = 12 + 16 * tables.len();
    for (head, data) in &tables {
        out.extend_from_slice(head);
        out.extend_from_slice(&(pos as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        pos += data.len().div_ceil(4) * 4;
    }
    for (_, data) in &tables {
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(4) * 4, 0);
    }
    Some(out)
}

#[cfg(all(test, windows))]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn doc_with(path: &str, index: u32) -> Option<Document> {
        let data = std::fs::read(path).ok()?;
        let mut doc = Document::default();
        let font = Font {
            data: Arc::new(data),
            index,
            family: "rpx".into(),
            weight: 400,
            generic: Some("serif".into()),
            outline_in_xhtml: false,
        };
        doc.add_font(font.clone());
        doc.add_font(Font { family: "rpmath".into(), outline_in_xhtml: true, ..font });
        Some(doc)
    }

    #[test]
    fn faces_point_to_the_reader_or_to_the_file() {
        let Some(doc) = doc_with(r"C:\Windows\Fonts\cambria.ttc", 0) else { return crate::may_skip("cambria.ttc") };
        let r = epub_fonts(&doc, &|_| None);
        assert_eq!(r.len(), 1, "輪郭で描くフォントは含めない");
        assert!(r[0].sources.contains(&fx::FontSource::Local("Cambria".into())), "{:?}", r[0].sources);
        let e = epub_fonts(&doc, &|_| Some("../fonts/f1.ttf".into()));
        assert_eq!(e[0].sources, [fx::FontSource::Url("../fonts/f1.ttf".into())]);
    }

    /// For glyphs that cannot be taken out (most .otf files), do not make a font with shifted numbers; leave
    /// it to the side that includes the whole font.
    #[test]
    fn a_font_with_other_outlines_is_not_cut() {
        let path = r"C:\Windows\Fonts\yumin.ttf";
        let Some(mut doc) = doc_with(path, 0) else { return crate::may_skip(path) };
        let chars = "春AB".chars().collect();
        assert!(font_subset(&doc.fonts[0], &chars).is_some());
        let mut tables = face_tables(&doc.fonts[0].data, 0).unwrap();
        tables.retain(|(t, _)| t != b"loca");
        tables.iter_mut().filter(|(t, _)| t == b"glyf").for_each(|(t, _)| *t = *b"CFF ");
        doc.fonts[0].data = Arc::new(join_tables(0x4F54_544F, tables));
        assert!(font_subset(&doc.fonts[0], &chars).is_none());
        // What an earlier version took out (with an empty name table) is made again
        assert!(!has_broken_tables(&doc.fonts[0].data));
        let mut tables = face_tables(&doc.fonts[0].data, 0).unwrap();
        tables.iter_mut().filter(|(t, _)| t == b"name").for_each(|(_, d)| *d = vec![0, 0, 0, 0, 0, 6]);
        let cut = join_tables(0x4F54_544F, tables);
        // The numbers are shifted and other characters would appear, so it cannot be fixed
        assert!(has_broken_tables(&cut) && without_broken_tables(&cut).is_none());
    }

    /// Fixes a font taken out by an earlier version without the original font.
    #[test]
    fn tables_cut_by_older_versions_are_dropped() {
        for path in [r"C:\Windows\Fonts\yumin.ttf", r"C:\Windows\Fonts\msgothic.ttc", r"C:\Windows\Fonts\meiryo.ttc"] {
            let Some(doc) = doc_with(path, 0) else {
                crate::may_skip(path);
                continue;
            };
            let data = font_subset(&doc.fonts[0], &"春、「図書室」ーAB".chars().collect()).expect("取り出し");
            let whole = face_tables(&font_file(&doc.fonts[0]).unwrap(), 0).unwrap();
            let count = crate::Face::new(&data, 0).unwrap().glyph_count();
            let empty = |tables: &mut Tables| tables.iter_mut().filter(|(t, _)| t == b"name").for_each(|(_, d)| *d = vec![0, 0, 0, 0, 0, 6]);
            let fixed = |tables: Tables| {
                let old = join_tables(version(&data).unwrap(), tables);
                assert!(has_broken_tables(&old), "{path}");
                let new = without_broken_tables(&old).unwrap();
                assert!(!has_broken_tables(&new), "{path}");
                let face = crate::Face::new(&new, 0).unwrap();
                assert!(face.has_char('春') && face.glyph_count() == count, "{path}");
                face_tables(&new, 0).unwrap().iter().map(|t| t.0).collect::<Vec<_>>()
            };
            // There are fewer vertical advances than glyphs, but the data is there for all the original
            // glyphs
            let mut tables = face_tables(&data, 0).unwrap();
            empty(&mut tables);
            for (t, d) in &mut tables {
                if let Some(w) = whole.iter().find(|w| w.0 == *t && matches!(&w.0, b"vhea" | b"vmtx")) {
                    *d = w.1.clone();
                }
                if t == b"vhea" {
                    d[34..36].copy_from_slice(&1u16.to_be_bytes());
                }
            }
            assert!(!fixed(tables).contains(b"vmtx"), "{path}");
            // If only `kern` is left over, the vertical advances can be used
            let mut tables = face_tables(&data, 0).unwrap();
            empty(&mut tables);
            tables.push((*b"kern", vec![0; 4]));
            let left = fixed(tables);
            assert!(!left.contains(b"kern") && left.contains(b"vmtx"), "{path}");
        }
    }

    /// Only the characters in use remain, and so does the glyph substitution for vertical writing.
    #[test]
    fn a_subset_keeps_the_letters_and_vertical_forms() {
        use skrifa::raw::TableProvider;
        use skrifa::MetadataProvider;
        for path in [r"C:\Windows\Fonts\yumin.ttf", r"C:\Windows\Fonts\msgothic.ttc", r"C:\Windows\Fonts\meiryo.ttc"] {
            let Some(doc) = doc_with(path, 0) else {
                crate::may_skip(path);
                continue;
            };
            let chars = "春、「図書室」ーAB".chars().collect();
            let data = font_subset(&doc.fonts[0], &chars).expect("取り出し");
            let face = crate::Face::new(&data, 0).unwrap();
            assert!(chars.iter().all(|c| face.has_char(*c)) && !face.has_char('夏'), "{path}");
            assert!(data.len() < 300_000, "{path}: {}", data.len());
            let gsub = face.font.gsub().expect("GSUB");
            let features = gsub.feature_list().unwrap();
            assert!(features.feature_records().iter().any(|f| f.feature_tag() == skrifa::Tag::new(b"vert")), "{path}");
            // The vertical advances also match the numbers of the glyphs that were kept
            assert!(!has_broken_tables(&data), "{path}");
            let old = doc.fonts[0].face().unwrap();
            let count = face.font.maxp().unwrap().num_glyphs();
            let long = face.font.vhea().unwrap().number_of_long_ver_metrics();
            assert!(long <= count, "{path}: {long} > {count}");
            assert_eq!(face.font.data_for_tag(skrifa::Tag::new(b"vmtx")).unwrap().len(), usize::from(long) * 4 + usize::from(count - long) * 2, "{path}");
            for c in &chars {
                let of = |f: &crate::Face| {
                    let (id, v) = (f.font.charmap().map(*c).unwrap(), f.font.vmtx().unwrap());
                    (v.advance(id), v.side_bearing(id))
                };
                assert_eq!(of(&face), of(&old), "{path}: {c}");
            }
            assert!(face.family_name().is_some() && face.font.data_for_tag(skrifa::Tag::new(b"kern")).is_none(), "{path}");
        }
    }
}
