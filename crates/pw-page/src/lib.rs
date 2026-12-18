//! Lenpitsu: a common page format for layout results, and output to PDF, page images and fixed-layout XHTML.
//!
//! The results of horizontal layout (`yokogumi`), manuscript paper (`genko-grid`) and math (`suushiki`) are
//! gathered in this format, and the screen, printing and the author's layout version are made from the same
//! pages (so that pagination never differs).
//!
//! Coordinates and sizes are in pt, with the origin at the top left of the page and y pointing down.

mod pdf;
mod raster;
pub mod system_fonts;
mod xhtml;

use std::sync::Arc;

pub use pdf::write_pdf;
pub use raster::{render_png, render_page};
pub use xhtml::{EpubFont, FontEmbedding, epub_fonts, font_file, local_names, to_frame_pages};

/// A font used in the document.
#[derive(Clone)]
pub struct Font {
    pub data: Arc<Vec<u8>>,
    /// Index in a font collection (.ttc).
    pub index: u32,
    /// Family name used in fixed-layout XHTML (CSS `font-family`).
    pub family: String,
    pub weight: u16,
    /// The generic family (`serif`, `sans-serif` and so on) used in fixed-layout XHTML when `family` is not
    /// available.
    pub generic: Option<String>,
    /// In fixed-layout XHTML, draw as outlines (SVG paths) instead of characters. For fonts that use glyphs
    /// not corresponding to characters (parts of stretched brackets and so on), such as math fonts. Not
    /// embedded in EPUB.
    pub outline_in_xhtml: bool,
}

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Font").field("family", &self.family).field("index", &self.index).finish()
    }
}

impl Font {
    pub fn face(&self) -> Option<ttf_parser::Face<'_>> {
        ttf_parser::Face::parse(&self.data, self.index).ok()
    }
}

/// Color (sRGB).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8);

impl Color {
    pub const BLACK: Color = Color(0, 0, 0);

    pub fn css(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

/// Glyph.
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    pub id: u16,
    /// x of the origin (pt).
    pub x: f32,
    /// The characters this glyph stands for (when several glyphs make one character, only the first has it
    /// and the rest are empty).
    pub text: String,
}

/// A run of horizontally laid-out glyphs with the same font, size and baseline.
#[derive(Debug, Clone, PartialEq)]
pub struct GlyphRun {
    pub font: usize,
    pub size: f32,
    pub color: Color,
    /// y of the baseline.
    pub baseline: f32,
    /// Horizontal scale (used, for example, to fit tate-chu-yoko in one cell). Normally 1.
    pub hscale: f32,
    pub glyphs: Vec<Glyph>,
}

/// One vertical character (or one group of tate-chu-yoko) placed in a manuscript paper cell.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// Top left and side length of the cell.
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub text: String,
    pub tcy: bool,
    /// Glyphs for drawing (already replaced with vertical glyphs). XHTML uses `text`.
    pub run: GlyphRun,
}

/// Something placed on a page.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Glyphs(GlyphRun),
    Cell(Cell),
    Line { x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: Color },
    Rect { x: f32, y: f32, w: f32, h: f32, stroke: Option<(Color, f32)>, fill: Option<Color> },
}

/// One page.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    pub items: Vec<Item>,
    /// IDs of the text blocks on this page.
    pub block_ids: Vec<String>,
}

/// Document.
#[derive(Debug, Clone, Default)]
pub struct Document {
    pub title: String,
    pub fonts: Vec<Font>,
    pub pages: Vec<Page>,
}

impl Document {
    pub fn add_font(&mut self, font: Font) -> usize {
        self.fonts.push(font);
        self.fonts.len() - 1
    }
}

/// Advance width of a glyph (value of hmtx, pt).
pub(crate) fn glyph_advance(face: &ttf_parser::Face<'_>, id: u16, size: f32) -> f32 {
    let upem = f32::from(face.units_per_em());
    face.glyph_hor_advance(ttf_parser::GlyphId(id)).map(|a| f32::from(a) / upem * size).unwrap_or(0.0)
}

/// Makes the glyphs placed in a cell of vertical writing.
///
/// A single character is replaced with its vertical glyph through OpenType `vert` and centered in the cell
/// (half-width alphanumerics stay upright too; `vrt2` lays half-width characters on their side, so it is not
/// used). Tate-chu-yoko is laid out horizontally and narrowed if it does not fit the width of the cell.
///
/// `square` is x and y of the top left of the cell, and its side length.
pub fn cell(font_id: usize, font: &Font, square: (f32, f32, f32), font_size: f32, text: &str, tcy: bool) -> Cell {
    let (x, y, size) = square;
    let face = rustybuzz::Face::from_slice(&font.data, font.index).expect("フォントを読めない");
    let upem = face.units_per_em() as f32;
    let mut buf = rustybuzz::UnicodeBuffer::new();
    buf.push_str(text);
    buf.guess_segment_properties();
    let features: Vec<rustybuzz::Feature> =
        if tcy { Vec::new() } else { ["vert"].iter().filter_map(|f| f.parse().ok()).collect() };
    let out = rustybuzz::shape(&face, &features, buf);
    let scale = font_size / upem;
    let width: f32 = out.glyph_positions().iter().map(|p| p.x_advance as f32 * scale).sum();
    let hscale = if tcy && width > font_size { font_size / width } else { 1.0 };
    // Top of the em box (for Japanese fonts, typo ascender + |descender| = 1em)
    let asc = f32::from(face.typographic_ascender().unwrap_or(face.ascender()));
    let desc = f32::from(face.typographic_descender().unwrap_or(face.descender()));
    let ascent = if asc - desc > 0.0 { asc / (asc - desc) } else { 0.88 };
    let baseline = y + (size - font_size) / 2.0 + ascent * font_size;
    let mut gx = x + (size - width * hscale) / 2.0;
    let mut glyphs = Vec::new();
    for (i, (info, pos)) in out.glyph_infos().iter().zip(out.glyph_positions()).enumerate() {
        glyphs.push(Glyph {
            id: info.glyph_id as u16,
            x: gx + pos.x_offset as f32 * scale * hscale,
            text: if i == 0 { text.to_string() } else { String::new() },
        });
        gx += pos.x_advance as f32 * scale * hscale;
    }
    Cell {
        x,
        y,
        size,
        text: text.to_string(),
        tcy,
        run: GlyphRun { font: font_id, size: font_size, color: Color::BLACK, baseline, hscale, glyphs },
    }
}
