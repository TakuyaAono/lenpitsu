//! Fonts used in the document, where they are used, and replacing them all.

use std::ops::Range;

use pw_canvas::edit;
use pw_export::fonts::{Family, FontBook};
use pw_i18n::t;
use pw_model::{BaseFonts, BlockId, BlockKind, Document, MarkKind};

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
    let base = &doc.fonts;
    let auto = |f: Option<(std::sync::Arc<pw_export::fonts::Loaded>, _)>| f.map(|f| f.0.font.family.clone());
    let body = base.body.clone().or_else(|| auto(book.body(base, 400))).unwrap_or_default();
    let heading = base.heading.clone().or_else(|| auto(book.heading(base))).unwrap_or_default();
    let math = base.math.clone().or_else(|| book.math(base).map(|m| m.font.family.clone())).unwrap_or_default();
    let mut adds = vec![(at(&body, false), Add::Body)];
    for b in doc.blocks() {
        let len = b.len();
        let mut plain = len;
        for m in b.marks().iter() {
            match &m.kind {
                MarkKind::Font(_) => plain -= m.range.len(),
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

/// List of replacements. The first is "Automatic" or "Match the body text".
pub(super) fn targets(u: &Used, base: &BaseFonts, on: Option<&str>, book: &FontBook) -> (Row, Vec<Section>) {
    let auto = if u.math {
        book.math(&BaseFonts::default()).map(|m| m.font.family.clone())
    } else if u.body {
        book.body(&BaseFonts::default(), 400).map(|f| f.0.font.family.clone())
    } else if u.heading {
        book.heading(&BaseFonts::default()).map(|f| f.0.font.family.clone())
    } else {
        book.body(base, 400).map(|f| f.0.font.family.clone())
    };
    let first = |on: bool| Row {
        text: if u.is_base() { t!("font-auto") } else { t!("font-follow-body") },
        note: auto.as_deref().map(font_list::shown_name).unwrap_or_default(),
        on,
        value: None,
        keys: Vec::new(),
    };
    // Math fonts only for math; fonts with Japanese characters only for body and headings
    let keep = |f: &Family| {
        !f.is(&u.name) && if u.math { f.math } else if u.is_base() { f.japanese } else { f.japanese || f.latin }
    };
    let note = |f: &Family| if u.math || f.japanese { String::new() } else { t!("font-latin-only") };
    let mut all = vec![Section { title: String::new(), rows: vec![first(on.is_none())] }];
    all.extend(font_list::sections(on, keep, note));
    (first(true), all)
}

/// Replaces every place that uses `u` with `to` (undone in one step).
pub(super) fn replace(
    session: &mut pw_model::Session,
    sel: &pw_model::Selection,
    u: &Used,
    to: Option<&str>,
    now: u64,
) -> Result<pw_model::Selection, pw_model::ModelError> {
    let mut base = session.doc().fonts.clone();
    let to_owned = to.map(str::to_string);
    if u.body {
        base.body = to_owned.clone();
    }
    if u.heading {
        base.heading = to_owned.clone();
    }
    if u.math {
        base.math = to_owned;
    }
    edit::replace_fonts(session, sel, &u.runs, to, Some(base), now)
}
