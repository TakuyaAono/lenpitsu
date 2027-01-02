//! Fonts embedded in EPUB (only those the user chose). Extracts only the characters in use; both versions use
//! the same files.
//!
//! Whether a font may be embedded is decided by `fsType` in its `OS/2` table.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pw_model::{Document, FontEmbedding, MarkKind};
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
fn used_chars(doc: &Document, book: &FontBook) -> Chars {
    let mut out = Chars::new();
    let families = |f: Option<(Arc<Loaded>, Arc<Loaded>)>, named: &Option<String>| -> Vec<String> {
        let mut v: Vec<String> = named.iter().map(|n| canonical(book, n)).collect();
        // With "Automatic", the paired font for alphanumerics is used too
        v.extend(f.into_iter().flat_map(|f| [f.0.font.family.clone(), f.1.font.family.clone()]));
        v.sort();
        v.dedup();
        v
    };
    let t = Typeset::of_doc(doc);
    // In table header rows, the table of contents and so on, body characters appear in the heading font and
    // heading characters in the body font, so both basic fonts get all the characters
    let mut base = families(book.body(t, &doc.fonts, 400), &doc.fonts.body);
    base.extend(families(book.heading_of(t, doc, 700), &doc.fonts.heading));
    base.sort();
    base.dedup();
    let mut add = |names: &[String], chars: &mut dyn Iterator<Item = char>| {
        let chars: Vec<char> = chars.collect();
        for n in names {
            out.entry(n.clone()).or_default().extend(chars.iter().copied());
        }
    };
    // Page numbers, list bullets and numbers, indents, and the title of the table of contents
    add(&base, &mut "0123456789.・•◦‣○●■-—()（） \u{3000}".chars());
    add(&base, &mut doc.toc_title().chars());
    for b in doc.blocks() {
        add(&base, &mut b.text().chars());
        // On manuscript paper, the description is written in place of a picture
        if let Some(p) = b.picture() {
            add(&base, &mut p.alt.chars());
        }
        for m in b.marks().iter() {
            match &m.kind {
                MarkKind::Font(f) => {
                    let text = pw_model::text::slice(b.text(), m.range.clone()).unwrap_or_default();
                    add(&[canonical(book, f)], &mut text.chars());
                }
                MarkKind::Ruby { text, .. } | MarkKind::Footnote(text) => add(&base, &mut text.chars()),
                // Formulas on manuscript paper, and formulas that cannot be typeset, appear as the characters
                // that were written
                MarkKind::Math { latex, .. } => add(&base, &mut latex.chars()),
                _ => {}
            }
        }
    }
    out
}

/// The fonts set in the document that are not on this PC (including the font for formulas).
pub(crate) fn missing(doc: &Document, book: &FontBook) -> Vec<String> {
    let f = &doc.fonts;
    let mut names: BTreeSet<&str> = [&f.body, &f.heading, &f.math].into_iter().flatten().map(String::as_str).collect();
    names.extend(doc.blocks().iter().flat_map(|b| b.marks().iter()).filter_map(|m| if let MarkKind::Font(f) = &m.kind { Some(f.as_str()) } else { None }));
    names.into_iter().filter(|n| book.get(n, 400).is_none()).map(String::from).collect()
}

fn canonical(book: &FontBook, name: &str) -> String {
    book.get(name, 400).map_or_else(|| name.to_string(), |l| l.font.family.clone())
}

/// Other names that the document uses for `family` (such as "メイリオ" for "Meiryo").
pub(crate) fn aliases(doc: &Document, book: &FontBook, family: &str) -> Vec<String> {
    let base = [&doc.fonts.body, &doc.fonts.heading, &doc.fonts.math].into_iter().flatten();
    let marks = doc.blocks().iter().flat_map(|b| b.marks().iter()).filter_map(|m| if let MarkKind::Font(f) = &m.kind { Some(f) } else { None });
    let names: BTreeSet<&String> = base.chain(marks).collect();
    names.into_iter().filter(|n| *n != family && canonical(book, n) == family).cloned().collect()
}

/// Brings the fonts in the opened file in line with how they are named now (earlier versions included them
/// under the Japanese names written in the document). If two names point to the same font, only the first one
/// stays (so that two files with the same name are not written).
fn renamed(carried: &[EmbeddedFont], book: &FontBook) -> Vec<EmbeddedFont> {
    let mut first: BTreeMap<String, &String> = BTreeMap::new();
    let named = carried.iter().map(|f| (canonical(book, &f.family), f));
    named.filter(|(n, f)| **first.entry(n.clone()).or_insert(&f.family) == f.family).map(|(family, f)| EmbeddedFont { family, ..f.clone() }).collect()
}

/// The names of the fonts that appear on the pages, in the record of the opened file, are brought in line in
/// the same way.
pub(crate) fn renamed_chars(page: &Chars, book: &FontBook) -> Chars {
    let mut out = Chars::new();
    for (n, chars) in page {
        out.entry(canonical(book, n)).or_default().extend(chars);
    }
    out
}

/// Whether there are fonts that appear on the pages but whose characters are not known (the record in an
/// opened file has only names), and that could be included but are not.
pub(crate) fn needs_pages(doc: &Document, book: &FontBook, page: &Chars, fonts: &[EmbeddedFont], free: &BTreeSet<String>) -> bool {
    let wanted = |n: &String| match doc.embedding {
        FontEmbedding::Auto => may_share(book, n, free),
        FontEmbedding::Chosen => doc.embed_fonts.iter().any(|x| canonical(book, x) == *n) && book.get(n, 400).is_some_and(|l| may_embed(&l).epub),
        FontEmbedding::Never => false,
    };
    page.iter().any(|(n, c)| c.is_empty() && !fonts.iter().any(|f| f.family == *n) && wanted(n))
}

/// The characters for each font.
pub(crate) type Chars = BTreeMap<String, BTreeSet<char>>;

/// Fonts that were in the opened file.
#[derive(Clone, Debug, Default)]
pub(crate) struct Carried {
    pub fonts: Vec<EmbeddedFont>,
    /// Of these, the ones included by "Redistributable fonts".
    pub auto: BTreeSet<String>,
}

impl Carried {
    fn has(&self, family: &str) -> bool {
        self.fonts.iter().any(|c| c.family == family)
    }

    fn renamed(&self, book: &FontBook) -> Self {
        Self { fonts: renamed(&self.fonts, book), auto: self.auto.iter().map(|n| canonical(book, n)).collect() }
    }

    /// Whether the font may stay under "Redistributable fonts" even if it is not known whether the one on
    /// this PC may be included. Fonts the user chose to include stay only when they are not on this PC.
    fn keeps(&self, family: &str, book: &FontBook) -> bool {
        self.auto.contains(family) || book.get(family, 400).is_none()
    }

    /// The ones that may stay as they are under "Redistributable fonts".
    pub fn kept(&self, book: &FontBook) -> Vec<EmbeddedFont> {
        let c = self.renamed(book);
        c.fonts.iter().filter(|f| c.keeps(&f.family, book)).cloned().collect()
    }

    /// Adds the fonts in `old` that are not here.
    pub fn add_missing(&mut self, old: Self, book: &FontBook) {
        let here: BTreeSet<String> = self.fonts.iter().map(|f| canonical(book, &f.family)).collect();
        for f in old.fonts.into_iter().filter(|f| !here.contains(&canonical(book, &f.family))) {
            if old.auto.contains(&f.family) {
                self.auto.insert(f.family.clone());
            }
            self.fonts.push(f);
        }
    }
}

/// The fonts that appear on the laid-out pages and their characters (without formulas drawn as outlines, and
/// spaces).
pub(crate) fn page_chars(pages: &pw_page::Document) -> Chars {
    let mut out = Chars::new();
    let mut add = |font: usize, text: &str| {
        let f = &pages.fonts[font];
        if f.outline_in_xhtml || text.chars().all(char::is_whitespace) {
            return;
        }
        match out.get_mut(&f.family) {
            Some(s) => s.extend(text.chars()),
            None => {
                out.insert(f.family.clone(), text.chars().collect());
            }
        }
    };
    for i in pages.pages.iter().flat_map(|p| &p.items) {
        match i {
            pw_page::Item::Glyphs(r) => r.glyphs.iter().for_each(|g| add(r.font, &g.text)),
            pw_page::Item::Cell(c) => add(c.run.font, &c.text),
            _ => {}
        }
    }
    out
}

/// Whether all the weights may be put into documents and may be given to anyone.
/// `free` holds the fonts the user marked as free after checking the license.
fn may_share(book: &FontBook, family: &str, free: &BTreeSet<String>) -> bool {
    let all: Vec<_> = [400, 700].into_iter().filter_map(|w| book.get(family, w)).collect();
    !all.is_empty() && all.iter().all(|l| may_embed(l).epub && (free.contains(family) || license(l).is_some()))
}

/// The font for formulas (`None` if there are no formulas). If it is included, it is included whole (with
/// only the characters used, glyphs such as symbols in other sizes and the table for formulas would be
/// missing).
fn math_family(doc: &Document, book: &FontBook) -> Option<String> {
    let has_math = doc.blocks().iter().any(|b| b.marks().iter().any(|m| matches!(m.kind, MarkKind::Math { .. })));
    book.math(&doc.fonts).filter(|_| has_math).map(|m| m.font.family.clone())
}

/// What "Redistributable fonts" includes. `page` holds the fonts and characters that appear on the pages.
pub(crate) fn build_auto(doc: &Document, book: &FontBook, page: &Chars, carried: &Carried, free: &BTreeSet<String>) -> Vec<EmbeddedFont> {
    let carried = &carried.renamed(book);
    let mut used = used_chars(doc, book);
    let mut names: BTreeSet<String> = page.keys().filter(|n| may_share(book, n, free)).cloned().collect();
    // What was in the opened file stays even if the font on this PC cannot be included
    let kept = |n: &&String| carried.has(n) && !names.contains(*n) && carried.keeps(n, book);
    let kept: BTreeSet<String> = used.keys().chain(page.keys()).filter(kept).cloned().collect();
    names.extend(kept.iter().cloned());
    for (n, chars) in page {
        used.entry(n.clone()).or_default().extend(chars);
    }
    let math = math_family(doc, book).filter(|m| names.contains(m));
    make(&names, &used, math.as_ref(), book, &carried.fonts, &kept)
}

/// Fonts that appear on the pages but are not in the document (also those with missing characters).
pub(crate) fn left_out(page: &Chars, fonts: &[EmbeddedFont], book: &FontBook) -> Vec<String> {
    let lacks = |n: &String, chars: &BTreeSet<char>| {
        let faces: Vec<_> = fonts.iter().filter(|f| f.family == *n).filter_map(|f| pw_page::Face::new(&f.data, 0)).collect();
        if faces.is_empty() {
            return true;
        }
        // Characters that the font on this PC does not have did not appear in it in the first place
        let Some(l) = book.get(n, 400) else { return false };
        let Some(here) = pw_page::Face::new(&l.data, l.font.index) else { return false };
        chars.iter().any(|c| here.has_char(*c) && !faces.iter().any(|f| f.has_char(*c)))
    };
    page.iter().filter(|(n, c)| lacks(n, c)).map(|(n, _)| n.clone()).collect()
}

/// Fonts included by an earlier version that show other characters and cannot be fixed.
pub(crate) fn unusable(f: &EmbeddedFont) -> bool {
    pw_page::has_broken_tables(&f.data) && pw_page::without_broken_tables(&f.data).is_none()
}

/// Fonts that were in the opened file but were left out because they show other characters, and whose
/// originals are not on this PC either.
pub(crate) fn lost(carried: &[EmbeddedFont], fonts: &[EmbeddedFont], book: &FontBook) -> Vec<String> {
    let gone = |n: &String| book.family(n).is_none() && !fonts.iter().any(|f| f.family == *n);
    let mut out: Vec<String> = carried.iter().filter(|c| unusable(c)).map(|c| c.family.clone()).filter(gone).collect();
    out.dedup();
    out
}

/// The fonts in use and their characters, as far as the settings of the document tell (without formulas and
/// the paired font for Latin letters and digits).
pub(crate) fn doc_chars(doc: &Document, book: &FontBook) -> Chars {
    let t = Typeset::of_doc(doc);
    let mut names: BTreeSet<String> = BTreeSet::new();
    for b in doc.blocks().iter().filter(|b| !b.text().trim().is_empty()) {
        names.extend(b.marks().iter().filter_map(|m| if let MarkKind::Font(f) = &m.kind { Some(canonical(book, f)) } else { None }));
        let base = if matches!(b.kind(), pw_model::BlockKind::Heading(_)) { book.heading_of(t, doc, 700) } else { book.body(t, &doc.fonts, 400) };
        names.extend(base.map(|f| f.0.font.family.clone()));
    }
    let mut out = used_chars(doc, book);
    out.retain(|n, _| names.contains(n));
    out
}

/// Makes the files of the fonts chosen in the document. For those not on this PC, what was in the opened file
/// (`carried`) is used as it is. Fonts that must not be included are left out even if they are chosen. `page`
/// holds the fonts and characters that appear on the pages (the characters of substitute fonts are known only
/// from here).
pub(crate) fn build(doc: &Document, book: &FontBook, page: &Chars, carried: &[EmbeddedFont]) -> Vec<EmbeddedFont> {
    if doc.embedding != FontEmbedding::Chosen || doc.embed_fonts.is_empty() {
        return Vec::new();
    }
    let carried = &renamed(carried, book);
    let mut used = used_chars(doc, book);
    for (n, chars) in page {
        used.entry(n.clone()).or_default().extend(chars);
    }
    let mut names: BTreeSet<String> = doc.embed_fonts.iter().map(|n| canonical(book, n)).collect();
    // The alphanumeric font paired with "Automatic" is not listed, but embedded together
    let t = Typeset::of_doc(doc);
    for f in [book.body(t, &doc.fonts, 400), book.heading_of(t, doc, 700)].into_iter().flatten() {
        if names.contains(&f.0.font.family) {
            names.insert(f.1.font.family.clone());
        }
    }
    let math = math_family(doc, book);
    // When saving without laying out pages, the characters of substitute fonts are not known. Include the
    // characters that no other font has
    let mut kept = BTreeSet::new();
    if page.is_empty() {
        let faces: Vec<Arc<Loaded>> = used.keys().filter_map(|n| book.get(n, 400)).collect();
        let faces: Vec<_> = faces.iter().filter_map(|l| pw_page::Face::new(&l.data, l.font.index)).collect();
        let all: BTreeSet<char> = used.values().flatten().copied().collect();
        let lacking: BTreeSet<char> = all.into_iter().filter(|c| !faces.iter().any(|f| f.has_char(*c))).collect();
        for n in names.iter().filter(|n| !used.contains_key(*n) && math.as_ref() != Some(n)).cloned().collect::<Vec<_>>() {
            if lacking.is_empty() && carried.iter().any(|c| c.family == n) {
                kept.insert(n.clone());
            }
            used.insert(n, lacking.clone());
        }
    }
    make(&names, &used, math.as_ref(), book, carried, &kept)
}

/// Whether what was in the opened file (`carried`) has the same weight as the one on this PC (`here`) and has
/// all the characters in use. If so, it is used as it is (so that saving again does not change the look by
/// switching to another version of the font).
fn still_fits(family: &str, chars: &BTreeSet<char>, whole: bool, here: &[(Arc<Loaded>, pw_page::Face)], carried: &[EmbeddedFont]) -> bool {
    !here.is_empty()
        && here.iter().all(|(l, face)| {
            let old = carried.iter().find(|c| c.family == family && c.weight == l.font.weight);
            let Some(old) = old.filter(|c| !pw_page::variable::is_variable(&c.data, 0) && !pw_page::has_broken_tables(&c.data)).and_then(|c| pw_page::Face::new(&c.data, 0)) else { return false };
            // Fonts included whole also need the glyphs that no character maps to
            (!whole || old.glyph_count() >= face.glyph_count()) && chars.iter().all(|c| old.has_char(*c) || !face.has_char(*c))
        })
}

/// Makes the files for `names`. `math` is included whole. For `kept`, the font that was in the opened file is
/// used even if this PC has it.
fn make(names: &BTreeSet<String>, used: &Chars, math: Option<&String>, book: &FontBook, carried: &[EmbeddedFont], kept: &BTreeSet<String>) -> Vec<EmbeddedFont> {
    let none = BTreeSet::new();
    let mut out: Vec<EmbeddedFont> = Vec::new();
    for (n, family) in names.iter().enumerate() {
        let whole = math == Some(family);
        let chars = used.get(family).unwrap_or(&none);
        if chars.is_empty() && !whole && !kept.contains(family) {
            continue;
        }
        // The other weights on this PC
        let mut loaded: Vec<Arc<Loaded>> = Vec::new();
        for l in [400, 700].into_iter().filter_map(|w| book.get(family, w)) {
            if !loaded.iter().any(|x| x.font.weight == l.font.weight) {
                loaded.push(l);
            }
        }
        let faces = loaded.iter().filter_map(|l| Some((l.clone(), pw_page::Face::new(&l.data, l.font.index)?)));
        let here: Vec<_> = faces.filter(|(_, f)| f.embedding().epub && (whole || chars.iter().any(|c| f.has_char(*c)))).collect();
        if kept.contains(family) || loaded.is_empty() || still_fits(family, chars, whole, &here, carried) {
            for c in carried.iter().filter(|c| c.family == *family) {
                let ext = c.name.rsplit('.').next().unwrap_or("ttf");
                let license = c.license.as_ref().map(|l| (format!("f{}-license.txt", n + 1), l.1.clone()));
                let mut new = EmbeddedFont { name: format!("f{}-{}.{ext}", n + 1, c.weight), license, ..c.clone() };
                // Repair fonts included by earlier versions that other readers do not use
                if pw_page::has_broken_tables(&new.data) {
                    // One that cannot be fixed would show other characters, so it is not included (and is
                    // reported as a font that was not included)
                    let Some(d) = pw_page::without_broken_tables(&new.data) else { continue };
                    new.data = d;
                }
                out.push(new);
            }
            continue;
        }
        for (l, face) in &here {
            let font = page_font(l);
            // Fonts in a form that cannot be subset are embedded whole
            let part = if face.cuts_for_epub() && !whole { pw_page::font_subset(&font, chars) } else { None };
            let Some(data) = part.or_else(|| pw_page::font_file(&font)) else { continue };
            let ext = if data.starts_with(b"OTTO") { "otf" } else { "ttf" };
            out.push(EmbeddedFont {
                family: family.clone(),
                weight: l.font.weight,
                name: format!("f{}-{}.{ext}", n + 1, l.font.weight),
                data,
                license: license(l).map(|t| (format!("f{}-license.txt", n + 1), t)),
            });
        }
    }
    out
}

/// If file names clash in what came from another file (such as when going back to an earlier version), all of
/// them get new names. Written with the clash, the contents of one would be replaced with those of the other.
pub(crate) fn with_own_names(mut fonts: Vec<EmbeddedFont>) -> Vec<EmbeddedFont> {
    let clash = |a: &EmbeddedFont, b: &EmbeddedFont| a.name == b.name || a.family != b.family && matches!((&a.license, &b.license), (Some(a), Some(b)) if a.0 == b.0);
    if !fonts.iter().enumerate().any(|(i, a)| fonts[..i].iter().any(|b| clash(a, b))) {
        return fonts;
    }
    let first: Vec<usize> = fonts.iter().map(|f| 1 + fonts.iter().position(|x| x.family == f.family).unwrap_or(0)).collect();
    for (i, f) in fonts.iter_mut().enumerate() {
        let ext = f.name.rsplit('.').next().unwrap_or("ttf");
        f.name = format!("f{}-{}.{ext}", i + 1, f.weight);
        if let Some(l) = &mut f.license {
            l.0 = format!("f{}-license.txt", first[i]);
        }
    }
    fonts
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

/// Whether it will be included whole in an EPUB.
pub fn goes_whole(l: &Loaded) -> bool {
    !pw_page::Face::new(&l.data, l.font.index).is_some_and(|f| f.cuts_for_epub())
}

/// Whether this font may be embedded in documents.
pub fn may_embed(l: &Loaded) -> Embedding {
    pw_page::Face::new(&l.data, l.font.index).map(|f| f.embedding()).unwrap_or(Embedding { epub: false, pdf: false, subset: false, restricted: true })
}
