//! Fonts embedded in EPUB (only those the user chose). Extracts only the characters in use; both versions use
//! the same files.
//!
//! Whether a font may be embedded is decided by `fsType` in its `OS/2` table.

use std::collections::{BTreeMap, BTreeSet};

use pw_model::{BlockKind, Document, MarkKind};
use pw_page::Embedding;

use crate::fonts::{FontBook, Loaded};
use crate::typeset::Typeset;

/// Location in the EPUB (next to the folder with the package document).
pub(crate) const DIR: &str = "shared/fonts/";

/// A font file to embed in EPUB.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbeddedFont {
    pub family: String,
    pub weight: u16,
    /// Name in `shared/fonts/`.
    pub name: String,
    pub data: Vec<u8>,
    /// License text (only for freely usable fonts). `(name, contents)`.
    pub license: Option<(String, Vec<u8>)>,
}

impl EmbeddedFont {
    pub(crate) fn media_type(&self) -> &'static str {
        if self.data.starts_with(b"OTTO") { "font/otf" } else { "font/ttf" }
    }
}

/// Size when embedded whole.
pub fn whole_size(l: &Loaded) -> usize {
    pw_page::font_file(&page_font(l)).map_or(0, |f| f.len())
}

fn page_font(l: &Loaded) -> pw_page::Font {
    crate::layout::page_font(l, "serif")
}

/// The license text written in the font.
pub fn license_info(l: &Loaded) -> pw_page::License {
    pw_page::Face::new(&l.data, l.font.index).map(|f| f.license()).unwrap_or_default()
}

/// License text. For fonts downloaded through Lenpitsu, the neighboring `OFL.txt`; for others, when the name
/// table says SIL OFL.
fn license(l: &Loaded) -> Option<Vec<u8>> {
    if let Ok(t) = std::fs::read(l.font.path.with_file_name("OFL.txt")) {
        return Some(t);
    }
    let i = license_info(l);
    i.is_ofl().then(|| i.text().into_bytes())
}

/// Characters in use, per font.
fn used_chars(doc: &Document, book: &FontBook) -> BTreeMap<String, BTreeSet<char>> {
    let mut out: BTreeMap<String, BTreeSet<char>> = BTreeMap::new();
    let families = |f: Option<(std::sync::Arc<Loaded>, std::sync::Arc<Loaded>)>, named: &Option<String>| -> Vec<String> {
        let mut v: Vec<String> = named.iter().map(|n| canonical(book, n)).collect();
        // With "Automatic", the paired font for alphanumerics is used too
        v.extend(f.into_iter().flat_map(|f| [f.0.font.family.clone(), f.1.font.family.clone()]));
        v.sort();
        v.dedup();
        v
    };
    let t = Typeset::of_doc(doc);
    let body = families(book.body(t, &doc.fonts, 400), &doc.fonts.body);
    let heading = families(book.heading_of(t, doc, 700), &doc.fonts.heading);
    let mut add = |names: &[String], chars: &mut dyn Iterator<Item = char>| {
        let chars: Vec<char> = chars.collect();
        for n in names {
            out.entry(n.clone()).or_default().extend(chars.iter().copied());
        }
    };
    // Page numbers, list bullets and numbers, and indents
    let extra = "0123456789.・•◦‣○●■-—()（） \u{3000}";
    add(&body, &mut extra.chars());
    add(&heading, &mut extra.chars());
    for b in doc.blocks() {
        let base = if matches!(b.kind(), BlockKind::Heading(_)) { &heading } else { &body };
        // If the specified font lacks a character, it appears in the base font, so include all characters in
        // the base font
        add(base, &mut b.text().chars());
        for m in b.marks().iter() {
            match &m.kind {
                MarkKind::Font(f) => {
                    let text = pw_model::text::slice(b.text(), m.range.clone()).unwrap_or_default();
                    add(&[canonical(book, f)], &mut text.chars());
                }
                MarkKind::Ruby { text, .. } => add(base, &mut text.chars()),
                MarkKind::Footnote(text) => add(&body, &mut text.chars()),
                _ => {}
            }
        }
    }
    out
}

fn canonical(book: &FontBook, name: &str) -> String {
    book.get(name, 400).map_or_else(|| name.to_string(), |l| l.font.family.clone())
}

/// Makes the files of the fonts chosen in the document. For those not on this PC, uses what was in the opened
/// file (`carried`) as it is. Fonts that must not be embedded are left out even if chosen.
pub(crate) fn build(doc: &Document, book: &FontBook, carried: &[EmbeddedFont]) -> Vec<EmbeddedFont> {
    if doc.embed_fonts.is_empty() {
        return Vec::new();
    }
    let used = used_chars(doc, book);
    let mut names: BTreeSet<String> = doc.embed_fonts.iter().map(|n| canonical(book, n)).collect();
    // The alphanumeric font paired with "Automatic" is not listed, but embedded together
    let t = Typeset::of_doc(doc);
    for f in [book.body(t, &doc.fonts, 400), book.heading_of(t, doc, 700)].into_iter().flatten() {
        if names.contains(&f.0.font.family) {
            names.insert(f.1.font.family.clone());
        }
    }
    // Embed math fonts whole (with only the characters in use, glyphs such as size variants of symbols would
    // be lost)
    let has_math = doc.blocks().iter().any(|b| b.marks().iter().any(|m| matches!(m.kind, MarkKind::Math { .. })));
    let math = book.math(&doc.fonts).filter(|_| has_math).map(|m| m.font.family.clone());
    let none = BTreeSet::new();
    let mut out: Vec<EmbeddedFont> = Vec::new();
    for (n, family) in names.iter().enumerate() {
        let whole = math.as_ref() == Some(family);
        let chars = used.get(family).unwrap_or(&none);
        if chars.is_empty() && !whole {
            continue;
        }
        if book.get(family, 400).is_none() {
            for c in carried.iter().filter(|c| c.family == *family) {
                let ext = c.name.rsplit('.').next().unwrap_or("ttf");
                let license = c.license.as_ref().map(|l| (format!("f{}-license.txt", n + 1), l.1.clone()));
                out.push(EmbeddedFont { name: format!("f{}-{}.{ext}", n + 1, c.weight), license, ..c.clone() });
            }
            continue;
        }
        let mut done: Vec<u16> = Vec::new();
        for weight in [400, 700] {
            let Some(l) = book.get(family, weight).filter(|l| !done.contains(&l.font.weight)) else { continue };
            let Some(face) = pw_page::Face::new(&l.data, l.font.index) else { continue };
            let may = face.embedding();
            let font = page_font(&l);
            if !may.epub {
                continue;
            }
            if !whole && !chars.iter().any(|c| face.has_char(*c)) {
                continue;
            }
            // Fonts in a form that cannot be subset are embedded whole
            let part = if may.subset && !whole { pw_page::font_subset(&font, chars) } else { None };
            let Some(data) = part.or_else(|| pw_page::font_file(&font)) else { continue };
            done.push(l.font.weight);
            let ext = if data.starts_with(b"OTTO") { "otf" } else { "ttf" };
            out.push(EmbeddedFont {
                family: family.clone(),
                weight: l.font.weight,
                name: format!("f{}-{}.{ext}", n + 1, l.font.weight),
                data,
                license: license(&l).map(|t| (format!("f{}-license.txt", n + 1), t)),
            });
        }
    }
    out
}

/// A copy without the fonts that must not go into PDF, and the names of the fonts removed.
pub(crate) fn for_pdf(doc: &Document, book: &FontBook) -> (Document, Vec<String>) {
    let mut d = doc.clone();
    let mut dropped: Vec<String> = Vec::new();
    let mut bad = |n: &str| {
        let all: Vec<_> = [400, 700].into_iter().filter_map(|w| book.get(n, w)).collect();
        let ok = all.iter().all(|l| may_embed(l).pdf);
        if !ok && !dropped.iter().any(|x| x == n) {
            dropped.push(n.to_string());
        }
        !ok
    };
    for f in [&mut d.fonts.body, &mut d.fonts.heading, &mut d.fonts.math] {
        if f.as_deref().is_some_and(&mut bad) {
            *f = None;
        }
    }
    let mut ops = Vec::new();
    for b in d.blocks() {
        let mut kinds: Vec<&MarkKind> = b.marks().iter().map(|m| &m.kind).filter(|k| matches!(k, MarkKind::Font(_))).collect();
        kinds.dedup();
        for k in kinds {
            if let MarkKind::Font(f) = k
                && bad(f)
                && let Ok(op) = d.set_mark_op(&b.id, 0..b.len(), k.clone(), false)
            {
                ops.push(op);
            }
        }
    }
    for op in &ops {
        let _ = d.apply_op(op);
    }
    (d, dropped)
}

/// Whether this font may be embedded in documents.
pub fn may_embed(l: &Loaded) -> Embedding {
    pw_page::Face::new(&l.data, l.font.index).map(|f| f.embedding()).unwrap_or(Embedding { epub: false, pdf: false, subset: false, restricted: true })
}
