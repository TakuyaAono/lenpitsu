//! Draws a page with line shapes (outlines) and images (used when sending to a printer).
//!
//! Characters are passed as outlines, so they print in the same shape without the fonts on the printer side,
//! and less data is sent than with an image.

use std::collections::HashMap;

use crate::{Color, Document, EMBOLDEN, GlyphRun, HOLE, Item, Page, SLANT};

/// One segment of a line shape. Coordinates are in the units of the destination (y points down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

/// The destination.
pub trait Sink {
    /// Fills the inside (where the winding number is not 0).
    fn fill(&mut self, path: &[Seg], color: Color);
    /// Draws a line.
    fn stroke(&mut self, path: &[Seg], width: f32, color: Color);
    /// Places an image at `(x, y)` with width `w` and height `h`.
    fn image(&mut self, x: f32, y: f32, w: f32, h: f32, data: &pw_model::ImageData);
}

/// Mapping from page coordinates (pt) to the destination.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub scale: f32,
    pub x: f32,
    pub y: f32,
}

impl Place {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.scale, self.y + y * self.scale)
    }
}

/// Outline of a glyph (font units, y up).
#[derive(Default)]
struct Outline {
    segs: Vec<Seg>,
    last: (f32, f32),
}

impl skrifa::outline::OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.segs.push(Seg::Move(x, y));
        self.last = (x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.segs.push(Seg::Line(x, y));
        self.last = (x, y);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (a, b) = self.last;
        let near = |p: f32, c: f32| p + (c - p) * 2.0 / 3.0;
        self.curve_to(near(a, cx), near(b, cy), near(x, cx), near(y, cy), x, y);
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.segs.push(Seg::Cubic(ax, ay, bx, by, x, y));
        self.last = (x, y);
    }
    fn close(&mut self) {
        self.segs.push(Seg::Close);
    }
}

/// Draws pages in order. Remembers the outlines it has read, so keep using the same one.
#[derive(Default)]
pub struct Drawer {
    outlines: HashMap<(usize, u16), Vec<Seg>>,
}

impl Drawer {
    /// The inked area of the page (left, top, right, bottom; pt). `None` if there is nothing.
    pub fn ink(&mut self, doc: &Document, page: &Page) -> Option<[f32; 4]> {
        #[derive(Default)]
        struct Bounds(Option<[f32; 4]>);
        impl Bounds {
            fn add(&mut self, x: f32, y: f32, r: f32) {
                let b = self.0.get_or_insert([x, y, x, y]);
                *b = [b[0].min(x - r), b[1].min(y - r), b[2].max(x + r), b[3].max(y + r)];
            }
            fn path(&mut self, path: &[Seg], r: f32) {
                for s in path {
                    match *s {
                        Seg::Move(x, y) | Seg::Line(x, y) => self.add(x, y, r),
                        // Control points lie outside the curve, so it is slightly larger
                        Seg::Cubic(a, b, c, d, x, y) => [(a, b), (c, d), (x, y)].iter().for_each(|p| self.add(p.0, p.1, r)),
                        Seg::Close => {}
                    }
                }
            }
        }
        impl Sink for Bounds {
            fn fill(&mut self, path: &[Seg], _: Color) {
                self.path(path, 0.0);
            }
            fn stroke(&mut self, path: &[Seg], width: f32, _: Color) {
                self.path(path, width / 2.0);
            }
            fn image(&mut self, x: f32, y: f32, w: f32, h: f32, _: &pw_model::ImageData) {
                self.add(x, y, 0.0);
                self.add(x + w, y + h, 0.0);
            }
        }
        let mut b = Bounds::default();
        self.draw(doc, page, Place { scale: 1.0, x: 0.0, y: 0.0 }, &mut b);
        b.0
    }

    /// Draws page `page`. Fonts and images are those of `doc`.
    pub fn draw(&mut self, doc: &Document, page: &Page, to: Place, sink: &mut dyn Sink) {
        let rect = |x: f32, y: f32, w: f32, h: f32| {
            let ((a, b), (c, d)) = (to.at(x, y), to.at(x + w, y + h));
            [Seg::Move(a, b), Seg::Line(c, b), Seg::Line(c, d), Seg::Line(a, d), Seg::Close]
        };
        for item in &page.items {
            match item {
                Item::Glyphs(r) => self.run(doc, r, to, sink),
                Item::Cell(c) => self.run(doc, &c.run, to, sink),
                Item::Line { x1, y1, x2, y2, width, color } => {
                    let (a, b) = (to.at(*x1, *y1), to.at(*x2, *y2));
                    sink.stroke(&[Seg::Move(a.0, a.1), Seg::Line(b.0, b.1)], width * to.scale, *color);
                }
                Item::Dots { x1, x2, y, size, step, color } => {
                    for x in crate::dots(*x1, *x2, *size, *step) {
                        sink.fill(&rect(x, y - size / 2.0, *size, *size), *color);
                    }
                }
                Item::Rect { x, y, w, h, stroke, fill } => {
                    let path = rect(*x, *y, *w, *h);
                    if let Some(c) = fill {
                        sink.fill(&path, *c);
                    }
                    if let Some((c, lw)) = stroke {
                        sink.stroke(&path, lw * to.scale, *c);
                    }
                }
                Item::Image { x, y, w, h, image, instead } => {
                    let data = &doc.images[*image].data;
                    if data.size().is_some() {
                        let (a, b) = to.at(*x, *y);
                        sink.image(a, b, w * to.scale, h * to.scale, data);
                    } else {
                        let edges = [(*x, *y, *w, 0.0), (*x, y + h, *w, 0.0), (*x, *y, 0.0, *h), (x + w, *y, 0.0, *h)];
                        for (x, y, dx, dy) in edges {
                            dashes(x, y, dx, dy, to, sink);
                        }
                    }
                    instead.iter().for_each(|r| self.run(doc, r, to, sink));
                }
                Item::Link { .. } | Item::Goto { .. } => {}
            }
        }
    }

    fn run(&mut self, doc: &Document, run: &GlyphRun, to: Place, sink: &mut dyn Sink) {
        let Some(face) = doc.fonts[run.font].face() else { return };
        let upem = face.units_per_em();
        let s = run.size / upem;
        let slant = if run.italic { s * SLANT } else { 0.0 };
        for g in &run.glyphs {
            let outline = self.outlines.entry((run.font, g.id)).or_insert_with(|| {
                let mut o = Outline::default();
                if face.outline(g.id, &mut o) { o.segs } else { Vec::new() }
            });
            if outline.is_empty() {
                continue;
            }
            let at = |x: f32, y: f32| to.at(g.x + x * s * run.hscale + y * slant, run.baseline - y * s);
            let path: Vec<Seg> = outline
                .iter()
                .map(|seg| match *seg {
                    Seg::Move(x, y) => {
                        let p = at(x, y);
                        Seg::Move(p.0, p.1)
                    }
                    Seg::Line(x, y) => {
                        let p = at(x, y);
                        Seg::Line(p.0, p.1)
                    }
                    Seg::Cubic(ax, ay, bx, by, x, y) => {
                        let (a, b, p) = (at(ax, ay), at(bx, by), at(x, y));
                        Seg::Cubic(a.0, a.1, b.0, b.1, p.0, p.1)
                    }
                    Seg::Close => Seg::Close,
                })
                .collect();
            sink.fill(&path, run.color);
            if run.bold {
                sink.stroke(&path, run.size * EMBOLDEN * to.scale, run.color);
            }
        }
    }
}

/// Dashed line of the frame for an image that cannot be shown.
fn dashes(x: f32, y: f32, dx: f32, dy: f32, to: Place, sink: &mut dyn Sink) {
    let len = dx + dy;
    let mut at = 0.0;
    while at < len {
        let end = (at + 3.0).min(len);
        let (a, b) = (to.at(x + dx / len * at, y + dy / len * at), to.at(x + dx / len * end, y + dy / len * end));
        sink.stroke(&[Seg::Move(a.0, a.1), Seg::Line(b.0, b.1)], 0.75 * to.scale, HOLE);
        at += 5.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log(Vec<String>);
    impl Sink for Log {
        fn fill(&mut self, p: &[Seg], _: Color) {
            self.0.push(format!("fill {:?}", p[0]));
        }
        fn stroke(&mut self, p: &[Seg], w: f32, _: Color) {
            self.0.push(format!("stroke {:?} {w}", p[0]));
        }
        fn image(&mut self, x: f32, y: f32, w: f32, h: f32, _: &pw_model::ImageData) {
            self.0.push(format!("image {x} {y} {w} {h}"));
        }
    }

    #[test]
    fn shapes_are_moved_and_scaled() {
        let items = vec![
            Item::Rect { x: 1.0, y: 2.0, w: 3.0, h: 4.0, stroke: Some((Color::BLACK, 0.5)), fill: Some(Color::BLACK) },
            Item::Line { x1: 10.0, y1: 20.0, x2: 30.0, y2: 20.0, width: 1.0, color: Color::BLACK },
        ];
        let page = Page { width: 100.0, height: 100.0, items, ..Default::default() };
        let mut log = Log::default();
        Drawer::default().draw(&Document::default(), &page, Place { scale: 2.0, x: 5.0, y: 7.0 }, &mut log);
        assert_eq!(log.0, ["fill Move(7.0, 11.0)", "stroke Move(7.0, 11.0) 1", "stroke Move(25.0, 47.0) 2"]);
        assert_eq!(Drawer::default().ink(&Document::default(), &page), Some([0.75, 1.75, 30.5, 20.5]));
        assert_eq!(Drawer::default().ink(&Document::default(), &Page::default()), None);
    }
}
