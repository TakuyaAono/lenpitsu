//! Export to PDF (pdf-writer; fonts are subset with subsetter).

use std::collections::BTreeMap;

use pdf_writer::types::{ActionType, AnnotationType, CidFontType, TextRenderingMode, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

use crate::{Color, Document, EMBOLDEN, GlyphRun, HOLE, Item, Page, SLANT, glyph_advance};

/// Glyphs used per font, and the characters they stand for.
#[derive(Default)]
struct FontUse {
    glyphs: BTreeMap<u16, String>,
}

fn collect_run(uses: &mut [FontUse], run: &GlyphRun) {
    for g in &run.glyphs {
        let e = uses[run.font].glyphs.entry(g.id).or_default();
        if e.is_empty() {
            *e = g.text.clone();
        }
    }
}

/// A page placed on one page of a PDF. Lengths are in pt, and `x` and `y` are from the top left (y points
/// down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// Page number.
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

/// One page of a PDF (one sheet of paper to print).
#[derive(Debug, Clone, PartialEq)]
pub struct Paper {
    pub width: f32,
    pub height: f32,
    pub pages: Vec<Placed>,
}

/// Turns a document into PDF.
pub fn write_pdf(doc: &Document) -> Result<Vec<u8>, String> {
    let pages: Vec<&Page> = doc.pages.iter().collect();
    let whole = |(page, p): (usize, &&Page)| Paper { width: p.width, height: p.height, pages: vec![Placed { page, x: 0.0, y: 0.0, scale: 1.0 }] };
    write_papers(doc, &pages, &pages.iter().enumerate().map(whole).collect::<Vec<_>>())
}

/// Makes a PDF with `pages` laid out on paper. Fonts and pictures are those of `doc` (the pages of `doc` are
/// not used). Links are written only when a page is placed at its original size at the top left of the paper.
pub fn write_papers(doc: &Document, pages: &[&Page], papers: &[Paper]) -> Result<Vec<u8>, String> {
    let mut uses: Vec<FontUse> = doc.fonts.iter().map(|_| FontUse::default()).collect();
    for page in pages {
        for item in &page.items {
            match item {
                Item::Glyphs(r) => collect_run(&mut uses, r),
                Item::Cell(c) => collect_run(&mut uses, &c.run),
                Item::Image { instead, .. } => instead.iter().for_each(|r| collect_run(&mut uses, r)),
                _ => {}
            }
        }
    }

    let mut alloc = Ref::new(1);
    let catalog_id = alloc.bump();
    let tree_id = alloc.bump();
    let info_id = alloc.bump();
    let mut pdf = Pdf::new();

    // Fonts
    let mut font_refs: Vec<Option<Ref>> = vec![None; doc.fonts.len()];
    let mut remappers: Vec<GlyphMap> = Vec::new();
    for (fi, (font, u)) in doc.fonts.iter().zip(&uses).enumerate() {
        let mut remapper = subsetter::GlyphRemapper::new();
        if u.glyphs.is_empty() {
            remappers.push(GlyphMap(None));
            continue;
        }
        for &g in u.glyphs.keys() {
            remapper.remap(g);
        }
        let face = font.face().ok_or("フォントを読めない")?;
        let upem = face.units_per_em();
        let is_cff = face.is_cff();
        // Fonts that must not be subset are embedded whole without renumbering
        let part = face.embedding().subset;
        let data = if part {
            subsetter::subset(&font.data, font.index, &remapper).map_err(|e| format!("部分埋め込み: {e:?}"))?
        } else {
            crate::font_file(font).ok_or("フォントを取り出せない")?
        };
        let remapper = GlyphMap(part.then_some(remapper));
        let compressed = miniz_compress(&data);

        let type0 = alloc.bump();
        let cid = alloc.bump();
        let descriptor = alloc.bump();
        let file = alloc.bump();
        let cmap = alloc.bump();
        font_refs[fi] = Some(type0);

        let ps_name = face
            .names(skrifa::string::StringId::POSTSCRIPT_NAME)
            .into_iter()
            .next()
            .unwrap_or_else(|| format!("Font{fi}"));
        let ps_name = ps_name.replace(' ', "");
        let base = if part { format!("{}+{ps_name}", subset_tag(fi)) } else { ps_name };

        pdf.type0_font(type0)
            .base_font(Name(base.as_bytes()))
            .encoding_predefined(Name(b"Identity-H"))
            .descendant_font(cid)
            .to_unicode(cmap);

        let mut c = pdf.cid_font(cid);
        c.subtype(if is_cff { CidFontType::Type0 } else { CidFontType::Type2 })
            .base_font(Name(base.as_bytes()))
            .system_info(SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 })
            .font_descriptor(descriptor)
            .default_width(0.0);
        if !is_cff {
            c.cid_to_gid_map_predefined(Name(b"Identity"));
        }
        {
            let mut w = c.widths();
            for &g in u.glyphs.keys() {
                let new = remapper.get(g).unwrap_or(0);
                w.consecutive(new, [face.advance(g) / upem * 1000.0]);
            }
        }
        c.finish();

        let m = &face.metrics;
        let bbox = m.bounds.unwrap_or_default();
        let s = |v: f32| v / upem * 1000.0;
        let mut d = pdf.font_descriptor(descriptor);
        d.name(Name(base.as_bytes()))
            .flags(FontFlags::NON_SYMBOLIC)
            .bbox(Rect::new(s(bbox.x_min), s(bbox.y_min), s(bbox.x_max), s(bbox.y_max)))
            .italic_angle(0.0)
            .ascent(s(m.ascent))
            .descent(s(m.descent))
            .cap_height(s(m.cap_height.unwrap_or(m.ascent)))
            .stem_v(80.0);
        if is_cff {
            d.font_file3(file);
        } else {
            d.font_file2(file);
        }
        d.finish();
        let mut st = pdf.stream(file, &compressed);
        st.filter(Filter::FlateDecode);
        if is_cff {
            st.pair(Name(b"Subtype"), Name(b"OpenType"));
        }
        st.finish();

        let mut um = UnicodeCmap::new(Name(b"Custom"), SystemInfo {
            registry: Str(b"Adobe"),
            ordering: Str(b"UCS"),
            supplement: 0,
        });
        for (&g, text) in &u.glyphs {
            if !text.is_empty() {
                um.pair_with_multiple(remapper.get(g).unwrap_or(0), text.chars());
            }
        }
        let um = um.finish();
        pdf.cmap(cmap, um.as_slice());
        remappers.push(remapper);
    }

    let images = write_images(&mut pdf, &mut alloc, doc);

    // Pages
    let mut page_ids = Vec::new();
    // Links inside the document (written once the numbers of the target pages are complete)
    let mut inner: Vec<(Ref, Rect, usize)> = Vec::new();
    for paper in papers {
        let page_id = alloc.bump();
        let content_id = alloc.bump();
        page_ids.push(page_id);
        let mut content = Content::new();
        let mut links = Vec::new();
        let mut gotos = Vec::new();
        for at in &paper.pages {
            let page = pages[at.page];
            let h = page.height;
            let whole = (at.x, at.y, at.scale, paper.height) == (0.0, 0.0, 1.0, h);
            if !whole {
                content.save_state();
                content.transform([at.scale, 0.0, 0.0, at.scale, at.x, paper.height - at.y - h * at.scale]);
            }
            for item in &page.items {
                match item {
                    Item::Glyphs(r) => write_run(&mut content, doc, &remappers, &uses, r, h),
                    Item::Cell(c) => write_run(&mut content, doc, &remappers, &uses, &c.run, h),
                    Item::Line { x1, y1, x2, y2, width, color } => {
                        set_stroke(&mut content, *color);
                        content.set_line_width(*width).move_to(*x1, h - y1).line_to(*x2, h - y2).stroke();
                    }
                    Item::Image { x, y, w, h: ih, image, instead } => {
                        match &images[*image] {
                            Some((_, m)) => {
                                let at = |u: f32, v: f32| (x + w * u, h - y - ih + ih * v);
                                let (e, f) = at(m[4], m[5]);
                                content.save_state();
                                content.transform([m[0] * w, m[1] * ih, m[2] * w, m[3] * ih, e, f]);
                                content.x_object(Name(format!("I{image}").as_bytes())).restore_state();
                            }
                            None => {
                                set_stroke(&mut content, HOLE);
                                content.save_state().set_line_width(0.75).set_dash_pattern([3.0, 2.0], 0.0);
                                content.rect(*x, h - y - ih, *w, *ih).stroke().restore_state();
                            }
                        }
                        instead.iter().for_each(|r| write_run(&mut content, doc, &remappers, &uses, r, h));
                    }
                    Item::Link { x, y, w, h: lh, url } if whole => links.push((Rect::new(*x, h - y - lh, x + w, h - y), url)),
                    Item::Goto { x, y, w, h: lh, page, .. } if whole => gotos.push((Rect::new(*x, h - y - lh, x + w, h - y), *page)),
                    Item::Link { .. } | Item::Goto { .. } => {}
                    Item::Dots { x1, x2, y, size, step, color } => {
                        content.set_fill_rgb(f32::from(color.0) / 255.0, f32::from(color.1) / 255.0, f32::from(color.2) / 255.0);
                        let mut any = false;
                        for x in crate::dots(*x1, *x2, *size, *step) {
                            content.rect(x, h - y - size / 2.0, *size, *size);
                            any = true;
                        }
                        if any {
                            content.fill_nonzero();
                        }
                    }
                    Item::Rect { x, y, w, h: rh, stroke, fill } => {
                        if let Some(f) = fill {
                            content.set_fill_rgb(f32::from(f.0) / 255.0, f32::from(f.1) / 255.0, f32::from(f.2) / 255.0);
                            content.rect(*x, h - y - rh, *w, *rh).fill_nonzero();
                        }
                        if let Some((c, lw)) = stroke {
                            set_stroke(&mut content, *c);
                            content.set_line_width(*lw).rect(*x, h - y - rh, *w, *rh).stroke();
                        }
                    }
                }
            }
            if !whole {
                content.restore_state();
            }
        }
        let data = miniz_compress(&content.finish().into_vec());
        pdf.stream(content_id, &data).filter(Filter::FlateDecode);
        let mut annotations = Vec::new();
        for (rect, url) in links {
            let id = alloc.bump();
            let mut a = pdf.annotation(id);
            a.subtype(AnnotationType::Link).rect(rect).border(0.0, 0.0, 0.0, None);
            a.action().action_type(ActionType::Uri).uri(Str(ascii_url(url).as_bytes()));
            annotations.push(id);
        }
        for (rect, page) in gotos {
            let id = alloc.bump();
            inner.push((id, rect, page));
            annotations.push(id);
        }
        let mut p = pdf.page(page_id);
        if !annotations.is_empty() {
            p.annotations(annotations);
        }
        p.media_box(Rect::new(0.0, 0.0, paper.width, paper.height)).parent(tree_id).contents(content_id);
        let mut res = p.resources();
        let mut fonts = res.fonts();
        for (i, r) in font_refs.iter().enumerate() {
            if let Some(r) = r {
                fonts.pair(Name(format!("F{i}").as_bytes()), *r);
            }
        }
        fonts.finish();
        let mut objects = res.x_objects();
        for item in paper.pages.iter().flat_map(|p| &pages[p.page].items) {
            if let Item::Image { image, .. } = item
                && let Some((r, _)) = &images[*image]
            {
                objects.pair(Name(format!("I{image}").as_bytes()), *r);
            }
        }
        objects.finish();
        res.finish();
        p.finish();
    }
    for (id, rect, page) in inner {
        // If the target page is not in this PDF at its own size, pressing does nothing
        let to = papers.iter().position(|p| p.pages.iter().any(|at| at.page == page));
        let mut a = pdf.annotation(id);
        a.subtype(AnnotationType::Link).rect(rect).border(0.0, 0.0, 0.0, None);
        if let Some(i) = to {
            a.action().action_type(ActionType::GoTo).destination().page(page_ids[i]).xyz(0.0, papers[i].height, None);
        }
    }
    pdf.pages(tree_id).kids(page_ids.iter().copied()).count(page_ids.len() as i32);
    pdf.catalog(catalog_id).pages(tree_id);
    let mut info = pdf.document_info(info_id);
    info.title(TextStr(&doc.title)).producer(TextStr("Lenpitsu (pw-page)"));
    if !doc.author.is_empty() {
        info.author(TextStr(&doc.author));
    }
    info.finish();
    Ok(pdf.finish())
}

/// The transform that places an image according to its orientation (within a 1×1 square; `x = a·u + c·v + e`,
/// `y = b·u + d·v + f`).
fn turn(exif: u8) -> [f32; 6] {
    match exif {
        2 => [-1.0, 0.0, 0.0, 1.0, 1.0, 0.0],
        3 => [-1.0, 0.0, 0.0, -1.0, 1.0, 1.0],
        4 => [1.0, 0.0, 0.0, -1.0, 0.0, 1.0],
        5 => [0.0, -1.0, -1.0, 0.0, 1.0, 1.0],
        6 => [0.0, -1.0, 1.0, 0.0, 0.0, 1.0],
        7 => [0.0, 1.0, 1.0, 0.0, 0.0, 0.0],
        8 => [0.0, 1.0, -1.0, 0.0, 1.0, 0.0],
        _ => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    }
}

/// Writes an image. JPEG goes in as it is; others are decoded and compressed again. `None` for an image that
/// cannot be shown.
fn write_images(pdf: &mut Pdf, alloc: &mut Ref, doc: &Document) -> Vec<Option<(Ref, [f32; 6])>> {
    let mut out: Vec<Option<(Ref, [f32; 6])>> = Vec::new();
    for (i, img) in doc.images.iter().enumerate() {
        // Write the same image only once
        if let Some(j) = doc.images[..i].iter().position(|o| o.data.same(&img.data)) {
            out.push(out[j]);
            continue;
        }
        let bytes = img.data.bytes();
        if img.data.size().is_none() {
            out.push(None);
            continue;
        }
        if let Some(info) = pw_image::jpeg_info(bytes) {
            let id = alloc.bump();
            let icc = info.icc.as_ref().map(|p| {
                let id = alloc.bump();
                let data = miniz_compress(p);
                let mut s = pdf.icc_profile(id, &data);
                s.n(info.components.into()).filter(Filter::FlateDecode);
                id
            });
            let mut x = pdf.image_xobject(id, bytes);
            x.width(info.width as i32).height(info.height as i32).bits_per_component(8).filter(Filter::DctDecode);
            match (icc, info.components) {
                (Some(p), _) => x.color_space().icc_based(p),
                (None, 1) => x.color_space().device_gray(),
                (None, _) => x.color_space().device_rgb(),
            }
            out.push(Some((id, turn(pw_image::orientation(bytes)))));
            continue;
        }
        let Some(p) = pw_image::decode(bytes, None) else {
            out.push(None);
            continue;
        };
        let id = alloc.bump();
        let (w, h) = (p.width as i32, p.height as i32);
        let mask = p.has_alpha().then(|| {
            let id = alloc.bump();
            let a: Vec<u8> = p.rgba.as_chunks::<4>().0.iter().map(|c| c[3]).collect();
            let data = miniz_compress(&a);
            let mut x = pdf.image_xobject(id, &data);
            x.width(w).height(h).bits_per_component(8).filter(Filter::FlateDecode);
            x.color_space().device_gray();
            id
        });
        let mut rgb = p.rgba;
        // Pack only R, G and B toward the front (without making a copy)
        for i in 0..rgb.len() / 4 {
            rgb.copy_within(i * 4..i * 4 + 3, i * 3);
        }
        rgb.truncate(rgb.len() / 4 * 3);
        let data = miniz_compress(&rgb);
        let mut x = pdf.image_xobject(id, &data);
        x.width(w).height(h).bits_per_component(8).filter(Filter::FlateDecode);
        x.color_space().device_rgb();
        if let Some(m) = mask {
            x.s_mask(m);
        }
        x.finish();
        out.push(Some((id, turn(1))));
    }
    out
}

/// Mapping of glyph numbers (unchanged for fonts embedded whole).
struct GlyphMap(Option<subsetter::GlyphRemapper>);

impl GlyphMap {
    fn get(&self, id: u16) -> Option<u16> {
        match &self.0 {
            Some(m) => m.get(id),
            None => Some(id),
        }
    }
}

fn set_stroke(c: &mut Content, color: Color) {
    c.set_stroke_rgb(f32::from(color.0) / 255.0, f32::from(color.1) / 255.0, f32::from(color.2) / 255.0);
}

fn write_run(content: &mut Content, doc: &Document, remappers: &[GlyphMap], uses: &[FontUse], run: &GlyphRun, h: f32) {
    if run.glyphs.is_empty() {
        return;
    }
    let Some(face) = doc.fonts[run.font].face() else { return };
    let remap = &remappers[run.font];
    let c = run.color;
    // When two characters were drawn with the same glyph (vertical "―" and "—"), the original character is
    // given here for the one that is not in the glyph table
    let other = match run.glyphs.as_slice() {
        [g] => uses[run.font].glyphs.get(&g.id).is_some_and(|t| !g.text.is_empty() && *t != g.text),
        _ => false,
    };
    if other {
        content.begin_marked_content_with_properties(Name(b"Span")).properties().actual_text(TextStr(&run.glyphs[0].text));
    }
    content.begin_text();
    content.set_fill_rgb(f32::from(c.0) / 255.0, f32::from(c.1) / 255.0, f32::from(c.2) / 255.0);
    content.set_font(Name(format!("F{}", run.font).as_bytes()), run.size);
    let x0 = run.glyphs[0].x;
    if run.bold {
        set_stroke(content, c);
        content.set_line_width(run.size * EMBOLDEN);
    }
    content.set_text_rendering_mode(if run.bold { TextRenderingMode::FillStroke } else { TextRenderingMode::Fill });
    let slant = if run.italic { SLANT } else { 0.0 };
    content.set_text_matrix([run.hscale, 0.0, slant, 1.0, x0, h - run.baseline]);
    let mut pos = content.show_positioned();
    let mut items = pos.items();
    let mut pen = x0;
    for g in &run.glyphs {
        let dx = g.x - pen;
        if dx.abs() > 0.001 {
            // Numbers in TJ are in units of 1/1000 em, and positive values move back to the left
            items.adjust(-dx / (run.size * run.hscale) * 1000.0);
        }
        let id = remap.get(g.id).unwrap_or(0);
        items.show(Str(&id.to_be_bytes()));
        pen = g.x + glyph_advance(&face, g.id, run.size) * run.hscale;
    }
    items.finish();
    pos.finish();
    content.end_text();
    if other {
        content.end_marked_content();
    }
}

/// Link targets in PDF must be ASCII, so other characters become %XX.
fn ascii_url(url: &str) -> String {
    url.bytes()
        .map(|b| if b.is_ascii_graphic() { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Name prefix of a subset font (6 uppercase letters).
fn subset_tag(i: usize) -> String {
    let mut n = i as u32 * 7919 + 12345;
    (0..6)
        .map(|_| {
            let c = (b'A' + (n % 26) as u8) as char;
            n /= 26;
            c
        })
        .collect()
}

fn miniz_compress(data: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(data, 6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_placed_on_papers() {
        let page = |url: &str| Page {
            width: 100.0,
            height: 200.0,
            items: vec![Item::Link { x: 1.0, y: 2.0, w: 3.0, h: 4.0, url: url.into() }],
            ..Page::default()
        };
        let (a, b) = (page("https://a.example/"), page("https://b.example/"));
        let doc = Document { pages: vec![a.clone()], ..Document::default() };
        let whole = Paper { width: 100.0, height: 200.0, pages: vec![Placed { page: 0, x: 0.0, y: 0.0, scale: 1.0 }] };
        assert_eq!(write_papers(&doc, &[&a], &[whole]).unwrap(), write_pdf(&doc).unwrap(), "そのまま置けば、いつもの PDF と同じ");

        let two = Paper { width: 300.0, height: 220.0, pages: vec![Placed { page: 0, x: 10.0, y: 20.0, scale: 0.5 }, Placed { page: 1, x: 150.0, y: 20.0, scale: 0.5 }] };
        let pdf = write_papers(&doc, &[&a, &b], &[two]).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/MediaBox [0 0 300 220]") && text.contains("/Count 1"), "{text}");
        assert!(!text.contains("a.example"), "縮めたページのリンクは書かない");
    }
}
