//! Things placed within lines of text: math and furigana.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use egui::{Color32, Mesh, Painter, Pos2, Rect, Stroke, pos2, vec2};
use parley::{Affinity, Cursor, FontData, FontFamily, InlineBox, Layout, LineHeight, PositionedLayoutItem, StyleProperty, VerticalAlign};
use pw_model::{MarkKind, OBJECT, text};
use suushiki::{MathBox, MathItem};

use super::{Canvas, INK, LayoutKey};
use crate::atlas::{GlyphAtlas, Synth};

/// Font data, and its number in the collection.
pub type FontFile = (Arc<Vec<u8>>, u32);

/// Fonts used on screen (the caller chooses the same ones as the layout and passes them).
#[derive(Clone, Default)]
pub struct CanvasFonts {
    /// Family names for body and headings. `None` uses the default of the widget.
    pub body: Option<String>,
    pub heading: Option<String>,
    /// The math font and the font for words inside math (data, and number in the collection).
    pub math: Option<FontFile>,
    pub math_text: Option<FontFile>,
    /// Files of the fonts added to Lenpitsu.
    pub added: Vec<PathBuf>,
}

impl PartialEq for CanvasFonts {
    fn eq(&self, o: &Self) -> bool {
        let same = |a: &Option<FontFile>, b: &Option<FontFile>| match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(&a.0, &b.0) && a.1 == b.1,
            (None, None) => true,
            _ => false,
        };
        self.body == o.body && self.heading == o.heading && self.added == o.added && same(&self.math, &o.math) && same(&self.math_text, &o.math_text)
    }
}

/// The object to edit on double-click or Enter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenObject {
    /// Math (paragraph, and character position).
    Math(pw_model::BlockId, usize),
    /// Furigana (paragraph, and range of the base characters).
    Ruby(pw_model::BlockId, Range<usize>),
    /// Description of a picture.
    Picture(pw_model::BlockId),
    /// A footnote (paragraph and character position).
    Footnote(pw_model::BlockId, usize),
}

/// The font that draws math glyphs.
#[derive(Clone)]
pub(super) struct MathFonts {
    data: FontFile,
    math: FontData,
    text: Option<(FontFile, FontData)>,
}

pub(super) fn font_data(d: &FontFile) -> FontData {
    let shared: Arc<dyn AsRef<[u8]> + Send + Sync> = d.0.clone();
    FontData::new(parley::fontique::Blob::new(shared), d.1)
}

/// Setting that uses the glyph shapes for the language of the document (so that the page and the writing view
/// have the same shapes).
pub(super) fn locale(t: &pw_export::typeset::Typeset) -> StyleProperty<'static, Color32> {
    StyleProperty::Locale(parley::Language::parse(t.shaping_language()).ok())
}

/// The drawing of an object placed in a line.
pub(super) enum Object {
    Math(MathBox),
    /// Math that cannot be typeset (the LaTeX is shown as is).
    Raw(Box<Layout<Color32>>),
    /// The number of a footnote, how far it is raised, and the space after it.
    Note(Box<Layout<Color32>>, f32, f32),
}

/// Size of footnote numbers (relative to the text), how far they are raised, their color, and the width that
/// can be clicked.
const NOTE: f32 = 0.65;
const NOTE_RISE: f32 = 0.36;
pub(super) const NOTE_COLOR: Color32 = Color32::from_rgb(0x2F, 0x43, 0xA3);
pub(super) const NOTE_HIT: f32 = 12.0;

impl Object {
    fn size(&self) -> (f32, f32, f32) {
        match self {
            Object::Math(b) => (b.width, b.ascent, b.descent),
            Object::Raw(l) => {
                let base = l.lines().next().map_or(0.0, |x| x.metrics().baseline);
                (l.width(), base, l.height() - base)
            }
            Object::Note(l, rise, gap) => {
                let base = l.lines().next().map_or(0.0, |x| x.metrics().baseline);
                (l.width() + rise * 0.12 + gap, base + rise, 0.0)
            }
        }
    }
}

/// One line of furigana.
pub(super) struct Reading {
    /// Range of the base characters (graphemes).
    pub base: Range<usize>,
    /// Area for the reading (the origin is the top left of the paragraph).
    pub rect: Rect,
    layout: Layout<Color32>,
    /// Space added between characters, and the starting x.
    gap: f32,
    x: f32,
}

#[cfg(test)]
impl Reading {
    pub fn layout(&self) -> &Layout<Color32> {
        &self.layout
    }
}

/// Size of furigana (relative to the base characters).
const RUBY: f32 = 0.5;

impl Canvas {
    /// Sets the fonts used on screen. Lays out again only if they changed.
    pub fn set_fonts(&mut self, f: CanvasFonts) {
        if f == self.fonts {
            return;
        }
        if f.added != self.fonts.added {
            self.fcx = parley::FontContext::new();
            for p in &f.added {
                if let Ok(d) = std::fs::read(p) {
                    self.fcx.collection.register_fonts(parley::fontique::Blob::from(d), None);
                }
            }
        }
        self.math = f.math.as_ref().map(|m| MathFonts {
            data: m.clone(),
            math: font_data(m),
            text: f.math_text.as_ref().map(|t| (t.clone(), font_data(t))),
        });
        self.fonts = f;
        self.cache.clear();
        self.toc.forget();
    }

    /// Family list of a paragraph (in CSS notation).
    pub(super) fn family(&self, kind: pw_model::BlockKind) -> String {
        // Table headings use the heading font too, as in the layout
        let heading = matches!(kind, pw_model::BlockKind::Heading(_)) || kind.toc().is_some_and(|t| t.title || t.depth == 1) || kind.cell().is_some_and(|c| c.header);
        let out = &self.typeset.output;
        let (base, rest) = if heading { (&self.fonts.heading, &out.editor_sans) } else { (&self.fonts.body, &out.editor_serif) };
        let mut names: Vec<_> = base.iter().map(|f| quote(f)).collect();
        names.push(rest.clone());
        // Adds the same substitute fonts as typesetting, for Chinese characters missing from the fonts of
        // this language (such as simplified characters in a Japanese document). Symbols and emoji are left to
        // parley, so only fonts used for the body text of Japanese or Chinese
        let text_font = |n: &&String| pw_export::typeset::all().iter().filter(|t| !t.fonts.coverage.is_ascii()).any(|t| t.fonts.serif.contains(n) || t.fonts.sans.contains(n));
        names.extend(self.typeset.fonts.fallback.iter().filter(text_font).map(|f| quote(f)));
        names.join(", ")
    }

    /// Typesets math. Shrinks it if wider than `width`.
    pub fn layout_math(&self, latex: &str, size: f32, display: bool, width: f32) -> Option<MathBox> {
        let f = self.math.as_ref()?;
        let nodes = suushiki::parse(latex).ok()?;
        let mut font = suushiki::MathFont::new(&f.data.0, f.data.1)?;
        if let Some((t, _)) = &f.text {
            font = font.with_text_font(&t.0, t.1);
        }
        let b = font.layout(&nodes, size, display);
        Some(if b.width > width { font.layout(&nodes, size * width / b.width * 0.999, display) } else { b })
    }

    /// Lays out the objects in a paragraph, and returns a list for adding their places to `b`.
    pub(super) fn objects(&mut self, key: &LayoutKey, width: f32) -> Vec<(usize, Object)> {
        if !key.text.contains(OBJECT) {
            return Vec::new();
        }
        let size = self.style(key.kind).size * self.zoom;
        let mut out = Vec::new();
        for (i, g) in text::graphemes(&key.text).iter().enumerate() {
            if !g.starts_with(OBJECT) {
                continue;
            }
            let at = text::byte_offset(&key.text, i).expect("字の位置");
            // The number is in the key used for layout
            let number = key.marks.iter().find_map(|m| match &m.kind {
                MarkKind::Footnote(n) if m.range.contains(&i) => Some(n.clone()),
                _ => None,
            });
            if let Some(n) = number {
                let family = self.family(key.kind);
                let l = self.small_layout_weight(&n, &family, size * NOTE, NOTE_COLOR, 600.0);
                // Numbers added one after another are spaced so that they do not look like one number
                let next = key.marks.iter().any(|m| matches!(m.kind, MarkKind::Footnote(_)) && m.range.contains(&(i + 1)));
                out.push((at, Object::Note(Box::new(l), size * NOTE_RISE, if next { size * 0.2 } else { 0.0 })));
                continue;
            }
            let Some((latex, display)) = key.marks.iter().find_map(|m| match &m.kind {
                MarkKind::Math { latex, display } if m.range.contains(&i) => Some((latex.clone(), *display)),
                _ => None,
            }) else {
                continue;
            };
            let o = match self.layout_math(&latex, size, display, width) {
                Some(m) => Object::Math(m),
                None => {
                    let mut l = self.small_layout(&latex, "monospace", size * 0.85, Color32::from_rgb(0x9B, 0x2A, 0x22));
                    l.break_all_lines(Some(width));
                    Object::Raw(Box::new(l))
                }
            };
            out.push((at, o));
        }
        out
    }

    fn small_layout(&mut self, t: &str, family: &str, size: f32, color: Color32) -> Layout<Color32> {
        self.small_layout_weight(t, family, size, color, 400.0)
    }

    fn small_layout_weight(&mut self, t: &str, family: &str, size: f32, color: Color32, weight: f32) -> Layout<Color32> {
        let mut b = self.lcx.ranged_builder(&mut self.fcx, t, 1.0, false);
        b.push_default(StyleProperty::FontFamily(FontFamily::Source(Cow::Borrowed(family))));
        b.push_default(locale(self.typeset));
        b.push_default(StyleProperty::FontSize(size));
        b.push_default(StyleProperty::FontWeight(parley::FontWeight::new(weight)));
        b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(1.0)));
        b.push_default(StyleProperty::Brush(color));
        let mut l = b.build(shown(t));
        l.break_all_lines(None);
        l
    }

    /// When the furigana is wider than the base characters, the space added after characters (per grapheme
    /// position). Half of the missing width goes after the preceding character, so that the base characters
    /// are centered under the reading.
    pub(super) fn ruby_spacing(&mut self, key: &LayoutKey) -> BTreeMap<usize, f32> {
        let size = self.style(key.kind).size * self.zoom;
        let family = self.family(key.kind);
        let mut out = BTreeMap::new();
        for m in &key.marks {
            let MarkKind::Ruby { text: rt, .. } = &m.kind else { continue };
            let Some(base) = text::slice(&key.text, m.range.clone()) else { continue };
            let want = self.small_layout(rt, &family, size * RUBY, INK).width();
            let have = self.small_layout(base, &family, size, INK).width();
            if want <= have || m.range.is_empty() {
                continue;
            }
            let gap = (want - have) / m.range.len() as f32;
            for i in m.range.clone() {
                *out.entry(i).or_default() += if i + 1 == m.range.end { gap / 2.0 } else { gap };
            }
            // Nothing can go before the start of a paragraph, so shift it to the end
            let side = if m.range.start > 0 { m.range.start - 1 } else { m.range.end - 1 };
            *out.entry(side).or_default() += gap / 2.0;
        }
        out
    }

    /// The part of the space added after a character (negative to tighten) that depends on the glyphs:
    /// consecutive dashes are moved together until the lines join, and ’ in an English word is tightened
    /// after it when the glyph of the font has a gap. The same as the page layout (`yokogumi`).
    pub(super) fn tighten(&mut self, key: &LayoutKey, gaps: &mut BTreeMap<usize, f32>) {
        if !key.text.contains(['—', '―', '’']) {
            return;
        }
        let size = self.style(key.kind).size * self.zoom;
        let base = self.family(key.kind);
        let all = text::graphemes(&key.text);
        let in_words = pw_export::typeset::apostrophes(all.iter().copied());
        for (i, g) in all.iter().enumerate() {
            let dash = matches!(*g, "—" | "―") && all.get(i + 1) == Some(g);
            if !dash && !in_words.contains(&i) {
                continue;
            }
            let font = key.marks.iter().find_map(|m| match &m.kind {
                MarkKind::Font(f) if m.range.contains(&i) => Some(format!("{}, {base}", quote(f))),
                _ => None,
            });
            let l = self.small_layout(g, font.as_deref().unwrap_or(&base), size, INK);
            let Some((left, right, advance)) = glyph_ink(&l) else { continue };
            let cut = if dash { left + advance - right + size * 0.02 } else if advance - right > size * 0.2 { advance - right - size * 0.06 } else { 0.0 };
            if cut > 0.0 {
                *gaps.entry(i).or_default() -= cut;
            }
        }
    }

    /// Places furigana above a laid-out paragraph. When the base characters span lines, the reading is
    /// divided in proportion to the number of base characters.
    pub(super) fn readings(&mut self, key: &LayoutKey, layout: &Layout<Color32>, spacing: &BTreeMap<usize, f32>) -> Vec<Reading> {
        let size = self.style(key.kind).size * self.zoom;
        let family = self.family(key.kind);
        let mut out = Vec::new();
        for m in &key.marks {
            let MarkKind::Ruby { text: rt, .. } = &m.kind else { continue };
            // Range of base characters per line
            let mut parts: Vec<(Range<usize>, f32)> = Vec::new();
            for line in layout.lines() {
                let r = line.text_range();
                let a = text::grapheme_index(&key.text, r.start.min(key.text.len())).max(m.range.start);
                let z = text::grapheme_index(&key.text, r.end.min(key.text.len())).min(m.range.end);
                if a < z {
                    parts.push((a..z, line.metrics().baseline));
                }
            }
            let chars = text::graphemes(rt);
            let total = m.range.len().max(1);
            let mut done = 0;
            for (r, baseline) in parts {
                let to = chars.len() * (r.end - m.range.start) / total;
                let part = chars[done..to].concat();
                let n = to - done;
                done = to;
                if n == 0 {
                    continue;
                }
                let byte = |i| text::byte_offset(&key.text, i).unwrap_or(key.text.len());
                let sel = parley::Selection::new(
                    Cursor::from_byte_index(layout, byte(r.start), Affinity::Downstream),
                    Cursor::from_byte_index(layout, byte(r.end), Affinity::Upstream),
                );
                let Some((bb, _)) = sel.geometry(layout).into_iter().next() else { continue };
                // Width of the characters themselves (excluding the space added after the last one; not
                // excluded at the start of a paragraph)
                let tail = if m.range.start > 0 { spacing.get(&(r.end - 1)).copied().unwrap_or(0.0) } else { 0.0 };
                let (x0, w) = (bb.x0 as f32, (bb.x1 - bb.x0) as f32 - tail);
                let l = self.small_layout(&part, &family, size * RUBY, self.style(key.kind).ink);
                // If the reading is shorter, spread it with a ratio of 2 between characters and 1 at both
                // ends
                let gap = (w - l.width()).max(0.0) / n as f32;
                let x = if gap > 0.0 { x0 + gap / 2.0 } else { x0 + (w - l.width()) / 2.0 };
                let bottom = baseline - size * 0.88;
                let h = size * RUBY;
                out.push(Reading { base: m.range.clone(), rect: Rect::from_min_max(pos2(x0, bottom - h), pos2(x0 + w, bottom)), layout: l, gap, x });
            }
        }
        out
    }

    /// The footnote number under a point (paragraph, character position, rectangle of the number, in text
    /// coordinates).
    pub(super) fn note_at(&self, doc: &pw_model::Document, p: Pos2) -> Option<(pw_model::BlockId, usize, Rect)> {
        if self.composition.block.is_some() {
            return None;
        }
        if self.sheets.on {
            return self.genko_note(doc, p);
        }
        let near = |r: Rect| r.expand2(vec2(((NOTE_HIT - r.width()) / 2.0).max(0.0), 1.0)).contains(p);
        for (i, g) in self.geom.iter().enumerate().filter(|(_, g)| p.y >= g.top && p.y <= g.top + g.height) {
            let (Some(c), Some(b)) = (self.cache.get(&g.id), doc.blocks().get(i)) else { continue };
            if c.key.text != b.text() {
                continue;
            }
            // When numbers are side by side, the nearer one
            let mut found: Option<(f32, usize, Rect)> = None;
            for (at, _) in b.footnotes() {
                let Some(r) = c.grapheme_rects().get(at) else { continue };
                let r = r.translate(vec2(g.x, g.top));
                // The number is only in the upper part of the line
                let r = Rect::from_min_max(r.min, pos2(r.right(), r.top() + r.height() * 0.62));
                let far = (r.center().x - p.x).abs();
                if near(r) && found.is_none_or(|f| far < f.0) {
                    found = Some((far, at, r));
                }
            }
            if let Some((_, at, r)) = found {
                return Some((g.id.clone(), at, r));
            }
        }
        None
    }

    /// When the pointer is on a number, adds a light background and an underline, and shows the text of the
    /// footnote.
    pub(super) fn hover_note(&self, ui: &egui::Ui, resp: &egui::Response, doc: &pw_model::Document) {
        let Some(p) = resp.hover_pos().filter(|_| !resp.dragged()) else { return };
        let origin = self.origin.to_vec2();
        let Some((block, at, r)) = self.note_at(doc, p - origin) else { return };
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        let r = r.translate(origin);
        let painter = ui.painter_at(ui.clip_rect());
        painter.rect_filled(r, 2.0, NOTE_COLOR.gamma_multiply(0.12));
        painter.hline(r.x_range(), r.bottom(), Stroke::new(1.0, NOTE_COLOR));
        let Some(note) = doc.block(&block).and_then(|b| b.footnote_at(at)) else { return };
        resp.clone().on_hover_ui_at_pointer(|ui| {
            let mut job = egui::text::LayoutJob::simple(note.to_string(), egui::FontId::proportional(13.0), ui.visuals().text_color(), 320.0);
            job.wrap.max_rows = 3;
            job.wrap.break_anywhere = false;
            // Passed in the form after layout (left to Label, the width and number of lines would be decided
            // again)
            let galley = ui.painter().layout_job(job);
            ui.add(egui::Label::new(galley));
        });
    }

    /// The object at a point on the screen (math, or the small characters of furigana).
    pub(super) fn object_at(&self, doc: &pw_model::Document, p: Pos2) -> Option<OpenObject> {
        if self.sheets.on {
            return self.genko_object(doc, p);
        }
        for (i, g) in self.geom.iter().enumerate() {
            let Some(c) = self.cache.get(&g.id) else { continue };
            let q = p - vec2(g.x, g.top);
            if let Some(r) = c.readings.iter().find(|r| r.rect.contains(q)) {
                return Some(OpenObject::Ruby(g.id.clone(), r.base.clone()));
            }
            if q.y < 0.0 || q.y > g.height {
                continue;
            }
            let b = doc.blocks().get(i)?;
            if c.objects.is_empty() || c.key.text != b.text() {
                continue;
            }
            for (at, r) in c.grapheme_rects().iter().enumerate() {
                if r.contains(q) && b.math_at(at).is_some() {
                    return Some(OpenObject::Math(g.id.clone(), at));
                }
            }
        }
        None
    }
}

/// The left and right edges of the visible part of one shaped character, and its advance.
fn glyph_ink(l: &Layout<Color32>) -> Option<(f32, f32, f32)> {
    let line = l.lines().next()?;
    let PositionedLayoutItem::GlyphRun(r) = line.items().next()? else { return None };
    let g = r.positioned_glyphs().next()?;
    let font = swash::FontRef::from_index(r.run().font().data.data(), r.run().font().index as usize)?;
    let mut cx = swash::scale::ScaleContext::new();
    let size = r.run().font_size();
    let b = cx.builder(font).size(size).normalized_coords(r.run().normalized_coords().iter().map(|c| c.to_bits())).build().scale_outline(g.id as u16)?.bounds();
    Some((b.min.x, b.max.x, g.advance))
}

/// When a tab is laid out as a space, the space added after it (relative to the character size).
pub(super) const TAB: f32 = 1.5;

/// Text for laying out. No font has a glyph for tabs (a box symbol would appear), so replace them with a
/// space of the same length.
pub(super) fn shown(t: &str) -> Cow<'_, str> {
    if t.contains('\t') { Cow::Owned(t.replace('\t', " ")) } else { Cow::Borrowed(t) }
}

/// Puts a font name in quotes, in CSS notation.
pub(super) fn quote(f: &str) -> String {
    format!("\"{}\"", f.replace(['"', '\\'], ""))
}

/// Specifies a place within a line.
pub(super) fn inline_box(id: usize, at: usize, o: &Object) -> InlineBox {
    let (width, ascent, descent) = o.size();
    InlineBox { id: id as u64, index: at, width, height: ascent + descent, baseline: Some(ascent), vertical_align: VerticalAlign::BASELINE }
}

/// Values fixed while drawing.
pub(super) struct Pen<'a> {
    pub atlas: &'a mut GlyphAtlas,
    pub mesh: &'a mut Mesh,
    pub painter: &'a Painter,
    pub ppp: f32,
}

impl Pen<'_> {
    /// Draws laid-out text. `gap` is the space added per character.
    pub fn text(&mut self, layout: &Layout<Color32>, base: Pos2, gap: f32) {
        let mut n = 0.0;
        for line in layout.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else { continue };
                let r = run.run();
                let synth = Synth::of(r);
                let coords: Vec<i16> = r.normalized_coords().iter().map(|c| c.to_bits()).collect();
                for g in run.positioned_glyphs() {
                    let at = base + vec2(g.x + n * gap, g.y);
                    self.atlas.add_glyph(self.mesh, r.font(), &coords, g.id, r.font_size() * self.ppp, synth, at, self.ppp, run.style().brush);
                    n += 1.0;
                }
            }
        }
    }

    pub fn reading(&mut self, r: &Reading, base: Pos2) {
        self.text(&r.layout, base + vec2(r.x, r.rect.top()), r.gap);
    }

    pub(super) fn object(&mut self, o: &Object, fonts: Option<&MathFonts>, origin: Pos2, color: Color32) {
        match (o, fonts) {
            (Object::Raw(l), _) => {
                let top = l.lines().next().map_or(0.0, |x| x.metrics().baseline);
                self.text(l, origin - vec2(0.0, top), 0.0);
            }
            (Object::Note(l, rise, _), _) => {
                let top = l.lines().next().map_or(0.0, |x| x.metrics().baseline);
                self.text(l, origin - vec2(0.0, top + rise), 0.0);
            }
            (Object::Math(b), Some(f)) => self.math(b, f, origin, color),
            _ => {}
        }
    }

    /// Math. `origin` is the left end of the baseline.
    pub fn math(&mut self, b: &MathBox, f: &MathFonts, origin: Pos2, color: Color32) {
        let synth = Synth::default();
        for it in &b.items {
            match *it {
                MathItem::Glyph { id, x, y, size, text, .. } => {
                    let font = if text { f.text.as_ref().map_or(&f.math, |t| &t.1) } else { &f.math };
                    self.atlas.add_glyph(self.mesh, font, &[], id.into(), size * self.ppp, synth, origin + vec2(x, y), self.ppp, color);
                }
                MathItem::Rule { x, y, w, h } => {
                    let r = Rect::from_min_size(origin + vec2(x, y), vec2(w, h.max(1.0 / self.ppp)));
                    self.painter.rect_filled(r, 0.0, color);
                }
                MathItem::Hole { x, y, w, h } => {
                    let r = Rect::from_min_size(origin + vec2(x, y), vec2(w, h));
                    self.painter.rect_stroke(r, 0.0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
                }
            }
        }
    }
}

/// A widget that draws only math (for the "Result" part of the math window).
#[derive(Default)]
pub struct MathView {
    atlas: GlyphAtlas,
    fonts: Option<MathFonts>,
    source: CanvasFonts,
}

impl MathView {
    pub fn set_fonts(&mut self, f: &CanvasFonts) {
        if *f != self.source {
            self.fonts = f.math.as_ref().map(|m| MathFonts {
                data: m.clone(),
                math: font_data(m),
                text: f.math_text.as_ref().map(|t| (t.clone(), font_data(t))),
            });
            self.source = f.clone();
        }
    }

    /// Whether there is a math font.
    pub fn has_font(&self) -> bool {
        self.fonts.is_some()
    }

    /// Typesets. `None` if there is no math font.
    pub fn layout(&self, nodes: &[suushiki::Node], size: f32, display: bool) -> Option<suushiki::MathBox> {
        let f = self.fonts.as_ref()?;
        let mut font = suushiki::MathFont::new(&f.data.0, f.data.1)?;
        if let Some((t, _)) = &f.text {
            font = font.with_text_font(&t.0, t.1);
        }
        Some(font.layout_with_holes(nodes, size, display))
    }

    /// Draws at the center of `area`. Shrinks if it does not fit. Slots and □ are shown in the color `hole`.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &egui::Ui, area: Rect, nodes: &[suushiki::Node], size: f32, display: bool, color: Color32, hole: Color32) {
        let Some(mut b) = self.layout(nodes, size, display) else { return };
        let k = (area.width() / b.width.max(1.0)).min(area.height() / (b.ascent + b.descent).max(1.0));
        if k < 1.0 {
            let Some(small) = self.layout(nodes, size * k, display) else { return };
            b = small;
        }
        let origin = pos2(area.center().x - b.width / 2.0, area.center().y + (b.ascent - b.descent) / 2.0);
        self.paint(ui, area, b, origin, color, hole);
    }

    /// Draws the typeset formula with the left end of the baseline at `origin`.
    pub fn paint(&mut self, ui: &egui::Ui, area: Rect, mut b: suushiki::MathBox, origin: Pos2, color: Color32, hole: Color32) {
        self.atlas.begin_frame(ui.ctx());
        let Some(f) = self.fonts.clone() else { return };
        let is_hole = |i: &suushiki::MathItem| match i {
            suushiki::MathItem::Hole { .. } => true,
            suushiki::MathItem::Glyph { ch, .. } => *ch == Some('□'),
            suushiki::MathItem::Rule { .. } => false,
        };
        let (empty, rest) = std::mem::take(&mut b.items).into_iter().partition(is_hole);
        let mut mesh = Mesh::default();
        if let Some(t) = self.atlas.texture_id() {
            mesh.texture_id = t;
        }
        let painter = ui.painter_at(area.expand(2.0));
        let ppp = ui.ctx().pixels_per_point();
        for (items, color) in [(rest, color), (empty, hole)] {
            b.items = items;
            Pen { atlas: &mut self.atlas, mesh: &mut mesh, painter: &painter, ppp }.math(&b, &f, origin, color);
        }
        painter.add(egui::Shape::mesh(mesh));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tab does not become a box symbol (a character missing from the font).
    #[test]
    fn a_tab_has_a_glyph() {
        let mut c = Canvas::new(&pw_model::Document::new());
        let family = c.family(pw_model::BlockKind::Paragraph);
        let l = c.small_layout("a\tb", &family, 16.0, INK);
        let ids: Vec<u32> = l
            .lines()
            .flat_map(|x| x.items().collect::<Vec<_>>())
            .filter_map(|i| match i {
                PositionedLayoutItem::GlyphRun(r) => Some(r.positioned_glyphs().map(|g| g.id).collect::<Vec<_>>()),
                _ => None,
            })
            .flatten()
            .collect();
        assert!(ids.len() == 3 && !ids.contains(&0), "{ids:?}");
    }

    /// Simplified characters in a Japanese document, and Japanese characters in a Simplified Chinese
    /// document, do not turn into boxes in the writing view either (on pages, typesetting chooses the
    /// substitute font).
    #[test]
    fn letters_of_the_other_language_have_glyphs() {
        for (tag, s) in [("ja", "他说这们图书馆"), ("zh-Hans", "図書館の働く峠")] {
            let mut d = pw_model::Document::new();
            d.meta.language = tag.into();
            let mut c = Canvas::new(&d);
            c.follow_language(&d);
            for kind in [pw_model::BlockKind::Paragraph, pw_model::BlockKind::Heading(1)] {
                for body in [None, Some("BIZ UDMincho".to_string())] {
                    c.fonts.body = body;
                    let family = c.family(kind);
                    let l = c.small_layout(s, &family, 16.0, INK);
                    for line in l.lines() {
                        for i in line.items() {
                            let PositionedLayoutItem::GlyphRun(r) = i else { continue };
                            assert!(r.positioned_glyphs().all(|g| g.id != 0), "{tag} {s} {family}");
                        }
                    }
                }
            }
        }
    }

    /// Consecutive dashes join into one line, and there is no gap after ’ in an English word (in SimSun both
    /// have full-width glyphs, and the dash has gaps at both ends).
    #[test]
    fn dashes_touch_and_quotes_are_tight() {
        if !std::path::Path::new("C:/Windows/Fonts/simsun.ttc").exists() {
            let ok = std::env::var_os("LENPITSU_SKIP_FONT_TESTS").is_some_and(|v| v == "1");
            assert!(ok, "SimSun がない。飛ばすなら LENPITSU_SKIP_FONT_TESTS=1");
            return;
        }
        for language in ["ja", "en", "zh-Hans"] {
            let mut d = pw_model::Document::new();
            d.meta.language = language.into();
            let mut c = Canvas::new(&d);
            c.follow_language(&d);
            c.set_fonts(CanvasFonts { body: Some("SimSun".into()), ..CanvasFonts::default() });
            let mut xs = |t: &str| {
                let key = LayoutKey { text: t.into(), marks: vec![], kind: pw_model::BlockKind::Paragraph, width: 4000, zoom: 100 };
                let (l, ..) = c.build_layout(&key, 400.0);
                let line = l.lines().next().unwrap();
                let mut out = Vec::new();
                for i in line.items() {
                    let PositionedLayoutItem::GlyphRun(r) = i else { continue };
                    out.extend(r.positioned_glyphs().map(|g| (g.x, r.run().font_size())));
                }
                out
            };
            let x = xs("走——了");
            let size = x[0].1;
            let step = (x[2].0 - x[1].0) / size;
            assert!((0.8..0.99).contains(&step), "{step}");
            assert!(((x[3].0 - x[2].0) / size - 1.0).abs() < 0.01, "2 つ目の後ろは詰めない");
            let x = xs("don’t");
            assert!((x[4].0 - x[3].0) / size < 0.6, "{x:?}");
            for (text, at) in [("rock ’n’ roll", 5), ("rock ’n’ roll", 7), ("students’ books", 8), ("the students’", 12), ("students’の本", 8)] {
                let x = xs(text);
                let next = x.get(at + 1).map_or(0.0, |n| n.0 - x[at].0);
                assert!(next / size < 0.6, "{language} {text}: {x:?}");
            }
            // A closing quotation mark is left as it is
            for (text, at) in [("走’了", 1), ("‘yes’ と", 4), ("‘don’t’ と", 6)] {
                let x = xs(text);
                assert!((x[at + 1].0 - x[at].0) / size > 0.9, "{language} {text}: {x:?}");
            }
        }
    }

    /// Bold text looks bold even with a font that has no bold face (BIZ UDMincho of Windows has weight 500).
    /// Table headings use the heading font, as in the layout.
    #[test]
    fn bold_is_bold_in_every_font() {
        use pw_model::{BlockKind, Mark, MarkKind};
        if !std::path::Path::new("C:/Windows/Fonts/BIZ-UDMinchoM.ttc").exists() {
            // Does not report success without checking anything
            let ok = std::env::var_os("LENPITSU_SKIP_FONT_TESTS").is_some_and(|v| v == "1");
            assert!(ok, "BIZ UD明朝がない。飛ばすなら LENPITSU_SKIP_FONT_TESTS=1");
            return;
        }
        let mut c = Canvas::new(&pw_model::Document::new());
        c.set_fonts(CanvasFonts { body: Some("BIZ UDMincho".into()), heading: Some("BIZ UDGothic".into()), ..CanvasFonts::default() });
        let mut bold = |kind, marks| {
            let key = LayoutKey { text: "太い字".into(), marks, kind, width: 4000, zoom: 100 };
            let (l, ..) = c.build_layout(&key, 400.0);
            let line = l.lines().next().unwrap();
            let Some(PositionedLayoutItem::GlyphRun(r)) = line.items().next() else { panic!() };
            let r = *r.run();
            let font = swash::FontRef::from_index(r.font().data.data(), r.font().index as usize).unwrap();
            (Synth::of(&r).embolden, font.attributes().weight().0 >= 600)
        };
        let head = BlockKind::Cell(pw_model::Cell::new(1, 0, 0, true));
        assert_eq!(bold(BlockKind::Paragraph, vec![]), (false, false));
        assert_eq!(bold(BlockKind::Paragraph, vec![Mark::new(MarkKind::Bold, 0..3)]), (true, false));
        assert_eq!(bold(head, vec![]), (false, true));
        assert_eq!(bold(BlockKind::Heading(1), vec![]), (false, true));
    }

    /// Variable fonts are also drawn in the chosen weight (the default of Noto Serif JP in Windows is the
    /// thinnest, 200).
    #[test]
    fn variable_fonts_are_drawn_at_their_weight() {
        use pw_model::{BlockKind, Mark, MarkKind};
        let Ok(data) = std::fs::read("C:/Windows/Fonts/NotoSerifJP-VF.ttf") else {
            let ok = std::env::var_os("LENPITSU_SKIP_FONT_TESTS").is_some_and(|v| v == "1");
            assert!(ok, "可変フォントの Noto Serif JP がない。飛ばすなら LENPITSU_SKIP_FONT_TESTS=1");
            return;
        };
        let mut c = Canvas::new(&pw_model::Document::new());
        c.set_fonts(CanvasFonts { body: Some("Noto Serif JP".into()), ..CanvasFonts::default() });
        let mut drawn = |marks| {
            let key = LayoutKey { text: "永".into(), marks, kind: BlockKind::Paragraph, width: 4000, zoom: 100 };
            let (l, ..) = c.build_layout(&key, 400.0);
            let line = l.lines().next().unwrap();
            let Some(PositionedLayoutItem::GlyphRun(r)) = line.items().next() else { panic!() };
            let g = r.positioned_glyphs().next().unwrap().id;
            let run = *r.run();
            assert!(!Synth::of(&run).embolden);
            let coords: Vec<i16> = run.normalized_coords().iter().map(|c| c.to_bits()).collect();
            GlyphAtlas::default().ink(run.font(), &coords, g, 200.0, Synth::of(&run))
        };
        let same = |w: u16| {
            let i = pw_page::variable::instance(&data, 0, w).unwrap();
            let f = font_data(&(std::sync::Arc::new(i.data), 0));
            let id = swash::FontRef::from_index(f.data.data(), 0).unwrap().charmap().map('永');
            GlyphAtlas::default().ink(&f, &[], id.into(), 200.0, Synth::default())
        };
        for (marks, w) in [(vec![], 400), (vec![Mark::new(MarkKind::Bold, 0..1)], 700)] {
            let (a, b) = (drawn(marks), same(w));
            assert!((a / b - 1.0).abs() < 0.02, "{w}: {a} {b}");
        }
    }
}
