//! Lenpitsu: a common page format for layout results, and output to PDF, page images and fixed-layout XHTML.
//!
//! The results of horizontal layout (`yokogumi`), manuscript paper (`genko-grid`) and math (`suushiki`) are
//! gathered in this format, and the screen, printing and the author's layout version are made from the same
//! pages (so that pagination never differs).
//!
//! Coordinates and sizes are in pt, with the origin at the top left of the page and y pointing down.

pub mod pdf;
mod raster;
mod license;
pub mod variable;
pub mod vector;
pub mod system_fonts;
mod xhtml;

use std::collections::HashMap;
use std::sync::Arc;

use skrifa::instance::{LocationRef, Size};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider};

pub use pdf::write_pdf;
pub use raster::{decode_png, render_line, render_one, render_page, render_png};
pub use license::{Embedding, License};
#[doc(hidden)]
pub use xhtml::{face_zero_tables as tables, join_tables as from_tables};
pub use xhtml::{epub_fonts, font_file, font_subset, has_broken_tables, local_names, to_frame_pages, without_broken_tables};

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
    /// Reads a font. `None` if it cannot be read.
    pub fn face(&self) -> Option<Face<'_>> {
        Face::new(&self.data, self.index)
    }
}

/// The font that was read (at the default axis location; dimensions in font units).
#[derive(Clone)]
pub struct Face<'a> {
    font: FontRef<'a>,
    metrics: skrifa::metrics::Metrics,
    glyphs: skrifa::metrics::GlyphMetrics<'a>,
}

impl<'a> Face<'a> {
    pub fn new(data: &'a [u8], index: u32) -> Option<Self> {
        let font = FontRef::from_index(data, index).ok()?;
        let metrics = font.metrics(Size::unscaled(), LocationRef::default());
        if metrics.units_per_em == 0 {
            return None;
        }
        let glyphs = font.glyph_metrics(Size::unscaled(), LocationRef::default());
        Some(Self { font, metrics, glyphs })
    }

    pub fn units_per_em(&self) -> f32 {
        f32::from(self.metrics.units_per_em)
    }

    /// Advance width of a glyph (value of hmtx).
    pub fn advance(&self, id: u16) -> f32 {
        self.glyphs.advance_width(GlyphId::from(id)).unwrap_or(0.0)
    }

    /// Top and bottom of the em box (typo values of OS/2, or the line height values without them). The bottom
    /// is negative.
    pub(crate) fn body(&self) -> (f32, f32) {
        match self.font.os2() {
            Ok(os2) => (f32::from(os2.s_typo_ascender()), f32::from(os2.s_typo_descender())),
            Err(_) => (self.metrics.ascent, self.metrics.descent),
        }
    }

    /// Draws the outline of a glyph. `false` if it has none.
    pub(crate) fn outline(&self, id: u16, pen: &mut impl skrifa::outline::OutlinePen) -> bool {
        let settings = skrifa::outline::DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
        self.font.outline_glyphs().get(GlyphId::from(id)).is_some_and(|g| g.draw(settings, pen).is_ok())
    }

    /// The extent of the ink of a glyph (left, bottom, right, top; in font units, up from the baseline is
    /// positive).
    fn ink(&self, id: u16) -> Option<[f32; 4]> {
        self.glyphs.bounds(GlyphId::from(id)).map(|b| [b.x_min, b.y_min, b.x_max, b.y_max])
    }

    /// Whether the outlines are CFF (TrueType otherwise).
    pub(crate) fn is_cff(&self) -> bool {
        self.font.cff().is_ok()
    }

    /// The number of glyphs.
    pub fn glyph_count(&self) -> u16 {
        self.metrics.glyph_count as u16
    }

    /// Number of the glyph for this character (0 if none).
    pub fn glyph(&self, c: char) -> u16 {
        self.font.charmap().map(c).map_or(0, |g| g.to_u32() as u16)
    }

    /// Whether there is a glyph for this character.
    pub fn has_char(&self, c: char) -> bool {
        self.font.charmap().map(c).is_some_and(|g| g.to_u32() != 0)
    }

    /// Whether it has an OpenType MATH table.
    pub fn has_math(&self) -> bool {
        self.font.math().is_ok()
    }

    /// Family name of the font (name ID 16 of the name table, or else 1).
    pub fn family_name(&self) -> Option<String> {
        use skrifa::string::StringId;
        [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME].into_iter().find_map(|id| self.names(id).into_iter().next())
    }

    /// All the family names (including the names for each language).
    pub fn family_names(&self) -> Vec<String> {
        use skrifa::string::StringId;
        [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME].into_iter().flat_map(|id| self.names(id)).collect()
    }

    /// Names in the name table (all languages, in table order).
    pub(crate) fn names(&self, id: skrifa::string::StringId) -> Vec<String> {
        self.font.localized_strings(id).map(|s| s.to_string()).collect()
    }
}

/// Color (sRGB).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8);

impl Color {
    pub const BLACK: Color = Color(0, 0, 0);

    pub fn css(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

/// Horizontal shift per height of 1 when slanting (12 degrees).
pub(crate) const SLANT: f32 = 0.2126;
/// Width of the line when emboldening (relative to the character size).
pub(crate) const EMBOLDEN: f32 = 0.03;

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
    /// Draw emboldened, for fonts without a bold face.
    pub bold: bool,
    /// Draw slanted (for Japanese text without an italic face).
    pub italic: bool,
    /// The line it is on (the fixed-layout XHTML merges each paragraph into one element). `None` for ruby and
    /// formulas.
    pub line: Option<LineAt>,
    pub glyphs: Vec<Glyph>,
}

/// A line within a paragraph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineAt {
    /// The number of the paragraph within the page.
    pub para: usize,
    /// The number of the line within the page.
    pub index: usize,
    /// The y of the baseline of the line (before superscripts and subscripts are moved).
    pub baseline: f32,
    /// Whether it comes after a formula or something similar within the line (the number of objects to its
    /// left).
    pub part: usize,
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
    /// There was no vertical glyph, so it was drawn with the glyph of another character.
    pub stand_in: bool,
    /// Glyphs for drawing (already replaced with vertical glyphs). XHTML uses `text` (with `stand_in`, it
    /// draws the glyphs too).
    pub run: GlyphRun,
}

/// Something placed on a page.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Glyphs(GlyphRun),
    Cell(Cell),
    Line { x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: Color },
    Rect { x: f32, y: f32, w: f32, h: f32, stroke: Option<(Color, f32)>, fill: Option<Color> },
    /// Image. `image` is the number in [`Document::images`].
    Image {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        image: usize,
        /// Text shown in the frame in PDF and page images in place of an image that cannot be shown (in
        /// fixed-layout XHTML this is left to the reader).
        instead: Vec<GlyphRun>,
    },
    /// Range of a link (nothing visible is drawn).
    Link { x: f32, y: f32, w: f32, h: f32, url: String },
    /// The area of a link to a page in the document (`page` starts from 0). `label` is the text to read
    /// aloud.
    Goto { x: f32, y: f32, w: f32, h: f32, page: usize, label: String },
    /// Dots in a horizontal row (the dotted line of the table of contents). `y` is the center of the dots,
    /// `size` is the side of a dot, and `step` is the interval.
    Dots { x1: f32, x2: f32, y: f32, size: f32, step: f32, color: Color },
}

/// The x of the left ends of the dots. Placed at multiples of the interval, so that they line up vertically
/// across lines.
pub(crate) fn dots(x1: f32, x2: f32, size: f32, step: f32) -> impl Iterator<Item = f32> {
    let first = (x1 / step).ceil() as i32;
    (first..).map(move |i| i as f32 * step).take_while(move |x| x + size <= x2)
}

/// The name of the file of a page in a fixed-layout EPUB (`page` starts from 0).
pub fn page_file(page: usize) -> String {
    format!("page-{:04}.xhtml", page + 1)
}

/// Data of an image placed on a page.
#[derive(Debug, Clone, PartialEq)]
pub struct PageImage {
    pub data: pw_model::ImageData,
    /// Description (alternative text).
    pub alt: String,
    /// Decorative image.
    pub decorative: bool,
}

/// Color of the frame that replaces an image that cannot be shown.
pub(crate) const HOLE: Color = Color(0xb0, 0xab, 0x9f);

/// One page.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    pub items: Vec<Item>,
    /// IDs of the text blocks on this page.
    pub block_ids: Vec<String>,
    /// Places of the characters of the text (in layout order). Used to find the character at a point pressed
    /// on screen.
    pub spots: Vec<Spot>,
}

/// The place on the page of one character of the text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// Paragraph (number in [`Page::block_ids`]).
    pub block: u32,
    /// Position in the paragraph (grapheme number).
    pub offset: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Page {
    /// Paragraph ID and position of the character closest to `(x, y)`. `None` for a page without characters.
    /// `vertical` means vertical writing (pressing the second half of a character returns the position before
    /// the next one).
    pub fn hit(&self, x: f32, y: f32, vertical: bool) -> Option<(&str, usize)> {
        // Prefer one whose line contains the point, and otherwise choose the closest
        let far = |a: f32, from: f32, len: f32| (from - a).max(a - from - len).max(0.0);
        let key = |s: &Spot| {
            let (dx, dy) = (far(x, s.x, s.w), far(y, s.y, s.h));
            if vertical { (dx, dy) } else { (dy, dx) }
        };
        let s = self.spots.iter().min_by(|a, b| key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal))?;
        let after = if vertical { y > s.y + s.h / 2.0 } else { x > s.x + s.w / 2.0 };
        Some((self.block_ids.get(s.block as usize)?, s.offset as usize + usize::from(after)))
    }
}

/// Document.
#[derive(Debug, Clone, Default)]
pub struct Document {
    pub title: String,
    /// Author (not written if empty).
    pub author: String,
    pub fonts: Vec<Font>,
    pub pages: Vec<Page>,
    /// Images placed on the pages.
    pub images: Vec<PageImage>,
    /// Characters found in no font, which appear as boxes and the like.
    pub missing: String,
}

impl Document {
    pub fn add_font(&mut self, font: Font) -> usize {
        self.fonts.push(font);
        self.fonts.len() - 1
    }
}

/// Advance width of a glyph (value of hmtx, pt).
pub(crate) fn glyph_advance(face: &Face<'_>, id: u16, size: f32) -> f32 {
    face.advance(id) / face.units_per_em() * size
}

/// A tool that makes the glyphs placed in cells of vertical writing. Remembers the shaping setup and the
/// results for characters already looked up (repeating this for every cell is slow). Use it only while laying
/// out one [`Document`] (fonts are told apart by number).
#[derive(Default)]
pub struct CellShaper {
    fonts: HashMap<usize, CellFont>,
    language: Option<harfrust::Language>,
    /// Characters drawn instead when there are no glyphs for vertical writing.
    forms: HashMap<String, char>,
}

/// Glyph number, horizontal offset and advance width (font units).
type Shaped = (u16, i32, i32);

struct CellFont {
    shaper: harfrust::Font,
    upem: f32,
    /// Ratio of the top of the em box.
    ascent: f32,
    /// Characters already looked up: those turned into vertical glyphs, and tate-chu-yoko.
    shaped: [HashMap<String, Vec<Shaped>>; 2],
}

/// Characters that should look like one line across squares (dashes).
const DASHES: [&str; 3] = ["—", "―", "⸺"];

/// The rectangle that fills the gap between the lines of two identical dashes set one below the other (x, y
/// of the top left, width and height). `None` if they are not to be connected or already are. The square of
/// `lower` must be right below that of `upper`. `font` is the font both share.
pub fn dash_link(font: &Font, upper: &Cell, lower: &Cell) -> Option<[f32; 4]> {
    if upper.text != lower.text || upper.run.font != lower.run.font || upper.tcy || lower.tcy || !DASHES.contains(&upper.text.as_str()) {
        return None;
    }
    let face = font.face()?;
    let ink = |c: &Cell| {
        let [g] = c.run.glyphs.as_slice() else { return None };
        let s = c.run.size / face.units_per_em();
        let [l, b, r, t] = face.ink(g.id)?.map(|v| v * s);
        // Cannot be connected if there is only a horizontal glyph
        (t - b > r - l).then_some((g.x + l, r - l, c.run.baseline - t, c.run.baseline - b))
    };
    let ((x, w, _, end), (_, _, start, _)) = (ink(upper)?, ink(lower)?);
    // Overlap a little above and below so that the seam does not show
    let over = upper.run.size * 0.03;
    (start > end - over).then_some([x, end - over, w, start - end + over * 2.0])
}

impl CellFont {
    fn new(font: &Font) -> Self {
        let face = font.face().expect("フォントを読めない");
        // For Japanese fonts, typo ascender + |descender| = 1em
        let (asc, desc) = face.body();
        let shared: Arc<dyn AsRef<[u8]> + Send + Sync> = font.data.clone();
        Self {
            shaper: harfrust::Font::new(shared, font.index).expect("フォントを読めない"),
            upem: face.units_per_em(),
            ascent: if asc - desc > 0.0 { asc / (asc - desc) } else { 0.88 },
            shaped: Default::default(),
        }
    }

    fn shape(&mut self, text: &str, tcy: bool, language: Option<&harfrust::Language>) -> &[Shaped] {
        let map = &mut self.shaped[usize::from(tcy)];
        if !map.contains_key(text) {
            let mut buf = harfrust::Buffer::new();
            buf.push_str(text);
            buf.guess_segment_properties();
            if let Some(l) = language {
                buf.set_language(Some(l.clone()));
            }
            let features: Vec<harfrust::Feature> =
                if tcy { Vec::new() } else { ["vert"].iter().filter_map(|f| f.parse().ok()).collect() };
            harfrust::shape(&harfrust::ShaperFont::new(&self.shaper), &mut buf, harfrust::ShapeOptions::new().features(&features))
                .expect("向きは guess_segment_properties で決めた");
            let glyphs = buf.glyph_infos().iter().zip(buf.glyph_positions()).map(|(i, p)| (i.glyph_id as u16, p.x_offset, p.x_advance));
            map.insert(text.to_string(), glyphs.collect());
        }
        &map[text]
    }

    fn glyph(&self, c: char) -> Option<u16> {
        self.shaper.charmap().map_unicode(c).map(|g| g.to_u32() as u16).filter(|g| *g != 0)
    }

    /// Whether it has glyphs for vertical writing.
    fn has_vertical(&mut self, text: &str, language: Option<&harfrust::Language>) -> bool {
        let plain = text.chars().next().and_then(|c| self.glyph(c));
        self.shape(text, false, language).first().is_some_and(|g| Some(g.0) != plain)
    }
}

impl CellShaper {
    /// Uses the glyph shapes for `language` (BCP 47). `forms` are the characters drawn instead when there are
    /// no glyphs for vertical writing (the characters of the document do not change).
    pub fn new(language: &str, forms: impl IntoIterator<Item = (char, char)>) -> Self {
        let forms = forms.into_iter().map(|(a, b)| (a.to_string(), b)).collect();
        Self { language: language.parse().ok(), forms, ..Self::default() }
    }

    /// When this font has neither glyphs for vertical writing nor substitute characters that look vertical,
    /// the substitute for drawing with another font.
    pub fn missing_form(&mut self, font_id: usize, font: &Font, text: &str) -> Option<char> {
        let form = *self.forms.get(text)?;
        let f = self.fonts.entry(font_id).or_insert_with(|| CellFont::new(font));
        let l = self.language.as_ref();
        // The substitute is a character that is vertical to begin with (such as ︱) or one that has a glyph
        // for vertical writing
        let stands = f.glyph(form).is_some() && (matches!(form, '\u{FE10}'..='\u{FE4F}') || f.has_vertical(&form.to_string(), l));
        (!f.has_vertical(text, l) && !stands).then_some(form)
    }

    /// A single character is replaced with its vertical glyph through OpenType `vert` and centered in the
    /// cell (half-width alphanumerics stay upright too; `vrt2` lays half-width characters on their side, so
    /// it is not used). Tate-chu-yoko is laid out horizontally and narrowed if it does not fit the width of
    /// the cell.
    ///
    /// `square` is x and y of the top left of the cell, and its side length. If `font_id` is the same, `font`
    /// must be the same too.
    pub fn cell(&mut self, font_id: usize, font: &Font, square: (f32, f32, f32), font_size: f32, text: &str, tcy: bool) -> Cell {
        let f = self.fonts.entry(font_id).or_insert_with(|| CellFont::new(font));
        let (scale, ascent) = (font_size / f.upem, f.ascent);
        let language = self.language.as_ref();
        let form = self.forms.get(text).copied().filter(|c| !tcy && f.glyph(*c).is_some());
        let form = form.filter(|_| !f.has_vertical(text, language)).map(String::from);
        let made = place_cell(font_id, square, font_size, (text, tcy), (scale, ascent), f.shape(form.as_deref().unwrap_or(text), tcy, language));
        Cell { stand_in: form.is_some(), ..made }
    }
}

fn place_cell(font_id: usize, square: (f32, f32, f32), font_size: f32, (text, tcy): (&str, bool), (scale, ascent): (f32, f32), shaped: &[Shaped]) -> Cell {
    let (x, y, size) = square;
    let width: f32 = shaped.iter().map(|g| g.2 as f32 * scale).sum();
    let hscale = if tcy && width > font_size { font_size / width } else { 1.0 };
    let baseline = y + (size - font_size) / 2.0 + ascent * font_size;
    let mut gx = x + (size - width * hscale) / 2.0;
    let mut glyphs = Vec::with_capacity(shaped.len());
    for (i, (id, x_offset, advance)) in shaped.iter().enumerate() {
        glyphs.push(Glyph {
            id: *id,
            x: gx + *x_offset as f32 * scale * hscale,
            text: if i == 0 { text.to_string() } else { String::new() },
        });
        gx += *advance as f32 * scale * hscale;
    }
    Cell {
        x,
        y,
        size,
        text: text.to_string(),
        tcy,
        stand_in: false,
        run: GlyphRun { font: font_id, size: font_size, color: Color::BLACK, baseline, hscale, bold: false, italic: false, line: None, glyphs },
    }
}

/// Fails if there is no font (does not report success without checking anything). To skip where there is
/// none, set `LENPITSU_SKIP_FONT_TESTS=1`.
#[cfg(test)]
pub(crate) fn may_skip(what: &str) {
    let ok = std::env::var_os("LENPITSU_SKIP_FONT_TESTS").is_some_and(|v| v == "1");
    assert!(ok, "検査に使うフォントがない: {what}。飛ばすなら LENPITSU_SKIP_FONT_TESTS=1");
    eprintln!("飛ばした: {what}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without a glyph for vertical writing, draws the glyph of the substitute character. The character that
    /// gets copied stays the original.
    #[test]
    fn vertical_forms_stand_in() {
        let Ok(data) = std::fs::read("C:/Windows/Fonts/msyhbd.ttc") else { return may_skip("msyhbd.ttc") };
        // The bold of Microsoft YaHei has no glyphs for vertical writing, but has the substitute characters
        let font = Font { data: Arc::new(data), index: 0, family: "x".into(), weight: 700, generic: None, outline_in_xhtml: false };
        let mut s = CellShaper::new("zh-Hans", [('“', '﹃'), ('字', '\u{10FFFD}')]);
        let square = (0.0, 0.0, 10.0);
        let quote = s.cell(0, &font, square, 10.0, "“", false).run.glyphs[0].clone();
        assert_eq!(quote.id, font.face().unwrap().glyph('﹃'));
        assert_eq!(quote.text, "“");
        assert_eq!((s.missing_form(0, &font, "“"), s.missing_form(0, &font, "字")), (None, Some('\u{10FFFD}')));
    }

    /// Dashes that follow one another vertically are connected between the squares with a line of the same
    /// thickness.
    #[test]
    fn dashes_are_linked_over_cells() {
        for path in ["yumin.ttf", "BIZ-UDMinchoM.ttc", "simsun.ttc"] {
            let Ok(data) = std::fs::read(format!("C:/Windows/Fonts/{path}")) else { return may_skip(path) };
            let font = Font { data: Arc::new(data), index: 0, family: "x".into(), weight: 400, generic: None, outline_in_xhtml: false };
            let mut s = CellShaper::default();
            let mut at = |y: f32, text: &str| s.cell(0, &font, (10.0, y, 20.0), 16.0, text, false);
            let (a, b) = (at(0.0, "―"), at(20.0, "―"));
            let [x, y, w, h] = dash_link(&font, &a, &b).unwrap();
            assert!((x + w / 2.0 - 20.0).abs() < 0.3 && w > 0.4 && w < 1.5, "{path}: 列の中央で、線と同じ太さ {x} {w}");
            assert!((y + h / 2.0 - 20.0).abs() < 1.0 && h > 4.0, "{path}: マスの境目をふさぐ {y} {h}");
            assert_eq!(dash_link(&font, &a, &at(20.0, "一")), None);
            assert_eq!(dash_link(&font, &at(0.0, "…"), &at(20.0, "…")), None);
        }
    }

    /// Reusing the results for characters already looked up gives the same as looking them up every time
    /// (vertical characters and tate-chu-yoko are not mixed up).
    #[test]
    fn cells_are_reused_without_changes() {
        let Ok(data) = std::fs::read("C:/Windows/Fonts/BIZ-UDMinchoM.ttc") else { return may_skip("BIZ-UDMinchoM.ttc") };
        let font = Font { data: Arc::new(data), index: 0, family: "x".into(), weight: 400, generic: None, outline_in_xhtml: false };
        let mut shared = CellShaper::default();
        for size in [12.0, 18.5] {
            for (text, tcy) in [("永", false), ("、", false), ("12", true), ("12", false), ("ー", false), ("ー", true), ("永", false), ("、", false)] {
                let square = (30.0, 40.0, 20.0);
                let made = shared.cell(0, &font, square, size, text, tcy);
                assert_eq!(made, CellShaper::default().cell(0, &font, square, size, text, tcy), "{text} {tcy}");
            }
        }
    }
}
