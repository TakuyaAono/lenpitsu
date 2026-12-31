//! Page images (tiny-skia). Glyph outlines are read with skrifa.

use std::collections::HashMap;

use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::{Color, Document, EMBOLDEN, GlyphRun, HOLE, Item, Page, SLANT};

struct Outline(PathBuilder);

impl skrifa::outline::OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.0, c.1, c.2, 255);
    p.anti_alias = true;
    p
}

type Cache = HashMap<(usize, u16), Option<tiny_skia::Path>>;

fn draw_run(pm: &mut Pixmap, doc: &Document, cache: &mut Cache, run: &GlyphRun, scale: f32) {
    let font = &doc.fonts[run.font];
    let Some(face) = font.face() else { return };
    let upem = face.units_per_em();
    let s = run.size / upem;
    let p = paint(run.color);
    for g in &run.glyphs {
        let path = cache.entry((run.font, g.id)).or_insert_with(|| {
            let mut o = Outline(PathBuilder::new());
            if face.outline(g.id, &mut o) { o.0.finish() } else { None }
        });
        if let Some(path) = path {
            // Glyph coordinates (y up, font units) → page (y down, pt) → pixels
            let slant = if run.italic { s * SLANT } else { 0.0 };
            let t = Transform::from_row(s * run.hscale, 0.0, slant, -s, g.x, run.baseline).post_scale(scale, scale);
            pm.fill_path(path, &p, FillRule::Winding, t, None);
            if run.bold {
                let st = Stroke { width: upem * EMBOLDEN, ..Stroke::default() };
                pm.stroke_path(path, &p, &st, t, None);
            }
        }
    }
}

/// Draws one line of text in black on a transparent background (for font samples; no kerning or ligatures).
/// `size` is the character size (pixels).
pub fn render_line(face: &crate::Face<'_>, text: &str, size: f32) -> Option<Pixmap> {
    let s = size / face.units_per_em();
    let ids: Vec<u16> = text.chars().map(|c| face.glyph(c)).collect();
    let width: f32 = ids.iter().map(|g| face.advance(*g) * s).sum();
    let mut pm = Pixmap::new((width.ceil() as u32 + 2).min(8192), (size * 1.4).ceil() as u32)?;
    let (mut x, p) = (1.0, paint(Color(0x1C, 0x1C, 0x1A)));
    for g in ids {
        let mut o = Outline(PathBuilder::new());
        if face.outline(g, &mut o)
            && let Some(path) = o.0.finish()
        {
            pm.fill_path(&path, &p, FillRule::Winding, Transform::from_row(s, 0.0, 0.0, -s, x, size * 1.08), None);
        }
        x += face.advance(g) * s;
    }
    Some(pm)
}

/// Reads an image, shrunk until its long side is `need` pixels.
fn picture(bytes: &[u8], need: u32) -> Option<Pixmap> {
    let p = pw_image::decode(bytes, Some(need.max(1)))?;
    let mut pm = Pixmap::new(p.width, p.height)?;
    for (to, c) in pm.pixels_mut().iter_mut().zip(p.rgba.as_chunks::<4>().0) {
        *to = tiny_skia::ColorU8::from_rgba(c[0], c[1], c[2], c[3]).premultiply();
    }
    Some(pm)
}

/// Draws one page. `dpi` is the resolution (at 72, 1pt = 1px).
pub fn render_page(doc: &Document, page: usize, dpi: f32) -> Option<Pixmap> {
    render_one(doc, doc.pages.get(page)?, dpi)
}

/// Draws page `pg` with the fonts and images of `doc`.
pub fn render_one(doc: &Document, pg: &Page, dpi: f32) -> Option<Pixmap> {
    let scale = dpi / 72.0;
    let mut pm = Pixmap::new((pg.width * scale).ceil() as u32, (pg.height * scale).ceil() as u32)?;
    pm.fill(tiny_skia::Color::WHITE);
    let mut cache = Cache::new();
    let ts = Transform::from_scale(scale, scale);
    for item in &pg.items {
        match item {
            Item::Glyphs(r) => draw_run(&mut pm, doc, &mut cache, r, scale),
            Item::Cell(c) => draw_run(&mut pm, doc, &mut cache, &c.run, scale),
            Item::Line { x1, y1, x2, y2, width, color } => {
                let mut pb = PathBuilder::new();
                pb.move_to(*x1, *y1);
                pb.line_to(*x2, *y2);
                if let Some(path) = pb.finish() {
                    let st = Stroke { width: *width, ..Stroke::default() };
                    pm.stroke_path(&path, &paint(*color), &st, ts, None);
                }
            }
            Item::Dots { x1, x2, y, size, step, color } => {
                let mut pb = PathBuilder::new();
                for x in crate::dots(*x1, *x2, *size, *step) {
                    if let Some(r) = tiny_skia::Rect::from_xywh(x, y - size / 2.0, *size, *size) {
                        pb.push_rect(r);
                    }
                }
                if let Some(path) = pb.finish() {
                    pm.fill_path(&path, &paint(*color), FillRule::Winding, ts, None);
                }
            }
            Item::Image { x, y, w, h, image, instead } => {
                let need = (w.max(*h) * scale).ceil() as u32;
                let data = &doc.images[*image].data;
                match data.size().and_then(|_| picture(data.bytes(), need)) {
                    Some(img) => {
                        let t = Transform::from_row(w * scale / img.width() as f32, 0.0, 0.0, h * scale / img.height() as f32, x * scale, y * scale);
                        let q = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
                        pm.draw_pixmap(0, 0, img.as_ref(), &q, t, None);
                    }
                    None => {
                        if let Some(rect) = tiny_skia::Rect::from_xywh(*x, *y, *w, *h) {
                            let st = Stroke { width: 0.75, dash: tiny_skia::StrokeDash::new(vec![3.0, 2.0], 0.0), ..Stroke::default() };
                            pm.stroke_path(&PathBuilder::from_rect(rect), &paint(HOLE), &st, ts, None);
                        }
                    }
                }
                instead.iter().for_each(|r| draw_run(&mut pm, doc, &mut cache, r, scale));
            }
            Item::Link { .. } | Item::Goto { .. } => {}
            Item::Rect { x, y, w, h, stroke, fill } => {
                let Some(rect) = tiny_skia::Rect::from_xywh(*x, *y, *w, *h) else { continue };
                let path = PathBuilder::from_rect(rect);
                if let Some(f) = fill {
                    pm.fill_path(&path, &paint(*f), FillRule::Winding, ts, None);
                }
                if let Some((c, lw)) = stroke {
                    let st = Stroke { width: *lw, ..Stroke::default() };
                    pm.stroke_path(&path, &paint(*c), &st, ts, None);
                }
            }
        }
    }
    Some(pm)
}

/// Turns one page into PNG.
pub fn render_png(doc: &Document, page: usize, dpi: f32) -> Option<Vec<u8>> {
    render_page(doc, page, dpi)?.encode_png().ok()
}

/// Reads PNG.
pub fn decode_png(data: &[u8]) -> Option<Pixmap> {
    Pixmap::decode_png(data).ok()
}
