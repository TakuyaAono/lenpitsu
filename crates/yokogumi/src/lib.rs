//! # yokogumi
//!
//! Horizontal typesetting of Japanese, guided by JIS X 4051 and "Requirements for Japanese Text Layout"
//! (jlreq).
//!
//! - Punctuation (brackets, commas, full stops, middle dots) is treated as "half-em character + space", and
//!   the space between consecutive ones is reduced by the rules (for example, 「。」」 drops the space after the
//!   full stop, and 「」「」 has half an em). The space after a closing bracket, comma or full stop at the end of
//!   a line is dropped
//! - A quarter em between Japanese and Latin text (shrinks to an eighth, stretches to a half)
//! - Line breaking keeps kinsoku (characters that must not start or end a line, sequences that must not be
//!   split), **squeezes in first**, and pushes out if that is not possible
//! - Line adjustment (justification) shrinks in the order "spaces of punctuation → between Japanese and Latin
//!   text, and between Latin words", and stretches in the order "between Japanese and Latin text, and between
//!   Latin words → character spacing (evenly)", **uniformly within the line**
//! - Ruby is group ruby (centered on the base characters, distributed 1:2:1 to match the longer side)
//! - Paragraphs are set at constant line spacing and divided into pages (a heading stays with the next
//!   paragraph)
//!
//! Shaping is left to harfrust (OpenType GSUB/GPOS). The output is a sequence of glyph IDs and positions
//! ([`Page`]). It does not draw or make PDF (the caller does that).

mod class;
mod notes;
mod table;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, OnceLock};

use harfrust::{Buffer, Feature, ShapeOptions, ShaperFont};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, MetadataProvider, instance::{LocationRef, Size}};
use unicode_segmentation::UnicodeSegmentation;

pub use class::{Class, OBJECT, Rules, apostrophes};
use class::Kind;
pub use notes::Notes;
pub use table::{CellBox, Table, TableCell};

// ---------------------------------------------------------------------------
// Fonts

/// Font (data, and index in the collection).
#[derive(Clone)]
pub struct Font {
    data: Arc<Vec<u8>>,
    index: u32,
    /// For shaping (already parsed; copies are shared, so they are cheap).
    shaper: harfrust::Font,
    upem: f32,
    /// Ratio from the baseline to the top of the em box (em). Normally 0.88 for Japanese fonts.
    ascent: f32,
    /// Results of looking up glyphs (the same characters and words appear many times. Shared with clones).
    /// Kept separately for each language.
    shaped: Arc<Mutex<HashMap<String, Shaped>>>,
}

/// From characters and words to glyphs.
type Shaped = HashMap<String, Arc<[RawGlyph]>>;

/// Result of shaping (in font units).
#[derive(Debug)]
struct RawGlyph {
    id: u16,
    x_offset: i32,
    advance: i32,
    text: String,
}

/// Limits on the number of characters and words to remember, and on the length of each (bytes).
const SHAPED_MAX: usize = 20_000;
const SHAPED_LEN: usize = 64;

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Font").field("index", &self.index).field("len", &self.data.len()).finish()
    }
}

impl Font {
    /// Reads a font. `None` for invalid data.
    pub fn new(data: Arc<Vec<u8>>, index: u32) -> Option<Self> {
        let face = FontRef::from_index(&data, index).ok()?;
        let metrics = face.metrics(Size::unscaled(), LocationRef::default());
        if metrics.units_per_em == 0 {
            return None;
        }
        let upem = f32::from(metrics.units_per_em);
        let (asc, desc) = match face.os2() {
            Ok(os2) => (f32::from(os2.s_typo_ascender()), f32::from(os2.s_typo_descender())),
            Err(_) => (metrics.ascent, metrics.descent),
        };
        // For Japanese fonts, typo ascender + |descender| is 1em. Compute the ratio of the top of the em box
        let body = asc - desc;
        let ascent = if body > 0.0 { asc / body } else { 0.88 };
        let shared: Arc<dyn AsRef<[u8]> + Send + Sync> = data.clone();
        let shaper = harfrust::Font::new(shared, index)?;
        Some(Self { data, index, shaper, upem, ascent, shaped: Arc::default() })
    }

    pub fn data(&self) -> &Arc<Vec<u8>> {
        &self.data
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    fn has_glyph(&self, c: char) -> bool {
        self.shaper.charmap().map_unicode(c).is_some()
    }
}

/// List of fonts used for the layout. [`FontId`] is the number in this list.
#[derive(Debug, Clone, Default)]
pub struct FontSet {
    pub fonts: Vec<Font>,
}

pub type FontId = usize;

impl FontSet {
    pub fn add(&mut self, font: Font) -> FontId {
        self.fonts.push(font);
        self.fonts.len() - 1
    }
}

// ---------------------------------------------------------------------------
// Input

/// The look of characters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// Font for Japanese text.
    pub cjk_font: FontId,
    /// Font for Latin text.
    pub latin_font: FontId,
    /// Character size (pt).
    pub size: f32,
}

/// Paragraph format.
#[derive(Debug, Clone, PartialEq)]
pub struct ParaStyle {
    pub text: TextStyle,
    /// Line spacing (pt).
    pub line_height: f32,
    pub space_before: f32,
    pub space_after: f32,
    /// Left indent (pt), for lists and so on.
    pub left_indent: f32,
    /// Justified. Left-aligned if `false`.
    pub justify: bool,
    /// Keep on the same page as the next paragraph (headings).
    pub keep_with_next: bool,
    /// Center the lines (display math, or paragraphs with only a picture).
    pub center: bool,
}

/// Ruby (group ruby).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ruby {
    /// Range of the base characters (byte range in the string of the paragraph).
    pub base: Range<usize>,
    pub text: String,
    /// A mark for the caller. It goes as it is into [`GlyphRun::tag`] of the ruby (not [`Span::tag`] of the
    /// base text).
    pub tag: u32,
}

/// Something placed in a line (math and so on). Put one [`OBJECT`] (U+FFFC) at position `at` of the text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InlineObject {
    /// Byte position of U+FFFC in the text.
    pub at: usize,
    pub width: f32,
    /// Height above the baseline.
    pub ascent: f32,
    /// Depth below the baseline.
    pub descent: f32,
    /// A tag for the caller. Passed on as it is to [`PlacedObject::tag`] in the output.
    pub tag: usize,
}

/// Something in a line, placed on the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedObject {
    pub tag: usize,
    /// x of the left end, and y of the baseline (pt, from the top left of the page).
    pub x: f32,
    pub baseline: f32,
}

/// A range that changes the look of characters for part of a paragraph (size, font, raising and lowering).
/// Ranges must not overlap.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    /// Byte range in the string of the paragraph (never cuts a character).
    pub range: Range<usize>,
    pub style: TextStyle,
    /// How far it is raised from the baseline (pt; positive for superscript, negative for subscript).
    pub shift: f32,
    /// A tag for the caller. Passed on as it is to [`GlyphRun::tag`] in the output (used for decorations that
    /// do not affect the layout, such as underlines and colors).
    pub tag: u32,
    /// For the characters of a footnote number, the index in [`Notes::paragraphs`]. It is not separated from
    /// the previous character, and no spacing between Japanese and Latin text is put around it.
    pub note: Option<usize>,
}

/// Paragraph.
#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    /// ID of the text block (appears in [`Page::block_ids`] of the output).
    pub id: Option<String>,
    pub text: String,
    /// Ranges that change the look. Characters outside them are laid out with `style.text`.
    pub spans: Vec<Span>,
    pub ruby: Vec<Ruby>,
    pub objects: Vec<InlineObject>,
    /// Mark put at the start ("・" or "1." of lists). Placed right-aligned within the left indent.
    pub marker: Option<String>,
    pub style: ParaStyle,
}

/// Layout options.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Small kana and prolonged sound marks must not start a line ("strict" in jlreq).
    pub strict: bool,
    /// Size of ruby characters (relative to the base characters).
    pub ruby_scale: f32,
    /// Rules that differ by language.
    pub rules: Arc<Rules>,
}

impl Default for Options {
    fn default() -> Self {
        static JAPANESE: OnceLock<Arc<Rules>> = OnceLock::new();
        Self { strict: true, ruby_scale: 0.5, rules: JAPANESE.get_or_init(Arc::default).clone() }
    }
}

/// Text area. The unit is pt.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSpec {
    pub width: f32,
    pub height: f32,
    pub margin_top: f32,
    pub margin_bottom: f32,
    pub margin_left: f32,
    pub margin_right: f32,
}

impl PageSpec {
    pub fn measure(&self) -> f32 {
        self.width - self.margin_left - self.margin_right
    }
}

// ---------------------------------------------------------------------------
// Output

/// A placed glyph.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedGlyph {
    pub id: u16,
    /// x of the glyph origin (pt, from the left edge of the page).
    pub x: f32,
    /// The characters this glyph stands for (for ligatures and several glyphs, all go to the first glyph and
    /// the rest are empty).
    pub text: String,
    /// The glyph's own advance width (pt).
    pub advance: f32,
}

/// A run of glyphs with the same font, size and baseline.
#[derive(Debug, Clone, PartialEq)]
pub struct GlyphRun {
    pub font: FontId,
    pub size: f32,
    /// y of the baseline (pt, from the top edge of the page). Includes `shift`.
    pub baseline: f32,
    /// How far it was raised from the baseline of the line ([`Span::shift`]).
    pub shift: f32,
    /// [`Span::tag`] (0 outside the range). For ruby, [`Ruby::tag`].
    pub tag: u32,
    pub glyphs: Vec<PlacedGlyph>,
}

/// One page.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    pub runs: Vec<GlyphRun>,
    /// The range of `runs` for each line.
    pub lines: Vec<LineAt>,
    /// Frames of table cells (drawn below the characters).
    pub cells: Vec<CellBox>,
    /// Things in lines.
    pub objects: Vec<PlacedObject>,
    /// IDs of the paragraphs on this page.
    pub block_ids: Vec<String>,
    /// Places of characters (without list marks and ruby).
    pub spots: Vec<Spot>,
    /// The separator line above the footnotes (left end x, y, length).
    pub note_rule: Option<(f32, f32, f32)>,
}

impl Page {
    /// Adds a line. `first`: whether it is the first line on this page of the paragraph (a list bullet and
    /// the like counts as one of its own).
    fn push_line(&mut self, line: PlacedLine, first: bool) {
        let at = self.runs.len();
        self.runs.extend(line.runs);
        let para = self.lines.last().map_or(0, |l| l.para + usize::from(first));
        self.lines.push(LineAt { runs: at..self.runs.len(), para, baseline: line.baseline, objects: line.objects.iter().map(|o| o.1).collect() });
    }
}

/// One line on a page.
#[derive(Debug, Clone, PartialEq)]
pub struct LineAt {
    /// The range of [`Page::runs`].
    pub runs: std::ops::Range<usize>,
    /// The number of the paragraph within the page (lines of the same paragraph have the same number).
    pub para: usize,
    /// The y of the baseline (before superscripts and subscripts are moved).
    pub baseline: f32,
    /// The left edges of inline objects.
    pub objects: Vec<f32>,
}

/// The place of one character on the page (for finding the character at a point pressed on screen).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// Paragraph (number in [`Page::block_ids`]).
    pub block: usize,
    /// Position in the string of the paragraph (bytes).
    pub at: usize,
    pub x: f32,
    pub width: f32,
    /// Top and height of the line.
    pub y: f32,
    pub height: f32,
}

/// The place of one character in the line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    /// Position in the string of the paragraph (bytes).
    pub at: usize,
    pub x: f32,
    pub width: f32,
}

/// Layout result of one line (also used for tests and checking).
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// String of the line (without ruby).
    pub text: String,
    /// Run of glyphs from the start of the line (x is the distance from the start of the line).
    pub runs: Vec<GlyphRun>,
    /// Width of the line (pt). Does not include the space after punctuation at the end of the line. Equal to
    /// the line length for justified lines.
    pub width: f32,
    /// Amount added by line adjustment (pt; negative when shrunk).
    pub adjustment: f32,
    /// Whether it contains ruby.
    pub has_ruby: bool,
    /// A line that was broken by force because kinsoku could not be kept.
    pub forced: bool,
    /// Things in the line (number in [`Paragraph::objects`], and x from the start of the line).
    pub objects: Vec<(usize, f32)>,
    /// Largest height and depth of the things in the line.
    pub object_ascent: f32,
    pub object_descent: f32,
    /// Place of a character (x is the distance from the start of the line).
    pub stops: Vec<Stop>,
}

// ---------------------------------------------------------------------------
// Units (the smallest pieces that cannot be split)

#[derive(Debug, Clone)]
struct ShapedGlyph {
    id: u16,
    /// Position from the start of the unit (pt).
    x: f32,
    advance: f32,
    text: String,
}

#[derive(Debug, Clone)]
struct Unit {
    bytes: Range<usize>,
    first: Class,
    last: Class,
    font: FontId,
    /// Character width (half an em for punctuation).
    width: f32,
    /// How far the glyph origin is shifted from the start of the unit (minus half an em for opening
    /// brackets).
    glyph_shift: f32,
    glyphs: Vec<ShapedGlyph>,
    /// Space before (in pt, not em) and space after.
    aki_before: f32,
    aki_after: f32,
    /// Space before it when it comes to the start of a line.
    lead: f32,
    /// Kinsoku it has besides the class.
    no_start: bool,
    no_end: bool,
    ruby: Option<RubyUnit>,
    /// Base characters of ruby (positions, and units of one character or word each). Empty for other units.
    base: Vec<(f32, Unit)>,
    /// Continuation of a Latin word that was split for being too long (the line may be broken between it and
    /// the previous unit).
    split: bool,
    /// Attached to the previous unit (footnote numbers).
    attached: bool,
    /// Number of the thing in the line.
    object: Option<usize>,
    /// 1em (pt, the size of Japanese text).
    em: f32,
    shift: f32,
    tag: u32,
}

#[derive(Debug, Clone)]
struct RubyUnit {
    tag: u32,
    font: FontId,
    size: f32,
    glyphs: Vec<ShapedGlyph>,
}

fn shape(font: &Font, text: &str, size: f32, language: &str) -> Vec<ShapedGlyph> {
    let lock = || font.shaped.lock().unwrap_or_else(|e| e.into_inner());
    let known = lock().get(language).and_then(|m| m.get(text)).cloned();
    let raw = known.unwrap_or_else(|| {
        let raw: Arc<[RawGlyph]> = shape_raw(font, text, language).into();
        if text.len() <= SHAPED_LEN {
            let mut all = lock();
            let map = match all.get_mut(language) {
                Some(m) => m,
                None => all.entry(language.to_string()).or_default(),
            };
            if map.len() >= SHAPED_MAX {
                map.clear();
            }
            map.insert(text.to_string(), raw.clone());
        }
        raw
    });
    let scale = size / font.upem;
    let mut x = 0.0f32;
    raw.iter()
        .map(|g| {
            let advance = g.advance as f32 * scale;
            let placed = ShapedGlyph { id: g.id, x: x + g.x_offset as f32 * scale, advance, text: g.text.clone() };
            x += advance;
            placed
        })
        .collect()
}

fn shape_raw(font: &Font, text: &str, language: &str) -> Vec<RawGlyph> {
    let face = ShaperFont::new(&font.shaper);
    let mut buf = Buffer::new();
    buf.push_str(text);
    buf.guess_segment_properties();
    if let Ok(lang) = language.parse() {
        buf.set_language(Some(lang));
    }
    // No ligatures, to keep the correspondence between characters and glyphs simple (kerning is used)
    let features: Vec<Feature> = ["-liga", "-clig"].iter().filter_map(|f| f.parse().ok()).collect();
    harfrust::shape(&face, &mut buf, ShapeOptions::new().features(&features)).expect("向きは guess_segment_properties で決めた");
    let infos = buf.glyph_infos();
    let poss = buf.glyph_positions();
    let mut glyphs = Vec::with_capacity(infos.len());
    for (i, (info, pos)) in infos.iter().zip(poss).enumerate() {
        let start = info.cluster as usize;
        let end = infos[i + 1..]
            .iter()
            .map(|n| n.cluster as usize)
            .find(|&c| c != start)
            .unwrap_or(text.len());
        let first_of_cluster = i == 0 || infos[i - 1].cluster != info.cluster;
        let t = if first_of_cluster && end > start { text[start.min(end)..end.max(start)].to_string() } else { String::new() };
        glyphs.push(RawGlyph { id: info.glyph_id as u16, x_offset: pos.x_offset, advance: pos.x_advance, text: t });
    }
    glyphs
}

fn glyphs_width(g: &[ShapedGlyph]) -> f32 {
    g.iter().map(|g| g.advance).sum()
}

fn pick_font(fonts: &FontSet, style: &TextStyle, c: char, latin: bool) -> FontId {
    let (a, b) = if latin { (style.latin_font, style.cjk_font) } else { (style.cjk_font, style.latin_font) };
    if fonts.fonts[a].has_glyph(c) || !fonts.fonts[b].has_glyph(c) { a } else { b }
}

/// The look of the character at position `at` (number of the range, look, raise, tag).
fn style_at(para: &Paragraph, at: usize) -> (Option<usize>, TextStyle, f32, u32) {
    match para.spans.iter().enumerate().find(|(_, s)| s.range.contains(&at)) {
        Some((i, s)) => (Some(i), s.style, s.shift, s.tag),
        None => (None, para.style.text, 0.0, 0),
    }
}

/// The characters, and where they start. An inline object ([`OBJECT`]) is never merged into one character
/// with a combining mark right after it.
fn letters(s: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    s.split_inclusive(OBJECT).flat_map(move |part| {
        let start = at;
        at += part.len();
        let (head, object) = part.split_at(part.strip_suffix(OBJECT).map_or(part.len(), str::len));
        let object = (!object.is_empty()).then_some((start + head.len(), object));
        head.grapheme_indices(true).map(move |(i, g)| (start + i, g)).chain(object)
    })
}

/// Divides the range `range` of a paragraph into units. If `ruby` is false, ruby is ignored (when laying out
/// the inside of base characters).
fn build_units(fonts: &FontSet, para: &Paragraph, opts: &Options, range: Range<usize>, ruby: bool) -> Vec<Unit> {
    let text = &para.text[..range.end];
    // A combining mark right after raised or lowered text (such as a footnote number) is not merged with the
    // number
    let raised: Vec<usize> = para.spans.iter().filter(|s| s.shift != 0.0).map(|s| s.range.end).collect();
    let graphemes: Vec<(usize, &str)> = letters(&text[range.start..])
        .map(|(i, g)| (i + range.start, g))
        .flat_map(|(at, g)| match raised.iter().find(|r| (at + 1..at + g.len()).contains(r)) {
            Some(r) => [Some((at, &g[..r - at])), Some((*r, &g[r - at..]))],
            None => [Some((at, g)), None],
        })
        .flatten()
        .collect();
    let rules = &*opts.rules;
    let kinds = rules.kinds(&graphemes);
    let rubies: &[Ruby] = if ruby { &para.ruby } else { &[] };
    let mut units = Vec::new();
    let mut i = 0;
    // The range of consecutive identical dashes
    let mut dashes = 0..0;
    while i < graphemes.len() {
        let (start, g) = graphemes[i];
        let c = g.chars().next().unwrap_or(' ');
        let (span, style, shift, tag) = style_at(para, start);
        let style = &style;
        let size = style.size;
        // Ruby
        if let Some(r) = rubies.iter().find(|r| r.base.start == start && r.base.end > start) {
            let mut j = i;
            while j < graphemes.len() && graphemes[j].0 < r.base.end {
                j += 1;
            }
            // Choose the font and look per character for base characters too
            let inner = build_units(fonts, para, opts, r.base.clone(), false);
            let mut base = Vec::with_capacity(inner.len());
            let mut bw = 0.0;
            for (k, u) in inner.iter().enumerate() {
                bw += if k == 0 { u.aki_before } else { glue_between(&inner[k - 1], u, rules).natural };
                base.push((bw, u.clone()));
                bw += u.width;
            }
            bw += inner.last().map_or(0.0, |u| u.aki_after);
            let latin = |c: char| matches!(rules.classify(c), Class::Latin | Class::Space);
            let latin = rules.center_latin_ruby && !r.text.is_empty() && r.text.chars().all(latin);
            let font = pick_font(fonts, style, r.text.chars().next().unwrap_or('あ'), latin);
            let rsize = size * opts.ruby_scale;
            let mut ruby_glyphs = shape(&fonts.fonts[font], &r.text, rsize, &rules.language);
            let rw = glyphs_width(&ruby_glyphs);
            let width = bw.max(if latin { rw + rsize * 0.25 } else { rw });
            if latin {
                ruby_glyphs.iter_mut().for_each(|g| g.x += (width - rw) / 2.0);
            } else {
                ruby_glyphs = spread(ruby_glyphs, width);
            }
            spread_base(&mut base, width - bw);
            // Spaces at the ends of the base text are not treated as spaces that disappear at a line end or
            // as spaces between words (the characters and the reading would disappear too)
            let solid = |c: Option<Class>| c.filter(|c| *c != Class::Space).unwrap_or(Class::Ideographic);
            units.push(Unit {
                bytes: r.base.clone(),
                first: solid(inner.first().map(|u| u.first)),
                last: solid(inner.last().map(|u| u.last)),
                font,
                width,
                glyph_shift: 0.0,
                glyphs: Vec::new(),
                aki_before: 0.0,
                aki_after: 0.0,
                lead: 0.0,
                no_start: inner.first().is_some_and(|u| u.no_start),
                no_end: inner.last().is_some_and(|u| u.no_end),
                ruby: Some(RubyUnit { font, size: rsize, tag: r.tag, glyphs: ruby_glyphs }),
                base,
                split: false,
                attached: false,
                object: None,
                em: size,
                shift,
                tag,
            });
            i = j;
            continue;
        }
        let kind = kinds[i];
        let class = kind.class;
        // Something in the line
        if class == Class::Object
            && let Some((oi, o)) = para.objects.iter().enumerate().find(|(_, o)| o.at == start)
        {
            units.push(Unit {
                bytes: start..start + g.len(),
                first: Class::Object,
                last: Class::Object,
                font: style.latin_font,
                width: o.width,
                glyph_shift: 0.0,
                glyphs: Vec::new(),
                aki_before: 0.0,
                aki_after: 0.0,
                lead: 0.0,
                no_start: false,
                no_end: false,
                ruby: None,
                base: Vec::new(),
                split: false,
                attached: false,
                object: Some(oi),
                em: size,
                shift,
                tag,
            });
            i += 1;
            continue;
        }
        // Latin word
        if class == Class::Latin {
            let mut j = i;
            while j < graphemes.len() {
                if kinds[j].class != Class::Latin || style_at(para, graphemes[j].0).0 != span || rubies.iter().any(|r| r.base.start == graphemes[j].0) {
                    break;
                }
                j += 1;
            }
            let end = graphemes.get(j).map(|g| g.0).unwrap_or(text.len());
            let word = &text[start..end];
            let font = pick_font(fonts, style, c, true);
            let mut glyphs = shape(&fonts.fonts[font], word, size, &rules.language);
            if word.contains('’') {
                narrow_apostrophes(&fonts.fonts[font], &mut glyphs, size);
            }
            units.push(Unit {
                bytes: start..end,
                first: Class::Latin,
                last: Class::Latin,
                font,
                width: glyphs_width(&glyphs),
                glyph_shift: 0.0,
                glyphs,
                aki_before: 0.0,
                aki_after: 0.0,
                lead: 0.0,
                no_start: starts_with_closing(word),
                no_end: word.ends_with(OPENING),
                ruby: None,
                base: Vec::new(),
                split: false,
                attached: false,
                object: None,
                em: size,
                shift,
                tag,
            });
            i = j;
            continue;
        }
        // Inseparable pair
        let mut end_i = i + 1;
        if class == Class::Inseparable && graphemes.get(i + 1).is_some_and(|&(at, n)| n == g && style_at(para, at).0 == span) {
            end_i = i + 2;
        }
        let end = graphemes.get(end_i).map(|g| g.0).unwrap_or(text.len());
        let s = &text[start..end];
        let font = pick_font(fonts, style, c, c.is_ascii());
        // No font has a glyph for tabs (a box symbol would appear), so lay it out as a space of 2 characters
        let tab = s == "\t";
        let mut glyphs = shape(&fonts.fonts[font], if tab { " " } else { s }, size, &rules.language);
        if let Some(g) = glyphs.last_mut().filter(|_| tab) {
            g.advance = size * 2.0;
        }
        let dash = matches!(c, '—' | '―');
        if dash && i >= dashes.end {
            let more = graphemes[i..].iter().take_while(|&&(at, n)| n == g && style_at(para, at).0 == span).count();
            dashes = i..i + more;
        }
        let long = dash && dashes.len() > 2;
        if dash && dashes.len() > 1 {
            let pad = long || class != Class::Inseparable || rules.pair_width == 0.0;
            join_dashes(&fonts.fonts[font], &mut glyphs, size, i - dashes.start, dashes.len(), pad);
        }
        let adv = glyphs_width(&glyphs);
        let mut unit = Unit { shift, tag, ..simple_unit(start..end, kind, s, font, adv, size, glyphs, rules) };
        if long {
            // Centering every 2 characters in a fixed width leaves a gap between the pairs
            (unit.width, unit.glyph_shift) = (adv, 0.0);
            // Not split into 2+1 and so on at the end of a line. Long runs, like rules, are split
            unit.no_start |= i > dashes.start && dashes.len() <= 8;
        }
        units.push(unit);
        i = end_i;
    }
    units
}

/// The left and right edges of the visible part of the glyphs (x within the run of glyphs).
fn ink(font: &Font, g: &ShapedGlyph, size: f32) -> Option<(f32, f32)> {
    let face = FontRef::from_index(&font.data, font.index).ok()?;
    let r = face.glyph_metrics(Size::unscaled(), LocationRef::default()).bounds(u32::from(g.id).into())?;
    Some((g.x + r.x_min * size / font.upem, g.x + r.x_max * size / font.upem))
}

/// In fonts that leave a gap between the lines of consecutive dashes (SimSun, Yu Mincho and so on), moves
/// them together until they overlap a little. `glyphs` start at number `at` of the `count` characters in a
/// row. With `pad`, half of the space is added at each end of the run (with 2 characters, they are centered
/// without changing the width).
fn join_dashes(font: &Font, glyphs: &mut [ShapedGlyph], size: f32, at: usize, count: usize, pad: bool) {
    let mut moved = 0.0;
    for (i, g) in glyphs.iter_mut().enumerate() {
        g.x += moved;
        let Some((left, right)) = ink(font, g, size) else { return };
        let over = g.advance - (right - left) + size * 0.02;
        if over <= 0.0 || g.text.graphemes(true).nth(1).is_some() {
            return;
        }
        let (first, last) = (at + i == 0, at + i + 1 == count);
        if pad && first {
            g.x += over / 2.0;
            g.advance += over / 2.0;
            moved += over / 2.0;
        }
        if !last {
            g.advance -= over;
            moved -= over;
        } else if pad {
            g.advance += over / 2.0;
        }
    }
}

/// Whether a run of the same dash is split between two units.
fn one_dash(a: &Unit, b: &Unit) -> bool {
    let (Some(x), Some(y)) = (a.glyphs.last(), b.glyphs.first()) else { return false };
    x.text == y.text && x.text.starts_with(['—', '―'])
}

/// In fonts where the glyph of ’ in an English word has a gap (SimSun, Noto Serif SC, BIZ UDPMincho and so
/// on), tightens the space around it.
fn narrow_apostrophes(font: &Font, glyphs: &mut [ShapedGlyph], size: f32) {
    let side = size * 0.06;
    let mut cut = 0.0;
    for g in glyphs {
        g.x -= cut;
        if g.text == "’"
            && let Some((left, right)) = ink(font, g, size)
            && g.advance - (right - g.x) > size * 0.2
        {
            let width = right - left + side * 2.0;
            let start = g.x;
            g.x -= left - start - side;
            cut += g.advance - width;
            g.advance = width;
        }
    }
}

/// Unit of one character (or two that must not be split). Punctuation is treated as "half em + space" only if
/// its glyph is full width (1em).
#[expect(clippy::too_many_arguments)]
fn simple_unit(bytes: Range<usize>, kind: Kind, text: &str, font: FontId, adv: f32, size: f32, glyphs: Vec<ShapedGlyph>, rules: &Rules) -> Unit {
    let class = kind.class;
    // Pairs of characters, and dashes where one character takes the width of two
    let pair = class == Class::Inseparable && (text == "⸺" || text.graphemes(true).nth(1).is_some());
    let full = (adv - size).abs() < size * 0.02;
    let (width, shift, before, after) = match class {
        Class::Open if full => (size * 0.5, -size * 0.5, size * 0.5, 0.0),
        Class::Close | Class::Comma | Class::Stop if full => (size * 0.5, 0.0, 0.0, size * 0.5),
        Class::Middle if rules.middle_any_width => (size * 0.5, (size * 0.5 - adv) / 2.0, 0.0, 0.0),
        Class::Inseparable if pair && rules.pair_width > 0.0 => (size * rules.pair_width, (size * rules.pair_width - adv) / 2.0, 0.0, 0.0),
        Class::Middle if full => (size * 0.5, -size * 0.25, size * 0.25, size * 0.25),
        _ => (adv, 0.0, 0.0, 0.0),
    };
    // For narrow glyphs (fonts whose characters have different widths, such as BIZ UDPMincho), no space is
    // added or removed; only kinsoku at line starts and ends is kept
    let narrow = class.is_punct() && !full && !rules.narrow_keeps_rules;
    let (no_start, no_end) = (narrow && class::forbids_line_start(class, true), narrow && class::forbids_line_end(class));
    let class = if narrow { Class::FullSymbol } else { class };
    Unit {
        bytes,
        first: class,
        last: class,
        font,
        width,
        glyph_shift: shift,
        glyphs,
        aki_before: before,
        aki_after: after,
        lead: if class == Class::Open && rules.trim_open_at_line_start { 0.0 } else { before },
        no_start: no_start || kind.no_start && class != Class::SmallKana,
        no_end: no_end || kind.no_end,
        ruby: None,
        base: Vec::new(),
        split: false,
        attached: false,
        object: None,
        em: size,
        shift: 0.0,
        tag: 0,
    }
}

/// Widens the base characters 1:2:1 by the missing width `extra`.
fn spread_base(base: &mut [(f32, Unit)], extra: f32) {
    if extra <= 0.01 {
        return;
    }
    let count = |u: &Unit| u.glyphs.iter().filter(|g| g.advance > 0.0).count().max(1);
    let d = extra / base.iter().map(|(_, u)| count(u)).sum::<usize>().max(1) as f32;
    let mut shift = d / 2.0;
    for (x, u) in base {
        *x += shift;
        let n = count(u);
        let mut inner = 0.0;
        for g in &mut u.glyphs {
            g.x += inner;
            if g.advance > 0.0 {
                inner += d;
            }
        }
        shift += d * n as f32;
    }
}

/// Divides a run of Western text that does not fit on one line (such as a URL): after `/`, `.`, `-` and the
/// like, and if it is still too long, at each character. `head` is the width of the indent at the start of
/// the paragraph; the first word has that much less room.
fn split_long(fonts: &FontSet, text: &str, units: Vec<Unit>, measure: f32, head: f32, language: &str) -> Vec<Unit> {
    let mut out = Vec::with_capacity(units.len());
    let first = indent(&units);
    for (k, u) in units.into_iter().enumerate() {
        let measure = if k == first { measure - head } else { measure };
        if u.first != Class::Latin || u.ruby.is_some() || u.width <= measure + 0.01 {
            out.push(u);
            continue;
        }
        let word = &text[u.bytes.clone()];
        let mut push = |range: Range<usize>, first: bool| {
            let glyphs = shape(&fonts.fonts[u.font], &word[range.clone()], u.em, language);
            let bytes = u.bytes.start + range.start..u.bytes.start + range.end;
            out.push(Unit { bytes, width: glyphs_width(&glyphs), glyphs, split: !first || u.split, ..u.clone() });
        };
        let mut from = 0;
        for piece in word.split_inclusive(['/', '.', '-', '_', '?', '&', '=']) {
            let end = from + piece.len();
            if glyphs_width(&shape(&fonts.fonts[u.font], piece, u.em, language)) <= measure {
                push(from..end, from == 0);
            } else {
                for (i, g) in piece.grapheme_indices(true) {
                    push(from + i..from + i + g.len(), from + i == 0);
                }
            }
            from = end;
        }
    }
    out
}

/// Splits ruby that does not fit on one line, halving both base characters and reading. `None` if there is
/// nothing to split.
fn split_ruby(para: &Paragraph, units: &[Unit], measure: f32) -> Option<Paragraph> {
    let long = |r: &&Ruby| units.iter().any(|u| u.ruby.is_some() && u.bytes == r.base && u.width > measure + 0.01);
    let at = para.ruby.iter().position(|r| long(&r) && para.text[r.base.clone()].graphemes(true).nth(1).is_some())?;
    let half = |s: &str| {
        let g: Vec<usize> = s.grapheme_indices(true).map(|x| x.0).collect();
        g.get(g.len().div_ceil(2)).copied().unwrap_or(s.len())
    };
    let mut p = para.clone();
    let r = p.ruby[at].clone();
    let (b, t) = (r.base.start + half(&para.text[r.base.clone()]), half(&r.text));
    p.ruby[at] = Ruby { base: r.base.start..b, text: r.text[..t].to_string(), tag: r.tag };
    p.ruby.insert(at + 1, Ruby { base: b..r.base.end, text: r.text[t..].to_string(), tag: r.tag });
    Some(p)
}

/// Distributes glyphs 1:2:1 over `width` (for the shorter of ruby and base characters).
fn spread(mut glyphs: Vec<ShapedGlyph>, width: f32) -> Vec<ShapedGlyph> {
    let w = glyphs_width(&glyphs);
    let n = glyphs.iter().filter(|g| g.advance > 0.0).count().max(1) as f32;
    let extra = width - w;
    if extra <= 0.01 {
        return glyphs;
    }
    let d = extra / n;
    let mut shift = d / 2.0;
    for g in &mut glyphs {
        g.x += shift;
        if g.advance > 0.0 {
            shift += d;
        }
    }
    glyphs
}

// ---------------------------------------------------------------------------
// Spacing between units

/// Space between units a and b (natural amount, minimum, maximum).
#[derive(Debug, Clone, Copy, Default)]
struct Glue {
    natural: f32,
    /// Amount that can be shrunk (spaces of punctuation).
    shrink_punct: f32,
    /// Amount that can be shrunk (between Japanese and Latin text, and between Latin words).
    shrink_space: f32,
    /// Amount that can be stretched (between Japanese and Latin text, and between Latin words).
    stretch_space: f32,
    /// Whether it takes part in the even distribution of character spacing.
    inter_char: bool,
    /// Where a single word was split (not stretched).
    joined: bool,
}

fn glue_between(a: &Unit, b: &Unit, rules: &Rules) -> Glue {
    if b.attached {
        // When numbers follow each other, leaves a little space so that they do not look like one number
        let natural = if a.attached { b.em * 0.25 } else { 0.0 };
        return Glue { joined: true, natural, ..Glue::default() };
    }
    if a.attached && b.first != Class::Space {
        // A Latin "." and the like stay attached to the number (not spread by justification either)
        let inter_char = !matches!(b.first, Class::Latin | Class::Object);
        return Glue { natural: b.aki_before, inter_char, ..Glue::default() };
    }
    if b.split {
        return Glue { joined: true, ..Glue::default() };
    }
    let em = a.em.max(b.em);
    // Things in lines are treated the same as Latin text (spacing next to Japanese text). A thing next to a
    // Latin word takes no part in character spacing
    let lat = |c: Class| if c == Class::Object { Class::Latin } else { c };
    let (a, b) = (
        &Unit { last: lat(a.last), ..a.clone() },
        &Unit { first: lat(b.first), ..b.clone() },
    );
    // Spaces between Latin words are units, so there is 0 before and after a space
    if a.last == Class::Space || b.first == Class::Space {
        return Glue::default();
    }
    // The space between consecutive dashes is not spread by justification either (the line would break)
    let mut g = Glue { inter_char: !one_dash(a, b), ..Glue::default() };
    // Space of punctuation
    let after = a.aki_after;
    let before = b.aki_before;
    let aki = if a.last.is_closing() && (b.first.is_closing() || b.first == Class::Middle) {
        // 「。」」「」、」: drop the space after the first punctuation mark
        before
    } else if a.last == Class::Open && b.first == Class::Open {
        // 「「『」: drop the space before the second opening bracket
        0.0
    } else {
        after.max(before)
    };
    if aki > 0.0 {
        g.natural = aki;
        // The space after a full stop is not shrunk within a line (order of priority in jlreq)
        let fixed = if a.last == Class::Stop && !rules.stop_shrinks_in_line { a.aki_after.min(aki) } else { 0.0 };
        g.shrink_punct = aki - fixed;
        g.inter_char = false;
        return g;
    }
    // Between Japanese and Latin text (Japanese characters without punctuation spacing)
    let latin_cjk =
        (a.last == Class::Latin && b.first.is_cjk_letter()) || (a.last.is_cjk_letter() && b.first == Class::Latin);
    if latin_cjk {
        let [natural, min, max] = rules.latin_space;
        g.natural = em * natural;
        g.shrink_space = em * (natural - min);
        g.stretch_space = em * (max - natural);
        g.inter_char = false;
        return g;
    }
    if a.last == Class::Latin && b.first == Class::Latin {
        // Consecutive Latin words (separated by symbols and so on). They take no part in character spacing
        g.inter_char = false;
    }
    g
}

fn space_glue(units: &[Unit], k: usize) -> (f32, f32, f32) {
    // A space between Western words: natural width, shrink, stretch. A space at the start of a paragraph is
    // an indent, so its width does not change
    let w = units[k].width;
    if k < indent(units) { (w, 0.0, 0.0) } else { (w, w * 0.25, w * 0.5) }
}

// ---------------------------------------------------------------------------
// Line breaking

struct LineSpan {
    start: usize,
    end: usize,
    forced: bool,
}

/// Natural width of the range [s, e) as one line, and the largest amount it can be shrunk by.
fn measure_range(units: &[Unit], glues: &[Glue], s: usize, e: usize) -> (f32, f32) {
    let (s, e) = trim_spaces(units, s, e);
    if s >= e {
        return (0.0, 0.0);
    }
    let mut w = 0.0;
    let mut shrink = 0.0;
    for k in s..e {
        let u = &units[k];
        if u.first == Class::Space {
            let (n, sh, _) = space_glue(units, k);
            w += n;
            shrink += sh;
        } else {
            w += u.width;
        }
        if k + 1 < e {
            let g = &glues[k];
            w += g.natural;
            shrink += g.shrink_punct + g.shrink_space;
        }
    }
    // The space before an opening bracket at the start of a line is kept (full width) or dropped, depending
    // on the rules. The space after closing brackets and the like at the end of a line is dropped
    w += units[s].lead;
    (w, shrink)
}

/// Removes the spaces at the start and the end of a line. A space at the start of the paragraph is an indent,
/// so it stays.
fn trim_spaces(units: &[Unit], mut s: usize, mut e: usize) -> (usize, usize) {
    while s > 0 && s < e && units[s].first == Class::Space {
        s += 1;
    }
    while e > s && units[e - 1].first == Class::Space {
        e -= 1;
    }
    (s, e)
}

/// The number of spaces at the start of the paragraph. They are an indent, so they are not removed, nor
/// stretched when the lines are justified.
fn indent(units: &[Unit]) -> usize {
    units.iter().take_while(|u| u.first == Class::Space).count()
}

/// Half-width opening brackets. When a Western word ends with one, it is not put at the end of a line.
const OPENING: [char; 3] = ['(', '[', '{'];

/// Whether a Western word begins with a half-width sign that is not put at the start of a line. A period
/// followed by letters, as in `.NET`, does not count as such a sign.
fn starts_with_closing(word: &str) -> bool {
    let mut c = word.chars();
    match c.next() {
        Some(')' | ']' | '}') => true,
        Some(',' | '.' | '!' | '?' | ':' | ';') => !c.next().is_some_and(char::is_alphanumeric),
        _ => false,
    }
}

/// Whether the line may be broken at position e (between units e-1 and e).
fn can_break(units: &[Unit], e: usize, strict: bool) -> bool {
    if e == 0 || e >= units.len() {
        return true;
    }
    let (a, b) = (&units[e - 1], &units[e]);
    if b.attached {
        return false;
    }
    if a.first == Class::Space || b.first == Class::Space {
        return true;
    }
    if b.split {
        return true;
    }
    // A Latin word divided into two units where the look changes is not split in the middle
    if a.last == Class::Latin && b.first == Class::Latin {
        return false;
    }
    !(class::forbids_line_end(a.last) || a.no_end || class::forbids_line_start(b.first, strict) || b.no_start)
}

fn break_lines(units: &[Unit], glues: &[Glue], measure: f32, strict: bool) -> Vec<LineSpan> {
    let n = units.len();
    let head = indent(units);
    let mut lines = Vec::new();
    let mut s = 0;
    while s < n {
        while s > 0 && s < n && units[s].first == Class::Space {
            s += 1;
        }
        if s >= n {
            break;
        }
        // The last position that fits at natural width
        let mut fit = s;
        for e in s + 1..=n {
            if measure_range(units, glues, s, e).0 <= measure + 0.01 {
                fit = e;
            } else {
                break;
            }
        }
        if fit == n {
            lines.push(LineSpan { start: s, end: n, forced: false });
            break;
        }
        // If a break is allowed where the natural width fits, break there
        let mut chosen = (fit > s.max(head) && can_break(units, fit, strict)).then_some(fit);
        // Squeezing in: does it fit when shrunk up to the first allowed break after fit
        if chosen.is_none()
            && let Some(e) = (fit + 1..=n).find(|&e| can_break(units, e, strict)) {
            let (w, shrink) = measure_range(units, glues, s, e);
            if w - shrink <= measure + 0.01 {
                chosen = Some(e);
            }
        }
        // Pushing out: the last place at or before fit where it can be divided (does not make a line of only
        // the indent)
        if chosen.is_none() {
            chosen = (s.max(head) + 1..=fit).rev().find(|&e| can_break(units, e, strict));
        }
        match chosen {
            Some(e) => {
                lines.push(LineSpan { start: s, end: e, forced: false });
                s = e;
            }
            None => {
                // Kinsoku cannot be kept (long Latin text and so on). Break where it fits
                let e = fit.max(s.max(head) + 1).min(n);
                lines.push(LineSpan { start: s, end: e, forced: true });
                s = e;
            }
        }
    }
    if lines.is_empty() {
        lines.push(LineSpan { start: 0, end: 0, forced: false });
    }
    lines
}

// ---------------------------------------------------------------------------
// Line adjustment and placement

fn set_line(
    units: &[Unit],
    glues: &[Glue],
    span: &LineSpan,
    measure: f32,
    justify: bool,
    para_text: &str,
    rules: &Rules,
) -> Line {
    let (s, e) = trim_spaces(units, span.start, span.end);
    let mut line = Line {
        text: String::new(),
        runs: Vec::new(),
        width: 0.0,
        adjustment: 0.0,
        has_ruby: false,
        forced: span.forced,
        objects: Vec::new(),
        object_ascent: 0.0,
        object_descent: 0.0,
        stops: Vec::new(),
    };
    if s >= e {
        return line;
    }
    line.text = para_text[units[s].bytes.start..units[e - 1].bytes.end].to_string();
    let (natural, _) = measure_range(units, glues, s, e);
    let mut excess = measure - natural;
    if !justify && excess > 0.0 {
        excess = 0.0;
    }
    // The actual amount of each space
    let mut gaps: Vec<f32> = (s..e.saturating_sub(1)).map(|k| glues[k].natural).collect();
    let mut spaces: Vec<(usize, f32)> =
        (s..e).filter(|&k| units[k].first == Class::Space).map(|k| (k, space_glue(units, k).0)).collect();
    if excess < 0.0 {
        let mut need = -excess;
        // 1. Spaces of punctuation
        let cap: f32 = (s..e - 1).map(|k| glues[k].shrink_punct).sum();
        if cap > 0.0 {
            let r = (need / cap).min(1.0);
            for (i, k) in (s..e - 1).enumerate() {
                gaps[i] -= glues[k].shrink_punct * r;
            }
            need -= cap * r;
        }
        // 2. Between Japanese and Latin text, and between Latin words
        if need > 0.001 {
            let cap: f32 = (s..e - 1).map(|k| glues[k].shrink_space).sum::<f32>()
                + spaces.iter().map(|&(k, _)| space_glue(units, k).1).sum::<f32>();
            if cap > 0.0 {
                let r = (need / cap).min(1.0);
                for (i, k) in (s..e - 1).enumerate() {
                    gaps[i] -= glues[k].shrink_space * r;
                }
                for sp in &mut spaces {
                    sp.1 -= space_glue(units, sp.0).1 * r;
                }
            }
        }
    } else if excess > 0.0 {
        let mut left = excess;
        let head = indent(units);
        // 1. Between Japanese and Latin text, and between Latin words
        let cap: f32 = (s..e - 1).map(|k| glues[k].stretch_space).sum::<f32>()
            + spaces.iter().map(|&(k, _)| space_glue(units, k).2).sum::<f32>();
        if cap > 0.0 {
            let r = (left / cap).min(1.0);
            for (i, k) in (s..e - 1).enumerate() {
                gaps[i] += glues[k].stretch_space * r;
            }
            for sp in &mut spaces {
                sp.1 += space_glue(units, sp.0).2 * r;
            }
            left -= cap * r;
        }
        // 2. Character spacing (even distribution)
        if left > 0.001 {
            let indent = if rules.keep_indent { units[s..e].iter().take_while(|u| &para_text[u.bytes.clone()] == "\u{3000}").count() } else { 0 };
            let open = |k: usize| glues[k].inter_char && k >= (s + indent).max(head);
            let n = (s..e - 1).filter(|&k| open(k)).count();
            if n > 0 {
                let d = left / n as f32;
                for (i, k) in (s..e - 1).enumerate() {
                    if open(k) {
                        gaps[i] += d;
                    }
                }
            } else if spaces.iter().any(|sp| sp.0 >= head) {
                let d = left / spaces.iter().filter(|sp| sp.0 >= head).count() as f32;
                for sp in spaces.iter_mut().filter(|sp| sp.0 >= head) {
                    sp.1 += d;
                }
            } else {
                // Character spacing cannot be stretched (a line with only Latin text and punctuation, for
                // example). Divide equally among all spaces except where a word was split
                let open = |k: &usize| !glues[*k].joined && *k >= head;
                let d = left / (s..e - 1).filter(open).count().max(1) as f32;
                for k in (s..e - 1).filter(open) {
                    gaps[k - s] += d;
                }
            }
        }
    }
    line.adjustment = gaps.iter().zip(s..).map(|(g, k)| g - glues[k].natural).sum::<f32>()
        + spaces.iter().map(|&(k, w)| w - space_glue(units, k).0).sum::<f32>();

    // Placement
    let mut x = units[s].lead;
    for k in s..e {
        let u = &units[k];
        if u.base.is_empty() {
            push_stops(&mut line.stops, u, x);
        } else {
            u.base.iter().for_each(|(at, b)| push_stops(&mut line.stops, b, x + at));
        }
        if u.first == Class::Space {
            let w = spaces.iter().find(|sp| sp.0 == k).map(|sp| sp.1).unwrap_or(u.width);
            // Place spaces as glyphs too (so that words do not run together on text extraction)
            push_glyphs(&mut line, u, &u.glyphs, x);
            x += w;
        } else if let Some(oi) = u.object {
            line.objects.push((oi, x));
            x += u.width;
        } else {
            push_glyphs(&mut line, u, &u.glyphs, x + u.glyph_shift);
            for (at, b) in &u.base {
                match b.object {
                    Some(oi) => line.objects.push((oi, x + at)),
                    None => push_glyphs(&mut line, b, &b.glyphs, x + at + b.glyph_shift),
                }
            }
            if let Some(r) = &u.ruby {
                line.has_ruby = true;
                // The baseline of ruby is where it touches the top of the em box of the base characters (the
                // caller decides y)
                line.runs.push(GlyphRun { font: r.font, size: r.size, baseline: -1.0, shift: 0.0, tag: r.tag, glyphs: place(&r.glyphs, x) });
            }
            x += u.width;
        }
        if k + 1 < e {
            x += gaps[k - s];
        }
    }
    line.width = x;
    line
}

fn place(glyphs: &[ShapedGlyph], x: f32) -> Vec<PlacedGlyph> {
    glyphs.iter().map(|g| PlacedGlyph { id: g.id, x: x + g.x, text: g.text.clone(), advance: g.advance }).collect()
}

/// Adds the places of the characters when the unit `u` is placed at `x`.
fn push_stops(stops: &mut Vec<Stop>, u: &Unit, x: f32) {
    let first = stops.len();
    let mut at = u.bytes.start;
    for g in u.glyphs.iter().filter(|g| !g.text.is_empty()) {
        let left = if stops.len() == first { x } else { x + g.x };
        if let Some(prev) = stops[first..].last_mut() {
            prev.width = left - prev.x;
        }
        stops.push(Stop { at, x: left, width: 0.0 });
        at += g.text.len();
    }
    if stops.len() == first {
        stops.push(Stop { at, x, width: 0.0 });
    }
    if let Some(last) = stops.last_mut() {
        last.width = x + u.width - last.x;
    }
}

/// Adds glyphs of the text to the line. `baseline` is a provisional value (0 = text, -1 = ruby), replaced
/// when placed on the page.
fn push_glyphs(line: &mut Line, u: &Unit, glyphs: &[ShapedGlyph], x: f32) {
    if glyphs.is_empty() {
        return;
    }
    let placed = place(glyphs, x);
    // Split where it crosses an inline object
    let object = line.objects.last().map_or(f32::MIN, |o| o.1);
    match line.runs.last_mut() {
        Some(r)
            if r.font == u.font
                && (r.size - u.em).abs() < 0.001
                && r.baseline == 0.0
                && r.shift == u.shift
                && r.tag == u.tag
                && r.glyphs.last().is_some_and(|g| g.x >= object) =>
        {
            r.glyphs.extend(placed);
        }
        _ => line.runs.push(GlyphRun { font: u.font, size: u.em, baseline: 0.0, shift: u.shift, tag: u.tag, glyphs: placed }),
    }
}

/// Lays out one paragraph, divided into lines. `measure` is the line length (pt, without the indent).
pub fn layout_paragraph(fonts: &FontSet, para: &Paragraph, measure: f32, opts: &Options) -> Vec<Line> {
    let mut units = build_units(fonts, para, opts, 0..para.text.len(), true);
    for s in para.spans.iter().filter(|s| s.note.is_some()) {
        if let Some(u) = units.iter_mut().find(|u| u.bytes.start == s.range.start) {
            u.attached = true;
        }
    }
    if let Some(p) = split_ruby(para, &units, measure) {
        return layout_paragraph(fonts, &p, measure, opts);
    }
    // The indent takes at most half of the line, so that a narrow place does not get a line of only the
    // indent
    let mut room = measure / 2.0;
    let head = units.iter().take_while(|u| u.first == Class::Space && { room -= u.width; room >= 0.0 }).count();
    units.drain(head..indent(&units));
    let head: f32 = units[..head].iter().map(|u| u.width).sum();
    let units = split_long(fonts, &para.text, units, measure, head, &opts.rules.language);
    if units.is_empty() {
        return vec![Line {
            text: String::new(),
            runs: Vec::new(),
            width: 0.0,
            adjustment: 0.0,
            has_ruby: false,
            forced: false,
            objects: Vec::new(),
            object_ascent: 0.0,
            object_descent: 0.0,
            stops: vec![Stop { at: 0, x: 0.0, width: 0.0 }],
        }];
    }
    let glues: Vec<Glue> = units.windows(2).map(|w| glue_between(&w[0], &w[1], &opts.rules)).collect();
    let spans = break_lines(&units, &glues, measure, opts.strict);
    let last = spans.len() - 1;
    spans
        .iter()
        .enumerate()
        .map(|(i, sp)| {
            let mut l = set_line(&units, &glues, sp, measure, para.style.justify && i != last, &para.text, &opts.rules);
            for &(oi, _) in &l.objects {
                l.object_ascent = l.object_ascent.max(para.objects[oi].ascent);
                l.object_descent = l.object_descent.max(para.objects[oi].descent);
            }
            l
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Placing lines and pagination

/// Result of placing lines on a page.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedLine {
    pub runs: Vec<GlyphRun>,
    /// Things in lines (number, x, y of the baseline).
    pub objects: Vec<(usize, f32, f32)>,
    /// Height taken by the line (line spacing + the addition for ruby).
    pub height: f32,
    pub baseline: f32,
}

/// Places glyphs in page coordinates, given the top `y` of the line (top of the line spacing) and the left
/// end `x0`.
///
/// `at_top` tells whether it is at the start of the text area (no line before it). Only when ruby does not
/// fit between the lines is the line moved down by that much.
pub fn place_line(
    fonts: &FontSet,
    line: &Line,
    style: &ParaStyle,
    opts: &Options,
    x0: f32,
    y: f32,
    at_top: bool,
) -> PlacedLine {
    let size = style.text.size;
    let cjk = &fonts.fonts[style.text.cjk_font];
    let half_leading = (style.line_height - size) / 2.0;
    let ruby_h = size * opts.ruby_scale;
    let room = if at_top { half_leading } else { style.line_height - size };
    let mut extra = if line.has_ruby { (ruby_h - room).max(0.0) } else { 0.0 };
    // How far things in the line stick out above and below the em box of the characters
    extra = extra.max(line.object_ascent - cjk.ascent * size - room);
    let extra_below = (line.object_descent - (1.0 - cjk.ascent) * size - half_leading).max(0.0);
    let baseline = y + extra + half_leading + cjk.ascent * size;
    let ruby_baseline = baseline - cjk.ascent * size - (1.0 - cjk.ascent) * ruby_h;
    let runs = line
        .runs
        .iter()
        .map(|r| GlyphRun {
            font: r.font,
            size: r.size,
            baseline: if r.baseline < 0.0 { ruby_baseline } else { baseline - r.shift },
            shift: r.shift,
            tag: r.tag,
            glyphs: r.glyphs.iter().map(|g| PlacedGlyph { x: g.x + x0, ..g.clone() }).collect(),
        })
        .collect();
    let objects = line.objects.iter().map(|&(i, x)| (i, x + x0, baseline)).collect();
    PlacedLine { runs, objects, height: extra + style.line_height + extra_below, baseline }
}

/// Adds placed things to the list of the page.
fn push_objects(pg: &mut Page, para: &Paragraph, objects: &[(usize, f32, f32)]) {
    pg.objects.extend(objects.iter().map(|&(i, x, baseline)| PlacedObject { tag: para.objects[i].tag, x, baseline }));
}

/// Width of a string laid out as one line (for measuring heading numbers, list marks and so on).
pub fn measure_text(fonts: &FontSet, text: &str, style: &TextStyle) -> f32 {
    let para = Paragraph {
        id: None,
        text: text.to_string(),
        spans: Vec::new(),
        ruby: Vec::new(),
        objects: vec![],
        marker: None,
        style: ParaStyle {
            text: *style,
            line_height: style.size,
            space_before: 0.0,
            space_after: 0.0,
            left_indent: 0.0,
            justify: false,
            keep_with_next: false,
            center: false,
        },
    };
    layout_paragraph(fonts, &para, f32::MAX / 4.0, &Options::default())[0].width
}

/// Adds the places of the characters of a line to the list of the page. Call it after adding the ID of the
/// paragraph to the page.
fn push_spots(pg: &mut Page, para: &Paragraph, line: &Line, x0: f32, y: f32, height: f32) {
    if para.id.is_none() {
        return;
    }
    let block = pg.block_ids.len() - 1;
    pg.spots.extend(line.stops.iter().map(|s| Spot { block, at: s.at, x: x0 + s.x, width: s.width, y, height }));
}

/// Something stacked vertically.
#[derive(Debug, Clone, PartialEq)]
pub enum Flow {
    Paragraph(Paragraph),
    Table(Table),
    /// Starts the next item on a new page.
    PageBreak,
}

/// Something laid out.
enum Built<'a> {
    Lines(&'a Paragraph, Vec<Line>),
    Table(&'a Table, table::Sheet<'a>),
    PageBreak,
}

/// Lays out a sequence of paragraphs and divides it into pages.
pub fn layout(fonts: &FontSet, paras: &[Paragraph], page: &PageSpec, opts: &Options) -> Vec<Page> {
    let flow: Vec<Flow> = paras.iter().cloned().map(Flow::Paragraph).collect();
    layout_flow(fonts, &flow, page, opts)
}

/// Lays out a sequence of paragraphs and tables and divides it into pages.
pub fn layout_flow(fonts: &FontSet, flow: &[Flow], page: &PageSpec, opts: &Options) -> Vec<Page> {
    let mut pages = Vec::new();
    layout_flow_each(fonts, flow, page, opts, |p| {
        pages.push(p);
        true
    });
    pages
}

/// Lays out like [`layout_flow`] and passes pages one at a time as they are finished. Stops when `emit`
/// returns false.
pub fn layout_flow_each(fonts: &FontSet, flow: &[Flow], page: &PageSpec, opts: &Options, emit: impl FnMut(Page) -> bool) {
    layout_notes_each(fonts, flow, &Notes::default(), page, opts, emit);
}

/// Lays out in the same way as [`layout_flow_each`], and places footnotes at the bottom of the page that has
/// their number ([`Span::note`]).
pub fn layout_notes_each(fonts: &FontSet, flow: &[Flow], notes: &Notes, page: &PageSpec, opts: &Options, mut emit: impl FnMut(Page) -> bool) {
    // A heading is placed by looking at the height of the next thing, so proceed while laying out one ahead
    let mut blocks = flow
        .iter()
        .map(|f| match f {
            Flow::Paragraph(p) => {
                Built::Lines(p, layout_paragraph(fonts, p, page.measure() - p.style.left_indent, opts))
            }
            Flow::Table(t) => Built::Table(t, t.sheet(fonts, page.measure(), opts)),
            Flow::PageBreak => Built::PageBreak,
        })
        .peekable();
    let bottom = page.height - page.margin_bottom;
    let mut foot = notes::Foot::new(fonts, notes, page, opts);
    let mut pages = vec![foot.first_page()];
    let mut y = page.margin_top;
    let mut at_top = true;
    while let Some(built) = blocks.next() {
        // Pass on the finished pages (the last one still receives more)
        while pages.len() > 1 {
            if !emit(pages.remove(0)) {
                return;
            }
        }
        let (p, lines) = match &built {
            Built::Lines(p, lines) => (*p, lines),
            Built::PageBreak => {
                foot.turn(&mut pages);
                y = page.margin_top;
                at_top = true;
                continue;
            }
            Built::Table(t, sheet) => {
                if !at_top {
                    y += t.space_before;
                }
                let area = (page.margin_top, bottom);
                y = sheet.paginate(fonts, opts, page.margin_left, y, area, at_top, &mut pages, &mut foot);
                y += t.space_after;
                at_top = false;
                continue;
            }
        };
        let st = &p.style;
        if !at_top {
            y += st.space_before;
            // A heading goes on the same page as up to the 2nd line of the next paragraph (if the next item
            // starts on a new page, there is no way to do so)
            if st.keep_with_next && !matches!(blocks.peek(), Some(Built::PageBreak)) {
                // A line grows taller by the things in it (display math, pictures)
                let tall = |l: &Line, st: &ParaStyle| st.line_height.max(l.object_ascent + l.object_descent);
                let mut h: f32 = lines.iter().map(|l| tall(l, st)).sum();
                h += match blocks.peek() {
                    Some(Built::Lines(np, nl)) => {
                        st.space_after + np.style.space_before + nl.iter().take(2).map(|l| tall(l, &np.style)).sum::<f32>()
                    }
                    Some(Built::Table(t, s)) => st.space_after + t.space_before + s.first_height(),
                    Some(Built::PageBreak) | None => 0.0,
                };
                // So that the footnotes of a heading and of the next line fit on the same page too
                let mut with = notes::refs(p, lines);
                if let Some(Built::Lines(np, nl)) = blocks.peek() {
                    with.extend(notes::refs(np, &nl[..nl.len().min(2)]));
                }
                if y + h > bottom - foot.grown(&with) {
                    foot.turn(&mut pages);
                    y = page.margin_top;
                    at_top = true;
                }
            }
        }
        let x0 = page.margin_left + st.left_indent;
        for (li, line) in lines.iter().enumerate() {
            let measure = page.measure() - st.left_indent;
            let x0 = if st.center { x0 + ((measure - line.width) / 2.0).max(0.0) } else { x0 };
            let mut placed = place_line(fonts, line, st, opts, x0, y, at_top);
            let here = notes::refs(p, std::slice::from_ref(line));
            if y + placed.height > bottom - foot.wanted(&here, placed.height) + 0.01 && !at_top {
                foot.turn(&mut pages);
                y = page.margin_top;
                at_top = true;
                placed = place_line(fonts, line, st, opts, x0, y, at_top);
            }
            foot.add(&here, bottom - y - placed.height);
            let pg = pages.last_mut().expect("page");
            if let Some(id) = &p.id
                && pg.block_ids.last() != Some(id)
            {
                pg.block_ids.push(id.clone());
            }
            if li == 0
                && let Some(m) = &p.marker
            {
                let mp = Paragraph { text: m.clone(), spans: Vec::new(), ruby: Vec::new(), objects: vec![], marker: None, id: None, style: st.clone() };
                let ml = layout_paragraph(fonts, &mp, f32::MAX / 4.0, opts);
                let mx = x0 - ml[0].width - st.text.size * 0.5;
                pg.push_line(place_line(fonts, &ml[0], st, opts, mx, y, at_top), true);
            }
            push_objects(pg, p, &placed.objects);
            push_spots(pg, p, line, x0, y, placed.height);
            y += placed.height;
            pg.push_line(placed, li == 0);
            at_top = false;
        }
        y += st.space_after;
    }
    foot.finish(&mut pages);
    for p in pages {
        if !emit(p) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EM: f32 = 10.0;

    /// Makes units without a font (1em for Japanese characters, 0.5em per Latin character, 0.25em for a
    /// space).
    fn units(text: &str) -> Vec<Unit> {
        units_by(text, &Rules::default(), "")
    }

    /// The characters in `narrow` are given glyphs 0.35em wide in this font.
    fn units_by(text: &str, rules: &Rules, narrow: &str) -> Vec<Unit> {
        let mut out = Vec::new();
        let g: Vec<(usize, &str)> = text.grapheme_indices(true).collect();
        let kinds = rules.kinds(&g);
        let mut i = 0;
        while i < g.len() {
            let (start, s) = g[i];
            let class = kinds[i].class;
            if class == Class::Latin {
                let mut j = i;
                while j < g.len() && kinds[j].class == Class::Latin {
                    j += 1;
                }
                let end = g.get(j).map(|x| x.0).unwrap_or(text.len());
                let w = (j - i) as f32 * EM * 0.5;
                let word = &text[start..end];
                let glyphs = Vec::new();
                out.push(Unit { no_start: starts_with_closing(word), no_end: word.ends_with(OPENING), ..simple_unit(start..end, kinds[i], word, 0, w, EM, glyphs, rules) });
                i = j;
                continue;
            }
            let mut j = i + 1;
            if class == Class::Inseparable && g.get(i + 1).is_some_and(|x| x.1 == s) {
                j = i + 2;
            }
            let end = g.get(j).map(|x| x.0).unwrap_or(text.len());
            let adv = match class {
                Class::Space => EM * 0.25,
                Class::Inseparable => EM * (j - i) as f32,
                _ if narrow.contains(s) => EM * 0.35,
                _ => EM,
            };
            out.push(simple_unit(start..end, kinds[i], &text[start..end], 0, adv, EM, Vec::new(), rules));
            i = j;
        }
        out
    }

    fn lines(text: &str, measure_em: f32) -> Vec<Line> {
        lines_by(text, measure_em, &Rules::default(), "")
    }

    fn lines_by(text: &str, measure_em: f32, rules: &Rules, narrow: &str) -> Vec<Line> {
        let u = units_by(text, rules, narrow);
        let glues: Vec<Glue> = u.windows(2).map(|w| glue_between(&w[0], &w[1], rules)).collect();
        let spans = break_lines(&u, &glues, measure_em * EM, true);
        let last = spans.len() - 1;
        spans.iter().enumerate().map(|(i, sp)| set_line(&u, &glues, sp, measure_em * EM, i != last, text, rules)).collect()
    }

    fn glue(text: &str) -> f32 {
        let u = units(text);
        assert_eq!(u.len(), 2, "{text}");
        glue_between(&u[0], &u[1], &Rules::default()).natural / EM
    }

    #[test]
    fn objects_do_not_join_marks() {
        let got: Vec<_> = letters("か\u{3099}\u{fffc}\u{3099}い\u{fffc}").collect();
        assert_eq!(got, [(0, "か\u{3099}"), (6, "\u{fffc}"), (9, "\u{3099}"), (12, "い"), (15, "\u{fffc}")]);
    }

    /// Half-width spaces at the start of a paragraph stay as an indent (such as program examples). Their
    /// width does not change when the lines are justified.
    #[test]
    fn leading_spaces_are_an_indent() {
        let l = lines("    let x = 1;", 20.0);
        assert_eq!(l[0].text, "    let x = 1;");
        assert_eq!(l[0].stops[4].x, EM, "空白 4 つ分");
        // A space at the start of a wrapped line disappears as before
        let l = lines("  あいう えおかき", 4.0);
        assert_eq!(l.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["  あいう", "えおかき"]);
        let l = lines("  ab cd ef gh", 4.2);
        assert_eq!((l[0].text.as_str(), l[0].stops[2].x), ("  ab cd ef", EM * 0.5));
        assert!((l[0].width - 42.0).abs() < 0.01, "{}", l[0].width);
        // Does not make a line of only the indent
        assert_eq!(lines("  abcdefgh ij", 4.2)[0].text, "  abcdefgh");
        assert_eq!(lines("    ", 4.0)[0].text, "");
    }

    /// Half-width brackets and punctuation follow the rules for the start and the end of a line too.
    #[test]
    fn half_width_punctuation_keeps_the_rules() {
        assert!(starts_with_closing(")") && starts_with_closing("),") && starts_with_closing(".") && starts_with_closing("?)"));
        assert!(!starts_with_closing(".NET") && !starts_with_closing("a)") && !starts_with_closing("(a)"));
        assert_eq!(lines("ヘッダとの比較)と", 7.0)[0].text, "ヘッダとの比");
        assert_eq!(lines("クレート(使い方)", 4.8)[0].text, "クレート");
        assert_eq!(lines("あいうえ.NETの", 4.2)[0].text, "あいうえ");
    }

    #[test]
    fn punctuation_spacing() {
        // Full stop + closing bracket: drop the space after the full stop (half + half = 1em)
        assert_eq!(glue("。」"), 0.0);
        // Closing bracket + opening bracket: half an em
        assert_eq!(glue("」「"), 0.5);
        // Comma + opening bracket: half an em
        assert_eq!(glue("、「"), 0.5);
        // Consecutive opening brackets: no space
        assert_eq!(glue("「『"), 0.0);
        // Kanji + opening bracket: half an em before the opening bracket
        assert_eq!(glue("字「"), 0.5);
        // A quarter em between Japanese and Latin text. None next to brackets, punctuation and full-width
        // spaces
        assert_eq!(glue("字A"), 0.25);
        assert_eq!(glue("A字"), 0.25);
        assert_eq!(glue("（A"), 0.0);
        assert_eq!(glue("A、"), 0.0);
        assert_eq!(glue("　A"), 0.0);
        assert_eq!(glue("→A"), 0.0);
    }

    #[test]
    fn line_end_punctuation_has_no_trailing_space() {
        // 「あいう。」 is 3 characters + half + half = 4em (the space after the full stop is dropped)
        let l = &lines("あいう。」", 10.0)[0];
        assert!((l.width - 4.0 * EM).abs() < 0.01, "{}", l.width);
        // An opening bracket at the start of a line is full width (keeps the half em before it)
        let l = &lines("「あ", 10.0)[0];
        assert!((l.width - 2.0 * EM).abs() < 0.01, "{}", l.width);
    }

    #[test]
    fn kinsoku_and_justification() {
        let text = "「吾輩は猫である。」名前はまだ無い。どこで生れたか、とんと見当がつかぬ。ちょっとしたキャッシュ、ジャッジ――時々……です。LenpitsuはRustで書かれ、MCP（Model Context Protocol）経由で読み書きできる。";
        for m in 6..=30 {
            let ls = lines(text, m as f32);
            let n = ls.len();
            for (i, l) in ls.iter().enumerate() {
                // Lists here the characters that cannot be placed, without using the table of the
                // implementation
                let first = l.text.chars().next().unwrap();
                let last = l.text.chars().last().unwrap();
                assert!(!"」）】、。，．・：；？！ゝ々ーぁぃぅぇぉっゃゅょァィゥェォッャュョ".contains(first), "行長 {m}: 行頭禁則 {}", l.text);
                assert!(!"「（【".contains(last), "行長 {m}: 行末禁則 {}", l.text);
                assert!(!l.forced, "行長 {m}: 強制分割 {}", l.text);
                // A line with a single Latin word has nowhere to stretch, so it is not justified
                let one_word = l.text.chars().all(|c| c.is_ascii_alphabetic());
                if i + 1 < n && !one_word {
                    assert!((l.width - m as f32 * EM).abs() < 0.01, "行長 {m}: 幅 {} {}", l.width, l.text);
                } else {
                    assert!(l.width <= m as f32 * EM + 0.01);
                }
            }
            // Must not be split
            assert!(ls.iter().all(|l| !l.text.ends_with('―') || l.text.ends_with("――")), "行長 {m}");
        }
    }

    /// Tries the characters that cannot start a line one by one, at a length that would bring each to the
    /// start of a line.
    #[test]
    fn each_forbidden_letter_stays_off_the_line_start() {
        for c in "」』）］｝〉》】〕、。，．・：；？！ヽヾゝゞ々〻ーぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ".chars() {
            let ls = lines(&format!("亜亜亜亜亜{c}亜亜亜"), 5.0);
            assert!(ls.len() > 1 && ls.iter().all(|l| !l.text.starts_with(c)), "{c}");
        }
        for c in "「『（［｛〈《【〔".chars() {
            let ls = lines(&format!("亜亜亜亜{c}亜亜亜"), 5.0);
            assert!(ls.len() > 1 && ls.iter().all(|l| !l.text.ends_with(c)), "{c}");
        }
    }

    #[test]
    fn prefers_natural_break_then_pull_in() {
        // If exactly 5 characters fit and the next is an ordinary character, break there without shrinking
        let ls = lines("あいうえおかきくけこ", 5.0);
        assert_eq!(ls[0].text, "あいうえお");
        assert_eq!(ls[0].adjustment, 0.0);
        // Where a comma would start a line, shrink the space of the comma to squeeze it in (it fits if the
        // half em after 「、」 is shrunk)
        let ls = lines("あい、うえお。かき", 6.0);
        assert_eq!(ls[0].text, "あい、うえお。");
        assert!(ls[0].adjustment < 0.0);
    }

    #[test]
    fn push_out_when_pull_in_impossible() {
        // If an opening bracket would end the line, push it out and stretch the character spacing to justify
        let ls = lines("あいうえ「かき」くけこ", 5.0);
        assert_eq!(ls[0].text, "あいうえ");
        assert!(ls[0].adjustment > 0.0);
    }

    #[test]
    fn latin_word_split_by_style_is_not_broken() {
        // Even if the look changes in the middle of "Lenpitsu" and makes two units, there is no break between
        // them
        let mut u = units("あLenpitsu");
        let word = u.pop().unwrap();
        let mid = word.bytes.start + 3;
        for r in [word.bytes.start..mid, mid..word.bytes.end] {
            let w = r.len() as f32 * EM * 0.5;
            let kind = Kind { class: Class::Latin, no_start: false, no_end: false };
            u.push(simple_unit(r, kind, "x", 0, w, EM, Vec::new(), &Rules::default()));
        }
        assert!(can_break(&u, 1, true));
        assert!(!can_break(&u, 2, true));
    }

    fn chinese() -> Rules {
        Rules {
            language: "zh-Hans".into(),
            open: "“‘《（".into(),
            close: "”’》）".into(),
            comma: "，、；：".into(),
            stop: "。".into(),
            middle: "·".into(),
            no_start: "–～％／".into(),
            no_end: "￥／".into(),
            inseparable: "—…⸺".into(),
            exclam_space: true,
            middle_any_width: true,
            narrow_keeps_rules: true,
            trim_open_at_line_start: true,
            pair_width: 2.0,
            latin_apostrophe: true,
            lone_slash: true,
            keep_indent: true,
            center_latin_ruby: true,
            ..Rules::default()
        }
    }

    #[test]
    fn chinese_widths() {
        for (text, want) in [
            ("他说：“你好。”", 6.5),
            ("爱因斯坦·罗森", 6.5),
            ("他——走了", 5.0),
            ("他⸺走了", 5.0),
            ("真的！！", 3.0),
            ("真的？", 2.5),
            ("“你”", 2.0),
            ("和/或", 3.0),
            // Latin letters are 0.5em each. There is no space after ’, and none between a number and ％ either
            ("don’t", 2.5),
            ("50％", 2.0),
            ("￥50", 2.0),
        ] {
            for narrow in ["", "·"] {
                let l = &lines_by(text, 50.0, &chinese(), narrow)[0];
                assert!((l.width / EM - want).abs() < 0.001, "{text}: {}", l.width / EM);
            }
        }
        assert_eq!(units_by("don’t", &chinese(), "").len(), 1);
        // A single dash is a connecting mark
        assert_eq!(units_by("上海—北京", &chinese(), "")[2].last, Class::NoStart);
        // The glyph of a middle dot is at the center of half an em, whatever its width
        let shift = |narrow| units_by("·", &chinese(), narrow)[0].glyph_shift / EM;
        assert!((shift("") + 0.25).abs() < 0.001 && (shift("·") - 0.075).abs() < 0.001);
    }

    #[test]
    fn chinese_kinsoku() {
        for narrow in ["", "“”‘’·"] {
            for c in "”’》）；：，、。？！·～％–—/".chars() {
                let ls = lines_by(&format!("字字字字字{c}字字字"), 5.0, &chinese(), narrow);
                assert!(ls.len() > 1 && ls.iter().all(|l| !l.text.starts_with(c)), "{c} {narrow}");
            }
            for c in "“‘《（￥/".chars() {
                let ls = lines_by(&format!("字字字字{c}字字字"), 5.0, &chinese(), narrow);
                assert!(ls.len() > 1 && ls.iter().all(|l| !l.text.ends_with(c)), "{c} {narrow}");
            }
        }
        // Two dashes in a row are not separated, but can start a line
        let ls = lines_by("字字字字——字字", 5.0, &chinese(), "");
        assert_eq!(ls[1].text, "——字字");
    }

    /// Full-width spaces at the start of a paragraph stay 2 characters wide even when justified.
    #[test]
    fn indent_is_not_stretched() {
        let text = "\u{3000}\u{3000}字字《字字字》字字字字字";
        let at = |r: &Rules| lines_by(text, 5.0, r, "")[0].stops[2].x / EM;
        assert!((at(&chinese()) - 2.0).abs() < 0.001, "{}", at(&chinese()));
        let japanese = lines("\u{3000}\u{3000}字字「字字字", 5.0);
        assert!(japanese[0].stops[2].x / EM > 2.1, "日本語の組み方は変えていない");
    }

    /// Checks that the Japanese layout (line breaks and character positions) has not changed unnoticed. The
    /// only changes since 0.3.1 are ’ in English words and 「——」.
    #[test]
    fn japanese_layout_is_unchanged() {
        let text = "「吾輩は猫である。」名前はまだ無い……、という（『本』・〈章〉）——と――を：；で分け、don’t や A·B の‘引用’“符”、50％／￥100、〜や～も！？\u{3000}\u{3000}和/或は Lenpitsu の word で、ちょっとキャッシュ⸺だ。々ゝ※→①は？！！";
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for m in 4..=40 {
            for l in lines(text, m as f32) {
                let stops: Vec<(usize, i32)> = l.stops.iter().map(|s| (s.at, (s.x * 100.0).round() as i32)).collect();
                for b in format!("{} {} {:.2} {:.2} {stops:?}", l.text, l.forced, l.width, l.adjustment).bytes() {
                    h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
                }
            }
        }
        assert_eq!(h, 14_368_103_641_294_958_830);
    }

    #[test]
    fn non_strict_allows_small_kana_at_line_start() {
        assert!(class::forbids_line_start(Class::SmallKana, true));
        assert!(!class::forbids_line_start(Class::SmallKana, false));
        assert!(class::forbids_line_start(Rules::default().classify('々'), false));
    }
}
