//! Layout of the author's layout version: lays out the text (a `pw-model` document) into pages of the common
//! page format (`pw-page`).
//!
//! - Horizontal: `yokogumi`. Character size and line spacing of the body text follow the document settings
//!   (default 10pt, 17.5pt). Headings in Gothic, body in Mincho. Paper and margins follow the document
//!   settings (default A5)
//! - Manuscript paper: `genko-grid`. 400 characters per sheet (20 characters × 20 lines). The paper follows
//!   the document settings (default B4 landscape)
//!
//! Uses the fonts of the running system (the product bundles no fonts). Bold uses the bold face if there is
//! one and is emboldened otherwise. Italic is slanted (since many Japanese Mincho fonts have no bold or
//! italic faces). Characters missing from the body font are taken from other fonts. Character marks are not
//! reflected on manuscript paper yet.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use genko_grid::geometry::{Geometry, Paper};
use genko_grid::{GridSpec, KinsokuRules, SlotPosition, UnitKind};
use pw_model::{Block, BlockKind, BodyText, Document, Grid, GridSetup, MarkKind, Mode, PageSetup, table_range};
use yokogumi as yk;

use crate::fonts::{FontBook, Loaded};

/// Name and version of the layout engine (`layout_engine` of `postword/manifest.json`).
pub fn engine_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Yokogaki => "yokogumi 0.3.1",
        Mode::Genko => "genko-grid 0.1.0+ruby+tab",
    }
}

/// Base fonts used in the layout.
struct Fonts {
    book: Arc<FontBook>,
    body: (Arc<Loaded>, Arc<Loaded>),
    heading: (Arc<Loaded>, Arc<Loaded>),
    math: Option<Arc<Loaded>>,
}

fn fonts(doc: &Document) -> Result<Fonts, String> {
    let book = crate::fonts::book();
    Ok(Fonts {
        body: book.body(&doc.fonts, 400).ok_or_else(|| pw_i18n::tr("export-no-font"))?,
        heading: book.heading(&doc.fonts).ok_or_else(|| pw_i18n::tr("export-no-font"))?,
        math: book.math(&doc.fonts),
        book,
    })
}

/// A pw-page font. `family` is the name used for CSS `font-family`.
pub(crate) fn page_font(l: &Loaded, generic: &str) -> pw_page::Font {
    pw_page::Font {
        data: l.data.clone(),
        index: l.font.index,
        family: l.font.family.clone(),
        weight: l.font.weight,
        generic: Some(generic.into()),
        outline_in_xhtml: false,
    }
}

/// Registers the fonts used in the layout. The numbers in `yokogumi` and pw-page are the same.
struct Registry {
    book: Arc<FontBook>,
    set: yk::FontSet,
    page: Vec<pw_page::Font>,
    ids: HashMap<(PathBuf, u32), usize>,
    /// Results of checking whether a character exists (per font number and character).
    has: HashMap<(usize, char), bool>,
    /// Characters found in no font.
    missing: String,
}

impl Registry {
    fn new(book: Arc<FontBook>) -> Self {
        Self { book, set: yk::FontSet::default(), page: Vec::new(), ids: HashMap::new(), has: HashMap::new(), missing: String::new() }
    }

    fn add(&mut self, l: &Loaded, generic: &str) -> usize {
        let key = (l.font.path.clone(), l.font.index);
        if let Some(id) = self.ids.get(&key) {
            return *id;
        }
        let id = self.set.add(yk::Font::new(l.data.clone(), l.font.index).expect("一度読めたフォント"));
        self.page.push(page_font(l, generic));
        self.ids.insert(key, id);
        id
    }

    fn has(&mut self, id: usize, c: char) -> bool {
        let page = &self.page;
        *self.has.entry((id, c)).or_insert_with(|| page[id].face().is_some_and(|f| f.has_char(c)))
    }

    /// Applies the font set on characters. If the font has no Japanese characters, Japanese text stays as it
    /// was.
    fn apply(&mut self, base: yk::TextStyle, family: Option<&str>, bold: bool) -> yk::TextStyle {
        let weight = if bold { 700 } else { 400 };
        let mut st = base;
        if let Some(l) = family.and_then(|f| self.book.get(f, weight)) {
            let id = self.add(&l, "serif");
            if l.japanese {
                st.cjk_font = id;
            }
            if l.latin {
                st.latin_font = id;
            }
        } else if bold {
            // Use the bold face if there is one (otherwise embolden when placing)
            for id in [&mut st.cjk_font, &mut st.latin_font] {
                let f = self.page[*id].family.clone();
                if let Some(l) = self.book.get(&f, 700).filter(|l| l.font.weight >= 600) {
                    let generic = self.page[*id].generic.clone().unwrap_or_default();
                    *id = self.add(&l, &generic);
                }
            }
        }
        st
    }

    /// The look for characters missing from the font of `st`. `None` if it has the character.
    fn rescue(&mut self, st: yk::TextStyle, c: char) -> Option<yk::TextStyle> {
        if c.is_ascii() || c.is_whitespace() || c.is_control() || is_invisible(c) || self.has(st.cjk_font, c) || self.has(st.latin_font, c) {
            return None;
        }
        match self.book.fallback(c).and_then(|n| self.book.get(&n, 400)) {
            Some(l) => {
                let id = self.add(&l, "sans-serif");
                Some(yk::TextStyle { cjk_font: id, latin_font: id, ..st })
            }
            None => {
                if !self.missing.contains(c) {
                    self.missing.push(c);
                }
                None
            }
        }
    }
}

/// Characters invisible on their own (variation selectors, combining marks and so on).
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{2060}'..='\u{206F}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{E0100}'..='\u{E01EF}' | '\u{FFFC}')
}

/// Lays out a document. `title` is the title of the pages (PDF information and so on; for a document without
/// a title, the substitute title used when saving).
pub fn layout(doc: &Document, title: &str) -> Result<pw_page::Document, String> {
    let mut pages = Vec::new();
    let mut out = pw_page::Document::default();
    layout_each(doc, title, &mut |s| {
        match s {
            Step::Start(d) => out = d,
            Step::Page(p) => pages.push(p),
        }
        true
    })?;
    out.pages = pages;
    Ok(out)
}

/// What [`layout_each`] passes.
pub enum Step {
    /// Only once, at the start. Contains fonts, pictures and so on, but no pages yet.
    Start(pw_page::Document),
    /// A finished page (in order from the first).
    Page(pw_page::Page),
}

/// Lays out like [`layout`], passing pages as they are finished. Stops when `emit` returns false.
pub fn layout_each(doc: &Document, title: &str, emit: &mut dyn FnMut(Step) -> bool) -> Result<(), String> {
    let fonts = fonts(doc)?;
    let base = pw_page::Document { title: title.into(), author: doc.meta.author.clone(), ..Default::default() };
    match doc.mode {
        Mode::Yokogaki => yokogaki(doc, &fonts, base, emit),
        Mode::Genko => genko(doc, &fonts, base, emit),
    }
    Ok(())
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
    pdf_with_notes(doc, title).map(|r| r.0)
}

/// [`pdf`], together with the names of fonts that must not be embedded and were replaced with "Automatic".
pub fn pdf_with_notes(doc: &Document, title: &str) -> Result<(Vec<u8>, Vec<String>), String> {
    let (doc, dropped) = crate::embed::for_pdf(doc, &crate::fonts::book());
    Ok((pw_page::write_pdf(&layout(&doc, title)?)?, dropped))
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

/// Width and height of the text area in horizontal writing (pt). Picture widths are held as a ratio to this
/// width.
pub fn text_area(p: PageSetup, t: BodyText) -> (f32, f32) {
    let s = page_spec(p, t);
    (s.measure(), s.height - s.margin_top - s.margin_bottom)
}

/// Line spacing of horizontal body text (mm). Used for the paper preview.
pub fn yokogaki_pitch_mm(t: BodyText) -> f32 {
    body_pt(t).1 * 25.4 / 72.0
}

/// Margin around the manuscript paper (in units of 0.1mm). The grid is placed at the center of the paper, so
/// it follows the widest side.
pub fn genko_margin(p: PageSetup) -> u16 {
    p.top.max(p.bottom).max(p.left).max(p.right).min(genko_max_margin(p))
}

/// Upper limit of [`genko_margin`].
pub fn genko_max_margin(p: PageSetup) -> u16 {
    p.width.min(p.height) / 3
}

/// Length of 1pt (mm).
const PT_MM: f64 = 25.4 / 72.0;
/// The side of a cell is 1.25 times the character, and the space between lines is 0.4 times the cell.
const CELL: f64 = 1.25;
const GAP: f64 = 0.4;

fn grid_spec(g: GridSetup) -> GridSpec {
    let kinsoku = if g.strict { KinsokuRules::strong() } else { KinsokuRules::default() };
    GridSpec { chars_per_line: g.chars, lines_per_page: g.lines, burasage: g.hang, kinsoku }
}

/// Placement when it fills the paper.
fn genko_fit(p: PageSetup, g: GridSetup) -> Geometry {
    let mm10 = |v: u16| f64::from(v) / 10.0;
    let paper = Paper { width_mm: mm10(p.width), height_mm: mm10(p.height) };
    Geometry::fit(&grid_spec(g), paper, mm10(genko_margin(p)), GAP)
}

/// The largest text that fits the paper (in units of 0.1pt, rounded down).
pub fn genko_max_size(p: PageSetup, g: GridSetup) -> u16 {
    (genko_fit(p, g).auto_font_size_pt() * 10.0 + 1e-6) as u16
}

/// Placement decided by the grid of the manuscript paper, the paper and the margins. If the chosen size does
/// not fit the paper, it fills the paper.
fn genko_geometry(p: PageSetup, g: GridSetup) -> Geometry {
    let fit = genko_fit(p, g);
    let cell = g.size.map(|s| f64::from(s) / 10.0 * CELL * PT_MM).filter(|c| *c < fit.cell_mm);
    cell.map_or(fit, |c| Geometry::with_cell(&grid_spec(g), fit.paper, c, GAP))
}

/// The frame of each line of the manuscript paper (x, y, width, height; mm). Used for the paper preview.
pub fn genko_columns_mm(p: PageSetup, g: GridSetup) -> Vec<[f32; 4]> {
    let geo = genko_geometry(p, g);
    let cell = geo.cell_mm as f32;
    (0..u32::from(g.lines))
        .map(|l| {
            let (x, y) = geo.cell_origin(l, 0);
            [x as f32, y as f32, cell, cell * f32::from(g.chars)]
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

/// Contents of a paragraph.
struct Content {
    text: String,
    /// Byte position in `text`, and position in the original paragraph (grapheme number).
    from: Vec<(usize, usize)>,
    spans: Vec<yk::Span>,
    ruby: Vec<yk::Ruby>,
    objects: Vec<yk::InlineObject>,
}

/// Typeset math, its color and so on.
struct Formula {
    math: suushiki::MathBox,
    /// Number of the font used for words.
    text_font: usize,
    color: pw_page::Color,
}

/// Things placed in lines. [`yk::InlineObject::tag`] is the number in this list.
enum Object {
    Formula(Formula),
    /// A picture (number in [`pw_page::Document::images`], width, height).
    Picture(usize, f32, f32),
}

/// Puts the contents of the text into a form that can be laid out.
struct Composer<'a> {
    fonts: &'a Fonts,
    reg: Registry,
    decos: Vec<Deco>,
    objects: Vec<Object>,
    images: Vec<pw_page::PageImage>,
}

impl Composer<'_> {
    /// Turns ranges with marks into layout ranges (font, size, raising and lowering) and decorations, and
    /// takes out math and furigana. `measure` is the length of the line (wider math is shrunk).
    fn content(&mut self, b: &Block, base: yk::TextStyle, measure: f32) -> Content {
        let mut out = Content { text: String::new(), from: Vec::new(), spans: Vec::new(), ruby: Vec::new(), objects: Vec::new() };
        let mut ruby_from = 0;
        for seg in crate::flow::segments(b) {
            let start = out.text.len();
            if seg.ruby_start {
                ruby_from = start;
            }
            let mut d = Deco { size: base.size, ..Deco::default() };
            let mut shift = 0.0;
            let mut size = base.size;
            let mut family = None;
            for k in &seg.kinds {
                match k {
                    MarkKind::Bold => d.bold = true,
                    MarkKind::Italic => d.italic = true,
                    MarkKind::Underline => d.underline = true,
                    MarkKind::Strike => d.strike = true,
                    MarkKind::Superscript | MarkKind::Subscript => {
                        size = base.size * SCRIPT_SCALE;
                        shift = base.size * if **k == MarkKind::Superscript { SUPER_RISE } else { -SUB_DROP };
                    }
                    MarkKind::Link(u) => d.link = Some(u.clone()),
                    MarkKind::Font(f) => family = Some(f.as_str()),
                    MarkKind::Ruby { .. } | MarkKind::Math { .. } => {}
                }
            }
            let mut text = seg.text.replace('\n', " ");
            if seg.math.is_some() {
                out.from.push((start, seg.at));
            } else {
                let mut at = start;
                for (i, g) in pw_model::text::graphemes(&seg.text).into_iter().enumerate() {
                    out.from.push((at, seg.at + i));
                    at += g.len();
                }
            }
            if let Some((latex, display)) = seg.math {
                match self.formula(latex, display, size, measure, base, d.link.is_some()) {
                    Some(m) => {
                        out.objects.push(yk::InlineObject {
                            at: start,
                            width: m.math.width,
                            ascent: m.math.ascent,
                            descent: m.math.descent,
                            tag: self.objects.len(),
                        });
                        self.objects.push(Object::Formula(m));
                    }
                    // For formulas that cannot be typeset, show the LaTeX as is
                    None => text = latex.to_string(),
                }
            } else {
                text.retain(|c| c != yk::OBJECT);
            }
            let style = self.reg.apply(yk::TextStyle { size, ..base }, family, d.bold);
            out.text.push_str(&text);
            let plain = seg.kinds.is_empty();
            let tag = if plain {
                0
            } else {
                let i = self.decos.iter().position(|x| *x == d).unwrap_or_else(|| {
                    self.decos.push(d);
                    self.decos.len() - 1
                });
                i as u32 + 1
            };
            // For characters missing from the font, use another font just there
            let mut from = start;
            let mut push = |range: std::ops::Range<usize>, style, plain: bool| {
                if !plain && !range.is_empty() {
                    out.spans.push(yk::Span { range, style, shift, tag });
                }
            };
            let mut at = start;
            for g in pw_model::text::graphemes(&text) {
                let end = at + g.len();
                if let Some(other) = g.chars().next().and_then(|c| self.reg.rescue(style, c)) {
                    push(from..at, style, plain);
                    push(at..end, other, false);
                    from = end;
                }
                at = end;
            }
            push(from..at, style, plain);
            if let Some(rt) = seg.ruby.filter(|_| seg.ruby_end)
                && at > ruby_from
            {
                out.ruby.push(yk::Ruby { base: ruby_from..at, text: rt.to_string() });
            }
        }
        if out.text.is_empty() {
            // An empty paragraph takes the height of one line too
            out.text.push('\u{3000}');
        }
        out
    }

    /// Contents that are a single picture. If too tall for one page, it is shrunk keeping its aspect ratio.
    fn picture(&mut self, p: &pw_model::Picture, area: (f32, f32)) -> Content {
        let mut w = area.0 * f32::from(p.width) / 1000.0;
        let mut h = w * p.image.ratio();
        if h > area.1 - 1.0 {
            (w, h) = ((area.1 - 1.0) / p.image.ratio(), area.1 - 1.0);
        }
        let object = yk::InlineObject { at: 0, width: w, ascent: h, descent: 0.0, tag: self.objects.len() };
        self.objects.push(Object::Picture(self.images.len(), w, h));
        self.images.push(pw_page::PageImage { data: p.image.clone(), alt: p.alt.clone(), decorative: p.decorative });
        Content { text: yk::OBJECT.to_string(), from: vec![(0, 0)], spans: Vec::new(), ruby: Vec::new(), objects: vec![object] }
    }

    fn formula(&self, latex: &str, display: bool, size: f32, measure: f32, base: yk::TextStyle, link: bool) -> Option<Formula> {
        let math = self.fonts.math.as_ref()?;
        let text = &self.reg.page[base.cjk_font];
        let font = suushiki::MathFont::new(&math.data, math.font.index)?.with_text_font(&text.data, text.index);
        let nodes = suushiki::parse(latex).ok()?;
        let mut made = font.layout(&nodes, size, display);
        if made.width > measure && measure > 0.0 {
            made = font.layout(&nodes, size * measure / made.width * 0.999, display);
        }
        Some(Formula { math: made, text_font: base.cjk_font, color: if link { LINK_COLOR } else { pw_page::Color::BLACK } })
    }
}

/// Places typeset math on the page.
fn place_formula(f: &Formula, math_font: usize, o: &yk::PlacedObject, out: &mut Vec<pw_page::Item>) {
    for it in &f.math.items {
        out.push(match *it {
            suushiki::MathItem::Glyph { id, x, y, size, ch, text } => pw_page::Item::Glyphs(pw_page::GlyphRun {
                font: if text { f.text_font } else { math_font },
                size,
                color: f.color,
                baseline: o.baseline + y,
                hscale: 1.0,
                bold: false,
                italic: false,
                glyphs: vec![pw_page::Glyph { id, x: o.x + x, text: ch.map(String::from).unwrap_or_default() }],
            }),
            suushiki::MathItem::Rule { x, y, w, h } => {
                pw_page::Item::Rect { x: o.x + x, y: o.baseline + y, w, h, stroke: None, fill: Some(f.color) }
            }
            suushiki::MathItem::Hole { x, y, w, h } => {
                pw_page::Item::Rect { x: o.x + x, y: o.baseline + y, w, h, stroke: Some((f.color, 0.5)), fill: None }
            }
        });
    }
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

fn yokogaki(doc: &Document, f: &Fonts, base: pw_page::Document, emit: &mut dyn FnMut(Step) -> bool) {
    let mut reg = Registry::new(f.book.clone());
    let mincho = reg.add(&f.body.0, "serif");
    let mincho_p = reg.add(&f.body.1, "serif");
    let gothic = reg.add(&f.heading.0, "sans-serif");
    let gothic_p = reg.add(&f.heading.1, "sans-serif");
    let math_font = f.math.as_ref().map(|m| {
        let id = reg.add(m, "serif");
        // Parts of stretched brackets and the like do not correspond to characters, so draw them as outlines
        // in fixed layout
        reg.page[id].outline_in_xhtml = true;
        id
    });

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
        center: false,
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
    let measure = page_spec(doc.page_setup(), body_text).measure();
    let mut comp = Composer { fonts: f, reg, decos: Vec::new(), objects: Vec::new(), images: Vec::new() };
    let area = text_area(doc.page_setup(), body_text);
    let blocks = doc.blocks();
    // Per paragraph ID, a table for finding the original position from the laid-out string
    let mut origin: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    let paras = doc
        .blocks()
        .iter()
        .enumerate()
        .zip(marks)
        .map(|((i, b), marker)| {
            let mut style = match b.attrs.kind {
                BlockKind::Heading(1) => heading(16.0, 24.0, 12.0, 10.0),
                BlockKind::Heading(2) => heading(13.0, 20.0, 10.0, 6.0),
                BlockKind::Heading(_) => heading(11.0, 17.5, 8.0, 4.0),
                BlockKind::ListItem { depth, .. } => {
                    yk::ParaStyle { left_indent: 15.0 * k * f32::from(depth + 1), space_after: 2.0 * k, ..body.clone() }
                }
                BlockKind::Paragraph => body.clone(),
                // The picture alone decides the height of the line
                BlockKind::Picture => yk::ParaStyle {
                    text: yk::TextStyle { size: 0.1, ..body.text },
                    line_height: 0.1,
                    space_before: 4.0 * k,
                    space_after: 8.0 * k,
                    justify: false,
                    center: true,
                    ..body.clone()
                },
                // Heading cells are bold (Gothic). Lines are closer together than in body text
                BlockKind::Cell(c) => yk::ParaStyle {
                    text: if c.header { yk::TextStyle { cjk_font: gothic, latin_font: gothic_p, ..body.text } } else { body.text },
                    line_height: body_line.min(body_size * 1.5),
                    space_after: 0.0,
                    justify: false,
                    ..body.clone()
                },
            };
            if b.display_math().is_some() {
                style.center = true;
                if b.kind().cell().is_none() {
                    (style.space_before, style.space_after) = (4.0 * k, 8.0 * k);
                }
            }
            // Table columns are equal, so the number of columns decides the line length in cells
            let room = match table_range(blocks, i) {
                Some(r) => {
                    let cols = blocks[r].iter().filter_map(|b| b.kind().cell()).map(|c| c.col + c.cols).max().unwrap_or(1);
                    measure / f32::from(cols.max(1)) * f32::from(b.kind().cell().map_or(1, |c| c.cols)) - 10.0 * k
                }
                None => measure - style.left_indent,
            };
            let c = match b.picture() {
                Some(p) => comp.picture(p, area),
                None => comp.content(b, style.text, room),
            };
            origin.insert(b.id.to_string(), c.from);
            yk::Paragraph { id: Some(b.id.to_string()), spans: c.spans, text: c.text, ruby: c.ruby, objects: c.objects, marker, style }
        })
        .collect();
    let flow = flow(doc.blocks(), paras, k);
    let spec = page_spec(doc.page_setup(), body_text);
    let opts = yk::Options::default();
    let Composer { reg, decos, objects, images, .. } = comp;
    let set = reg.set;
    // Page numbers are 10pt whatever the size of the body text
    let nombre = yk::ParaStyle { text: yk::TextStyle { size: 10.0, ..body.text }, line_height: 10.0, justify: false, ..body.clone() };
    let out = pw_page::Document { fonts: reg.page, missing: reg.missing, images, ..base };
    if !emit(Step::Start(out.clone())) {
        return;
    }
    let mut i = 0;
    yk::layout_flow_each(&set, &flow, &spec, &opts, |p| {
        let spots = p.spots.iter().map(|s| {
            let from = &origin[&p.block_ids[s.block]];
            let offset = source_offset(from, s.at);
            pw_page::Spot { block: s.block as u32, offset: offset as u32, x: s.x, y: s.y, w: s.width, h: s.height }
        });
        let mut pg = pw_page::Page { width: p.width, height: p.height, spots: spots.collect(), items: Vec::new(), block_ids: p.block_ids };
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
        for o in &p.objects {
            match &objects[o.tag] {
                Object::Formula(m) => place_formula(m, math_font.unwrap_or(0), o, &mut pg.items),
                Object::Picture(i, w, h) => {
                    let at = (o.x, o.baseline - h, *w, *h);
                    let small = yk::ParaStyle { text: yk::TextStyle { size: 8.0, ..body.text }, line_height: 12.0, ..nombre.clone() };
                    let data = &out.images[*i].data;
                    let instead = if data.size().is_none() { hole_text(&set, data.name(), at, &small, &out.fonts) } else { Vec::new() };
                    pg.items.push(pw_page::Item::Image { x: at.0, y: at.1, w: *w, h: *h, image: *i, instead });
                }
            }
        }
        // Page number (bottom center)
        let np = yk::Paragraph { id: None, text: (i + 1).to_string(), spans: vec![], ruby: vec![], objects: vec![], marker: None, style: nombre.clone() };
        if let Some(l) = yk::layout_paragraph(&set, &np, f32::MAX / 4.0, &opts).first() {
            let x = (spec.width - l.width) / 2.0;
            // Keep it on the paper even when the bottom margin is small
            let y = (spec.height - spec.margin_bottom + 14.0).min(spec.height - 14.0);
            place_runs(yk::place_line(&set, l, &nombre, &opts, x, y, false).runs, &decos, &out.fonts, &mut pg.items);
        }
        i += 1;
        emit(Step::Page(pg))
    });
}

/// The position in the original paragraph for byte position `at` of the laid-out string. The start for things
/// without an original character, such as the space standing in for an empty paragraph.
fn source_offset(from: &[(usize, usize)], at: usize) -> usize {
    from.partition_point(|f| f.0 <= at).checked_sub(1).map_or(0, |i| from[i].1)
}

/// Text shown in the frame of a picture that cannot be shown (a notice and the file name). Placed at the
/// center of the frame.
fn hole_text(set: &yk::FontSet, name: &str, at: (f32, f32, f32, f32), style: &yk::ParaStyle, fonts: &[pw_page::Font]) -> Vec<pw_page::GlyphRun> {
    let mut lines = Vec::new();
    for text in [pw_i18n::tr("picture-unshown"), name.to_string()] {
        let p = yk::Paragraph { id: None, text, spans: vec![], ruby: vec![], objects: vec![], marker: None, style: style.clone() };
        lines.extend(yk::layout_paragraph(set, &p, (at.2 - 8.0).max(style.text.size), &yk::Options::default()));
    }
    let room = (at.3 / style.line_height) as usize;
    lines.truncate(room);
    let mut y = at.1 + (at.3 - lines.len() as f32 * style.line_height) / 2.0;
    let mut items = Vec::new();
    for l in &lines {
        place_runs(yk::place_line(set, l, style, &yk::Options::default(), at.0 + (at.2 - l.width) / 2.0, y, false).runs, &[], fonts, &mut items);
        y += style.line_height;
    }
    items.into_iter().filter_map(|i| if let pw_page::Item::Glyphs(r) = i { Some(r) } else { None }).collect()
}

/// Fonts and furigana of a manuscript paper paragraph (byte ranges of `text`).
#[derive(Default)]
struct GenkoPara {
    text: String,
    /// Byte position in `text`, and position in the original paragraph (grapheme number).
    from: Vec<(usize, usize)>,
    fonts: Vec<(std::ops::Range<usize>, String)>,
    ruby: Vec<(std::ops::Range<usize>, String)>,
}

fn genko_para(b: &Block) -> GenkoPara {
    let mut out = GenkoPara::default();
    // Pictures cannot be placed on manuscript paper, so show the description as text
    if let Some(p) = b.picture() {
        out.text = p.alt.clone();
        return out;
    }
    let mut ruby_from = 0;
    for seg in crate::flow::segments(b) {
        let start = out.text.len();
        if seg.ruby_start {
            ruby_from = start;
        }
        match seg.math {
            // Math cannot be typeset on manuscript paper, so show the LaTeX as is
            Some((latex, _)) => {
                out.from.push((start, seg.at));
                out.text.push_str(latex);
            }
            None => {
                for (i, g) in pw_model::text::graphemes(&seg.text).into_iter().enumerate() {
                    out.from.push((out.text.len(), seg.at + i));
                    out.text.extend(g.chars().filter(|c| !matches!(*c, '\n' | yk::OBJECT)));
                }
            }
        }
        for k in &seg.kinds {
            if let MarkKind::Font(f) = k {
                out.fonts.push((start..out.text.len(), f.clone()));
            }
        }
        if let Some(rt) = seg.ruby.filter(|_| seg.ruby_end) {
            out.ruby.push((ruby_from..out.text.len(), rt.to_string()));
        }
    }
    out
}

fn genko(doc: &Document, f: &Fonts, head: pw_page::Document, emit: &mut dyn FnMut(Step) -> bool) {
    let setup = doc.grid_setup();
    let spec = grid_spec(setup);
    let sources: Vec<GenkoPara> = doc.blocks().iter().map(genko_para).collect();
    let paras: Vec<genko_grid::Paragraph> = sources.iter().map(|s| genko_grid::Paragraph::new(s.text.clone())).collect();
    let laid = genko_grid::layout(&spec, &paras);
    let geo = genko_geometry(doc.page_setup(), setup);
    let pt = |mm: f64| (mm * 72.0 / 25.4) as f32;
    let font_pt = geo.auto_font_size_pt() as f32;
    let mut reg = Registry::new(f.book.clone());
    let fid = reg.add(&f.body.0, "serif");
    let base = yk::TextStyle { cjk_font: fid, latin_font: fid, size: font_pt };
    // Decide the fonts to use first (so that pages can be passed in order)
    let mut pick = |p: &genko_grid::Placement, c: char| {
        let family = sources[p.para].fonts.iter().find(|(r, _)| r.contains(&p.bytes.start)).map(|x| x.1.as_str());
        let st = reg.apply(base, family, false);
        let st = reg.rescue(st, c).unwrap_or(st);
        if reg.has(st.cjk_font, c) && !c.is_ascii() { st.cjk_font } else { st.latin_font }
    };
    let fonts: Vec<[usize; 2]> = laid
        .placements
        .iter()
        .map(|p| {
            let mut c = p.text.chars();
            let first = pick(p, c.next().unwrap_or(' '));
            [first, if p.kind == UnitKind::Pair { c.next().map_or(first, |c| pick(p, c)) } else { first }]
        })
        .collect();
    let out = pw_page::Document { fonts: reg.page, missing: reg.missing, ..head };
    if !emit(Step::Start(out.clone())) {
        return;
    }
    let grid = pw_page::Color(0xc8, 0x55, 0x3d);
    let c = pt(geo.cell_mm);
    let mut shaper = pw_page::CellShaper::default();
    // Paragraphs with furigana, and their runs of characters (the characters are in paragraph order)
    let ruby: Vec<(usize, &[genko_grid::Placement])> = sources
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.ruby.is_empty())
        .map(|(i, _)| {
            let at = |i: usize| laid.placements.partition_point(|p| p.para < i);
            (i, &laid.placements[at(i)..at(i + 1)])
        })
        .collect();
    for page in 0..laid.page_count {
        let mut pg = pw_page::Page { width: pt(geo.paper.width_mm), height: pt(geo.paper.height_mm), ..Default::default() };
        for line in 0..if setup.ruled { u32::from(spec.lines_per_page) } else { 0 } {
            for slot in 0..spec.chars_per_line {
                let (x, y) = geo.cell_origin(line, slot);
                pg.items.push(pw_page::Item::Rect { x: pt(x), y: pt(y), w: c, h: c, stroke: Some((grid, 0.45)), fill: None });
            }
        }
        let on_page = laid.placements.partition_point(|p| p.page < page)..laid.placements.partition_point(|p| p.page <= page);
        for at in on_page {
            let p = &laid.placements[at];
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
            let offset = source_offset(&sources[p.para].from, p.bytes.start);
            pg.spots.extend(cells.iter().enumerate().map(|(i, (_, y))| pw_page::Spot {
                block: pg.block_ids.len() as u32 - 1,
                offset: (offset + i) as u32,
                x: pt(x),
                y: pt(*y),
                w: c,
                h: c,
            }));
            for (i, (text, y)) in cells.into_iter().enumerate() {
                // No font has a glyph for tabs (a box symbol would appear), so make it an empty cell
                let text = text.replace('\t', " ");
                let tcy = p.kind == UnitKind::Tcy;
                let fs = if tcy { font_pt * 0.9 } else { font_pt };
                let font = fonts[at][i];
                pg.items.push(pw_page::Item::Cell(shaper.cell(font, &out.fonts[font], (pt(x), pt(y), c), fs, &text, tcy)));
            }
        }
        for (i, chars) in ruby.iter().filter(|(_, c)| c.iter().any(|p| p.page == page)) {
            for (range, rt) in &sources[*i].ruby {
                genko_ruby(&laid, chars, &geo, page, range, rt, &out.fonts[fid], fid, &mut shaper, &mut pg.items);
            }
        }
        if !emit(Step::Page(pg)) {
            return;
        }
    }
}

/// Furigana on manuscript paper. Placed in the space to the right of the cells (between lines), aligned with
/// the height of the base characters. When the base characters span lines, the reading is divided in
/// proportion to the number of base characters.
#[allow(clippy::too_many_arguments)]
fn genko_ruby(
    laid: &genko_grid::GridLayout,
    chars: &[genko_grid::Placement],
    geo: &Geometry,
    page: u32,
    range: &std::ops::Range<usize>,
    reading: &str,
    font: &pw_page::Font,
    font_id: usize,
    shaper: &mut pw_page::CellShaper,
    out: &mut Vec<pw_page::Item>,
) {
    let base: Vec<_> = chars.iter().filter(|p| p.bytes.start < range.end && range.start < p.bytes.end).collect();
    let chars: Vec<&str> = pw_model::text::graphemes(reading);
    let (total, mut done) = (base.len().max(1), 0);
    let mut i = 0;
    while i < base.len() {
        let same = base[i..].iter().take_while(|p| laid.global_line(p) == laid.global_line(base[i])).count();
        let part = &base[i..i + same];
        i += same;
        let to = chars.len() * i / total;
        let text = &chars[done..to];
        done = to;
        if part[0].page != page || text.is_empty() {
            continue;
        }
        let (x, top, w, _) = geo.placement_rect(part[0]);
        let (_, last, _, h) = geo.placement_rect(part[part.len() - 1]);
        let height = last + h - top;
        // The size is half that of the base characters. A long reading may extend up to half a cell above and
        // below; if it still does not fit, it is shrunk
        let half = geo.cell_mm * 0.8 * 0.5;
        let n = text.len() as f64;
        let size = half.min((height + geo.cell_mm) / n).min(geo.gap_mm);
        let step = (height / n).max(size);
        let start = top + (height - step * n) / 2.0 + (step - size) / 2.0;
        let pt = |mm: f64| (mm * 72.0 / 25.4) as f32;
        let left = x + w + (geo.gap_mm - size) / 2.0;
        for (k, t) in text.iter().enumerate() {
            let square = (pt(left), pt(start + step * k as f64), pt(size));
            out.push(pw_page::Item::Cell(shaper.cell(font_id, font, square, pt(size), t, false)));
        }
    }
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
        let f = fonts(&d).unwrap();
        eprintln!("明朝 {:?}、ゴシック {:?}", f.body.0.font, f.heading.0.font);
    }

    /// A picture is centered, moves to the next page if it does not fit in the rest, and is shrunk if taller
    /// than a page.
    #[cfg(windows)]
    #[test]
    fn pictures_fit_pages() {
        let png = |w: u32, h: u32| {
            let rgba = vec![200; (w * h * 4) as usize];
            crate::images::image_data("a.png", None, pw_image::Pixels { width: w, height: h, rgba }.to_png().unwrap())
        };
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let pic = |i, w| BlockAttrs::picture(pw_model::Picture::new(i, w));
        let blocks = vec![
            m.new_block(BlockAttrs::new(BlockKind::Paragraph), "前の段落。"),
            m.new_block(pic(png(40, 20), 500), ""),
            m.new_block(pic(png(20, 27), 1000), ""),
            m.new_block(pic(png(10, 90), 1000), ""),
            m.new_block(BlockAttrs::new(BlockKind::Paragraph), "後の段落。"),
        ];
        let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        let p = layout(&d, "T").unwrap();
        let spec = page_spec(d.page_setup(), BodyText::default());
        let (measure, tall) = text_area(d.page_setup(), BodyText::default());
        let found: Vec<_> = p
            .pages
            .iter()
            .enumerate()
            .flat_map(|(n, pg)| pg.items.iter().filter_map(move |i| match i {
                pw_page::Item::Image { x, y, w, h, .. } => Some((n, *x, *y, *w, *h)),
                _ => None,
            }))
            .collect();
        assert_eq!(found.len(), 3, "{found:?}");
        assert!((found[0].3 - measure / 2.0).abs() < 0.1 && (found[0].3 - found[0].4 * 2.0).abs() < 0.1, "{found:?}");
        assert_eq!((found[0].0, found[1].0, found[2].0), (0, 1, 2), "入りきらなければ次のページへ");
        assert!(found[2].4 <= tall + 0.1 && (found[2].4 / found[2].3 - 9.0).abs() < 0.05, "比を保って縮める {found:?}");
        for (_, x, y, w, h) in found {
            assert!((x + w / 2.0 - p.pages[0].width / 2.0).abs() < 1.0, "中央 {x} {w}");
            assert!(y >= spec.margin_top - 0.5 && y + h <= spec.height - spec.margin_bottom + 0.5, "{y} {h}");
        }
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

    /// A tab is placed as a space (no box symbol for characters missing from the font).
    #[cfg(windows)]
    #[test]
    fn tabs_leave_a_gap() {
        let mut d = doc(&[(BlockKind::Paragraph, "月\t貸出")]);
        for mode in [Mode::Yokogaki, Mode::Genko] {
            d.mode = mode;
            let p = layout(&d, "T").unwrap();
            let glyphs: Vec<&pw_page::Glyph> = p.pages[0]
                .items
                .iter()
                .flat_map(|i| match i {
                    pw_page::Item::Glyphs(r) => r.glyphs.iter().collect::<Vec<_>>(),
                    pw_page::Item::Cell(c) => c.run.glyphs.iter().collect(),
                    _ => Vec::new(),
                })
                .collect();
            assert!(glyphs.iter().all(|g| g.id != 0 && g.text != "\t"), "{mode:?}");
        }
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

    /// Grid settings: characters and lines, text size, ruled lines, line starts and ends.
    #[cfg(windows)]
    #[test]
    fn grid_setup_changes_the_page() {
        let mut d = doc(&[(BlockKind::Paragraph, "あいうえっ、かきくけこ")]);
        d.set_mode(Mode::Genko);
        let grid = GridSetup { chars: 5, lines: 60, ..GridSetup::default() };
        let make = |d: &mut Document, g: GridSetup| {
            d.grid = Some(g);
            layout(d, "T").unwrap().pages.remove(0)
        };
        let rects = |p: &pw_page::Page| p.items.iter().filter(|i| matches!(i, pw_page::Item::Rect { .. })).count();
        let at = |p: &pw_page::Page, c: &str| {
            let i = p.items.iter().filter_map(|i| if let pw_page::Item::Cell(c) = i { Some(c) } else { None }).position(|x| x.text == c).unwrap();
            let s = &p.spots[i];
            (s.x, s.y)
        };
        // Default: the line is 「あいうえっ」, and 「、」 hangs at the 6th cell
        let p = make(&mut d, grid);
        assert_eq!(rects(&p), 300);
        let (a, small, comma, next) = (at(&p, "あ"), at(&p, "っ"), at(&p, "、"), at(&p, "か"));
        let cell = p.spots[0].h;
        assert!((comma.1 - a.1 - cell * 5.0).abs() < 0.1 && comma.0 == a.0 && next.0 < a.0 && next.1 == a.1);
        assert_eq!(small.0, a.0);
        // Not hanging: shares the last cell
        let p = make(&mut d, GridSetup { hang: false, ..grid });
        assert!(at(&p, "、").1 - a.1 < cell * 4.5 && at(&p, "、").0 == a.0);
        // Small characters are not put at the start of a line either
        let mut e = doc(&[(BlockKind::Paragraph, "あいうえおっか")]);
        e.set_mode(Mode::Genko);
        let p = make(&mut e, grid);
        assert_eq!(at(&p, "っ").1, at(&p, "あ").1, "行の頭に来る");
        let p = make(&mut e, GridSetup { strict: true, ..grid });
        assert!(at(&p, "っ").1 > at(&p, "あ").1);
        // Without lines. The characters are in the same places
        let q = make(&mut e, GridSetup { strict: true, ruled: false, ..grid });
        assert_eq!((rects(&q), at(&q, "か")), (0, at(&p, "か")));

        // Text size: the cell is 1.25 times the character, placed at the center of the paper
        let g = GridSetup { chars: 30, lines: 15, size: Some(105), ..GridSetup::default() };
        let p = make(&mut e, g);
        assert!((p.spots[0].h - 10.5 * 1.25).abs() < 0.01);
        let cols = genko_columns_mm(e.page_setup(), g);
        let (left, right) = (cols[14][0], 364.0 - cols[0][0] - cols[0][2]);
        assert!(cols.len() == 15 && (left - right).abs() < 0.01, "{left} {right}");
        let size = p.items.iter().find_map(|i| if let pw_page::Item::Cell(c) = i { Some(c.run.size) } else { None });
        assert!((size.unwrap() - 10.5).abs() < 0.01);
        // A size that does not fit the paper fills the paper
        let fit = make(&mut e, GridSetup { size: None, ..g }).spots[0].h;
        assert_eq!(make(&mut e, GridSetup { size: Some(5000), ..g }).spots[0].h, fit);
        let max = genko_max_size(e.page_setup(), g);
        let near = make(&mut e, GridSetup { size: Some(max), ..g }).spots[0].h;
        assert!(near <= fit && fit - near < 0.13, "{near} {fit}");
        // The default margin is 12 mm
        assert_eq!((genko_margin(e.page_setup()), genko_max_margin(e.page_setup())), (120, 856));
    }

    fn glyph_text(p: &pw_page::Document) -> String {
        let runs = p.pages.iter().flat_map(|p| &p.items);
        runs.filter_map(|i| match i {
            pw_page::Item::Glyphs(r) => Some(r.glyphs.iter().map(|g| g.text.as_str()).collect::<String>()),
            pw_page::Item::Cell(c) => Some(c.text.clone()),
            _ => None,
        })
        .collect()
    }

    fn marked(items: &[(&str, Vec<pw_model::Mark>)]) -> Document {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let blocks = items
            .iter()
            .map(|(src, extra)| {
                let (t, mut marks) = pw_model::read_source(src);
                marks.extend(extra.iter().cloned());
                m.new_block(BlockAttrs::new(BlockKind::Paragraph), &t).with_marks(marks)
            })
            .collect();
        Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn formulas_readings_fonts_and_missing_letters() {
        use pw_model::Mark;
        let long = format!("$${}$$", ["\\frac{a}{b}"; 60].join("+"));
        let mut d = marked(&[
            ("<ruby>図書館<rt>としょかん</rt></ruby>の式 $x^2$ と한글😀", vec![]),
            ("$$\\text{速さ} = \\frac{\\text{距離}}{\\text{時間}}$$", vec![]),
            (&long, vec![]),
            ("$\\frac{$", vec![]),
            ("ゴシックABC", vec![Mark::new(MarkKind::Font("MS Gothic".into()), 0..7)]),
            ("英字だけのABC", vec![Mark::new(MarkKind::Font("Arial".into()), 0..8)]),
        ]);
        let p = layout(&d, "T").unwrap();
        let t = glyph_text(&p);
        for part in ["図書館", "としょかん", "한글", "😀", "速さ", "距離", "\\frac{"] {
            assert!(t.contains(part), "{part}: {t}");
        }
        assert_eq!(p.missing, "");
        let spec = page_spec(d.page_setup(), BodyText::default());
        for i in &p.pages[0].items {
            if let pw_page::Item::Rect { x, w, .. } = i {
                assert!(*x >= spec.margin_left - 0.1 && x + w <= spec.width - spec.margin_right + 0.1, "{x} {w}");
            }
        }
        let family = |text: &str| {
            p.pages[0].items.iter().find_map(|i| match i {
                pw_page::Item::Glyphs(r) if r.glyphs.iter().map(|g| g.text.as_str()).collect::<String>().contains(text) => Some(p.fonts[r.font].family.as_str()),
                _ => None,
            })
        };
        assert_eq!(family("ゴシック"), Some("MS Gothic"));
        assert_eq!(family("ABC"), Some("MS Gothic"));
        assert_eq!(family("英字だけの"), Some(p.fonts[0].family.as_str()));
        assert!(p.fonts.iter().any(|f| f.family == "Arial"));
        pw_page::write_pdf(&p).unwrap();
        // Change the base font
        d.fonts.body = Some("MS Gothic".into());
        assert_eq!(layout(&d, "T").unwrap().fonts[0].family, "MS Gothic");
        // Manuscript paper
        d.mode = Mode::Genko;
        let p = layout(&d, "T").unwrap();
        let t = glyph_text(&p);
        assert!(t.contains("としょかん") && t.contains("x^2"), "{t}");
        // Images for checking
        if let Ok(dir) = std::env::var("PW_LAYOUT_PNG") {
            d.fonts.body = None;
            for (mode, name) in [(Mode::Yokogaki, "yoko"), (Mode::Genko, "genko")] {
                d.mode = mode;
                std::fs::write(format!("{dir}/{name}.png"), pw_page::render_png(&layout(&d, "T").unwrap(), 0, 110.0).unwrap()).unwrap();
            }
        }
    }

    /// The original position can be found from the place of a character (furigana, math, empty paragraphs,
    /// manuscript paper).
    #[cfg(windows)]
    #[test]
    fn places_on_the_page_lead_back_to_the_text() {
        let mut d = marked(&[("式は $x+1$ と、漢字、終わり。", vec![]), ("", vec![]), ("次の\n行", vec![])]);
        let id = d.blocks()[0].id.clone();
        let len = d.blocks()[0].len();
        for mode in [Mode::Yokogaki, Mode::Genko] {
            d.mode = mode;
            let out = layout(&d, "t").unwrap();
            let p = &out.pages[0];
            let vertical = mode == Mode::Genko;
            // Every place refers to a position within the paragraph
            let of = |b: usize| {
                let id = d.blocks()[b].id.as_str();
                p.spots.iter().filter(move |s| p.block_ids[s.block as usize] == id)
            };
            assert!(of(0).all(|s| (s.offset as usize) < len), "{mode:?}");
            let seen: std::collections::BTreeSet<u32> = of(0).map(|s| s.offset).collect();
            assert!(seen.len() >= len - 2, "{mode:?} {seen:?}");
            // Pressing the top left of a character gives the position before it; pressing after the last
            // character gives the end of the paragraph
            for s in of(0).filter(|s| s.w > 1.0 && s.h > 1.0) {
                let (b, o) = p.hit(s.x + 0.3, s.y + 0.3, vertical).unwrap();
                assert_eq!((b, o), (id.as_str(), s.offset as usize), "{mode:?}");
            }
            // An empty paragraph gives the start
            if !vertical {
                assert_eq!(of(1).map(|s| s.offset).collect::<Vec<_>>(), [0]);
            }
            assert_eq!(of(2).map(|s| s.offset as usize).max(), Some(d.blocks()[2].len() - 1));
            let last = of(0).max_by_key(|s| s.offset).unwrap();
            let end = if vertical { (last.x + 1.0, last.y + last.h * 0.9) } else { (last.x + last.w + 5.0, last.y + 1.0) };
            assert_eq!(p.hit(end.0, end.1, vertical).unwrap().1, len, "{mode:?}");
        }
    }
}
