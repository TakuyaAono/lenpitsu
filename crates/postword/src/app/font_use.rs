//! Fonts used in the document, where they are used, and replacing them all.

use std::ops::Range;

use pw_canvas::edit;
use pw_export::fonts::{Family, FontBook};
use pw_export::typeset::Typeset;
use pw_i18n::t;
use pw_model::{BaseFonts, BlockId, BlockKind, Document, MarkKind, ModelError, Op, Selection, Session};

use super::font_list::{self, Row, Section};

/// A place in the text (a range within one paragraph).
pub(super) type Place = (BlockId, Range<usize>);

/// One font in use. The same font is one entry however it is used (only math is separate).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Used {
    /// The name written in the document (for "Automatic", the font actually used).
    pub name: String,
    pub shown: String,
    /// Not on this PC.
    pub missing: bool,
    /// Base font of the body text.
    pub body: bool,
    /// Base font of headings.
    pub heading: bool,
    /// Math font.
    pub math: bool,
    pub headings: Vec<Place>,
    /// Per-character use.
    pub runs: Vec<Place>,
    pub maths: Vec<Place>,
}

impl Used {
    /// All places that can be viewed (in the order of the text).
    pub fn places(&self, doc: &Document) -> Vec<Place> {
        let mut v: Vec<Place> = self.headings.iter().chain(&self.runs).chain(&self.maths).cloned().collect();
        let order: std::collections::HashMap<&BlockId, usize> = doc.blocks().iter().enumerate().map(|(i, b)| (&b.id, i)).collect();
        v.sort_by_key(|(id, r)| (order.get(id).copied().unwrap_or(usize::MAX), r.start));
        v
    }

    /// "Whole body, 14 headings".
    pub fn note(&self) -> String {
        let mut v = Vec::new();
        if self.body {
            v.push(t!("font-use-body"));
        }
        for (n, f) in [(self.headings.len(), "heading"), (self.runs.len(), "text"), (self.maths.len(), "math")] {
            if n > 0 {
                v.push(match f {
                    "heading" => t!("font-use-heading", count = n),
                    "text" => t!("font-use-text", count = n),
                    _ => t!("font-use-math", count = n),
                });
            }
        }
        v.join(&t!("list-separator"))
    }

    /// Used as a base font of the document (the first choice becomes "Automatic").
    pub fn is_base(&self) -> bool {
        self.body || self.heading || self.math
    }
}

/// List of fonts in use (body, headings, per-character, math, in that order).
pub(super) fn used(doc: &Document, book: &FontBook) -> Vec<Used> {
    let mut out: Vec<Used> = Vec::new();
    let mut at = |name: &str, math: bool| -> usize {
        let family = book.family(name);
        let same = |u: &Used| u.math == math && (u.name.eq_ignore_ascii_case(name) || family.is_some_and(|f| f.is(&u.name)));
        out.iter().position(same).unwrap_or_else(|| {
            out.push(Used {
                name: name.to_string(),
                shown: family.map_or_else(|| name.to_string(), font_list::shown),
                missing: family.is_none(),
                math,
                ..Default::default()
            });
            out.len() - 1
        })
    };
    // Decide first what to add to which row, then insert
    enum Add {
        Body,
        Heading(Place),
        Run(Place),
        Math(Place),
    }
    let (base, t) = (&doc.fonts, Typeset::of_doc(doc));
    let auto = |f: Option<(std::sync::Arc<pw_export::fonts::Loaded>, _)>| f.map(|f| f.0.font.family.clone());
    let body = base.body.clone().or_else(|| auto(book.body(t, base, 400))).unwrap_or_default();
    let heading = base.heading.clone().or_else(|| auto(book.heading_of(t, doc, 700))).unwrap_or_default();
    let math = base.math.clone().or_else(|| book.math(base).map(|m| m.font.family.clone())).unwrap_or_default();
    let mut adds = vec![(at(&body, false), Add::Body)];
    for b in doc.blocks() {
        let len = b.len();
        let mut plain = len;
        for m in b.marks().iter() {
            match &m.kind {
                MarkKind::Font(_) => plain = plain.saturating_sub(m.range.len()),
                k if k.is_object() => {
                    plain = plain.saturating_sub(m.range.len());
                    if matches!(k, MarkKind::Math { .. }) {
                        adds.push((at(&math, true), Add::Math((b.id.clone(), m.range.clone()))));
                    }
                }
                _ => {}
            }
        }
        if matches!(b.kind(), BlockKind::Heading(_)) && plain > 0 {
            adds.push((at(&heading, false), Add::Heading((b.id.clone(), 0..len))));
        }
        for m in b.marks().iter() {
            if let MarkKind::Font(f) = &m.kind {
                adds.push((at(f, false), Add::Run((b.id.clone(), m.range.clone()))));
            }
        }
    }
    for (i, a) in adds {
        let u = &mut out[i];
        match a {
            Add::Body => u.body = true,
            Add::Heading(p) => {
                u.heading = true;
                u.headings.push(p);
            }
            Add::Run(p) => u.runs.push(p),
            Add::Math(p) => u.maths.push(p),
        }
    }
    out.sort_by_key(|u| u.math);
    out
}

/// The font used when switched to "Automatic" or "Match the body text".
pub(super) fn auto_name(u: &Used, doc: &Document, book: &FontBook) -> Option<String> {
    let (auto, t) = (BaseFonts::default(), Typeset::of_doc(doc));
    if u.math {
        book.math(&auto).map(|m| m.font.family.clone())
    } else if u.body {
        book.body(t, &auto, 400).map(|f| f.0.font.family.clone())
    } else if u.heading {
        // If the look makes them follow the text, the font of the text
        let as_body = doc.look.as_ref().is_some_and(|l| l.body_heading);
        if as_body { book.body(t, &doc.fonts, 700) } else { book.heading(t, &auto) }.map(|f| f.0.font.family.clone())
    } else {
        book.body(t, &doc.fonts, 400).map(|f| f.0.font.family.clone())
    }
}

/// The font for Latin letters and digits paired with the body or heading font `family` (only with
/// "Automatic"). `to` is the replacement (`Some(None)` is "Automatic").
pub(super) fn latin_with(u: &Used, family: &str, to: Option<&Option<String>>, doc: &Document, book: &FontBook) -> Option<String> {
    if to.is_some_and(Option::is_some) {
        return None;
    }
    let mut doc = doc.clone();
    if to.is_some() {
        if u.body {
            doc.fonts.body = None;
        }
        if u.heading {
            doc.fonts.heading = None;
        }
    }
    let t = Typeset::of_doc(&doc);
    let body = u.body.then(|| book.body(t, &doc.fonts, 400)).flatten();
    let heading = u.heading.then(|| book.heading_of(t, &doc, 700)).flatten();
    [body, heading].into_iter().flatten().find(|(a, b)| a.font.family == family && b.font.family != family).map(|p| p.1.font.family.clone())
}

/// List of replacements. The first is "Automatic" or "Match the body text".
pub(super) fn targets(u: &Used, doc: &Document, on: Option<&str>, book: &FontBook) -> (Row, Vec<Section>) {
    let auto = auto_name(u, doc, book);
    let t = Typeset::of_doc(doc);
    let first = |on: bool| Row {
        text: if u.is_base() { t!("font-auto") } else { t!("font-follow-body") },
        note: auto.as_deref().map(font_list::shown_name).unwrap_or_default(),
        on,
        value: None,
        keys: Vec::new(),
    };
    // Math fonts for math, and for body text and headings only fonts with characters for the language of the
    // document
    let keep = |f: &Family| {
        !f.is(&u.name) && if u.math { f.math } else if u.is_base() { f.covers(t) } else { !f.languages.is_empty() || f.latin }
    };
    let note = |f: &Family| if u.math { String::new() } else { font_list::note(f, t) };
    let mut all = vec![Section { title: String::new(), rows: vec![first(on.is_none())] }];
    all.extend(font_list::sections(on, keep, note));
    (first(true), all)
}

/// One replacement.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Replace {
    /// The font to replace ([`Used::name`]).
    pub name: String,
    pub math: bool,
    /// The replacement (`None` is "Automatic" or "Match the body text").
    pub to: Option<String>,
}

/// Computes the replacement Ops while applying them to `doc`. If `base` is false, the base fonts of the
/// document do not change. From the second place in the same paragraph on, they are computed from the state
/// with the earlier changes applied.
pub(super) fn replace_ops(doc: &mut Document, list: &[Replace], base: bool) -> Result<Vec<Op>, ModelError> {
    let book = pw_export::fonts::book();
    let all = used(doc, &book);
    let mut fonts = doc.fonts.clone();
    let mut ops = Vec::new();
    for r in list {
        let Some(u) = all.iter().find(|u| u.name == r.name && u.math == r.math) else { continue };
        for (id, range) in &u.runs {
            let Some(b) = doc.block(id) else { continue };
            for op in edit::font_ops(doc, b, range.clone(), r.to.as_deref())? {
                doc.apply_op(&op)?;
                ops.push(op);
            }
        }
        for (on, slot) in [(u.body, &mut fonts.body), (u.heading, &mut fonts.heading), (u.math, &mut fonts.math)] {
            if on {
                slot.clone_from(&r.to);
            }
        }
    }
    if base && fonts != doc.fonts {
        let op = Op::SetFonts { before: doc.fonts.clone(), after: fonts };
        doc.apply_op(&op)?;
        ops.push(op);
    }
    Ok(ops)
}

/// Replaces every place that uses the font (undone in one step).
pub(super) fn replace(session: &mut Session, sel: &Selection, list: &[Replace], base: bool, now: u64) -> Result<Selection, ModelError> {
    let ops = replace_ops(&mut session.doc().clone(), list, base)?;
    edit::apply_ops(session, sel, ops, now)
}
