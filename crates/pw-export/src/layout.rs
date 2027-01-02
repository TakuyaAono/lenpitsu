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

use pw_model::{Block, BlockKind, BodyText, Document, Grid, MarkKind, Mode, PageSetup, table_range};
use yokogumi as yk;

use crate::fonts::{FontBook, Loaded};
use crate::genko as gk;
use crate::typeset::Typeset;

/// Name and version of the layout engine (`layout_engine` of `postword/manifest.json`).
pub fn engine_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Yokogaki => "yokogumi 0.4.0+quote2+dash2+notes+cut+para+ruby2+emoji",
        Mode::Genko => "genko-grid 0.1.0+ruby2+tab+lang+dash2+notes+para+emoji",
    }
}

/// Base fonts used in the layout.
pub(crate) struct Fonts {
    pub book: Arc<FontBook>,
    pub typeset: &'static Typeset,
    pub body: (Arc<Loaded>, Arc<Loaded>),
    heading: (Arc<Loaded>, Arc<Loaded>),
    /// A light heading font.
    heading_regular: (Arc<Loaded>, Arc<Loaded>),
    math: Option<Arc<Loaded>>,
}

pub(crate) fn fonts(doc: &Document) -> Result<Fonts, String> {
    let (book, typeset) = (crate::fonts::book(), Typeset::of_doc(doc));
    let body = book.body(typeset, &doc.fonts, 400).ok_or_else(|| pw_i18n::tr("export-no-font"))?;
    let ja = Typeset::of("ja");
    Ok(Fonts {
        // An English document whose body text is set to a Japanese font is also typeset with the Japanese
        // rules (to go with full-width punctuation)
        typeset: if typeset.fonts.coverage.is_ascii() && body.0.covers(ja) { ja } else { typeset },
        body,
        heading: book.heading_of(typeset, doc, 700).ok_or_else(|| pw_i18n::tr("export-no-font"))?,
        heading_regular: book.heading_of(typeset, doc, 400).ok_or_else(|| pw_i18n::tr("export-no-font"))?,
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
pub(crate) struct Registry {
    pub book: Arc<FontBook>,
    typeset: &'static Typeset,
    set: yk::FontSet,
    pub page: Vec<pw_page::Font>,
    /// The number for each file, number in it and weight (one file of a variable font gives several weights).
    ids: HashMap<(PathBuf, u32, u16), usize>,
    /// Results of checking whether a character exists (per font number and character).
    has: HashMap<(usize, char), bool>,
    /// Characters found in no font.
    pub missing: String,
}

impl Registry {
    pub fn new(book: Arc<FontBook>, typeset: &'static Typeset) -> Self {
        Self { book, typeset, set: yk::FontSet::default(), page: Vec::new(), ids: HashMap::new(), has: HashMap::new(), missing: String::new() }
    }

    pub fn add(&mut self, l: &Loaded, generic: &str) -> usize {
        let key = (l.font.path.clone(), l.face, l.font.weight);
        if let Some(id) = self.ids.get(&key) {
            return *id;
        }
        let id = self.set.add(yk::Font::new(l.data.clone(), l.font.index).expect("一度読めたフォント"));
        self.page.push(page_font(l, generic));
        self.ids.insert(key, id);
        id
    }

    /// The font for math. Even if it is the same font as the body (such as DejaVu Serif on Linux), it gets
    /// its own number. Parts such as stretched brackets have no characters, so the fixed layout draws them as
    /// outlines.
    fn add_math(&mut self, l: &Loaded) -> usize {
        let id = self.set.add(yk::Font::new(l.data.clone(), l.font.index).expect("一度読めたフォント"));
        self.page.push(pw_page::Font { outline_in_xhtml: true, ..page_font(l, "serif") });
        id
    }

    pub fn has(&mut self, id: usize, c: char) -> bool {
        let page = &self.page;
        *self.has.entry((id, c)).or_insert_with(|| page[id].face().is_some_and(|f| f.has_char(c)))
    }

    /// Applies the typeface given to characters. With a font that has no characters for the language of the
    /// document, the Japanese (Chinese) characters stay as they were.
    pub fn apply(&mut self, base: yk::TextStyle, family: Option<&str>, bold: bool) -> yk::TextStyle {
        let weight = if bold { 700 } else { 400 };
        let mut st = base;
        if let Some(l) = family.and_then(|f| self.book.get(f, weight)) {
            let id = self.add(&l, "serif");
            if l.covers(self.typeset) {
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

    /// Another font that has the character `c`.
    pub fn other(&mut self, c: char) -> Option<usize> {
        let l = self.book.fallback(self.typeset, c).and_then(|n| self.book.get(&n, 400))?;
        Some(self.add(&l, "sans-serif"))
    }

    /// [`Self::rescue`] for one visible character (grapheme). Emoji that join several characters (families,
    /// skin colors, keycaps) use an emoji font that has the joined shape. Other fonts show them as separate
    /// characters.
    pub fn rescue_whole(&mut self, st: yk::TextStyle, g: &str) -> Option<yk::TextStyle> {
        let c = g.chars().next()?;
        // In keycaps (1️⃣), the first character is a digit
        let joined = g.chars().skip(1).any(|n| n == '\u{20E3}' || !c.is_ascii() && matches!(n, '\u{200D}' | '\u{1F3FB}'..='\u{1F3FF}'));
        if let Some(l) = joined.then(|| self.book.emoji(self.typeset, c)).flatten() {
            let id = self.add(&l, "sans-serif");
            return Some(yk::TextStyle { cjk_font: id, latin_font: id, ..st });
        }
        self.rescue(st, c)
    }

    /// The look for characters missing from the font of `st`. `None` if it has the character.
    pub fn rescue(&mut self, st: yk::TextStyle, c: char) -> Option<yk::TextStyle> {
        if c.is_ascii() || c.is_whitespace() || c.is_control() || is_invisible(c) || self.has(st.cjk_font, c) || self.has(st.latin_font, c) {
            return None;
        }
        match self.other(c) {
            Some(id) => {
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
            Step::Numbered(i, p) => pages[i] = p,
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
    /// The pages that are done (in order from the first). A page with the table of contents is passed first
    /// without the numbers.
    Page(pw_page::Page),
    /// The pages with the numbers put into the table of contents (the number from 0, and the page to replace
    /// it with). Passed once the pages of all headings are decided.
    Numbered(usize, pw_page::Page),
}

/// Lays out like [`layout`], passing pages as they are finished. Stops when `emit` returns false.
pub fn layout_each(doc: &Document, title: &str, emit: &mut dyn FnMut(Step) -> bool) -> Result<(), String> {
    let fonts = fonts(doc)?;
    let base = pw_page::Document { title: title.into(), author: doc.meta.author.clone(), ..Default::default() };
    let most = most_pages(doc);
    let (mut pages, mut stuck) = (0, false);
    let mut emit = |s: Step| {
        pages += usize::from(matches!(s, Step::Page(_)));
        stuck = pages > most;
        !stuck && emit(s)
    };
    match doc.mode {
        Mode::Yokogaki => yokogaki(doc, &fonts, base, &mut emit),
        Mode::Genko => genko(doc, &fonts, base, &mut emit),
    }
    if stuck { Err(pw_i18n::tr("export-layout-stuck")) } else { Ok(()) }
}

/// There are never more pages than this. Every page has at least one character, empty paragraph or picture.
/// A safeguard that stops before memory is used up, if a defect in the layout makes it repeat the same place.
fn most_pages(doc: &Document) -> usize {
    let size = |b: &Block| {
        let marks = b.marks().iter().map(|m| match &m.kind {
            MarkKind::Footnote(t) => t.len(),
            MarkKind::Math { latex, .. } => latex.len(),
            _ => 0,
        });
        b.text().len() + marks.sum::<usize>() + 2
    };
    // The table of contents never has more lines than the headings have characters
    1000 + 4 * doc.blocks().iter().map(size).sum::<usize>()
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
    /// The color of text that is not a link.
    color: pw_page::Color,
    /// Character size of the paragraph (basis for the position and thickness of underlines; not changed by
    /// superscript and subscript).
    size: f32,
}

impl Deco {
    fn ink(&self) -> pw_page::Color {
        if self.link.is_some() { LINK_COLOR } else { self.color }
    }
}

/// The color and the weight of the text for the whole paragraph (from the look).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Tint {
    color: pw_page::Color,
    /// If the font has no bold face, makes it bolder.
    bold: bool,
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
    /// The footnotes in order of appearance, and the form of their paragraphs.
    notes: yk::Notes,
    note_style: yk::ParaStyle,
}

impl Composer<'_> {
    /// Turns ranges with marks into layout ranges (font, size, raising and lowering) and decorations, and
    /// takes out math and furigana. `measure` is the length of the line (wider math is shrunk).
    fn content(&mut self, b: &Block, base: yk::TextStyle, measure: f32, tint: Tint) -> Content {
        let mut out = Content { text: String::new(), from: Vec::new(), spans: Vec::new(), ruby: Vec::new(), objects: Vec::new() };
        let mut ruby_from = 0;
        for seg in crate::flow::segments(b) {
            let start = out.text.len();
            if seg.ruby_start {
                ruby_from = start;
            }
            if let Some(t) = seg.note {
                let number = (self.notes.paragraphs.len() + 1).to_string();
                out.from.push((start, seg.at));
                out.text.push_str(&number);
                let style = self.reg.rescue(base, '1').unwrap_or(base);
                out.spans.push(yk::Span {
                    range: start..out.text.len(),
                    style: yk::TextStyle { size: base.size * SCRIPT_SCALE, ..style },
                    shift: base.size * SUPER_RISE,
                    tag: 0,
                    note: Some(self.notes.paragraphs.len()),
                });
                let style = self.note_style.clone();
                let spans = rescued(&mut self.reg, t, style.text);
                self.notes.paragraphs.push(yk::Paragraph {
                    id: None,
                    text: t.to_string(),
                    spans,
                    ruby: vec![],
                    objects: vec![],
                    marker: Some(number),
                    style,
                });
                continue;
            }
            let mut d = Deco { size: base.size, color: tint.color, bold: tint.bold, ..Deco::default() };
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
                    MarkKind::Ruby { .. } | MarkKind::Math { .. } | MarkKind::Footnote(_) | MarkKind::Tcy(_) => {}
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
                match self.formula(latex, display, size, measure, base, d.ink()) {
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
            let plain = seg.kinds.is_empty() && tint == Tint::default();
            let tag = if plain { 0 } else { self.tag(d) };
            // For characters missing from the font, use another font just there
            let mut from = start;
            let mut push = |range: std::ops::Range<usize>, style, plain: bool| {
                if !plain && !range.is_empty() {
                    out.spans.push(yk::Span { range, style, shift, tag, note: None });
                }
            };
            let mut at = start;
            for g in pw_model::text::graphemes(&text) {
                let end = at + g.len();
                if let Some(other) = self.reg.rescue_whole(style, g) {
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
                let tag = if tint == Tint::default() { 0 } else { self.tag(Deco { size: base.size, color: tint.color, ..Deco::default() }) };
                out.ruby.push(yk::Ruby { base: ruby_from..at, text: rt.to_string(), tag });
            }
        }
        if out.text.is_empty() {
            // An empty paragraph takes the height of one line too
            out.text.push('\u{3000}');
        }
        out
    }

    /// The mark of a decoration.
    fn tag(&mut self, d: Deco) -> u32 {
        let i = self.decos.iter().position(|x| *x == d).unwrap_or_else(|| {
            self.decos.push(d);
            self.decos.len() - 1
        });
        i as u32 + 1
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

    fn formula(&mut self, latex: &str, display: bool, size: f32, measure: f32, base: yk::TextStyle, color: pw_page::Color) -> Option<Formula> {
        let math = self.fonts.math.as_ref()?;
        // If the body font has Latin letters only, Japanese in a formula is set in a substitute font
        let latin = self.fonts.typeset.fonts.coverage.is_ascii() && !self.reg.has(base.cjk_font, 'あ');
        let text_font = if latin { self.reg.other('あ') } else { None }.unwrap_or(base.cjk_font);
        let text = &self.reg.page[text_font];
        let font = suushiki::MathFont::new(&math.data, math.font.index)?.with_text_font(&text.data, text.index);
        let nodes = suushiki::parse(latex).ok()?;
        let mut made = font.layout(&nodes, size, display);
        if made.width > measure && measure > 0.0 {
            made = font.layout(&nodes, size * measure / made.width * 0.999, display);
        }
        Some(Formula { math: made, text_font, color })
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
                line: None,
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
fn place_runs(runs: Vec<yk::GlyphRun>, lines: &[yk::LineAt], decos: &[Deco], fonts: &[pw_page::Font], out: &mut Vec<pw_page::Item>) {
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
        let color = d.ink();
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
    for (i, r) in runs.into_iter().enumerate() {
        let line = lines.iter().enumerate().find(|(_, l)| l.runs.contains(&i));
        let d = deco(&r).cloned().unwrap_or_default();
        out.push(pw_page::Item::Glyphs(pw_page::GlyphRun {
            font: r.font,
            size: r.size,
            color: d.ink(),
            baseline: r.baseline,
            hscale: 1.0,
            // Do not embolden faces that are already bold, as in headings
            bold: d.bold && fonts[r.font].weight < 600,
            italic: d.italic,
            // Ruby does not flow in the line
            line: line.filter(|l| (r.baseline + r.shift - l.1.baseline).abs() < 0.01).map(|(index, l)| {
                let x = r.glyphs.first().map_or(0.0, |g| g.x);
                pw_page::LineAt { para: l.para, index, baseline: l.baseline, part: l.objects.iter().filter(|o| **o <= x).count() }
            }),
            glyphs: r.glyphs.into_iter().map(|g| pw_page::Glyph { id: g.id, x: g.x, text: g.text }).collect(),
        }));
    }
}

/// List marks (numbered lists count from 1 over consecutive items of the same depth).
fn markers(blocks: &[Block], t: &Typeset) -> Vec<Option<String>> {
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
                    Some(Typeset::bullet(&t.paragraph.bullets_page, depth).to_string())
                }
            }
            _ => {
                counters.clear();
                None
            }
        })
        .collect()
}

fn rgb([r, g, b]: [u8; 3]) -> pw_page::Color {
    pw_page::Color(r, g, b)
}

/// The line height of headings (as a ratio to the size of the text; large, medium, small).
const HEAD_LINES: [f32; 3] = [24.0 / 16.0, 20.0 / 13.0, 17.5 / 11.0];

/// Gathers the table cells in the sequence of paragraphs into tables, and puts in page breaks.
/// `toc` is the number of the paragraph of the table of contents, and its lines.
fn flow(doc: &Document, paras: Vec<yk::Paragraph>, toc: Option<(usize, Vec<yk::Paragraph>)>, k: f32) -> Vec<yk::Flow> {
    let blocks = doc.blocks();
    let mut paras = paras.into_iter();
    let (toc_at, mut toc) = toc.map_or((None, Vec::new()), |t| (Some(t.0), t.1));
    let mut out = Vec::new();
    let mut i = 0;
    while i < blocks.len() {
        // A table of contents without headings to list shows nothing, so page breaks may follow each other or
        // come first
        if doc.page_break_at(i) && !matches!(out.last(), None | Some(yk::Flow::PageBreak)) {
            out.push(yk::Flow::PageBreak);
        }
        if toc_at == Some(i) {
            paras.next();
            out.extend(std::mem::take(&mut toc).into_iter().map(yk::Flow::Paragraph));
            i += 1;
            continue;
        }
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
    let mut reg = Registry::new(f.book.clone(), f.typeset);
    let mincho = reg.add(&f.body.0, "serif");
    let mincho_p = reg.add(&f.body.1, "serif");
    let gothic = reg.add(&f.heading.0, "sans-serif");
    let gothic_p = reg.add(&f.heading.1, "sans-serif");
    let look = doc.look.clone().unwrap_or_default();
    // Registered only when there are light headings
    let thin = look.heads.iter().any(|h| !h.bold).then(|| (reg.add(&f.heading_regular.0, "sans-serif"), reg.add(&f.heading_regular.1, "sans-serif")));
    let (rule, ground) = (rgb(look.colors.line), rgb(look.colors.ground));
    // Makes bold headings look bold even when the font of the text used for them has no bold face
    let thick = Tint { bold: doc.look.is_some(), ..Tint::default() };
    let math_font = f.math.as_ref().map(|m| reg.add_math(m));

    let body_text = doc.body_text.unwrap_or_default();
    let (body_size, body_line) = body_pt(body_text);
    // Heading sizes and the space between paragraphs are proportional to the size of the body text (the
    // values below are for 10pt body text)
    let k = body_size / 10.0;
    let body = yk::ParaStyle {
        text: yk::TextStyle { cjk_font: mincho, latin_font: mincho_p, size: body_size },
        line_height: body_line,
        space_before: 0.0,
        space_after: f32::from(look.gap) * k,
        left_indent: 0.0,
        justify: true,
        keep_with_next: false,
        center: false,
    };
    let heading = |level: u8| {
        let h = look.head(level);
        let size = f32::from(h.size) / 10.0;
        let (cjk_font, latin_font) = thin.filter(|_| !h.bold).unwrap_or((gothic, gothic_p));
        yk::ParaStyle {
            text: yk::TextStyle { cjk_font, latin_font, size: size * k },
            line_height: size * HEAD_LINES[usize::from(level.clamp(1, 3)) - 1] * k,
            space_before: f32::from(h.before) * k,
            space_after: f32::from(h.after) * k,
            justify: false,
            keep_with_next: true,
            center: h.center,
            ..body.clone()
        }
    };
    let tint = |level: u8| Tint { color: rgb(look.color(level)), bold: doc.look.is_some() && look.head(level).bold };
    let marks = markers(doc.blocks(), f.typeset);
    let measure = page_spec(doc.page_setup(), body_text).measure();
    // Footnotes are 0.8 times the size of the text. The text has a hanging indent that fits the digits of the
    // number
    let note_size = body_size * 0.8;
    let digits = doc.footnotes_before(doc.blocks().len()).to_string().len() as f32;
    let note_style = yk::ParaStyle {
        text: yk::TextStyle { size: note_size, ..body.text },
        line_height: note_size * 1.5,
        space_after: 0.0,
        left_indent: note_size * (0.6 * digits + 0.5),
        ..body.clone()
    };
    let notes = yk::Notes { paragraphs: Vec::new(), gap: (body_line * 0.5, body_size * 0.4) };
    let mut comp = Composer { fonts: f, reg, decos: Vec::new(), objects: Vec::new(), images: Vec::new(), notes, note_style };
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
                BlockKind::Heading(l) => heading(l),
                BlockKind::ListItem { depth, .. } => {
                    yk::ParaStyle { left_indent: 15.0 * k * f32::from(depth + 1), space_after: 2.0 * k, ..body.clone() }
                }
                BlockKind::Paragraph => body.clone(),
                // The contents are laid out below
                BlockKind::Toc(_) => body.clone(),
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
                None => {
                    let tint = match b.kind() {
                        BlockKind::Heading(l) => tint(l),
                        BlockKind::Cell(c) if c.header => thick,
                        _ => Tint::default(),
                    };
                    comp.content(b, style.text, room, tint)
                }
            };
            origin.insert(b.id.to_string(), c.from);
            // In a font without the bullet character (common in fonts with Latin letters only), use one that
            // it has
            let marker = marker.map(|m| match m.chars().next() {
                Some(d) if !d.is_ascii() && !comp.reg.has(style.text.cjk_font, d) && !comp.reg.has(style.text.latin_font, d) => {
                    if comp.reg.has(style.text.latin_font, '•') { "•" } else { "-" }.to_string()
                }
                _ => m,
            });
            yk::Paragraph { id: Some(b.id.to_string()), spans: c.spans, text: c.text, ruby: c.ruby, objects: c.objects, marker, style }
        })
        .collect();
    let toc = doc.toc().map(|(i, t)| (i, toc_rows(doc, i, t, &mut comp, &body, &yk::ParaStyle { center: false, ..heading(2) }, (gothic, gothic_p), [Tint { color: pw_page::Color::BLACK, ..tint(2) }, thick], measure)));
    let mut numbers = TocNumbers::new(doc);
    let flow = flow(doc, paras, toc, k);
    let spec = page_spec(doc.page_setup(), body_text);
    let opts = f.typeset.options();
    let Composer { mut reg, decos, objects, images, notes, .. } = comp;
    // Page numbers are 10pt whatever the size of the body text
    let nombre = yk::ParaStyle { text: yk::TextStyle { size: 10.0, ..body.text }, line_height: 10.0, justify: false, ..body.clone() };
    let small = yk::ParaStyle { text: yk::TextStyle { size: 8.0, ..body.text }, line_height: 12.0, ..nombre.clone() };
    let holes: Vec<_> = images.iter().map(|i| if i.data.size().is_none() { hole_lines(&mut reg, i.data.name(), &small) } else { Vec::new() }).collect();
    let set = reg.set;
    let out = pw_page::Document { fonts: reg.page, missing: reg.missing, images, ..base };
    if !emit(Step::Start(out.clone())) {
        return;
    }
    let mut i = 0;
    yk::layout_notes_each(&set, &flow, &notes, &spec, &opts, |mut p| {
        let rows = numbers.take_rows(&mut p);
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
                stroke: Some((rule, 0.5)),
                fill: c.header.then_some(ground),
            });
        }
        if let Some((x, y, w)) = p.note_rule {
            pg.items.push(pw_page::Item::Line { x1: x, y1: y, x2: x + w, y2: y, width: 0.5, color: pw_page::Color::BLACK });
        }
        place_runs(p.runs, &p.lines, &decos, &out.fonts, &mut pg.items);
        for o in &p.objects {
            match &objects[o.tag] {
                Object::Formula(m) => place_formula(m, math_font.unwrap_or(0), o, &mut pg.items),
                Object::Picture(i, w, h) => {
                    let at = (o.x, o.baseline - h, *w, *h);
                    let instead = hole_text(&set, &holes[*i], at, &small, &out.fonts, &opts);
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
            place_runs(yk::place_line(&set, l, &nombre, &opts, x, y, false).runs, &[], &decos, &out.fonts, &mut pg.items);
        }
        numbers.add(i, rows, &pg);
        i += 1;
        if !emit(Step::Page(pg)) {
            return false;
        }
        if numbers.is_ready() {
            for (at, mut pg, rows) in numbers.pages.drain(..) {
                place_numbers(&mut pg, rows, &numbers.lines, &numbers.at, &spec, &|n, level, right, y| {
                    let style = toc_style(level, &body, gothic, gothic_p);
                    let np = yk::Paragraph { id: None, text: n.to_string(), spans: vec![], ruby: vec![], objects: vec![], marker: None, style: style.clone() };
                    let l = yk::layout_paragraph(&set, &np, f32::MAX / 4.0, &opts).remove(0);
                    let mut items = Vec::new();
                    place_runs(yk::place_line(&set, &l, &style, &opts, right - l.width, y, false).runs, &[], &[], &out.fonts, &mut items);
                    if level == 1 && thick.bold {
                        for i in &mut items {
                            if let pw_page::Item::Glyphs(g) = i {
                                g.bold = out.fonts[g.font].weight < 600;
                            }
                        }
                    }
                    (items, right - l.width)
                });
                if !emit(Step::Numbered(at, pg)) {
                    return false;
                }
            }
        }
        true
    });
}

/// The ID of the paragraph of a line of the table of contents is the ID of the paragraph of the table of
/// contents, followed by this and the number of the line (only for the last line of a heading).
const TOC_ROW: char = '\n';

/// The indent for each level of the table of contents (as a ratio to the size of the body text).
const TOC_INDENT: f32 = 1.2;

/// The style of a line of the table of contents. Large headings use the heading font.
fn toc_style(level: u8, body: &yk::ParaStyle, gothic: usize, gothic_p: usize) -> yk::ParaStyle {
    let text = if level == 1 { yk::TextStyle { cjk_font: gothic, latin_font: gothic_p, ..body.text } } else { body.text };
    yk::ParaStyle { text, justify: false, space_before: 0.0, space_after: 0.0, left_indent: f32::from(level - 1) * TOC_INDENT * body.text.size, ..body.clone() }
}

/// The paragraphs that lay out the title and the lines of the table of contents. So that the number of lines
/// does not change with the digits of the numbers, space for 4 digits and the dotted line is left at the
/// right, and each line is its own paragraph.
#[allow(clippy::too_many_arguments)]
fn toc_rows(doc: &Document, at: usize, toc: pw_model::Toc, comp: &mut Composer, body: &yk::ParaStyle, title: &yk::ParaStyle, (cjk_font, latin_font): (usize, usize), [title_tint, thick]: [Tint; 2], measure: f32) -> Vec<yk::Paragraph> {
    let lines = doc.toc_lines(toc.depth);
    if lines.is_empty() {
        return Vec::new();
    }
    let id = &doc.blocks()[at].id;
    let size = body.text.size;
    let gothic = yk::TextStyle { cjk_font, latin_font, ..body.text };
    let row = |comp: &mut Composer, name: String, text: &str, style: yk::ParaStyle, tint: Tint| {
        let c = comp.content(&Block::new(id.clone(), pw_model::BlockAttrs::new(BlockKind::Paragraph), text), style.text, measure, tint);
        yk::Paragraph { id: Some(name), spans: c.spans, text: c.text, ruby: vec![], objects: vec![], marker: None, style }
    };
    let mut out = Vec::new();
    if toc.title {
        out.push(row(comp, format!("{id}{TOC_ROW}"), doc.toc_title(), title.clone(), title_tint));
    }
    let digits = [gothic, body.text].map(|t| yk::measure_text(&comp.reg.set, "0000", &yk::TextStyle { size, ..t }));
    let digits = digits[0].max(digits[1]);
    let opts = comp.fonts.typeset.options();
    for (n, l) in lines.iter().enumerate() {
        let mut style = toc_style(l.level, body, gothic.cjk_font, gothic.latin_font);
        let tint = if l.level == 1 { thick } else { Tint::default() };
        let first = style.left_indent;
        let mut rest = l.text.trim().to_string();
        loop {
            // Lets at least some characters fit on a line even on narrow paper
            let room = (measure - style.left_indent - digits - size * 1.5).max(size * 4.0);
            let p = row(comp, format!("{id}{TOC_ROW}"), &rest, style.clone(), tint);
            let made = yk::layout_paragraph(&comp.reg.set, &p, room, &opts);
            let cut = made.get(1).and_then(|l| l.stops.first()).map(|s| s.at).filter(|at| *at > 0 && p.text.is_char_boundary(*at));
            let Some(cut) = cut else {
                out.push(yk::Paragraph { id: Some(format!("{id}{TOC_ROW}{n}")), ..p });
                break;
            };
            let (head, tail) = (p.text[..cut].to_string(), p.text[cut..].to_string());
            // The lines of one heading do not go across pages
            out.push(row(comp, format!("{id}{TOC_ROW}"), &head, yk::ParaStyle { keep_with_next: true, ..style.clone() }, tint));
            style.left_indent = first + size;
            rest = tail;
        }
    }
    if let Some(l) = out.last_mut() {
        l.style.space_after = size * 0.8;
    }
    out
}

/// One line of the table of contents placed on a page (the last line of a heading).
struct TocRow {
    /// The number of the heading (in the order of [`Document::toc_lines`]).
    line: usize,
    /// The left and right ends of the text, and the upper edge and the height of the line.
    x: (f32, f32),
    y: f32,
    h: f32,
}

/// Notes for deciding the numbers of the table of contents.
struct TocNumbers {
    lines: Vec<pw_model::TocLine>,
    /// The ID of the paragraph of the heading, and its number in `lines`.
    ids: HashMap<String, usize>,
    /// The page with the heading (from 0).
    at: Vec<Option<usize>>,
    left: usize,
    /// The page with the line of the table of contents.
    pages: Vec<(usize, pw_page::Page, Vec<TocRow>)>,
}

impl TocNumbers {
    fn new(doc: &Document) -> Self {
        let lines = doc.toc().map(|(_, t)| doc.toc_lines(t.depth)).unwrap_or_default();
        let ids = lines.iter().enumerate().map(|(n, l)| (doc.blocks()[l.block].id.to_string(), n)).collect();
        Self { at: vec![None; lines.len()], left: lines.len(), ids, lines, pages: Vec::new() }
    }

    /// Takes out the places of the lines of the table of contents, and puts back the paragraph ID to that of
    /// the table of contents.
    fn take_rows(&self, p: &mut yk::Page) -> Vec<TocRow> {
        let mut rows: Vec<TocRow> = Vec::new();
        if self.lines.is_empty() || !p.block_ids.iter().any(|i| i.contains(TOC_ROW)) {
            return rows;
        }
        for s in &p.spots {
            let Some(line) = p.block_ids[s.block].split_once(TOC_ROW).and_then(|r| r.1.parse().ok()) else { continue };
            match rows.last_mut().filter(|r| r.line == line) {
                Some(r) => r.x.1 = r.x.1.max(s.x + s.width),
                None => rows.push(TocRow { line, x: (s.x, s.x + s.width), y: s.y, h: s.height }),
            }
        }
        let mut ids: Vec<String> = Vec::new();
        let to: Vec<usize> = std::mem::take(&mut p.block_ids)
            .into_iter()
            .map(|i| {
                let i = i.split(TOC_ROW).next().unwrap_or_default().to_string();
                if ids.last() != Some(&i) {
                    ids.push(i);
                }
                ids.len() - 1
            })
            .collect();
        p.block_ids = ids;
        p.spots.iter_mut().for_each(|s| s.block = to[s.block]);
        rows
    }

    fn add(&mut self, page: usize, rows: Vec<TocRow>, pg: &pw_page::Page) {
        if self.lines.is_empty() {
            return;
        }
        for id in &pg.block_ids {
            if let Some(n) = self.ids.get(id).copied().filter(|n| self.at[*n].is_none()) {
                self.at[n] = Some(page);
                self.left -= 1;
            }
        }
        if !rows.is_empty() {
            self.pages.push((page, pg.clone(), rows));
        }
    }

    /// Whether the pages of all headings are decided.
    fn is_ready(&self) -> bool {
        self.left == 0 && !self.pages.is_empty()
    }
}

/// Puts the dotted line, the number and the link into the lines of the table of contents. `number` makes the
/// glyphs to place and their left end from the number, the level, the right end and the upper edge of the
/// line.
fn place_numbers(
    pg: &mut pw_page::Page,
    rows: Vec<TocRow>,
    lines: &[pw_model::TocLine],
    at: &[Option<usize>],
    spec: &yk::PageSpec,
    number: &dyn Fn(usize, u8, f32, f32) -> (Vec<pw_page::Item>, f32),
) {
    let right = spec.width - spec.margin_right;
    for r in rows {
        let (l, Some(page)) = (&lines[r.line], at[r.line]) else { continue };
        let (items, x) = number(page + 1, l.level, right, r.y);
        let Some((baseline, size)) = items.iter().find_map(|i| if let pw_page::Item::Glyphs(g) = i { Some((g.baseline, g.size)) } else { None }) else { continue };
        // Put right after the text of that line, so that the reading order stays right
        let here = |i: &pw_page::Item| matches!(i, pw_page::Item::Glyphs(g) if (g.baseline - baseline).abs() < 0.05);
        let to = pg.items.iter().rposition(here).map_or(pg.items.len(), |i| i + 1);
        let dots = pw_page::Item::Dots { x1: r.x.1 + size * 0.5, x2: x - size * 0.4, y: baseline - size * 0.1, size: size * 0.07, step: size * 0.3, color: pw_page::Color(0x5c, 0x58, 0x50) };
        let link = pw_page::Item::Goto { x: r.x.0, y: r.y, w: right - r.x.0, h: r.h, page, label: format!("{} {}", l.text, page + 1) };
        pg.items.splice(to..to, std::iter::once(dots).chain(items).chain([link]));
    }
}

/// The page numbers (from 1) of the headings listed in the table of contents, by paragraph number. Empty if
/// it cannot be laid out.
pub fn heading_pages(doc: &Document) -> HashMap<usize, usize> {
    let mut left: HashMap<&str, usize> = doc.toc_lines(3).iter().map(|l| (doc.blocks()[l.block].id.as_str(), l.block)).collect();
    let mut out = HashMap::new();
    let mut page = 0;
    let _ = layout_each(doc, "", &mut |s| {
        if let Step::Page(p) = s {
            page += 1;
            out.extend(p.block_ids.iter().filter_map(|id| Some((left.remove(id.as_str())?, page))));
        }
        !left.is_empty()
    });
    out
}

/// The position in the original paragraph for byte position `at` of the laid-out string. The start for things
/// without an original character, such as the space standing in for an empty paragraph.
fn source_offset(from: &[(usize, usize)], at: usize) -> usize {
    from.partition_point(|f| f.0 <= at).checked_sub(1).map_or(0, |i| from[i].1)
}

/// The ranges of characters in `text` that the font of `style` does not have, and the looks to use instead.
fn rescued(reg: &mut Registry, text: &str, style: yk::TextStyle) -> Vec<yk::Span> {
    let mut at = 0;
    let mut out = Vec::new();
    for g in pw_model::text::graphemes(text) {
        let range = at..at + g.len();
        at = range.end;
        out.extend(reg.rescue_whole(style, g).map(|style| yk::Span { range, style, shift: 0.0, tag: 0, note: None }));
    }
    out
}

/// The notice (in the UI language) and the file name shown in the frame of a picture that cannot be
/// displayed. Characters missing from the font of the body text come from other fonts.
fn hole_lines(reg: &mut Registry, name: &str, style: &yk::ParaStyle) -> Vec<yk::Paragraph> {
    let line = |text: String| {
        let spans = rescued(reg, &text, style.text);
        yk::Paragraph { id: None, text, spans, ruby: vec![], objects: vec![], marker: None, style: style.clone() }
    };
    [pw_i18n::tr("picture-unshown"), name.to_string()].map(line).into()
}

/// Places [`hole_lines`] at the center of the frame.
fn hole_text(set: &yk::FontSet, hole: &[yk::Paragraph], at: (f32, f32, f32, f32), style: &yk::ParaStyle, fonts: &[pw_page::Font], opts: &yk::Options) -> Vec<pw_page::GlyphRun> {
    let mut lines = Vec::new();
    for p in hole {
        lines.extend(yk::layout_paragraph(set, p, (at.2 - 8.0).max(style.text.size), opts));
    }
    let room = (at.3 / style.line_height) as usize;
    lines.truncate(room);
    let mut y = at.1 + (at.3 - lines.len() as f32 * style.line_height) / 2.0;
    let mut items = Vec::new();
    for l in &lines {
        place_runs(yk::place_line(set, l, style, opts, at.0 + (at.2 - l.width) / 2.0, y, false).runs, &[], &[], fonts, &mut items);
        y += style.line_height;
    }
    items.into_iter().filter_map(|i| if let pw_page::Item::Glyphs(r) = i { Some(r) } else { None }).collect()
}

fn genko(doc: &Document, f: &Fonts, head: pw_page::Document, emit: &mut dyn FnMut(Step) -> bool) {
    let setup = doc.grid_setup();
    let spec = gk::grid_spec(setup, f.typeset);
    let geo = gk::geometry(doc.page_setup(), setup);
    let per_page = u32::from(spec.lines_per_page.max(1));
    let font_pt = geo.auto_font_size_pt() as f32;
    // Decide the fonts to use first (so that pages can be passed in order)
    let mut fonts = gk::GridFonts::with(f);
    let mut lines = 0;
    let paras: Vec<(u32, gk::ParaGrid, Vec<usize>)> = doc
        .blocks()
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let g = gk::ParaGrid::new(b, &spec, f.typeset);
            let picked = g.cells.iter().map(|c| fonts.pick(&g, c)).collect();
            let first = gk::first_line(doc, i, lines, &spec);
            lines = first + g.lines;
            (first, g, picked)
        })
        .collect();
    // The text of footnotes is placed after the main text, with one empty line between
    let notes: Vec<(u32, gk::ParaGrid, Vec<usize>)> = gk::note_grids(doc, lines, &spec, f.typeset)
        .into_iter()
        .map(|(first, g)| {
            let picked = g.cells.iter().map(|c| fonts.pick(&g, c)).collect();
            lines = first + g.lines;
            (first, g, picked)
        })
        .collect();
    let before: Vec<usize> = doc.blocks().iter().scan(0, |n, b| Some(std::mem::replace(n, *n + b.footnotes().len()))).collect();
    let out = pw_page::Document { fonts: fonts.fonts().to_vec(), missing: fonts.missing().into(), ..head };
    if !emit(Step::Start(out)) {
        return;
    }
    let grid = pw_page::Color(0xc8, 0x55, 0x3d);
    let c = gk::pt(geo.cell_mm);
    for page in 0..lines.max(1).div_ceil(per_page) {
        let mut pg = pw_page::Page { width: gk::pt(geo.paper.width_mm), height: gk::pt(geo.paper.height_mm), ..Default::default() };
        for line in 0..if setup.ruled { per_page } else { 0 } {
            for slot in 0..spec.chars_per_line {
                let (x, y) = geo.cell_origin(line, slot);
                pg.items.push(pw_page::Item::Rect { x: gk::pt(x), y: gk::pt(y), w: c, h: c, stroke: Some((grid, 0.45)), fill: None });
            }
        }
        let here = page * per_page..(page + 1) * per_page;
        let on = paras.partition_point(|p| p.0 + p.1.lines <= here.start)..paras.partition_point(|p| p.0 < here.end);
        for i in on.clone() {
            let (first, g, picked) = &paras[i];
            let line = |l: u32| g.cells.partition_point(|c| first + c.line < l);
            let color = gk::ink(doc, i);
            let cells = line(here.start)..line(here.end);
            if !cells.is_empty() {
                pg.block_ids.push(doc.blocks()[i].id.to_string());
            }
            let mut last: Option<pw_page::Cell> = None;
            for at in cells {
                let cell = &g.cells[at];
                let (x, y) = gk::cell_origin(&geo, first + cell.line, cell);
                let (x, y) = (gk::pt(x), gk::pt(y));
                pg.spots.push(pw_page::Spot { block: pg.block_ids.len() as u32 - 1, offset: cell.offset as u32, x, y, w: c, h: c });
                let mut made = fonts.cell(picked[at], (x, y, c), font_pt, g.char(cell), cell.tcy);
                made.run.color = color;
                if let Some([x, y, w, h]) = last.and_then(|l| fonts.dash_link(&l, &made)) {
                    pg.items.push(pw_page::Item::Rect { x, y, w, h, stroke: None, fill: Some(made.run.color) });
                }
                last = Some(made.clone());
                pg.items.push(pw_page::Item::Cell(made));
            }
        }
        let body = fonts.body();
        for (first, g, picked) in &notes {
            let mut last: Option<pw_page::Cell> = None;
            for (cell, font) in g.cells.iter().zip(picked).filter(|(c, _)| here.contains(&(first + c.line))) {
                let (x, y) = gk::cell_origin(&geo, first + cell.line, cell);
                let made = fonts.cell(*font, (gk::pt(x), gk::pt(y), c), font_pt, g.char(cell), cell.tcy);
                if let Some([x, y, w, h]) = last.and_then(|l| fonts.dash_link(&l, &made)) {
                    pg.items.push(pw_page::Item::Rect { x, y, w, h, stroke: None, fill: Some(made.run.color) });
                }
                last = Some(made.clone());
                pg.items.push(pw_page::Item::Cell(made));
            }
        }
        for i in on.clone() {
            for n in paras[i].1.note_numbers(paras[i].0, &geo).into_iter().filter(|n| here.contains(&n.line)) {
                let size = gk::pt(n.size);
                let text = (before[i] + n.index + 1).to_string();
                pg.items.push(pw_page::Item::Cell(fonts.cell(body, (gk::pt(n.x), gk::pt(n.y), size), size, &text, true)));
            }
        }
        for i in on {
            let (first, g, _) = &paras[i];
            for r in g.ruby(*first, &geo).into_iter().filter(|r| here.contains(&r.line)) {
                let size = gk::pt(r.size);
                let mut made = fonts.cell(body, (gk::pt(r.x), gk::pt(r.y), size), size, r.text, false);
                made.run.color = gk::ink(doc, i);
                pg.items.push(pw_page::Item::Cell(made));
            }
        }
        if !emit(Step::Page(pg)) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use pw_model::GridSetup;
    use pw_model::{BlockAttrs, IdGen};

    fn doc(lines: &[(BlockKind, &str)]) -> Document {
        let mut maker = Document::with_id_gen(IdGen::fixed(1));
        let blocks = lines.iter().map(|(k, t)| maker.new_block(BlockAttrs::new(*k), t)).collect();
        Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
    }

    /// Even if the body and the math use the same font (such as DejaVu Serif on Linux), the fixed layout
    /// writes the body as text, not as outlines.
    #[test]
    fn a_body_in_the_formula_font_stays_text() {
        let en = Typeset::of("en");
        let Some(math) = crate::fonts::book().math(&Default::default()).filter(|m| m.covers(en)) else { return };
        let mut d = doc(&[(BlockKind::Paragraph, "Plain text, \u{FFFC}.")]);
        d.meta.language = "en".into();
        d.fonts.body = Some(math.font.family.clone());
        let id = d.blocks()[0].id.clone();
        let op = d.set_mark_op(&id, 12..13, MarkKind::math("x", false), true).unwrap();
        d.apply_op(&op).unwrap();
        let pages = layout(&d, "").unwrap();
        let drawn = |outline: bool| -> String {
            let runs = pages.pages[0].items.iter().filter_map(|i| if let pw_page::Item::Glyphs(r) = i { Some(r) } else { None });
            runs.filter(|r| pages.fonts[r.font].outline_in_xhtml == outline).flat_map(|r| r.glyphs.iter().map(|g| g.text.as_str())).collect()
        };
        assert!(drawn(false).starts_with("Plain text,"), "{} / {}", drawn(false), drawn(true));
        assert!(!drawn(true).is_empty() && !drawn(true).contains("Plain"));
        assert!(crate::embed::page_chars(&pages).contains_key(&math.font.family));
    }

    /// Joined emoji (families, skin colors) are not broken apart; they become one shape with the width of one
    /// character.
    #[cfg(windows)]
    #[test]
    fn joined_emoji_stay_in_one_piece() {
        for mode in [Mode::Yokogaki, Mode::Genko] {
            let mut d = doc(&[(BlockKind::Paragraph, "家族👨‍👩‍👧‍👦と👍🏽友達👨の分。")]);
            d.mode = mode;
            let out = layout(&d, "").unwrap();
            let mut seen = Vec::new();
            for i in out.pages.iter().flat_map(|p| &p.items) {
                let (pw_page::Item::Glyphs(r) | pw_page::Item::Cell(pw_page::Cell { run: r, .. })) = i else { continue };
                if out.fonts[r.font].family.contains("Emoji") {
                    // Only one glyph has a width
                    let face = out.fonts[r.font].face().unwrap();
                    seen.push(r.glyphs.iter().filter(|g| face.advance(g.id) > 0.0).count());
                }
            }
            // The family becomes one shape with two pictures, left and right (4 people if broken apart)
            assert_eq!(seen, [2, 1], "{mode:?}");
            // Runs of text on fixed pages end before the next run (if the width is too small, the characters
            // after it shift up to the end of the line)
            for p in pw_page::to_frame_pages(&out, &|_| None).iter().filter(|_| mode == Mode::Yokogaki) {
                let t: Vec<_> = p.items.iter().filter_map(|i| if let frame_xhtml::Item::Text(t) = i { Some(t) } else { None }).collect();
                assert!(t.len() > 2 && t.iter().any(|t| t.text.contains('と')));
                for w in t.windows(2).filter(|w| w[0].baseline == w[1].baseline) {
                    // The space before and after emoji is at most 1/4 of the character size
                    let gap = w[1].x - w[0].x - w[0].width;
                    assert!((-0.1..w[0].size * 0.26).contains(&gap), "{gap}: {:?} {:?}", w[0], w[1]);
                }
            }
        }
    }

    /// Keycaps (1️⃣) become one shape in the emoji font, in the body and in notes.
    #[cfg(windows)]
    #[test]
    fn keycaps_stay_in_one_piece() {
        let key = "1\u{FE0F}\u{20E3}";
        let mut d = doc(&[(BlockKind::Paragraph, &format!("囲み{key}と1の字\u{FFFC}。"))]);
        let id = d.blocks()[0].id.clone();
        let at = d.blocks()[0].text().find('\u{FFFC}').map(|b| pw_model::text::graphemes(&d.blocks()[0].text()[..b]).len()).unwrap();
        let op = d.set_mark_op(&id, at..at + 1, MarkKind::Footnote(format!("注{key}1")), true).unwrap();
        d.apply_op(&op).unwrap();
        let out = layout(&d, "").unwrap();
        let mut seen = 0;
        for i in out.pages.iter().flat_map(|p| &p.items) {
            let pw_page::Item::Glyphs(r) = i else { continue };
            assert!(r.glyphs.iter().all(|g| g.id != 0), "字形のない字: {:?}", r.glyphs);
            if out.fonts[r.font].family.contains("Emoji") {
                assert_eq!(r.glyphs.iter().map(|g| g.text.as_str()).collect::<String>(), key);
                seen += 1;
            }
        }
        assert_eq!(seen, 2);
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
        let m = markers(d.blocks(), Typeset::of("ja"));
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
    /// A heading row taller than the page is also cut where it fits on the page, and continues.
    #[test]
    fn tall_headers_run_over_pages() {
        for n in [150, 400, 1500] {
            let mut m = Document::with_id_gen(IdGen::fixed(1));
            let rows = vec![vec!["長い見出し。".repeat(n), "数".into()], vec!["本文。".into(), "7".into()], vec!["終わり。".into(), "8".into()]];
            let blocks = pw_model::table_blocks(&mut m, 1, &rows, 2, true);
            let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
            let p = layout(&d, "T").unwrap();
            let bottom = p.pages[0].height - page_spec(d.page_setup(), BodyText::default()).margin_bottom;
            let mut all = String::new();
            for r in p.pages.iter().flat_map(|p| &p.items).filter_map(|i| if let pw_page::Item::Glyphs(r) = i { Some(r) } else { None }) {
                let text: String = r.glyphs.iter().map(|g| g.text.as_str()).collect();
                // Nothing but the page number appears in the bottom margin
                assert!(r.baseline < bottom + 0.1 || text.trim().parse::<u32>().is_ok(), "{n}: {text} {} > {bottom}", r.baseline);
                all.push_str(&text);
            }
            assert!(all.matches("長い見出し。").count() >= n && all.contains("本文。") && all.contains("終わり。"), "{n}");
        }
    }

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
        let cols = gk::columns_mm(e.page_setup(), g);
        let (left, right) = (cols[14][0], 364.0 - cols[0][0] - cols[0][2]);
        assert!(cols.len() == 15 && (left - right).abs() < 0.01, "{left} {right}");
        let size = p.items.iter().find_map(|i| if let pw_page::Item::Cell(c) = i { Some(c.run.size) } else { None });
        assert!((size.unwrap() - 10.5).abs() < 0.01);
        // A size that does not fit the paper fills the paper
        let fit = make(&mut e, GridSetup { size: None, ..g }).spots[0].h;
        assert_eq!(make(&mut e, GridSetup { size: Some(5000), ..g }).spots[0].h, fit);
        let max = gk::max_size(e.page_setup(), g);
        let near = make(&mut e, GridSetup { size: Some(max), ..g }).spots[0].h;
        assert!(near <= fit && fit - near < 0.13, "{near} {fit}");
        // The default margin is 12 mm
        assert_eq!((gk::margin(e.page_setup()), gk::max_margin(e.page_setup())), (120, 856));
    }

    #[cfg(windows)]
    fn glyph_text(p: &pw_page::Document) -> String {
        let runs = p.pages.iter().flat_map(|p| &p.items);
        runs.filter_map(|i| match i {
            pw_page::Item::Glyphs(r) => Some(r.glyphs.iter().map(|g| g.text.as_str()).collect::<String>()),
            pw_page::Item::Cell(c) => Some(c.text.clone()),
            _ => None,
        })
        .collect()
    }

    #[cfg(windows)]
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

    #[cfg(windows)]
    fn noted(sources: &[&str]) -> Document {
        let mut maker = Document::with_id_gen(IdGen::fixed(1));
        let make = |s: &&str| {
            let (t, m) = pw_model::read_source(s);
            maker.new_block(BlockAttrs::new(BlockKind::Paragraph), &t).with_marks(m)
        };
        Document::from_blocks(sources.iter().map(make).collect(), IdGen::fixed(2)).unwrap()
    }

    /// Footnotes appear at the bottom of the page with their number in horizontal writing, and after the text
    /// on manuscript paper.
    #[cfg(windows)]
    #[test]
    fn footnotes_on_pages() {
        let long = "吾輩は猫である。名前はまだ無い。".repeat(40);
        let mut d = noted(&["はじめ<footnote>一つ目の注</footnote>。", &long, &long, &long, "<ruby>終<rt>おわ</rt></ruby>り<footnote>二つ目の注</footnote>"]);
        let text = |p: &pw_page::Page| -> String {
            let of = |i: &pw_page::Item| match i {
                pw_page::Item::Glyphs(r) => r.glyphs.iter().map(|g| g.text.as_str()).collect(),
                pw_page::Item::Cell(c) => c.run.glyphs.iter().map(|g| g.text.as_str()).collect::<String>(),
                _ => String::new(),
            };
            p.items.iter().map(of).collect()
        };
        let p = layout(&d, "T").unwrap();
        let rules = |p: &pw_page::Page| p.items.iter().filter(|i| matches!(i, pw_page::Item::Line { .. })).count();
        assert!(p.pages.len() >= 2);
        assert!(text(&p.pages[0]).contains("一つ目の注") && rules(&p.pages[0]) == 1);
        let last = p.pages.last().unwrap();
        assert!(text(last).contains("二つ目の注") && rules(last) == 1);
        d.mode = Mode::Genko;
        let before = {
            let bare = noted(&["はじめ。", &long, &long, &long, "終り"]);
            let mut bare = bare;
            bare.mode = Mode::Genko;
            layout(&bare, "T").unwrap().pages.len()
        };
        let p = layout(&d, "T").unwrap();
        assert!(p.pages.len() >= before);
        // The digits of the numbers and the texts are in order
        let all: String = p.pages.iter().map(text).collect();
        let (one, two) = (all.find("1　一つ目の注").unwrap(), all.find("2　二つ目の注").unwrap());
        assert!(one < two && all[..one].contains("名前はまだ無い"));
    }
}
