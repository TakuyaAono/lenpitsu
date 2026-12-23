//! Lays out the syntax tree according to the values of the MATH table of the math font.

use skrifa::charmap::Charmap;
use skrifa::instance::{LocationRef, Size};
use skrifa::metrics::GlyphMetrics;
use skrifa::raw::TableProvider;
use skrifa::raw::tables::math::{
    GlyphPartRecord, MathConstants, MathGlyphConstruction, MathItalicsCorrectionInfo, MathValueRecord, MathVariants, PartFlags,
    StretchAxis,
};
use skrifa::{FontRef, GlyphId, MetadataProvider};

use crate::parse::{Accent, Atom, Node, Variant};
use crate::write::is_hole;
use crate::{MathBox, MathItem};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Display,
    Text,
    Script,
    ScriptScript,
}

#[derive(Debug, Clone, Copy)]
struct Style {
    level: Level,
    cramped: bool,
}

impl Style {
    fn sup(self) -> Style {
        let level = match self.level {
            Level::Display | Level::Text => Level::Script,
            _ => Level::ScriptScript,
        };
        Style { level, cramped: self.cramped }
    }
    fn sub(self) -> Style {
        Style { cramped: true, ..self.sup() }
    }
    fn frac_num(self) -> Style {
        let level = match self.level {
            Level::Display => Level::Text,
            Level::Text => Level::Script,
            _ => Level::ScriptScript,
        };
        Style { level, cramped: self.cramped }
    }
    fn frac_den(self) -> Style {
        Style { cramped: true, ..self.frac_num() }
    }
    fn cramp(self) -> Style {
        Style { cramped: true, ..self }
    }
    fn is_script(self) -> bool {
        matches!(self.level, Level::Script | Level::ScriptScript)
    }
}

pub(crate) struct Ctx<'a> {
    charmap: Charmap<'a>,
    glyphs: GlyphMetrics<'a>,
    c: MathConstants<'a>,
    italics: Option<MathItalicsCorrectionInfo<'a>>,
    variants: Option<MathVariants<'a>>,
    upem: f32,
    size: f32,
    text: Option<TextFont<'a>>,
    holes: bool,
}

/// Font for characters missing from the math font.
struct TextFont<'a> {
    charmap: Charmap<'a>,
    glyphs: GlyphMetrics<'a>,
    upem: f32,
}

impl<'a> Ctx<'a> {
    /// `None` for a font without a MATH table (constants).
    pub(crate) fn new(face: &FontRef<'a>, size: f32) -> Option<Self> {
        let math = face.math().ok()?;
        let c = math.math_constants().ok()?;
        let upem = f32::from(face.head().ok()?.units_per_em());
        if upem == 0.0 {
            return None;
        }
        Some(Self {
            charmap: face.charmap(),
            glyphs: face.glyph_metrics(Size::unscaled(), LocationRef::default()),
            c,
            italics: math.math_glyph_info().ok().and_then(|g| g.math_italics_correction_info()?.ok()),
            variants: math.math_variants().ok(),
            upem,
            size,
            text: None,
            holes: false,
        })
    }

    pub(crate) fn with_text(mut self, font: Option<&FontRef<'a>>) -> Self {
        self.text = font.and_then(|f| {
            let upem = f32::from(f.head().ok()?.units_per_em());
            (upem > 0.0).then(|| TextFont { charmap: f.charmap(), glyphs: f.glyph_metrics(Size::unscaled(), LocationRef::default()), upem })
        });
        self
    }

    pub(crate) fn with_holes(mut self) -> Self {
        self.holes = true;
        self
    }

    /// A character missing from the math font. Becomes a full-width space if the font for words lacks it too.
    fn text_box(&self, ch: char, st: Style) -> MathBox {
        let size = self.style_size(st);
        let found = self.text.as_ref().and_then(|t| Some((t, t.charmap.map(ch).filter(|g| g.to_u32() != 0)?)));
        let Some((t, gid)) = found else {
            return MathBox { width: size, ascent: size * 0.8, descent: size * 0.2, items: Vec::new() };
        };
        let width = t.glyphs.advance_width(gid).unwrap_or(t.upem) * size / t.upem;
        let items = vec![MathItem::Glyph { id: gid.to_u32() as u16, x: 0.0, y: 0.0, size, ch: Some(ch), text: true }];
        MathBox { width, ascent: size * 0.86, descent: size * 0.14, items }
    }

    /// A box for an unfilled place, and the contents otherwise.
    fn slot(&self, n: &Node, st: Style) -> MathBox {
        if !(self.holes && is_hole(n)) {
            return self.node(n, st);
        }
        let em = self.style_size(st);
        let (w, h) = (em * 0.62, em * 0.74);
        MathBox { width: w, ascent: h, descent: 0.0, items: vec![MathItem::Hole { x: 0.0, y: -h, w, h }] }
    }

    fn accent(&self, accent: Accent, body: &Node, st: Style) -> MathBox {
        let mut out = self.slot(body, st);
        let c = &self.c;
        match accent {
            Accent::Overline => {
                let (gap, t) = (self.v(c.overbar_vertical_gap(), st), self.v(c.overbar_rule_thickness(), st));
                let y = -(out.ascent + gap + t);
                out.items.push(MathItem::Rule { x: 0.0, y, w: out.width, h: t });
                out.ascent = -y;
            }
            Accent::Underline => {
                let (gap, t) = (self.v(c.underbar_vertical_gap(), st), self.v(c.underbar_rule_thickness(), st));
                out.items.push(MathItem::Rule { x: 0.0, y: out.descent + gap, w: out.width, h: t });
                out.descent += gap + t;
            }
            _ => {
                // Glyphs of combining characters may have an advance width of 0, so center by the visible
                // extent
                let marks: &[char] = match accent {
                    Accent::Hat => &['\u{302}', 'ˆ', '^'],
                    Accent::Tilde => &['\u{303}', '˜', '~'],
                    Accent::Bar => &['\u{304}', '¯'],
                    Accent::Vec => &['\u{20D7}', '→'],
                    Accent::Dot => &['\u{307}', '˙'],
                    _ => &['\u{308}', '¨'],
                };
                let Some((ch, gid)) = marks.iter().find_map(|m| Some((*m, self.gid(*m)?))) else { return out };
                let Some(b) = self.glyphs.bounds(gid) else { return out };
                let size = self.style_size(st);
                let k = size / self.upem;
                // The top of an italic character leans to the right, so move right by the italic correction
                let slant = match body {
                    Node::Group(l) if l.len() == 1 => self.italic(&l[0], st),
                    n => self.italic(n, st),
                };
                let x = out.width / 2.0 + slant - (b.x_min + b.x_max) / 2.0 * k;
                let base = self.v(c.accent_base_height(), st);
                let up = (out.ascent - base).max(0.0);
                out.items.push(MathItem::Glyph { id: gid.to_u32() as u16, x, y: -up, size, ch: Some(ch), text: false });
                out.ascent = out.ascent.max(up + b.y_max * k);
            }
        }
        out
    }

    fn italic(&self, n: &Node, st: Style) -> f32 {
        match n {
            Node::Char { ch, variant, .. } => self.char_box(*ch, *variant, st).1 / 2.0,
            _ => 0.0,
        }
    }

    /// Height of the axis at body text size (pt).
    pub(crate) fn axis_height(&self) -> f32 {
        self.axis(Style { level: Level::Text, cramped: false })
    }

    fn vertical(&self, gid: GlyphId) -> Option<MathGlyphConstruction<'a>> {
        self.variants.as_ref()?.glyph_construction(gid, StretchAxis::Vertical)
    }

    fn style_size(&self, st: Style) -> f32 {
        match st.level {
            Level::Display | Level::Text => self.size,
            Level::Script => self.size * f32::from(self.c.script_percent_scale_down()) / 100.0,
            Level::ScriptScript => self.size * f32::from(self.c.script_script_percent_scale_down()) / 100.0,
        }
    }

    fn v(&self, m: &MathValueRecord, st: Style) -> f32 {
        f32::from(m.value().to_i16()) / self.upem * self.style_size(st)
    }

    fn units(&self, u: f32, st: Style) -> f32 {
        u / self.upem * self.style_size(st)
    }

    fn axis(&self, st: Style) -> f32 {
        self.v(self.c.axis_height(), st)
    }

    fn gid(&self, ch: char) -> Option<GlyphId> {
        self.charmap.map(ch).filter(|g| g.to_u32() != 0)
    }

    /// Box of one glyph. The 2nd return value is the italic correction.
    fn glyph_box(&self, gid: GlyphId, ch: Option<char>, st: Style) -> (MathBox, f32) {
        let size = self.style_size(st);
        let s = size / self.upem;
        let adv = self.glyphs.advance_width(gid).unwrap_or(0.0) * s;
        let (asc, desc) = match self.glyphs.bounds(gid) {
            Some(b) => (b.y_max * s, -b.y_min * s),
            None => (0.0, 0.0),
        };
        let ic = self.italics.as_ref().and_then(|i| i.correction(gid)).map(|v| v as f32 * s).unwrap_or(0.0);
        let b = MathBox {
            width: adv,
            ascent: asc,
            descent: desc,
            items: vec![MathItem::Glyph { id: gid.to_u32() as u16, x: 0.0, y: 0.0, size, ch, text: false }],
        };
        (b, ic)
    }

    fn char_box(&self, ch: char, variant: Variant, st: Style) -> (MathBox, f32) {
        let mapped = map_variant(ch, variant);
        let gid = match self.gid(mapped) {
            Some(g) => g,
            None => match self.gid(ch) {
                Some(g) => g,
                None => return (self.text_box(ch, st), 0.0),
            },
        };
        self.glyph_box(gid, Some(ch), st)
    }

    /// A vertically stretched glyph (delimiters, radicals, large operators). `target` is the height
    /// (ascent+descent).
    fn stretch_v(&self, ch: char, target: f32, st: Style) -> MathBox {
        let Some(gid) = self.gid(ch) else { return self.char_box(ch, Variant::Upright, st).0 };
        let base = self.glyph_box(gid, Some(ch), st).0;
        if base.ascent + base.descent >= target {
            return base;
        }
        let Some(cons) = self.vertical(gid) else { return base };
        let mut best = base;
        for v in cons.math_glyph_variant_records() {
            let b = self.glyph_box(v.variant_glyph().into(), Some(ch), st).0;
            let h = self.units(f32::from(v.advance_measurement().to_u16()), st);
            best = b;
            if h >= target {
                return best;
            }
        }
        match self.assembly(&cons, ch, target, st) {
            Some(a) => a,
            None => best,
        }
    }

    fn assembly(&self, cons: &MathGlyphConstruction<'_>, ch: char, target: f32, st: Style) -> Option<MathBox> {
        let asm = cons.glyph_assembly()?.ok()?;
        let parts = asm.part_records();
        if parts.is_empty() {
            return None;
        }
        let overlap = f32::from(self.variants.as_ref()?.min_connector_overlap().to_u16());
        let target_u = target / self.style_size(st) * self.upem;
        let mut repeat = 0usize;
        let seq = |r: usize| -> Vec<GlyphPartRecord> {
            parts
                .iter()
                .flat_map(|p| std::iter::repeat_n(*p, if p.part_flags().contains(PartFlags::EXTENDER_FLAG) { r } else { 1 }))
                .collect()
        };
        let total = |s: &[GlyphPartRecord]| -> f32 {
            s.iter().map(|p| f32::from(p.full_advance().to_u16())).sum::<f32>() - overlap * (s.len().saturating_sub(1)) as f32
        };
        while total(&seq(repeat)) < target_u && repeat < 200 {
            repeat += 1;
        }
        let s = seq(repeat);
        // Absorb the excess length in the overlap of the joints (the overlap never exceeds the length of the
        // connectors)
        let n_joints = s.len().saturating_sub(1) as f32;
        let excess = (total(&s) - target_u).max(0.0);
        let max_extra = s
            .windows(2)
            .map(|w| f32::from(w[0].end_connector_length().to_u16().min(w[1].start_connector_length().to_u16())) - overlap)
            .fold(f32::MAX, f32::min)
            .max(0.0);
        let extra = if n_joints > 0.0 { (excess / n_joints).min(max_extra) } else { 0.0 };
        let size = self.style_size(st);
        let k = size / self.upem;
        let mut items = Vec::new();
        let mut offset = 0.0f32; // Position from the bottom (font units, upward)
        let mut top = f32::MIN;
        let mut bottom = f32::MAX;
        let mut width = 0.0f32;
        for (i, p) in s.iter().enumerate() {
            let gid = GlyphId::from(p.glyph_id());
            if let Some(b) = self.glyphs.bounds(gid) {
                top = top.max(offset + b.y_max);
                bottom = bottom.min(offset + b.y_min);
            }
            width = width.max(self.glyphs.advance_width(gid).unwrap_or(0.0));
            items.push(MathItem::Glyph { id: p.glyph_id().to_u16(), x: 0.0, y: -offset * k, size, ch: (i == 0).then_some(ch), text: false });
            offset += f32::from(p.full_advance().to_u16()) - overlap - extra;
        }
        Some(MathBox { width: width * k, ascent: top * k, descent: -bottom * k, items })
    }

    /// Centers a box on the math axis.
    fn center_on_axis(&self, mut b: MathBox, st: Style) -> MathBox {
        let shift = (b.ascent - b.descent) / 2.0 - self.axis(st);
        b.shift(0.0, shift);
        b
    }

    fn atom_of(n: &Node) -> Option<Atom> {
        Some(match n {
            Node::Char { atom, .. } => *atom,
            Node::OpName { .. } | Node::LargeOp { .. } => Atom::Op,
            Node::Scripts { base, .. } => Self::atom_of(base).unwrap_or(Atom::Ord),
            Node::Frac { .. } | Node::Delimited { .. } => Atom::Inner,
            Node::Space(_) => return None,
            _ => Atom::Ord,
        })
    }

    fn list(&self, nodes: &[Node], st: Style) -> MathBox {
        // Decides which binary operators become ordinary characters because of where they are (TeX rules)
        let mut atoms: Vec<Option<Atom>> = nodes.iter().map(Self::atom_of).collect();
        let mut prev: Option<Atom> = None;
        for i in 0..atoms.len() {
            let Some(a) = atoms[i] else { continue };
            if a == Atom::Bin {
                let next = atoms[i + 1..].iter().flatten().next().copied();
                let bad_prev = matches!(prev, None | Some(Atom::Bin | Atom::Op | Atom::Rel | Atom::Open | Atom::Punct));
                let bad_next = matches!(next, None | Some(Atom::Rel | Atom::Close | Atom::Punct));
                if bad_prev || bad_next {
                    atoms[i] = Some(Atom::Ord);
                }
            }
            prev = atoms[i];
        }
        let mu = self.style_size(st) / 18.0;
        let mut out = MathBox::default();
        let mut prev: Option<Atom> = None;
        for (n, a) in nodes.iter().zip(&atoms) {
            if let (Some(p), Some(a)) = (prev, a) {
                out.width += spacing(p, *a, st.is_script()) * mu;
            }
            let b = self.node(n, st);
            out.append(b);
            if a.is_some() {
                prev = *a;
            }
        }
        out
    }

    fn node(&self, n: &Node, st: Style) -> MathBox {
        match n {
            Node::Char { ch, variant, .. } => self.char_box(*ch, *variant, st).0,
            Node::Group(l) => self.list(l, st),
            Node::Space(em) => MathBox { width: em * self.style_size(st), ..MathBox::default() },
            Node::Text(t) => {
                // Typeset words as one run of characters (in the same size as the formula)
                let mut b = MathBox::default();
                for ch in t.chars() {
                    if ch == ' ' {
                        b.width += self.style_size(st) * 0.25;
                        continue;
                    }
                    b.append(self.char_box(ch, Variant::Upright, st).0);
                }
                b
            }
            Node::OpName { name, .. } => {
                let mut b = MathBox::default();
                for ch in name.chars() {
                    b.append(self.char_box(ch, Variant::Upright, st).0);
                }
                b
            }
            Node::LargeOp { ch, .. } => self.large_op(*ch, st).0,
            Node::Scripts { base, sub, sup } => self.scripts(base, sub.as_deref(), sup.as_deref(), st),
            Node::Frac { num, den } => self.frac(num, den, st),
            Node::Sqrt { index, body } => self.sqrt(index.as_deref(), body, st),
            Node::Delimited { open, close, body } => self.delimited(*open, *close, body, st),
            Node::Matrix { rows } => self.matrix(rows, st),
            Node::Accent { accent, body } => self.accent(*accent, body, st),
        }
    }

    fn large_op(&self, ch: char, st: Style) -> (MathBox, f32) {
        let Some(gid) = self.gid(ch) else { return self.char_box(ch, Variant::Upright, st) };
        let (mut b, mut ic) = self.glyph_box(gid, Some(ch), st);
        if st.level == Level::Display {
            // In Cambria Math, this value and the "height at which stretchy delimiters start" are swapped.
            // The larger one is right
            let (a, b2) = (self.c.display_operator_min_height().to_u16(), self.c.delimited_sub_formula_min_height().to_u16());
            let min = self.units(f32::from(a.max(b2)), st);
            if let Some(cons) = self.vertical(gid) {
                for v in cons.math_glyph_variant_records() {
                    let (vb, vic) = self.glyph_box(v.variant_glyph().into(), Some(ch), st);
                    b = vb;
                    ic = vic;
                    if self.units(f32::from(v.advance_measurement().to_u16()), st) >= min {
                        break;
                    }
                }
            }
        }
        (self.center_on_axis(b, st), ic)
    }

    fn scripts(&self, base: &Node, sub: Option<&Node>, sup: Option<&Node>, st: Style) -> MathBox {
        let limits = st.level == Level::Display
            && matches!(base, Node::LargeOp { limits: true, .. } | Node::OpName { limits: true, .. });
        let (b, ic) = match base {
            Node::Char { ch, variant, .. } => self.char_box(*ch, *variant, st),
            Node::LargeOp { ch, .. } => self.large_op(*ch, st),
            other => (self.node(other, st), 0.0),
        };
        let is_op = matches!(base, Node::LargeOp { .. });
        let sup_b = sup.map(|n| self.slot(n, st.sup()));
        let sub_b = sub.map(|n| self.slot(n, st.sub()));
        if limits {
            return self.limits(b, ic, sub_b, sup_b, st);
        }
        let c = &self.c;
        let mut out = MathBox::default();
        let bw = b.width;
        let (b_asc, b_desc) = (b.ascent, b.descent);
        out.append(b);
        let mut sup_shift = 0.0;
        let mut sub_shift = 0.0;
        if let Some(s) = &sup_b {
            let up = if st.cramped { self.v(c.superscript_shift_up_cramped(), st) } else { self.v(c.superscript_shift_up(), st) };
            sup_shift = up
                .max(b_asc - self.v(c.superscript_baseline_drop_max(), st))
                .max(self.v(c.superscript_bottom_min(), st) + s.descent);
        }
        if let Some(s) = &sub_b {
            sub_shift = self
                .v(c.subscript_shift_down(), st)
                .max(b_desc + self.v(c.subscript_baseline_drop_min(), st))
                .max(s.ascent - self.v(c.subscript_top_max(), st));
        }
        if let (Some(p), Some(q)) = (&sup_b, &sub_b) {
            let gap = (sup_shift - p.descent) - (q.ascent - sub_shift);
            let min = self.v(c.sub_superscript_gap_min(), st);
            if gap < min {
                sub_shift += min - gap;
                let max_bottom = self.v(c.superscript_bottom_max_with_subscript(), st);
                let delta = max_bottom - (sup_shift - p.descent);
                if delta > 0.0 {
                    sup_shift += delta;
                    sub_shift -= delta;
                }
            }
        }
        let mut end = bw;
        if let Some(mut p) = sup_b {
            let x = bw + if is_op { 0.0 } else { ic };
            p.shift(x, -sup_shift);
            end = end.max(x + p.width);
            out.merge(p);
        }
        if let Some(mut q) = sub_b {
            let x = bw - if is_op { ic } else { 0.0 };
            q.shift(x, sub_shift);
            end = end.max(x + q.width);
            out.merge(q);
        }
        out.width = end + self.v(c.space_after_script(), st);
        out
    }

    fn limits(&self, b: MathBox, ic: f32, sub: Option<MathBox>, sup: Option<MathBox>, st: Style) -> MathBox {
        let c = &self.c;
        let w = b.width.max(sup.as_ref().map(|s| s.width).unwrap_or(0.0)).max(sub.as_ref().map(|s| s.width).unwrap_or(0.0));
        let mut out = MathBox::default();
        let (b_asc, b_desc, bw) = (b.ascent, b.descent, b.width);
        let mut base = b;
        base.shift((w - bw) / 2.0, 0.0);
        out.merge(base);
        if let Some(mut p) = sup {
            let gap = self.v(c.upper_limit_gap_min(), st).max(self.v(c.upper_limit_baseline_rise_min(), st) - p.descent);
            let y = -(b_asc + gap + p.descent);
            p.shift((w - p.width) / 2.0 + ic / 2.0, y);
            out.merge(p);
        }
        if let Some(mut q) = sub {
            let gap = self.v(c.lower_limit_gap_min(), st).max(self.v(c.lower_limit_baseline_drop_min(), st) - q.ascent);
            let y = b_desc + gap + q.ascent;
            q.shift((w - q.width) / 2.0 - ic / 2.0, y);
            out.merge(q);
        }
        out.width = w;
        out
    }

    fn frac(&self, num: &Node, den: &Node, st: Style) -> MathBox {
        let c = &self.c;
        let n = self.slot(num, st.frac_num());
        let d = self.slot(den, st.frac_den());
        let display = st.level == Level::Display;
        let t = self.v(c.fraction_rule_thickness(), st);
        let a = self.axis(st);
        let (num_up, den_down, gap_n, gap_d) = if display {
            (
                self.v(c.fraction_numerator_display_style_shift_up(), st),
                self.v(c.fraction_denominator_display_style_shift_down(), st),
                self.v(c.fraction_num_display_style_gap_min(), st),
                self.v(c.fraction_denom_display_style_gap_min(), st),
            )
        } else {
            (
                self.v(c.fraction_numerator_shift_up(), st),
                self.v(c.fraction_denominator_shift_down(), st),
                self.v(c.fraction_numerator_gap_min(), st),
                self.v(c.fraction_denominator_gap_min(), st),
            )
        };
        let num_up = num_up.max(gap_n + t / 2.0 + a + n.descent);
        let den_down = den_down.max(gap_d + t / 2.0 - a + d.ascent);
        // Leave a little space on both sides (\nulldelimiterspace of TeX)
        let pad = self.style_size(st) * 0.12;
        let w = n.width.max(d.width);
        let mut out = MathBox::default();
        let (nw, dw) = (n.width, d.width);
        let mut n = n;
        n.shift(pad + (w - nw) / 2.0, -num_up);
        let mut d = d;
        d.shift(pad + (w - dw) / 2.0, den_down);
        out.merge(n);
        out.merge(d);
        out.items.push(MathItem::Rule { x: pad, y: -a - t / 2.0, w, h: t });
        out.ascent = out.ascent.max(a + t / 2.0);
        out.width = w + pad * 2.0;
        out
    }

    fn sqrt(&self, index: Option<&Node>, body: &Node, st: Style) -> MathBox {
        let c = &self.c;
        let b = self.slot(body, st.cramp());
        let display = st.level == Level::Display;
        let gap = if display { self.v(c.radical_display_style_vertical_gap(), st) } else { self.v(c.radical_vertical_gap(), st) };
        let t = self.v(c.radical_rule_thickness(), st);
        let extra = self.v(c.radical_extra_ascender(), st);
        let target = b.ascent + b.descent + gap + t;
        let mut rad = self.stretch_v('√', target, st);
        let rad_h = rad.ascent + rad.descent;
        let gap = gap + ((rad_h - target) / 2.0).max(0.0);
        let rule_top = b.ascent + gap + t;
        // Align the top of the radical with the top of the rule
        let dy = rad.ascent - rule_top;
        let mut out = MathBox::default();
        let mut x0 = 0.0;
        if let Some(ix) = index {
            let mut ib = self.slot(ix, Style { level: Level::ScriptScript, cramped: true });
            let kb = self.v(c.radical_kern_before_degree(), st);
            let ka = self.v(c.radical_kern_after_degree(), st);
            let raise = f32::from(c.radical_degree_bottom_raise_percent()) / 100.0 * rad_h;
            let ib_w = ib.width;
            // Put the bottom of the index raise above the bottom of the radical (rad.descent + dy)
            ib.shift(kb.max(0.0), rad.descent + dy - raise - ib.descent);
            out.merge(ib);
            x0 = (kb + ib_w + ka).max(0.0);
        }
        rad.shift(x0, dy);
        let rw = rad.width;
        out.merge(rad);
        let mut bb = b;
        let bw = bb.width;
        bb.shift(x0 + rw, 0.0);
        out.merge(bb);
        out.items.push(MathItem::Rule { x: x0 + rw, y: -rule_top, w: bw, h: t });
        out.ascent = out.ascent.max(rule_top + extra);
        out.width = x0 + rw + bw;
        out
    }

    fn delimited(&self, open: Option<char>, close: Option<char>, body: &[Node], st: Style) -> MathBox {
        let b = self.list(body, st);
        let a = self.axis(st);
        let delta = (b.ascent - a).max(b.descent + a);
        let em = self.style_size(st);
        let target = (2.0 * delta * 0.901).max(2.0 * delta - 0.5 * em);
        let (d1, d2) = (self.c.delimited_sub_formula_min_height().to_u16(), self.c.display_operator_min_height().to_u16());
        let min = self.units(f32::from(d1.min(d2)), st);
        let mut out = MathBox::default();
        let make = |ch: char| {
            let d = if b.ascent + b.descent < min { self.char_box(ch, Variant::Upright, st).0 } else { self.stretch_v(ch, target, st) };
            self.center_on_axis(d, st)
        };
        if let Some(o) = open {
            out.append(make(o));
        }
        out.append(b.clone());
        if let Some(cl) = close {
            out.append(make(cl));
        }
        out
    }

    fn cell(&self, n: &Node, st: Style) -> MathBox {
        match n {
            Node::Group(l) if l.len() == 1 => self.slot(&l[0], st),
            n => self.node(n, st),
        }
    }

    fn matrix(&self, rows: &[Vec<Node>], st: Style) -> MathBox {
        let cell_st = if st.level == Level::Display { Style { level: Level::Text, ..st } } else { st };
        let cells: Vec<Vec<MathBox>> = rows.iter().map(|r| r.iter().map(|n| self.cell(n, cell_st)).collect()).collect();
        let ncol = cells.iter().map(Vec::len).max().unwrap_or(0);
        let mut widths = vec![0.0f32; ncol];
        for r in &cells {
            for (i, c) in r.iter().enumerate() {
                widths[i] = widths[i].max(c.width);
            }
        }
        let em = self.style_size(cell_st);
        let col_gap = em; // \arraycolsep of TeX, 5pt × 2
        let (strut_a, strut_d) = (0.85 * em, 0.35 * em);
        let mut out = MathBox::default();
        let mut y = 0.0f32; // Top of the row (from top to bottom)
        for r in &cells {
            let asc = r.iter().map(|c| c.ascent).fold(strut_a, f32::max);
            let desc = r.iter().map(|c| c.descent).fold(strut_d, f32::max);
            let base = y + asc;
            let mut x = 0.0;
            for (i, c) in r.iter().enumerate() {
                let mut c = c.clone();
                let cw = c.width;
                c.shift(x + (widths[i] - cw) / 2.0, base);
                out.merge(c);
                x += widths[i] + col_gap;
            }
            y = base + desc;
        }
        out.width = widths.iter().sum::<f32>() + col_gap * (ncol.saturating_sub(1)) as f32;
        // Center the whole on the axis
        let shift = -self.axis(st) - y / 2.0;
        out.shift(0.0, shift);
        out.ascent = out.ascent.max(-shift);
        out.descent = out.descent.max(y + shift);
        // Leave a little space on the left and right
        out.shift(em * 0.1, 0.0);
        out.width += em * 0.2;
        out
    }
}

/// Spacing between atoms (mu).
fn spacing(l: Atom, r: Atom, script: bool) -> f32 {
    use Atom::*;
    let idx = |a: Atom| match a {
        Ord => 0,
        Op => 1,
        Bin => 2,
        Rel => 3,
        Open => 4,
        Close => 5,
        Punct => 6,
        Inner => 7,
    };
    // 0: none, 1/2/3: thin, medium, thick, 11/12/13: not used in script size
    const T: [[u8; 8]; 8] = [
        [0, 1, 12, 13, 0, 0, 0, 11],
        [1, 1, 0, 13, 0, 0, 0, 11],
        [12, 12, 0, 0, 12, 0, 0, 12],
        [13, 13, 0, 0, 13, 0, 0, 13],
        [0, 0, 0, 0, 0, 0, 0, 0],
        [0, 1, 12, 13, 0, 0, 0, 11],
        [11, 11, 0, 11, 11, 11, 11, 11],
        [11, 1, 12, 13, 11, 0, 11, 11],
    ];
    let v = T[idx(l)][idx(r)];
    let v = if v > 10 {
        if script { 0 } else { v - 10 }
    } else {
        v
    };
    match v {
        1 => 3.0,
        2 => 4.0,
        3 => 5.0,
        _ => 0.0,
    }
}

/// Replaces characters with Unicode mathematical alphanumerics according to the alphabet.
fn map_variant(c: char, v: Variant) -> char {
    let off = |base: u32, from: char| char::from_u32(base + (c as u32 - from as u32)).unwrap_or(c);
    match v {
        Variant::Normal => match c {
            'h' => 'ℎ',
            'a'..='z' => off(0x1D44E, 'a'),
            'A'..='Z' => off(0x1D434, 'A'),
            'α'..='ω' => off(0x1D6FC, 'α'),
            'ϵ' => '𝜖',
            'ϑ' => '𝜗',
            'ϕ' => '𝜙',
            'ϱ' => '𝜚',
            'ϖ' => '𝜛',
            _ => c,
        },
        Variant::Upright => c,
        Variant::Bold => match c {
            'A'..='Z' => off(0x1D400, 'A'),
            'a'..='z' => off(0x1D41A, 'a'),
            '0'..='9' => off(0x1D7CE, '0'),
            'α'..='ω' => off(0x1D6C2, 'α'),
            _ => c,
        },
        Variant::BoldItalic => match c {
            'A'..='Z' => off(0x1D468, 'A'),
            'a'..='z' => off(0x1D482, 'a'),
            'α'..='ω' => off(0x1D736, 'α'),
            _ => c,
        },
        Variant::Blackboard => match c {
            'C' => 'ℂ',
            'H' => 'ℍ',
            'N' => 'ℕ',
            'P' => 'ℙ',
            'Q' => 'ℚ',
            'R' => 'ℝ',
            'Z' => 'ℤ',
            'A'..='Z' => off(0x1D538, 'A'),
            'a'..='z' => off(0x1D552, 'a'),
            '0'..='9' => off(0x1D7D8, '0'),
            _ => c,
        },
        Variant::Calligraphic => match c {
            'B' => 'ℬ',
            'E' => 'ℰ',
            'F' => 'ℱ',
            'H' => 'ℋ',
            'I' => 'ℐ',
            'L' => 'ℒ',
            'M' => 'ℳ',
            'R' => 'ℛ',
            'A'..='Z' => off(0x1D49C, 'A'),
            _ => c,
        },
    }
}

pub(crate) fn layout_root(ctx: &Ctx<'_>, nodes: &[Node], display: bool) -> MathBox {
    let st = Style { level: if display { Level::Display } else { Level::Text }, cramped: false };
    ctx.list(nodes, st)
}
