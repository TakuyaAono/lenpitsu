//! Writing and reading the saved file (EPUB).
//!
//! By default it contains both versions: the author's layout version (`layout/package.opf`, fixed layout,
//! first in the container) and the reflowable version (`flow/package.xml`, the manuscript). The author's
//! layout version is laid out again only when the flow_hash of the reflowable version changed
//! ([`LayoutCache`]). Autosave and the like write only the reflowable version ([`SaveOptions::draft`]). When
//! the user chose reflowable too, only the reflowable version is written, and the choice is kept in the
//! manifest ([`SaveOptions::reflow_only`]). On reading, the reflowable version is used if there is one,
//! otherwise the first rendition. Information specific to the application (protected blocks, AI permission,
//! layout mode) goes into `postword/manifest.json`.

use crate::embed::{Carried, Chars, EmbeddedFont};
use crate::images::{self, Images};
use std::io::Cursor;

use epub_multi::{
    Container, ContainerMetadata, EpubReader, EpubWriter, Item, Itemref, Package, Rootfile, Selection,
    nav_xhtml, resolve_href,
};
use crate::flow::{PackagePart, Width};
use pw_model::{MarkKind, BaseFonts, BodyText, Document, FontEmbedding, GridSetup, IdGen, ImageData, Mode, PageSetup, Picture};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::flow::{self, ReadNotes};

/// The version of the format of the files this app saves.
///
/// Raise it when adding something that is lost when an earlier version reads it (a new kind of paragraph, a
/// mark, and so on). A file with a larger number is confirmed before it is saved over.
///
/// - 1: the first form
/// - 2: the table of contents and the look (added in 2026.12.31.01, but the number stayed 1)
/// - 3: documents set to include no fonts (saving in an earlier version loses the choice, and the next
///   version would include fonts)
pub const FORMAT_VERSION: u32 = 3;

/// The number needed to read the document. A document that uses nothing new is written with the smaller
/// number, so that no message appears in earlier versions.
fn format_for(doc: &Document) -> u32 {
    let no_fonts = match doc.embedding {
        FontEmbedding::Auto => false,
        FontEmbedding::Chosen => doc.embed_fonts.is_empty(),
        FontEmbedding::Never => true,
    };
    if no_fonts {
        3
    } else if doc.toc().is_some() || doc.look.is_some() {
        2
    } else {
        1
    }
}
// Do not add pictures that are too large to read
const _: () = assert!(pw_image::MAX_BYTES as u64 == epub_multi::MAX_FILE);

const FLOW_OPF: &str = "flow/package.xml";
/// The name used when there is only the reflowable version. Kindle can convert neither a zip with two `.opf`
/// files nor one with none.
const FLOW_ONLY_OPF: &str = "flow/package.opf";
const LAYOUT_OPF: &str = "layout/package.opf";
const MANIFEST: &str = "postword/manifest.json";

/// `postword/manifest.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppManifest {
    pub format_version: u32,
    pub app_version: String,
    /// SHA-256 of the XHTML and CSS of the reflowable version, concatenated in order.
    pub flow_hash: String,
    /// The digest of the CSS of the reflowable version (to tell whether other software changed it; empty for
    /// old files without the record).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub css_hash: String,
    /// The flow_hash when the author's layout version was made (empty if there is no such version).
    #[serde(default)]
    pub layout_built_from: String,
    /// AI permission per document (`read_only`, `approval`, `auto`. Without it, the global setting applies).
    #[serde(default)]
    pub ai_policy: Option<String>,
    /// Blocks the AI cannot rewrite.
    #[serde(default)]
    pub protected_ids: Vec<String>,
    /// Layout mode (`yokogaki`, `genko`).
    #[serde(default)]
    pub mode: String,
    /// The engine and version that laid out the author's layout version (empty if there is no such version).
    #[serde(default)]
    pub layout_engine: String,
    /// The user chose to save the reflowable version only. Stays false when only autosave wrote just the
    /// reflowable version.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reflow_only: bool,
    /// The title was taken from the file name (saving under another name changes the title too). `None` for
    /// old files without a record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_from_file: Option<bool>,
    /// Paper and margins of the author's layout version (for the current layout. Only if specified).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageRecord>,
    /// Paper and margins of the other layout (only if specified).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_page: Option<PageRecord>,
    /// Grid of the manuscript paper (only if specified).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<GridRecord>,
    /// Character size and line spacing of the body text in the author's layout version (only when specified).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_text: Option<BodyTextRecord>,
    /// Base fonts (only when specified).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fonts: Option<FontsRecord>,
    /// The look (only when it is not standard). Read without fixing its form, so that a broken value does not
    /// keep the document from opening.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<serde_json::Value>,
    /// Embedded fonts (only those the user chose).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub embedded_fonts: Vec<EmbeddedRecord>,
    /// How the fonts to include are decided (`auto`, `chosen`, `never`. Empty for old files without a
    /// record).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub font_embedding: String,
    /// The fonts that appear on the pages of the author's layout version (without formulas). Used to tell,
    /// without laying out again, when they can now be included.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_fonts: Vec<String>,
    /// The fonts that were not on the PC when the author's layout version was laid out (set in the document).
    /// It is laid out again when saved on a PC that has them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_fonts: Vec<String>,
    /// How fonts are treated in the author's layout version (`reference`: not embedded, `embed`: embedded).
    #[serde(default)]
    pub layout_fonts: String,
    /// The pages could not be laid out, so only the reflowable version was written (not the form the user
    /// chose).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub layout_failed: bool,
}

/// Record of paper and margins. All lengths are in units of 0.1mm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRecord {
    pub width: u16,
    pub height: u16,
    pub top: u16,
    pub bottom: u16,
    pub left: u16,
    pub right: u16,
}

/// Record of the character size and line spacing of the body text, both in units of 0.1pt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyTextRecord {
    pub size: u16,
    pub pitch: u16,
}

/// Record of the grid of the manuscript paper. The text size is in units of 0.1pt, and if missing, as large
/// as the paper allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GridRecord {
    pub chars: u16,
    pub lines: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u16>,
    pub ruled: bool,
    pub hang: bool,
    pub strict: bool,
}

impl From<GridSetup> for GridRecord {
    fn from(g: GridSetup) -> Self {
        Self { chars: g.chars, lines: g.lines, size: g.size, ruled: g.ruled, hang: g.hang, strict: g.strict }
    }
}

impl From<GridRecord> for GridSetup {
    fn from(g: GridRecord) -> Self {
        Self { chars: g.chars, lines: g.lines, size: g.size, ruled: g.ruled, hang: g.hang, strict: g.strict }.normalized()
    }
}

/// Record of the base fonts (family names). Those not specified are "Automatic".
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontsRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub math: Option<String>,
}

impl From<PageSetup> for PageRecord {
    fn from(p: PageSetup) -> Self {
        Self { width: p.width, height: p.height, top: p.top, bottom: p.bottom, left: p.left, right: p.right }
    }
}

impl From<PageRecord> for PageSetup {
    fn from(p: PageRecord) -> Self {
        Self { width: p.width, height: p.height, top: p.top, bottom: p.bottom, left: p.left, right: p.right }.normalized()
    }
}

/// Record of embedded fonts. For those chosen but not embeddable, `files` is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddedRecord {
    pub family: String,
    /// `(weight, path in the EPUB)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<(u16, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Embedded as the font paired with "Automatic" (not chosen by the user).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paired: bool,
}

/// Options for saving.
#[derive(Clone, Debug, Default)]
pub struct SaveOptions {
    pub app_version: String,
    pub ai_policy: Option<String>,
    /// The user chose the reflowable version only (the default is both versions). Only the reflowable version
    /// is written, and the choice is kept in the manifest (so that it is saved in the same form after
    /// reopening).
    pub reflow_only: bool,
    /// A draft, such as autosave. Writes only the reflowable version whatever form was chosen (no layout
    /// while typing). The manifest still records `reflow_only`.
    pub draft: bool,
    /// The title was taken from the file name (kept in the manifest).
    pub title_from_file: bool,
    /// Title for a document without one. If empty, [`UNTITLED`].
    pub untitled: String,
    /// Fonts the user marked as redistributable after checking the license (family names).
    pub free_fonts: std::collections::BTreeSet<String>,
}

/// The result of `f`. If it stops partway because a font cannot be read, continues with `other` (so that a
/// font never keeps the text from being saved).
fn or_else_panicking<T>(f: impl FnOnce() -> T, other: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| other())
}

/// What a document without a name or title is called (window title, initial file name, `dc:title` of an EPUB
/// without a title). The same whatever the UI or document language.
pub const UNTITLED: &str = "NewDocument";

/// The laid-out author's layout version (reused in the next save if the flow_hash is the same).
#[derive(Clone, Debug, Default)]
pub struct LayoutCache {
    built: Option<BuiltLayout>,
    /// Number of layouts done (for checking whether it was reused).
    builds: usize,
    /// Fonts that were in the opened file (so that fonts not on this PC remain when saving again).
    carried: Carried,
    /// Fonts that appeared on the pages but were not included in the document in the previous save.
    left_out: Vec<String>,
    /// The pages could not be laid out at the last save.
    failed: bool,
    #[cfg(test)]
    break_layout: bool,
}

#[derive(Clone, Debug)]
struct BuiltLayout {
    flow_hash: String,
    engine: String,
    package: Package,
    /// `(path in the zip, contents)`. Does not include the package document (it is written with the date at
    /// every save).
    files: Vec<(String, Vec<u8>)>,
    pages: usize,
    /// The digest of the contents without the fonts (empty if taken over from the opened file).
    content_hash: String,
    /// The fonts that appear on the pages and their characters (no characters if taken over from the opened
    /// file). `None` for old files without a record.
    page_fonts: Option<Chars>,
    /// The fonts that were not on this PC at layout time (it was laid out with substitutes).
    missing: Vec<String>,
}

impl LayoutCache {
    /// A copy with only what autosave (`draft`) needs (without the laid-out author's layout version).
    pub fn for_draft(&self) -> Self {
        Self { carried: self.carried.clone(), ..Self::default() }
    }

    /// When replacing the document with what was opened from `from`, takes over the fonts in it. For those
    /// not in `from`, the current ones stay.
    pub fn take_fonts(&mut self, from: Self) {
        let mut new = from.carried;
        if new.fonts.is_empty() {
            return;
        }
        new.add_missing(std::mem::take(&mut self.carried), &crate::fonts::book());
        self.carried = new;
    }

    /// The names of the fonts in the opened file that can be kept.
    pub fn carried_fonts(&self) -> Vec<String> {
        self.carried.fonts.iter().filter(|f| !crate::embed::unusable(f)).map(|f| f.family.clone()).collect()
    }

    /// Fonts that appeared on the pages but were not included in the document in the previous save (one with
    /// the author's layout version).
    pub fn left_out(&self) -> &[String] {
        &self.left_out
    }

    /// Whether the pages could not be laid out at the last save (the text is saved as a reflowable version).
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Number of pages of the author's layout version laid out last.
    pub fn pages(&self) -> Option<usize> {
        self.built.as_ref().map(|b| b.pages)
    }

    /// Number of layouts done with this cache (a version taken over from an opened file does not count).
    pub fn builds(&self) -> usize {
        self.builds
    }

    /// Whether the author's layout version of the opened file was taken over.
    pub fn is_loaded(&self) -> bool {
        self.built.is_some() && self.builds == 0
    }
}

/// Lays out the author's layout version.
fn build_layout(doc: &Document, pages: &pw_page::Document, title: &str, lang: &str, flow_hash: &str, embedded: &[EmbeddedFont]) -> BuiltLayout {
    use frame_xhtml as fx;
    let images = Images::of(doc);
    // A picture without contents (not found in the opened document) is shown in fixed layout as a frame and
    // text
    let frame_pages = pw_page::to_frame_pages(pages, &|i| {
        let d = &pages.images[i].data;
        (!d.bytes().is_empty()).then(|| images.href(d, "../"))
    });
    let faces = pw_page::epub_fonts(pages, &|f| {
        let e = embedded.iter().find(|e| e.family == f.family && e.weight == f.weight)?;
        Some(format!("../../{}{}", crate::embed::DIR, e.name))
    });
    let mut pkg = Package::new(&doc.meta.identifier, title, lang, "");
    if !doc.meta.author.is_empty() {
        pkg.creators.push(doc.meta.author.clone());
    }
    pkg.add_meta("rendition:layout", "pre-paginated");
    pkg.add_meta("rendition:spread", "none");
    pkg.add_meta("rendition:orientation", "auto");
    if doc.mode == Mode::Genko {
        pkg.page_progression_direction = Some("rtl".into());
    }
    let mut files = Vec::new();
    files.push(("layout/css/page.css".to_string(), fx::page_css(&faces).into_bytes()));
    pkg.add_item(Item::new("css", "css/page.css", "text/css"));
    // Math is drawn as outlines, so do not list fonts used only for math
    let drawn = |e: &&EmbeddedFont| pages.fonts.iter().any(|f| !f.outline_in_xhtml && f.family == e.family);
    let used: Vec<EmbeddedFont> = embedded.iter().filter(drawn).cloned().collect();
    add_font_items(&mut pkg, &used);
    add_image_items(&mut pkg, &images);
    let opts = fx::PageOptions { title: title.into(), lang: lang.into(), css_href: "css/page.css".into() };
    let mut toc = Vec::new();
    for (i, page) in frame_pages.iter().enumerate() {
        let name = pw_page::page_file(i);
        files.push((format!("layout/{name}"), fx::page_xhtml(page, &opts).into_bytes()));
        let mut item = Item::new(format!("pg{:04}", i + 1), &name, "application/xhtml+xml");
        if fx::uses_svg(page) {
            item = item.with_properties("svg");
        }
        pkg.add_item(item);
        pkg.spine.push(Itemref::new(format!("pg{:04}", i + 1)));
        // Table of contents: the pages where level 1 headings start
        for id in &page.src_ids {
            if let Some(b) = doc.blocks().iter().find(|b| b.id.as_str() == id.as_str())
                && b.attrs.kind == pw_model::BlockKind::Heading(1)
                && !toc.iter().any(|(_, h): &(String, String)| h == &name)
            {
                toc.push((b.label(), name.clone()));
            }
        }
    }
    if toc.first().is_none_or(|(_, h)| h != "page-0001.xhtml") {
        toc.insert(0, (title.to_string(), "page-0001.xhtml".to_string()));
    }
    files.push(("layout/nav.xhtml".to_string(), nav_xhtml(title, lang, &toc).into_bytes()));
    pkg.add_item(Item::new("nav", "nav.xhtml", "application/xhtml+xml").with_properties("nav"));
    BuiltLayout {
        flow_hash: flow_hash.to_string(),
        engine: crate::layout::engine_name(doc.mode).to_string(),
        package: pkg,
        files,
        pages: frame_pages.len(),
        content_hash: String::new(),
        page_fonts: Some(crate::embed::page_chars(pages)),
        missing: crate::embed::missing(doc, &crate::fonts::book()),
    }
}

/// Lists the embedded fonts in the package document.
fn add_font_items(pkg: &mut Package, fonts: &[EmbeddedFont]) {
    let mut licenses: Vec<&str> = Vec::new();
    for (i, f) in fonts.iter().enumerate() {
        pkg.add_item(Item::new(format!("font{}", i + 1), format!("../{}{}", crate::embed::DIR, f.name), f.media_type()));
        if let Some((name, _)) = &f.license
            && !licenses.contains(&name.as_str())
        {
            licenses.push(name);
            pkg.add_item(Item::new(format!("font-license{}", licenses.len()), format!("../{}{name}", crate::embed::DIR), "text/plain"));
        }
    }
}

/// Lists the pictures in the package document.
fn add_image_items(pkg: &mut Package, images: &Images) {
    for (i, (d, name)) in images.files().enumerate() {
        pkg.add_item(Item::new(format!("img{:03}", i + 1), format!("../{}{name}", images::DIR), d.media_type()));
    }
}

/// Writes the picture files.
fn write_images<W: std::io::Write + std::io::Seek>(w: &mut EpubWriter<W>, images: &Images) -> Result<(), String> {
    for (d, name) in images.files() {
        let path = format!("{}{name}", images::DIR);
        // Pictures in supported formats are already compressed
        let r = if d.size().is_some() { w.add_stored(&path, d.bytes()) } else { w.add_file(&path, d.bytes()) };
        r.map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Writes the font files to embed.
fn write_fonts<W: std::io::Write + std::io::Seek>(w: &mut EpubWriter<W>, fonts: &[EmbeddedFont]) -> Result<(), String> {
    let mut done: Vec<&str> = Vec::new();
    for f in fonts {
        for (name, data) in std::iter::once((&f.name, &f.data)).chain(f.license.iter().map(|l| (&l.0, &l.1))) {
            if !done.contains(&name.as_str()) {
                done.push(name);
                w.add_file(&format!("{}{name}", crate::embed::DIR), data).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

/// A document that was read.
#[derive(Debug)]
pub struct Loaded {
    pub doc: Document,
    pub manifest: Option<AppManifest>,
    pub notes: ReadNotes,
    /// The author's layout version of the file (only if unchanged since it was made from the text; reused in
    /// the next save if the text does not change).
    pub layout: LayoutCache,
    /// Whether the file has a fixed-layout version (including those made by other tools). If not, it is an
    /// EPUB with only the reflowable version.
    pub has_fixed: bool,
}

/// Whether the rendition is fixed layout.
fn is_fixed(rf: &Rootfile, p: &Package) -> bool {
    match rf.selection.layout.as_deref() {
        Some(l) => l == "pre-paginated",
        None => p.meta_value("rendition:layout") == Some("pre-paginated"),
    }
}

/// Takes over the author's layout version of the file, only when the text (reflowable version) is as it was
/// when the layout was made (`layout_built_from` equals `flow_hash`).
fn inherit_layout<R: std::io::Read + std::io::Seek>(
    r: &mut EpubReader<R>,
    renditions: &[(Rootfile, Package)],
    manifest: Option<&AppManifest>,
) -> LayoutCache {
    let Some(m) = manifest.filter(|m| !m.layout_built_from.is_empty() && m.layout_built_from == m.flow_hash) else {
        return LayoutCache::default();
    };
    let Some((root, pkg)) = renditions.iter().find(|(rf, p)| {
        rf.full_path == LAYOUT_OPF
            && (rf.selection.layout.as_deref() == Some("pre-paginated") || p.meta_value("rendition:layout") == Some("pre-paginated"))
    }) else {
        return LayoutCache::default();
    };
    let mut files = Vec::new();
    for name in r.file_names() {
        if name == root.full_path || !(name.starts_with("layout/") || name.starts_with("shared/")) || name.starts_with(crate::embed::DIR) || name.starts_with(images::DIR) {
            continue;
        }
        match r.read_file(&name) {
            Ok(data) => files.push((name, data)),
            Err(_) => return LayoutCache::default(),
        }
    }
    LayoutCache {
        built: Some(BuiltLayout {
            flow_hash: m.layout_built_from.clone(),
            engine: m.layout_engine.clone(),
            package: pkg.clone(),
            files,
            pages: pkg.spine.len(),
            content_hash: String::new(),
            page_fonts: (!m.font_embedding.is_empty()).then(|| m.page_fonts.iter().map(|n| (n.clone(), Default::default())).collect()),
            missing: m.missing_fonts.clone(),
        }),
        builds: 0,
        ..LayoutCache::default()
    }
}

/// Title and language for export.
fn title_and_language(doc: &Document, opts: &SaveOptions) -> (String, String) {
    let title = match (doc.meta.title.is_empty(), opts.untitled.is_empty()) {
        (false, _) => doc.meta.title.clone(),
        (true, false) => opts.untitled.clone(),
        (true, true) => UNTITLED.to_string(),
    };
    let lang = if doc.meta.language.is_empty() { "ja".to_string() } else { doc.meta.language.clone() };
    (title, lang)
}

/// Container entry of the author's layout version.
fn layout_rootfile() -> Rootfile {
    Rootfile::new(LAYOUT_OPF).with_selection(Selection {
        layout: Some("pre-paginated".into()),
        label: Some(pw_i18n::tr("rendition-layout")),
        ..Selection::default()
    })
}

/// Makes an EPUB with only the author's layout version (for export. It does not contain the manuscript, so it
/// is not a file to edit in Lenpitsu).
pub fn save_fixed(doc: &mut Document, opts: &SaveOptions) -> Result<Vec<u8>, String> {
    save_fixed_with(doc, opts, &mut LayoutCache::default())
}

/// [`save_fixed`]. `cache` is used to take over fonts not on this PC from the opened file (the fonts that
/// were not included stay too).
pub fn save_fixed_with(doc: &mut Document, opts: &SaveOptions, cache: &mut LayoutCache) -> Result<Vec<u8>, String> {
    if doc.meta.identifier.is_empty() {
        doc.meta.identifier = new_uuid_urn();
    }
    let (title, lang) = title_and_language(doc, opts);
    let book = crate::fonts::book();
    let pages = crate::layout::layout(doc, &title)?;
    let page = crate::embed::page_chars(&pages);
    let mut fonts = match doc.embedding {
        FontEmbedding::Auto => crate::embed::build_auto(doc, &book, &page, &cache.carried, &opts.free_fonts),
        _ => crate::embed::build(doc, &book, &page, &cache.carried.fonts),
    };
    cache.left_out = crate::embed::left_out(&page, &fonts, &book);
    cache.left_out.extend(crate::embed::lost(&cache.carried.fonts, &fonts, &book));
    let mut built = build_layout(doc, &pages, &title, &lang, "", &fonts);
    built.package.modified = utc_now();
    fonts.retain(|f| built.package.manifest.iter().any(|i| i.href.ends_with(&format!("/{}", f.name))));
    let mut w = EpubWriter::new(Cursor::new(Vec::new())).map_err(|e| e.to_string())?;
    for (path, data) in &built.files {
        w.add_file(path, data).map_err(|e| e.to_string())?;
    }
    write_fonts(&mut w, &fonts)?;
    write_images(&mut w, &Images::of(doc))?;
    w.add_file(LAYOUT_OPF, built.package.to_xml().as_bytes()).map_err(|e| e.to_string())?;
    // There is only one version, so do not write how to select one (rendition:layout and so on)
    let container = Container { rootfiles: vec![Rootfile::new(LAYOUT_OPF)] };
    Ok(w.finish(&container, None).map_err(|e| e.to_string())?.into_inner())
}

/// Turns a document into EPUB (calls [`save_with`] without reusing a laid-out author's layout version).
pub fn save(doc: &mut Document, opts: &SaveOptions) -> Result<Vec<u8>, String> {
    save_with(doc, opts, &mut LayoutCache::default())
}

/// Turns a document into EPUB. If the identifier (`meta.identifier`) is empty, creates one. By default both
/// versions are included, and the author's layout version is laid out again only when the flow_hash of
/// `cache` differs.
pub fn save_with(doc: &mut Document, opts: &SaveOptions, cache: &mut LayoutCache) -> Result<Vec<u8>, String> {
    if doc.meta.identifier.is_empty() {
        doc.meta.identifier = new_uuid_urn();
    }
    let doc = &*doc;
    let (title, lang) = title_and_language(doc, opts);
    let modified = utc_now();
    let rtl = doc.mode == Mode::Genko;

    let chapters = flow::chapters(doc, &title);
    let mut pkg = Package::new(&doc.meta.identifier, &title, &lang, &modified);
    if !doc.meta.author.is_empty() {
        pkg.creators.push(doc.meta.author.clone());
    }
    pkg.add_meta("rendition:layout", "reflowable");
    if rtl {
        pkg.page_progression_direction = Some("rtl".into());
    }
    let mut w = EpubWriter::new(Cursor::new(Vec::new())).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    for (i, c) in chapters.iter().enumerate() {
        let id = format!("ch{:03}", i + 1);
        let mut item = Item::new(&id, &c.href, "application/xhtml+xml");
        if c.xhtml.contains("<math ") {
            item = item.with_properties("mathml");
        }
        pkg.add_item(item);
        pkg.spine.push(Itemref::new(&id));
        w.add_file(&format!("flow/{}", c.href), c.xhtml.as_bytes()).map_err(|e| e.to_string())?;
        hash.update(c.xhtml.as_bytes());
    }
    // From here on, it changes with the included fonts
    let start = hash.clone();
    let digests: Vec<String> = Images::of(doc).files().map(|(d, _)| images::digest(d).to_string()).collect();
    let flow_hash_of = |css: &str, fonts: &[EmbeddedFont]| {
        let mut hash = start.clone();
        hash.update(css.as_bytes());
        digests.iter().for_each(|d| hash.update(d.as_bytes()));
        // Put the mode and the title into the flow_hash too, so that a change in how it is laid out triggers
        // a new layout
        hash.update(format!("{:?}\n{title}", doc.mode).as_bytes());
        if let Some(p) = doc.page {
            hash.update(format!("\n{p:?}").as_bytes());
        }
        if let Some(g) = doc.grid.filter(|_| doc.mode == Mode::Genko) {
            hash.update(format!("\n{g:?}").as_bytes());
        }
        if let Some(t) = doc.horizontal_text() {
            hash.update(format!("\n{t:?}").as_bytes());
        }
        if doc.fonts != BaseFonts::default() {
            hash.update(format!("\n{:?}", doc.fonts).as_bytes());
        }
        if let Some(l) = &doc.look {
            hash.update(format!("\n{l:?}").as_bytes());
        }
        // Names of the embedded fonts go into the css, and whether there is a license text goes into the
        // package document
        for l in fonts.iter().filter_map(|f| f.license.as_ref()) {
            hash.update(l.0.as_bytes());
        }
        // The author also goes into the package document of the author's layout version (without one, keep
        // the same value as in earlier files)
        if !doc.meta.author.is_empty() {
            hash.update(b"\0author\0");
            hash.update(doc.meta.author.as_bytes());
        }
        format!("sha256:{}", hash.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>())
    };
    // Decide the fonts to include. "Redistributable fonts" looks at what appears on the laid-out pages
    let book = crate::fonts::book();
    let with_layout = !opts.reflow_only && !opts.draft;
    let mut pages = None;
    let content_hash = flow_hash_of("", &[]);
    let lay = |cache: &LayoutCache| {
        #[cfg(test)]
        let break_layout = cache.break_layout;
        #[cfg(not(test))]
        let _ = cache;
        // Always save the text, even if the pages cannot be laid out (a font that cannot be read, a bug in
        // the typesetting and so on)
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            assert!(!break_layout, "試験のために失敗させる");
            crate::layout::layout(doc, &title)
        }))
        .ok()
        .and_then(Result::ok)
    };
    // The contents laid out before (other than fonts) may be the same as the current document
    let same_engine = |b: &&BuiltLayout| {
        b.package.identifier == doc.meta.identifier
            // When the layout version goes up, lay out again even if the text is the same
            && b.engine == crate::layout::engine_name(doc.mode)
            // Even if it was laid out with substitutes, lay out again once the set font can be used
            && !b.missing.iter().any(|n| book.get(n, 400).is_some())
    };
    // For old files without a record, what the settings of the document tell
    let page_fonts_of = |b: &BuiltLayout| b.page_fonts.as_ref().map_or_else(|| crate::embed::doc_chars(doc, &book), |p| crate::embed::renamed_chars(p, &book));
    let fonts = match doc.embedding {
        FontEmbedding::Auto | FontEmbedding::Chosen if with_layout => {
            let auto = doc.embedding == FontEmbedding::Auto;
            let pick = |page: &Chars| {
                let make = || if auto { crate::embed::build_auto(doc, &book, page, &cache.carried, &opts.free_fonts) } else { crate::embed::build(doc, &book, page, &cache.carried.fonts) };
                or_else_panicking(make, || if auto { cache.carried.kept(&book) } else { cache.carried.fonts.clone() })
            };
            let known = cache.built.as_ref().filter(same_engine).filter(|b| b.content_hash.is_empty() || b.content_hash == content_hash).and_then(|b| {
                let page = page_fonts_of(b);
                let fonts = pick(&page);
                let same = flow_hash_of(&theme_css(doc, &fonts), &fonts) == b.flow_hash;
                (same && !crate::embed::needs_pages(doc, &book, &page, &fonts, &opts.free_fonts)).then_some(fonts)
            });
            match known {
                Some(f) => f,
                None => {
                    pages = lay(cache);
                    match &pages {
                        Some(p) => pick(&crate::embed::page_chars(p)),
                        None if auto => cache.carried.kept(&book),
                        None => pick(&Chars::new()),
                    }
                }
            }
        }
        // Drafts keep only what was in the opened file
        FontEmbedding::Auto if opts.draft && !opts.reflow_only => cache.carried.kept(&book),
        FontEmbedding::Auto => Vec::new(),
        _ => or_else_panicking(|| crate::embed::build(doc, &book, &Chars::new(), &cache.carried.fonts), || cache.carried.fonts.clone()),
    };
    let fonts = crate::embed::with_own_names(fonts);
    let css = theme_css(doc, &fonts);
    let flow_hash = flow_hash_of(&css, &fonts);
    pkg.add_item(Item::new("css", "css/theme.css", "text/css"));
    pkg.add_item(Item::new("nav", "nav.xhtml", "application/xhtml+xml").with_properties("nav"));
    add_font_items(&mut pkg, &fonts);
    write_fonts(&mut w, &fonts)?;
    let images = Images::of(doc);
    add_image_items(&mut pkg, &images);
    write_images(&mut w, &images)?;
    w.add_file("flow/css/theme.css", css.as_bytes()).map_err(|e| e.to_string())?;
    let toc: Vec<(String, String)> = chapters.iter().map(|c| (c.label.clone(), c.href.clone())).collect();
    w.add_file("flow/nav.xhtml", nav_xhtml(&title, &lang, &toc).as_bytes()).map_err(|e| e.to_string())?;
    // The author's layout version
    let mut layout_rootfile = None;
    cache.failed = false;
    if with_layout {
        if !cache.built.as_ref().filter(same_engine).is_some_and(|b| b.flow_hash == flow_hash) {
            if pages.is_none() {
                pages = lay(cache);
            }
            let build = |p| build_layout(doc, p, &title, &lang, &flow_hash, &fonts);
            cache.built = pages.as_ref().and_then(|p| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(p))).ok());
            cache.builds += 1;
            cache.failed = cache.built.is_none();
        }
        cache.left_out = match cache.built.as_mut() {
            Some(b) => {
                b.content_hash = content_hash;
                let page = page_fonts_of(b);
                or_else_panicking(|| crate::embed::left_out(&page, &fonts, &book), || page.keys().cloned().collect())
            }
            None => Vec::new(),
        };
        cache.left_out.extend(crate::embed::lost(&cache.carried.fonts, &fonts, &book));
    } else if !opts.draft {
        // Those that had been chosen and included in a file with only the reflow version
        cache.left_out = if doc.embedding == FontEmbedding::Chosen { crate::embed::lost(&cache.carried.fonts, &fonts, &book) } else { Vec::new() };
    }
    if let Some(built) = cache.built.as_mut().filter(|_| with_layout) {
        built.package.modified = modified.clone();
        for (path, data) in &built.files {
            w.add_file(path, data).map_err(|e| e.to_string())?;
        }
        w.add_file(LAYOUT_OPF, built.package.to_xml().as_bytes()).map_err(|e| e.to_string())?;
        layout_rootfile = Some(self::layout_rootfile());
    }
    let flow_opf = if layout_rootfile.is_some() { FLOW_OPF } else { FLOW_ONLY_OPF };
    w.add_file(flow_opf, pkg.to_xml().as_bytes()).map_err(|e| e.to_string())?;
    let layout_engine = layout_rootfile
        .as_ref()
        .and(cache.built.as_ref())
        .map(|b| b.engine.clone())
        .unwrap_or_default();

    let manifest = AppManifest {
        format_version: format_for(doc),
        app_version: opts.app_version.clone(),
        layout_built_from: if layout_rootfile.is_some() { flow_hash.clone() } else { String::new() },
        layout_fonts: match (layout_rootfile.is_some(), fonts.is_empty()) {
            (false, _) => String::new(),
            (true, true) => "reference".into(),
            (true, false) => "embed".into(),
        },
        embedded_fonts: font_records(doc, &fonts),
        font_embedding: match doc.embedding {
            FontEmbedding::Auto => "auto".into(),
            FontEmbedding::Chosen => "chosen".into(),
            FontEmbedding::Never => "never".into(),
        },
        page_fonts: cache.built.as_ref().filter(|_| with_layout).map(|b| page_fonts_of(b).into_keys().collect()).unwrap_or_default(),
        missing_fonts: cache.built.as_ref().filter(|_| with_layout).map(|b| b.missing.clone()).unwrap_or_default(),
        layout_engine,
        flow_hash,
        css_hash: css_hash(css.as_bytes()),
        ai_policy: opts.ai_policy.clone(),
        reflow_only: opts.reflow_only,
        layout_failed: cache.failed,
        title_from_file: Some(opts.title_from_file),
        page: doc.page.map(PageRecord::from),
        other_page: doc.other_page.map(PageRecord::from),
        grid: doc.grid.map(GridRecord::from),
        body_text: doc.body_text.map(|t| BodyTextRecord { size: t.size, pitch: t.pitch }),
        fonts: (doc.fonts != BaseFonts::default()).then(|| FontsRecord {
            body: doc.fonts.body.clone(),
            heading: doc.fonts.heading.clone(),
            math: doc.fonts.math.clone(),
        }),
        look: doc.look.as_ref().map(crate::look::record),
        protected_ids: doc
            .blocks()
            .iter()
            .filter(|b| b.attrs.protected)
            .map(|b| b.id.to_string())
            .collect(),
        mode: match doc.mode {
            Mode::Yokogaki => "yokogaki".into(),
            Mode::Genko => "genko".into(),
        },
    };
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    w.add_file(MANIFEST, json.as_bytes()).map_err(|e| e.to_string())?;

    // Put the author's layout version first (so that readers without multiple-rendition support also open the
    // author's design)
    let mut rootfiles: Vec<Rootfile> = layout_rootfile.into_iter().collect();
    rootfiles.push(Rootfile::new(flow_opf).with_selection(Selection {
        layout: Some("reflowable".into()),
        label: Some(pw_i18n::tr("rendition-reflow")),
        ..Selection::default()
    }));
    let container = Container { rootfiles };
    let meta = ContainerMetadata {
        identifier: doc.meta.identifier.clone(),
        modified,
        title: Some(title),
        language: Some(lang),
    };
    Ok(w.finish(&container, Some(&meta)).map_err(|e| e.to_string())?.into_inner())
}

fn css_hash(css: &[u8]) -> String {
    Sha256::digest(css).iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether it is an EPUB written by Lenpitsu that this version can read (the contents are not looked at).
pub fn is_ours(bytes: &[u8]) -> bool {
    let json = EpubReader::new(Cursor::new(bytes)).ok().and_then(|mut r| r.read_string(MANIFEST).ok());
    json.map(|s| read_manifest(&s)).is_some_and(|(m, whole)| whole && m.format_version <= FORMAT_VERSION)
}

/// Reads an EPUB.
pub fn load(bytes: &[u8]) -> Result<Loaded, String> {
    let mut r = EpubReader::new(Cursor::new(bytes)).map_err(|e| pw_i18n::t!("export-not-epub", error = e.to_string()))?;
    let renditions = r.renditions().map_err(|e| pw_i18n::t!("export-package-unreadable", error = e.to_string()))?;
    let is_flow = |p: &Package| p.meta_value("rendition:layout") != Some("pre-paginated");
    let (root, pkg) = renditions
        .iter()
        .find(|(rf, p)| rf.selection.layout.as_deref() == Some("reflowable") || (rf.selection.layout.is_none() && is_flow(p)))
        .or(renditions.first())
        .cloned()
        .ok_or_else(|| pw_i18n::tr("export-no-rendition"))?;
    let mut notes = ReadNotes { language: if pkg.language.is_empty() { "ja".into() } else { pkg.language.clone() }, ..ReadNotes::default() };
    let manifest: Option<AppManifest> = r.read_string(MANIFEST).ok().map(|s| {
        let (m, whole) = read_manifest(&s);
        notes.settings_lost = !whole;
        m
    });
    let mut blocks = Vec::new();
    // To find pictures and other files that no chapter points to
    let mut media: Vec<String> = pkg
        .manifest
        .iter()
        .filter(|i| ["image/", "audio/", "video/"].iter().any(|t| i.media_type.starts_with(t)))
        .map(|i| resolve_href(&root.full_path, &i.href))
        .collect();
    let mut ids = IdGen::new();
    let mut pictures: std::collections::HashMap<String, (ImageData, bool)> = Default::default();
    let area = crate::layout::text_area(PageSetup::default_for(Mode::Yokogaki), BodyText::default());
    for it in &pkg.spine {
        let Some(item) = pkg.item(&it.idref) else { continue };
        if !item.media_type.contains("xhtml") {
            continue;
        }
        let path = resolve_href(&root.full_path, &item.href);
        let x = r.read_string(&path).map_err(|e| pw_i18n::t!("export-file-unreadable", path = path.clone(), error = e.to_string()))?;
        if !media.is_empty() {
            let used = references(&x, &path);
            media.retain(|n| !used.contains(n));
        }
        flow::read_chapter(&x, &mut blocks, &mut ids, &mut notes, manifest.is_some()).map_err(|e| format!("{path}: {e}"))?;
        for p in std::mem::take(&mut notes.pictures) {
            let Some(b) = blocks.iter_mut().rfind(|b| b.id == p.block) else { continue };
            let Some(pic) = &mut b.attrs.picture else { continue };
            // Do not fetch pictures at external URLs
            let at = if p.src.contains("://") { p.src.clone() } else { resolve_href(&path, &p.src) };
            let read = || read_picture(&mut r, &at, &root.full_path, &pkg);
            let (image, whole) = pictures.entry(at.clone()).or_insert_with(read);
            pic.image = image.clone();
            // A picture that is there but cannot be read is lost when saving over the file
            if !*whole && !notes.skipped.iter().any(|n| n == "img") {
                notes.skipped.push("img".into());
            }
            pic.width = match p.width {
                Some(Width::Part(v)) => Picture::clamp_width(v),
                Some(Width::Px(v)) => Picture::clamp_width((v as f32 * 0.75 / area.0 * 1000.0).round().min(1000.0) as u16),
                None => Picture::initial_width(&pic.image, area),
            };
        }
    }
    if let Some(m) = &manifest {
        for id in &m.protected_ids {
            if let Some(b) = blocks.iter_mut().find(|b| b.id.as_str() == id.as_str()) {
                b.attrs.protected = true;
            }
        }
    }
    // Even with a record by Lenpitsu, other software may have added something
    for p in lost_parts(&mut r, root.full_path.as_str(), &pkg, &blocks, !media.is_empty(), manifest.as_ref()) {
        notes.lose(p);
    }
    // The author layout version of Lenpitsu is made again when saving
    let other = |rf: &Rootfile| rf.full_path != root.full_path && !(manifest.is_some() && rf.full_path == LAYOUT_OPF);
    if renditions.iter().any(|(rf, _)| other(rf)) || is_fixed(&root, &pkg) {
        notes.lose(PackagePart::Rendition);
    }
    if has_loose_files(&mut r, &renditions) {
        notes.lose(PackagePart::Files);
    }
    notes.language.clear();
    if manifest.as_ref().is_some_and(|m| m.format_version > FORMAT_VERSION) {
        notes.lose(PackagePart::Newer);
    }
    let has_fixed = renditions.iter().any(|(rf, p)| is_fixed(rf, p));
    let mut layout = inherit_layout(&mut r, &renditions, manifest.as_ref());
    let fonts = manifest.as_ref().map(|m| m.embedded_fonts.clone()).unwrap_or_default();
    let embedding = match manifest.as_ref().map(|m| m.font_embedding.as_str()) {
        Some("auto") => FontEmbedding::Auto,
        Some("never") => FontEmbedding::Never,
        Some("chosen") => FontEmbedding::Chosen,
        // Old files without a record: if fonts are included, the user chose them
        _ if fonts.is_empty() => FontEmbedding::Auto,
        _ => FontEmbedding::Chosen,
    };
    let auto = if embedding == FontEmbedding::Auto { fonts.iter().map(|f| f.family.clone()).collect() } else { Default::default() };
    layout.carried = Carried { fonts: read_fonts(&mut r, &fonts), auto };
    let mut doc = Document::from_blocks(blocks, ids).map_err(|e| e.to_string())?;
    doc.meta.title = pkg.title.clone();
    if manifest.is_none() && toc_changes(&mut r, &root.full_path, &pkg, &doc) {
        notes.lose(PackagePart::Toc);
    }
    // There is one author box, so join them if there are several
    doc.meta.author = pkg.creators.join("、");
    doc.meta.language = pkg.language.clone();
    doc.meta.identifier = pkg.identifier.clone();
    doc.mode = match manifest.as_ref().map(|m| m.mode.as_str()) {
        Some("genko") => Mode::Genko,
        _ => Mode::Yokogaki,
    };
    // In a file with only one paper and margins (an earlier version), they belong to the layout of that file
    doc.page = manifest.as_ref().and_then(|m| m.page).map(PageSetup::from);
    doc.other_page = manifest.as_ref().and_then(|m| m.other_page).map(PageSetup::from);
    doc.grid = manifest.as_ref().and_then(|m| m.grid).map(GridSetup::from);
    if let Some(f) = manifest.as_ref().and_then(|m| m.fonts.clone()) {
        doc.fonts = BaseFonts { body: f.body, heading: f.heading, math: f.math };
    }
    doc.look = manifest.as_ref().and_then(|m| m.look.as_ref()).and_then(crate::look::read);
    doc.embedding = embedding;
    if embedding == FontEmbedding::Chosen {
        doc.embed_fonts = fonts.into_iter().filter(|f| !f.paired).map(|f| f.family).collect();
    }
    doc.body_text = manifest
        .as_ref()
        .and_then(|m| m.body_text)
        .map(|t| BodyText { size: t.size, pitch: t.pitch }.normalized());
    Ok(Loaded { doc, manifest, notes, layout, has_fixed })
}

/// Reads a picture in the EPUB. If it is not found, makes a picture without contents (its place and name
/// remain). If it is there but cannot be read, false comes with it.
fn read_picture<R: std::io::Read + std::io::Seek>(r: &mut EpubReader<R>, path: &str, opf: &str, pkg: &Package) -> (ImageData, bool) {
    if path.contains("://") {
        return (ImageData::new(path, "", Vec::new(), None), true);
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    let media = pkg.manifest.iter().find(|i| resolve_href(opf, &i.href) == path).map(|i| i.media_type.as_str());
    let bytes = r.read_file(path);
    let whole = bytes.is_ok() || !r.file_names().iter().any(|n| n == path);
    (images::image_data(name, media, bytes.unwrap_or_default()), whole)
}

/// Reads the record by Lenpitsu. Unreadable entries are dropped and take their defaults (false if any was
/// dropped).
fn read_manifest(s: &str) -> (AppManifest, bool) {
    if let Ok(m) = serde_json::from_str(s) {
        return (m, true);
    }
    let Ok(serde_json::Value::Object(all)) = serde_json::from_str(s) else {
        return (AppManifest::default(), false);
    };
    let good = |k: &String, v: &serde_json::Value| {
        let one = serde_json::Map::from_iter([(k.clone(), v.clone())]);
        serde_json::from_value::<AppManifest>(one.into()).is_ok()
    };
    let rest: serde_json::Map<_, _> = all.into_iter().filter(|(k, v)| good(k, v)).collect();
    (serde_json::from_value(rest.into()).unwrap_or_default(), false)
}

/// Whether there are files that are in no list of any version.
fn has_loose_files(r: &mut EpubReader<Cursor<&[u8]>>, renditions: &[(Rootfile, Package)]) -> bool {
    let mut known: std::collections::HashSet<String> = ["mimetype", "META-INF/container.xml", "META-INF/metadata.xml", MANIFEST].map(String::from).into();
    for (rf, p) in renditions {
        known.insert(rf.full_path.clone());
        known.extend(p.manifest.iter().map(|i| resolve_href(&rf.full_path, &i.href)));
    }
    r.file_names().iter().any(|n| !n.ends_with('/') && !known.contains(n))
}

/// Whether the table of contents changes when it is made again from the headings.
fn toc_changes(r: &mut EpubReader<Cursor<&[u8]>>, opf: &str, pkg: &Package, doc: &Document) -> bool {
    let nav = pkg.manifest.iter().find(|i| i.properties.as_deref().is_some_and(|p| p.split_whitespace().any(|p| p == "nav")));
    let Some(item) = nav.or_else(|| pkg.manifest.iter().find(|i| i.media_type == NCX)) else { return false };
    let Ok(xml) = r.read_string(&resolve_href(opf, &item.href)) else { return true };
    let plain = |s: &String| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let made = flow::labels(doc, &pkg.title);
    flow::toc_labels(&xml).is_none_or(|l| !l.iter().map(plain).eq(made.iter().map(plain)))
}

const NCX: &str = "application/x-dtbncx+xml";

/// The parts of an EPUB from other software that are lost when Lenpitsu saves it again. The files (paths in
/// the zip) that the quoted parts of a chapter may point to. Also looks inside `srcset` and `url(...)`.
fn references(xhtml: &str, path: &str) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    // Pictures written inline (data:) and long text are not file names
    for t in xhtml.split(['"', '\'']).filter(|t| t.len() < 2000 && !t.starts_with("data:")) {
        let t = t.replace("&amp;", "&");
        out.insert(resolve_href(path, t.trim()));
        out.extend(t.split([' ', ',', '(', ')', '\t', '\n', '\r']).filter(|p| !p.is_empty()).map(|p| resolve_href(path, p)));
    }
    out
}

fn lost_parts(r: &mut EpubReader<Cursor<&[u8]>>, opf: &str, pkg: &Package, blocks: &[pw_model::Block], media: bool, ours: Option<&AppManifest>) -> Vec<PackagePart> {
    let mut out = Vec::new();
    let fonts: Vec<&str> = ours.iter().flat_map(|m| &m.embedded_fonts).flat_map(|f| &f.files).map(|f| f.1.as_str()).collect();
    // What Lenpitsu wrote is not counted
    let added = |i: &&Item| {
        let path = resolve_href(opf, &i.href);
        ours.is_none() || !(path == "flow/css/theme.css" || fonts.contains(&path.as_str()))
    };
    let css: Vec<&Item> = pkg.manifest.iter().filter(|i| i.media_type == "text/css").filter(added).collect();
    if !css.is_empty() || pkg.manifest.iter().filter(added).any(|i| i.media_type.contains("font") || i.media_type.contains("opentype")) {
        out.push(PackagePart::Style);
    }
    if ours.is_some_and(|m| !m.css_hash.is_empty() && r.read_file("flow/css/theme.css").is_ok_and(|c| css_hash(&c) != m.css_hash)) {
        out.push(PackagePart::Style);
    }
    let property = |i: &Item, name: &str| i.properties.as_deref().is_some_and(|p| p.split_whitespace().any(|p| p == name));
    if media || pkg.manifest.iter().any(|i| property(i, "cover-image")) {
        out.push(PackagePart::Media);
    }
    // Authors are joined into one. Settings of `rendition:layout` other than these are not written back
    if pkg.other_metadata.iter().any(|n| n != "guide") || pkg.creators.len() > 1 || pkg.meta.iter().any(|m| m.property != "rendition:layout") {
        out.push(PackagePart::Metadata);
    }
    let mut vertical = ours.is_none() && pkg.page_progression_direction.as_deref() == Some("rtl");
    for i in css {
        let s = r.read_file(&resolve_href(opf, &i.href)).unwrap_or_default();
        vertical |= String::from_utf8_lossy(&s).contains("vertical-rl");
    }
    if vertical {
        out.push(PackagePart::Vertical);
    }
    // Pages that are not in the reading order, and files that nothing refers to
    let licenses: Vec<&str> = ours.iter().flat_map(|m| &m.embedded_fonts).filter_map(|f| f.license.as_deref()).collect();
    let read = |i: &Item| {
        let t = i.media_type.as_str();
        // The license text of a font that Lenpitsu put in
        if licenses.contains(&resolve_href(opf, &i.href).as_str()) {
            return true;
        }
        property(i, "nav") || t == NCX || t == "text/css" || ["font", "opentype", "image/", "audio/", "video/"].iter().any(|k| t.contains(k))
    };
    if pkg.manifest.iter().any(|i| !read(i) && !pkg.spine.iter().any(|s| s.idref == i.id)) {
        out.push(PackagePart::Files);
    }
    if pkg.other_metadata.iter().any(|n| n == "guide") {
        out.push(PackagePart::Toc);
    }
    if pkg.spine.iter().any(|s| !s.linear || s.properties.is_some()) {
        out.push(PackagePart::Details);
    }
    if pkg.spine.iter().filter_map(|i| pkg.item(&i.idref)).any(|i| !i.media_type.contains("xhtml")) {
        out.push(PackagePart::Chapters);
    }
    // Both the names of chapter files and the link targets change, so links within the document break
    let inner = |k: &MarkKind| matches!(k, MarkKind::Link(h) if !h.split(['/', '#', '?']).next().unwrap_or("").contains(':'));
    if ours.is_none() && blocks.iter().any(|b| b.marks().iter().any(|m| inner(&m.kind))) {
        out.push(PackagePart::Links);
    }
    out
}

/// Record of embedded fonts. For those chosen but not embeddable, the choice itself is kept.
fn font_records(doc: &Document, fonts: &[EmbeddedFont]) -> Vec<EmbeddedRecord> {
    let book = crate::fonts::book();
    let auto = doc.embedding == FontEmbedding::Auto;
    let chosen: Vec<String> = doc.embed_fonts.iter().filter(|_| doc.embedding == FontEmbedding::Chosen).map(|n| book.get(n, 400).map_or_else(|| n.clone(), |l| l.font.family.clone())).collect();
    let mut out: Vec<EmbeddedRecord> = chosen.iter().map(|n| EmbeddedRecord { family: n.clone(), ..Default::default() }).collect();
    for f in fonts {
        let i = out.iter().position(|r| r.family == f.family).unwrap_or_else(|| {
            out.push(EmbeddedRecord { family: f.family.clone(), paired: !auto, ..Default::default() });
            out.len() - 1
        });
        out[i].files.push((f.weight, format!("{}{}", crate::embed::DIR, f.name)));
        out[i].license = f.license.as_ref().map(|l| format!("{}{}", crate::embed::DIR, l.0));
    }
    out
}

/// Reads the fonts in the file.
fn read_fonts<R: std::io::Read + std::io::Seek>(r: &mut EpubReader<R>, records: &[EmbeddedRecord]) -> Vec<EmbeddedFont> {
    let mut out = Vec::new();
    for rec in records {
        let short = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
        let license = rec.license.as_ref().and_then(|p| Some((short(p), r.read_file(p).ok()?)));
        for (weight, path) in &rec.files {
            if let Ok(data) = r.read_file(path) {
                out.push(EmbeddedFont { family: rec.family.clone(), weight: *weight, name: short(path), data, license: license.clone() });
            }
        }
    }
    out
}

fn theme_css(doc: &Document, fonts: &[EmbeddedFont]) -> String {
    let book = crate::fonts::book();
    let mut faces = String::new();
    for f in fonts {
        let dir = crate::embed::DIR;
        // The text carries the name written in the document. That name also points to the included font
        for name in std::iter::once(f.family.clone()).chain(crate::embed::aliases(doc, &book, &f.family)) {
            faces.push_str(&format!(
                "@font-face {{ font-family: {}; src: url(\"../../{dir}{}\"); font-weight: {}; font-style: normal; }}\n",
                flow::css_family(&name), f.name, f.weight
            ));
        }
    }
    // When the "Automatic" font is embedded, write its name first
    let t = crate::typeset::Typeset::of_doc(doc);
    let inside = |f: Option<(std::sync::Arc<crate::fonts::Loaded>, _)>| {
        f.map(|f| f.0.font.family.clone()).filter(|n| fonts.iter().any(|x| x.family == *n))
    };
    let base = BaseFonts {
        body: doc.fonts.body.clone().or_else(|| if fonts.is_empty() { None } else { inside(book.body(t, &doc.fonts, 400)) }),
        heading: doc.fonts.heading.clone().or_else(|| if fonts.is_empty() { None } else { inside(book.heading_of(t, doc, 700)) }),
        math: None,
    };
    // The reader chooses the character size, so do not write it. Only the line spacing ratio follows the
    // document settings
    let line = doc.horizontal_text().map_or(1.8, |t| f32::from(t.pitch) / f32::from(t.size));
    let line = (line * 100.0).round() / 100.0;
    let family = |f: &Option<String>| f.as_ref().map(|f| format!("{}, ", flow::css_family(f))).unwrap_or_default();
    let (body, heading) = (family(&base.body), family(&base.heading));
    // When the look is set to use the font of the text for headings
    let as_body = doc.fonts.heading.is_none() && doc.look.as_ref().is_some_and(|l| l.body_heading);
    let (heading, heading_generic) = if as_body { (body.clone(), &t.output.css_serif) } else { (heading, &t.output.css_sans) };
    let mut s = faces;
    s.push_str(&format!(
        "body {{ font-family: {body}{}; line-height: {line}; }}\n\
h1, h2, h3, h4, h5, h6 {{ font-family: {heading}{}; }}\n",
        t.output.css_serif, heading_generic
    ));
    s.push_str("\
li.pw-wrap { list-style: none; }\n\
table { width: 100%; border-collapse: collapse; margin: 1em 0; }\n\
th, td { border: 1px solid #8a867c; padding: 0.3em 0.5em; text-align: left; vertical-align: top; }\n\
th { background: #f0eee8; font-weight: bold; }\n\
td p, th p { margin: 0; }\n\
figure { margin: 1em 0; text-align: center; }\n\
figure img { max-width: 100%; }\n\
aside { font-size: 0.85em; margin: 0.5em 0; }\n\
aside p { margin: 0; }\n\
.pw-break { break-before: page; page-break-before: always; }\n\
body > .pw-break:first-child, body > :first-child > li.pw-break:first-child { break-before: auto; page-break-before: auto; }\n",
    );
    s.push_str(&crate::look::css(doc));
    if let Some(m) = book.math(&doc.fonts).filter(|m| fonts.iter().any(|f| f.family == m.font.family)) {
        s.push_str(&format!("math {{ font-family: {}, math; }}\n", flow::css_family(&m.font.family)));
    }
    // Keeps half-width spaces used for indents and alignment from being collapsed in other readers too (such
    // as program examples)
    if doc.blocks().iter().any(|b| b.text().starts_with(' ') || b.text().contains("  ")) {
        s.push_str("p, td, th { white-space: pre-wrap; }\n");
    }
    if doc.mode == Mode::Genko {
        s.push_str("html { writing-mode: vertical-rl; -epub-writing-mode: vertical-rl; }\n");
        s.push_str(".tcy { -webkit-text-combine: horizontal; -epub-text-combine: horizontal; text-combine-upright: all; }\n");
    }
    s
}

/// A `urn:uuid:` identifier (version 4 form; the randomness comes from the hash seed of the standard library
/// and the time).
pub fn new_uuid_urn() -> String {
    use std::hash::{BuildHasher, Hasher};
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut words = [0u64; 2];
    for (i, w) in words.iter_mut().enumerate() {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(now);
        h.write_u32(std::process::id());
        h.write_usize(i);
        *w = h.finish();
    }
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&words[0].to_le_bytes());
    b[8..].copy_from_slice(&words[1].to_le_bytes());
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("urn:uuid:{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// The current time (UTC, in the form `2026-12-20T09:15:00Z`).
fn utc_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    utc(secs)
}

/// Turns seconds since 1970-01-01 into the form `2026-01-02T03:04:05Z`.
fn utc(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Days since 1970-01-01 to year, month and day (civil_from_days by Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rewrites the text files in an EPUB (returning `None` drops the file). Fonts and pictures are copied as
    /// they are.
    fn rewrite(epub: &[u8], f: impl Fn(&str, String) -> Option<String>) -> Vec<u8> {
        rewrite_bytes(epub, |n, b| match String::from_utf8(b) {
            Ok(s) => f(n, s).map(String::into_bytes),
            Err(e) => Some(e.into_bytes()),
        })
    }

    fn rewrite_bytes(epub: &[u8], f: impl Fn(&str, Vec<u8>) -> Option<Vec<u8>>) -> Vec<u8> {
        use std::io::{Read, Write};
        let mut from = zip::ZipArchive::new(Cursor::new(epub)).unwrap();
        let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..from.len() {
            let mut e = from.by_index(i).unwrap();
            let name = e.name().unwrap().to_string();
            let mut b = Vec::new();
            e.read_to_end(&mut b).unwrap();
            let Some(b) = f(&name, b) else { continue };
            to.start_file(name, zip::write::SimpleFileOptions::default().compression_method(e.compression())).unwrap();
            to.write_all(&b).unwrap();
        }
        to.finish().unwrap().into_inner()
    }

    /// Only the chosen fonts go into both versions, with only the characters in use, and remain after
    /// reopening and saving.
    #[cfg(windows)]
    #[test]
    fn chosen_fonts_are_embedded_and_kept() {
        let names = |b: &[u8]| -> Vec<String> {
            let r = EpubReader::new(Cursor::new(b)).unwrap();
            r.file_names().into_iter().filter(|n| n.starts_with("shared/fonts/")).collect()
        };
        let mut d = doc();
        assert!(names(&save(&mut d, &SaveOptions::default()).unwrap()).is_empty(), "既定では入れない");
        d.fonts.body = Some("Yu Mincho".into());
        d.embedding = FontEmbedding::Chosen;
        d.embed_fonts = vec!["Yu Mincho".into()];
        let bytes = save(&mut d, &SaveOptions::default()).unwrap();
        let files = names(&bytes);
        assert!(!files.is_empty());
        assert!(bytes.len() < 3_000_000, "{}", bytes.len());
        let mut r = EpubReader::new(Cursor::new(&bytes[..])).unwrap();
        for css in ["flow/css/theme.css", "layout/css/page.css"] {
            let s = String::from_utf8(r.read_file(css).unwrap()).unwrap();
            assert!(s.contains(&format!("../../{}", files[0])), "{css}: {s}");
        }
        // Without math, the math font is not embedded even if chosen
        let mut m = d.clone();
        m.embedding = FontEmbedding::Chosen;
        m.embed_fonts = vec!["Cambria Math".into()];
        assert!(names(&save(&mut m, &SaveOptions::default()).unwrap()).is_empty());
        let mut l = load(&bytes).unwrap();
        assert_eq!(l.doc.embed_fonts, ["Yu Mincho"]);
        // With the same text it is not laid out again, and the fonts remain too
        let again = save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
        assert_eq!(l.layout.builds(), 0);
        assert_eq!(names(&again), files);
    }

    /// Variable fonts are fixed to the weights of the body and the headings, and only the characters in use
    /// are included (they used to go in whole, in the thinnest default form). What was in the opened document
    /// is not replaced while it has enough characters.
    #[cfg(windows)]
    #[test]
    fn variable_fonts_go_in_at_the_weights_in_use() {
        let book = crate::fonts::book();
        let names = ["Noto Serif JP", "Noto Sans JP"];
        if !names.iter().all(|n| book.get(n, 400).is_some_and(|l| pw_page::variable::is_variable(&std::fs::read(&l.font.path).unwrap(), l.face))) {
            return;
        }
        let fonts = |b: &[u8]| -> Vec<(String, u16, Vec<u8>)> { load(b).unwrap().layout.carried.fonts.into_iter().map(|f| (f.family, f.weight, f.data)).collect() };
        let mut d = doc();
        d.fonts = BaseFonts { body: Some(names[0].into()), heading: Some(names[1].into()), math: None };
        let bytes = save(&mut d, &SaveOptions::default()).unwrap();
        let first = fonts(&bytes);
        for n in names {
            for w in [400, 700] {
                let f = first.iter().find(|f| f.0 == n && f.1 == w).unwrap_or_else(|| panic!("{n} {w}"));
                assert!(!pw_page::variable::is_variable(&f.2, 0) && f.2.len() < 1_000_000, "{n} {w} {}", f.2.len());
            }
        }
        let css = |b: &[u8]| {
            let mut r = EpubReader::new(Cursor::new(b)).unwrap();
            String::from_utf8(r.read_file("layout/css/page.css").unwrap()).unwrap()
        };
        assert!(css(&bytes).contains("font-weight: 400") && css(&bytes).contains("font-weight: 700") && !css(&bytes).contains("font-weight: 100"));
        // The thin form does not go into the PDF either
        let pdf = crate::layout::pdf(&d, "").unwrap();
        let has = |s: &str| pdf.windows(s.len()).any(|w| w == s.as_bytes());
        assert!(has("NotoSerifJP-Regular") && has("NotoSansJP-Bold") && !has("-ExtraLight") && !has("-Thin"));
        // A document with another version of the font (here, the form with weight 500 included as 400)
        let l = book.get(names[0], 400).unwrap();
        let other = pw_page::variable::instance(&std::fs::read(&l.font.path).unwrap(), l.face, 500).unwrap();
        let chars: std::collections::BTreeSet<char> = (' '..='~').chain("・•◦‣○●■—（）\u{3000}目次".chars()).chain(d.blocks().iter().flat_map(|b| b.text().chars().collect::<Vec<_>>())).collect();
        let other = pw_page::font_subset(&pw_page::Font { data: other.data.into(), index: 0, ..crate::layout::page_font(&l, "serif") }, &chars).unwrap();
        let old = first.iter().find(|f| f.0 == names[0] && f.1 == 400).unwrap().2.clone();
        let changed = rewrite_bytes(&bytes, |_, b| Some(if b == old { other.clone() } else { b }));
        let mut l = load(&changed).unwrap();
        let again = save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
        assert!(fonts(&again).iter().any(|f| f.2 == other), "保存し直しただけで、別のフォントに替わった");
        assert_eq!(l.layout.builds(), 0);
        // When a character is missing, it is replaced with the one on this PC
        let id = l.doc.blocks().iter().find(|b| matches!(b.kind(), BlockKind::Paragraph)).unwrap().id.clone();
        l.doc.apply_op(&pw_model::Op::InsertText { block: id, at: 0, text: "鯖".into(), marks: Default::default() }).unwrap();
        let more = fonts(&save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap());
        let body = more.iter().find(|f| f.0 == names[0] && f.1 == 400).unwrap();
        assert!(body.2 != other && pw_page::Face::new(&body.2, 0).unwrap().has_char('鯖'));
        // A document where an earlier version included the thin form whole is fixed by saving it again
        let file = std::fs::read(&book.get(names[0], 400).unwrap().font.path).unwrap();
        let thin = rewrite_bytes(&bytes, |_, b| Some(if b == old { file.clone() } else { b }));
        let mut l = load(&thin).unwrap();
        let healed = fonts(&save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap());
        assert_eq!(healed.iter().find(|f| f.0 == names[0] && f.1 == 400).unwrap().2, old);
    }

    /// Earlier versions included fonts with the wrong number of vertical advances (browsers and Kindle do not
    /// use them). Saving again fixes them.
    #[cfg(windows)]
    #[test]
    fn fonts_other_readers_refuse_are_healed() {
        let book = crate::fonts::book();
        if book.get("Yu Mincho", 400).is_none() {
            return;
        }
        let fonts = |b: &[u8]| load(b).unwrap().layout.carried.fonts;
        let mut d = doc();
        d.fonts.body = Some("Yu Mincho".into());
        d.embedding = FontEmbedding::Chosen;
        d.embed_fonts = vec!["Yu Mincho".into()];
        let bytes = save(&mut d, &SaveOptions::default()).unwrap();
        let good = fonts(&bytes);
        assert!(!good.is_empty() && good.iter().all(|f| !pw_page::has_broken_tables(&f.data)));
        // Make the number of vertical advances larger than the number of glyphs
        let spoil = |b: &[u8]| {
            let mut b = b.to_vec();
            let n = usize::from(u16::from_be_bytes([b[4], b[5]]));
            let r = (0..n).map(|i| 12 + 16 * i).find(|r| &b[*r..*r + 4] == b"vhea").unwrap();
            let at = u32::from_be_bytes(b[r + 8..r + 12].try_into().unwrap()) as usize;
            b[at + 34..at + 36].copy_from_slice(&23_396u16.to_be_bytes());
            b
        };
        let bad = rewrite_bytes(&bytes, |_, b| Some(if good.iter().any(|f| f.data == b) { spoil(&b) } else { b }));
        assert!(fonts(&bad).iter().all(|f| pw_page::has_broken_tables(&f.data)));
        let mut l = load(&bad).unwrap();
        let healed = fonts(&save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap());
        assert!(healed.len() == good.len() && healed.iter().zip(&good).all(|(a, b)| a.data == b.data), "この PC にあるフォントで作り直す");
        // For a font not on this PC, only the broken tables are removed
        let gone = rewrite_bytes(&bad, |n, b| {
            let text = n.ends_with(".xhtml") || n.ends_with(".css") || n.ends_with(".json") || n.ends_with(".opf") || n.ends_with(".xml");
            Some(if text { String::from_utf8(b).unwrap().replace("Yu Mincho", "No Such Mincho").into_bytes() } else { b })
        });
        let mut l = load(&gone).unwrap();
        let kept = fonts(&save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap());
        assert!(kept.len() == good.len() && kept.iter().all(|f| f.family == "No Such Mincho" && !pw_page::has_broken_tables(&f.data)));
        let glyphs = |f: &crate::embed::EmbeddedFont| pw_page::Face::new(&f.data, 0).unwrap().glyph_count();
        assert!(kept.iter().zip(&good).all(|(a, b)| glyphs(a) == glyphs(b)));
        assert!(l.layout.left_out().iter().all(|n| n != "No Such Mincho"));
        // Glyphs with shifted numbers (an .otf taken out by an earlier version) cannot be fixed, so leave
        // them out and report it
        let otf = |b: &[u8]| {
            let mut t = pw_page::tables(b).unwrap();
            t.retain(|(t, _)| t != b"loca");
            for (t, d) in &mut t {
                match &t[..] {
                    b"glyf" => *t = *b"CFF ",
                    b"name" => *d = vec![0, 0, 0, 0, 0, 6],
                    _ => {}
                }
            }
            pw_page::from_tables(0x4F54_544F, t)
        };
        let cut = rewrite_bytes(&gone, |_, b| Some(if pw_page::has_broken_tables(&b) { otf(&b) } else { b }));
        let mut l = load(&cut).unwrap();
        assert_eq!(l.layout.carried.fonts.len(), good.len());
        assert!(l.layout.carried_fonts().is_empty(), "残せないものは、残すと言わない");
        // It is reported even when saving only the reflow version
        let mut flow = load(&cut).unwrap();
        save_with(&mut flow.doc, &SaveOptions { reflow_only: true, ..Default::default() }, &mut flow.layout).unwrap();
        assert_eq!(flow.layout.left_out(), ["No Such Mincho"]);
        let out = save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
        assert!(fonts(&out).is_empty());
        assert_eq!(l.layout.left_out().iter().filter(|n| *n == "No Such Mincho").count(), 1, "{:?}", l.layout.left_out());
    }

    /// If the body and the formulas use the same font, it is included whole even with "Include those that may
    /// be redistributed" (the table for formulas and glyphs such as stretched brackets are needed).
    #[test]
    fn a_body_in_the_formula_font_goes_in_whole() {
        let Some(math) = crate::fonts::book().math(&Default::default()).filter(|m| crate::embed::may_embed(m).epub) else { return };
        let name = math.font.family.clone();
        for formula in [false, true] {
            let mut d = doc();
            d.meta.language = "en".into();
            d.fonts.body = Some(name.clone());
            let id = d.blocks().iter().find(|b| b.len() > 2).unwrap().id.clone();
            if formula {
                let op = d.insert_text_op(&id, 0, "\u{FFFC}", &[]);
                d.apply_op(&op).unwrap();
                let op = d.set_mark_op(&id, 0..1, MarkKind::math("x", false), true).unwrap();
                d.apply_op(&op).unwrap();
            }
            let opts = SaveOptions { free_fonts: [name.clone()].into(), ..Default::default() };
            let fonts = load(&save(&mut d, &opts).unwrap()).unwrap().layout.carried.fonts;
            let f = fonts.iter().find(|f| f.family == name).expect("入る");
            assert_eq!(pw_page::tables(&f.data).unwrap().iter().any(|(t, _)| t == b"MATH"), formula);
        }
    }

    /// "Redistributable fonts": only in fixed documents, fonts that may be given to anyone are included, with
    /// only the characters in use.
    #[cfg(windows)]
    #[test]
    fn redistributable_fonts_go_in_by_default() {
        let font_names = |b: &[u8]| -> Vec<String> {
            let m = load(b).unwrap().manifest.unwrap();
            m.embedded_fonts.into_iter().map(|f| f.family).collect()
        };
        let book = crate::fonts::book();
        if ["Yu Mincho", "Yu Gothic", "Malgun Gothic"].iter().any(|n| book.get(n, 400).is_none()) {
            return;
        }
        let mut d = doc();
        d.fonts = BaseFonts { body: Some("Yu Mincho".into()), heading: Some("Yu Gothic".into()), math: None };
        let last = d.blocks().last().map(|b| b.id.clone());
        let b = pw_model::Block::new(pw_model::BlockId::new("ko").unwrap(), pw_model::BlockAttrs::new(BlockKind::Paragraph), "한글も鰯も");
        d.apply_op(&pw_model::Op::InsertBlock { after: last, block: b }).unwrap();
        assert_eq!(d.embedding, FontEmbedding::Auto);
        // Fonts that come with Windows are not included. What was not included is known
        let mut cache = LayoutCache::default();
        let none = save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        assert!(font_names(&none).is_empty());
        let left: Vec<String> = cache.left_out().to_vec();
        assert!(["Yu Mincho", "Yu Gothic"].iter().all(|n| left.iter().any(|l| l == n)), "{left:?}");
        assert!(!left.iter().any(|n| n == "Cambria Math"), "数式は輪郭で描く: {left:?}");
        let korean = left.iter().find(|n| !n.starts_with("Yu ")).expect("代わりのフォント").clone();
        assert_eq!(cache.builds(), 1);
        save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        assert_eq!(cache.builds(), 1, "変わらなければ組み直さない");
        assert_eq!(cache.left_out(), left);
        // Fonts that may be given to anyone are included (also those used as substitutes). It is laid out
        // again even if the text is the same
        let opts = SaveOptions { free_fonts: ["Yu Mincho".to_string(), korean.clone()].into(), ..SaveOptions::default() };
        let bytes = save_with(&mut d, &opts, &mut cache).unwrap();
        assert_eq!(cache.builds(), 2);
        assert_eq!(font_names(&bytes).len(), 2);
        assert_eq!(cache.left_out(), ["Yu Gothic"]);
        for reflow in [SaveOptions { reflow_only: true, ..opts.clone() }, SaveOptions { draft: true, ..opts.clone() }] {
            assert!(font_names(&save_with(&mut d.clone(), &reflow, &mut cache).unwrap()).is_empty());
        }
        // Opening it again does not turn it into "Choose". On a PC where the font is not marked as
        // redistributable, what was included stays, and it is not laid out again
        let mut l = load(&bytes).unwrap();
        assert_eq!((l.doc.embedding, l.doc.embed_fonts.len()), (FontEmbedding::Auto, 0));
        assert_eq!(l.manifest.unwrap().format_version, 1);
        let again = save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
        assert_eq!((l.layout.builds(), font_names(&again)), (0, font_names(&bytes)));
        assert_eq!(l.layout.left_out(), ["Yu Gothic"]);
        let draft = save_with(&mut l.doc.clone(), &SaveOptions { draft: true, ..SaveOptions::default() }, &mut l.layout.for_draft()).unwrap();
        assert_eq!(font_names(&draft), font_names(&bytes));
        // After adding characters, what was included is not enough
        let id = l.doc.blocks()[0].id.clone();
        l.doc.apply_op(&pw_model::Op::InsertText { block: id, at: 0, text: "鯖".into(), marks: Default::default() }).unwrap();
        let p = l.doc.blocks().last().unwrap().id.clone();
        l.doc.apply_op(&pw_model::Op::InsertText { block: p, at: 0, text: "鯖".into(), marks: Default::default() }).unwrap();
        save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
        assert!(l.layout.left_out().iter().any(|n| n == "Yu Mincho"), "{:?}", l.layout.left_out());
        // The choice not to include fonts stays
        d.embedding = FontEmbedding::Never;
        let bytes = save_with(&mut d, &opts, &mut cache).unwrap();
        let l = load(&bytes).unwrap();
        assert_eq!((l.doc.embedding, font_names(&bytes).len(), l.manifest.unwrap().format_version), (FontEmbedding::Never, 0, 3));
        // Old files without a record: if no fonts are included it becomes "Redistributable fonts", and it is
        // not laid out again if nothing changed
        let old = rewrite(&none, |n, s| Some(if n == MANIFEST { let mut v: serde_json::Value = serde_json::from_str(&s).unwrap(); let m = v.as_object_mut().unwrap(); m.remove("font_embedding"); m.remove("page_fonts"); v.to_string() } else { s }));
        let mut l = load(&old).unwrap();
        assert_eq!(l.doc.embedding, FontEmbedding::Auto);
        save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
        assert_eq!(l.layout.builds(), 0);
        assert!(l.layout.left_out().iter().any(|n| n == "Yu Mincho"));
        let mut l = load(&old).unwrap();
        let bytes = save_with(&mut l.doc, &opts, &mut l.layout).unwrap();
        assert_eq!((l.layout.builds(), font_names(&bytes).len()), (1, 2));
    }

    /// A PC without the set font lays out with a substitute, and saving on a PC with the font lays out again
    /// (the pages with the substitute font used to stay). While the font is still missing, it is not laid out
    /// again.
    #[test]
    fn pages_are_laid_out_again_once_the_font_is_here() {
        let mut d = doc();
        d.fonts.body = Some("この PC にないフォント".into());
        let bytes = save(&mut d, &SaveOptions::default()).unwrap();
        let again = |bytes: &[u8]| {
            let mut l = load(bytes).unwrap();
            let bytes = save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
            (l.layout.builds(), bytes)
        };
        let (n, same) = again(&bytes);
        assert_eq!(n, 0, "ないままなら、組み直さない");
        assert_eq!(again(&same).0, 0, "記録は、組み直さなくても残る");
        let book = crate::fonts::book();
        let Some(here) = book.families().first().map(|f| f.names[0].clone()) else { return };
        let found = rewrite(&same, |n, s| {
            Some(if n == MANIFEST {
                assert!(s.contains("missing_fonts"), "{s}");
                let mut v: serde_json::Value = serde_json::from_str(&s).unwrap();
                v["missing_fonts"] = serde_json::json!([here]);
                v.to_string()
            } else {
                s
            })
        });
        let (n, fresh) = again(&found);
        assert_eq!(n, 1, "使えるようになったら、組み直す");
        assert_eq!(again(&fresh).0, 0, "2 度目は、組み直さない");
    }

    /// Characters in the table of contents and table headings are also in the included fonts (characters
    /// found only in the body were missing from the heading font and appeared in another font).
    #[test]
    fn embedded_fonts_have_the_characters_of_the_toc() {
        let mut d = doc();
        d.fonts = BaseFonts { body: Some("Yu Mincho".into()), heading: Some("Yu Gothic".into()), math: None };
        d.embedding = FontEmbedding::Chosen;
        d.embed_fonts = vec!["Yu Mincho".into(), "Yu Gothic".into()];
        let book = crate::fonts::book();
        if book.get("Yu Mincho", 400).is_none() || book.get("Yu Gothic", 400).is_none() {
            return;
        }
        for (i, (k, t)) in [(BlockKind::Toc(pw_model::Toc::default()), ""), (BlockKind::Heading(2), "鰯"), (BlockKind::Paragraph, "鯖")].into_iter().enumerate() {
            let b = pw_model::Block::new(pw_model::BlockId::new(format!("toc{i}")).unwrap(), pw_model::BlockAttrs::new(k), t);
            d.apply_op(&pw_model::Op::InsertBlock { after: d.blocks().last().map(|b| b.id.clone()), block: b }).unwrap();
        }
        let fonts = crate::embed::build(&d, &book, &Chars::new(), &[]);
        assert!(fonts.len() >= 2);
        for f in &fonts {
            let face = pw_page::Face::new(&f.data, 0).unwrap();
            let missing: String = "目次鰯鯖".chars().filter(|c| !face.has_char(*c)).collect();
            assert_eq!(missing, "", "{} {}", f.family, f.weight);
        }
    }

    /// The LaTeX of formulas that cannot be typeset and the descriptions of pictures on manuscript paper are
    /// also in the included fonts.
    #[cfg(windows)]
    #[test]
    fn embedded_fonts_have_the_letters_of_formulas_and_descriptions() {
        let free = SaveOptions { free_fonts: ["Yu Mincho".to_string(), "Yu Gothic".to_string()].into(), ..SaveOptions::default() };
        let (bad, alt) = ("\\begin{鱈}", "鰤の絵");
        for (embedding, mode) in [(FontEmbedding::Auto, Mode::Genko), (FontEmbedding::Chosen, Mode::Genko), (FontEmbedding::Auto, Mode::Yokogaki), (FontEmbedding::Chosen, Mode::Yokogaki)] {
            let mut d = doc();
            d.mode = mode;
            d.fonts = BaseFonts { body: Some("Yu Mincho".into()), heading: Some("Yu Gothic".into()), math: None };
            d.embedding = embedding;
            d.embed_fonts = vec!["Yu Mincho".into(), "Yu Gothic".into()];
            let id = d.blocks().iter().find(|b| matches!(b.kind(), BlockKind::Paragraph)).unwrap().id.clone();
            let math = pw_model::Mark::new(pw_model::MarkKind::Math { latex: bad.into(), display: false }, 0..1);
            d.apply_op(&pw_model::Op::InsertText { block: id, at: 0, text: pw_model::OBJECT.to_string(), marks: [math].into_iter().collect() }).unwrap();
            let mut p = pw_model::Picture::new(images::image_data("a.png", None, Vec::new()), 50);
            p.alt = alt.into();
            let b = pw_model::Block::new(pw_model::BlockId::new("pic").unwrap(), pw_model::BlockAttrs::picture(p), "");
            d.apply_op(&pw_model::Op::InsertBlock { after: d.blocks().last().map(|b| b.id.clone()), block: b }).unwrap();
            let bytes = save(&mut d, &free).unwrap();
            // Open again, add characters, and once more
            let mut l = load(&bytes).unwrap();
            // Nothing is missing even when it is replaced with the one on this PC (even if the included one
            // lacks characters)
            l.layout.carried.fonts.iter_mut().for_each(|f| f.data = vec![0, 1, 0, 0]);
            let again = save_with(&mut l.doc, &free, &mut l.layout).unwrap();
            for b in [&bytes, &again] {
                let fonts = load(b).unwrap().layout.carried.fonts;
                let f = fonts.iter().find(|f| f.family == "Yu Mincho" && f.weight == 400).unwrap();
                let face = pw_page::Face::new(&f.data, 0).unwrap();
                let want = if mode == Mode::Genko { "鱈鰤" } else { "鱈" };
                assert!(want.chars().all(|c| face.has_char(c)), "{embedding:?} {mode:?}");
            }
        }
    }

    /// If a font used as a substitute can be included later, it goes in even when saving without changing the
    /// text.
    #[cfg(windows)]
    #[test]
    fn substitutes_go_in_once_they_may() {
        let book = crate::fonts::book();
        let mut d = doc();
        let last = d.blocks().last().map(|b| b.id.clone());
        let b = pw_model::Block::new(pw_model::BlockId::new("ko").unwrap(), pw_model::BlockAttrs::new(BlockKind::Paragraph), "한글");
        d.apply_op(&pw_model::Op::InsertBlock { after: last, block: b }).unwrap();
        let bytes = save(&mut d, &SaveOptions::default()).unwrap();
        let t = crate::typeset::Typeset::of_doc(&d);
        let Some(korean) = book.fallback(t, '한').filter(|n| book.get(n, 400).is_some_and(|l| crate::embed::may_embed(&l).epub)) else { return };
        let inside = |b: &[u8]| load(b).unwrap().layout.carried.fonts.iter().any(|f| f.family == korean && pw_page::Face::new(&f.data, 0).unwrap().has_char('한'));
        assert!(!inside(&bytes));
        let opts = SaveOptions { free_fonts: [korean.clone()].into(), ..SaveOptions::default() };
        let mut l = load(&bytes).unwrap();
        assert!(inside(&save_with(&mut l.doc, &opts, &mut l.layout).unwrap()));
        // With "Choose", too, a font used as a substitute goes in if it is chosen
        let mut l = load(&bytes).unwrap();
        l.doc.embedding = FontEmbedding::Chosen;
        l.doc.embed_fonts = vec![korean.clone()];
        let chosen = save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
        assert!(inside(&chosen));
        // It remains after opening again
        let mut l = load(&chosen).unwrap();
        assert!(inside(&save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap()));
        // Also included when saving without laying out pages (only the reflowable version, or autosave),
        // whether or not it was included before
        for from in [&bytes, &chosen] {
            for (draft, reflow_only) in [(true, false), (false, true)] {
                let mut l = load(from).unwrap();
                l.doc.embedding = FontEmbedding::Chosen;
                l.doc.embed_fonts = vec![korean.clone()];
                let opts = SaveOptions { draft, reflow_only, ..SaveOptions::default() };
                assert!(inside(&save_with(&mut l.doc, &opts, &mut l.layout).unwrap()), "{draft} {reflow_only}");
            }
        }
    }

    /// When going back to a version, fonts the user chose to include do not go in as "redistributable". The
    /// same font is not kept under two names.
    #[cfg(windows)]
    #[test]
    fn fonts_of_a_version_keep_how_they_came_in() {
        let book = crate::fonts::book();
        if book.get("游明朝", 400).is_none() {
            return;
        }
        let font = |family: &str, w: u16| {
            let l = book.get("游明朝", w).unwrap();
            EmbeddedFont { family: family.into(), weight: l.font.weight, name: format!("old-{w}.ttf"), data: l.data.to_vec(), license: None }
        };
        let other = "Lenpitsu No Such Font";
        let carried = |names: &[&str], auto: bool| LayoutCache {
            carried: Carried { fonts: names.iter().flat_map(|n| [font(n, 400), font(n, 700)]).collect(), auto: names.iter().filter(|_| auto).map(|n| n.to_string()).collect() },
            ..LayoutCache::default()
        };
        let families = |b: &[u8]| -> Vec<String> { load(b).unwrap().layout.carried_fonts() };
        for (now, version, kept) in [(false, true, false), (true, false, true), (true, true, true)] {
            for draft in [false, true] {
                let mut d = doc();
                d.fonts.body = Some("游明朝".into());
                d.embedding = FontEmbedding::Auto;
                let mut c = carried(&["Yu Mincho"], now);
                c.take_fonts(carried(&[other], version));
                let b = save_with(&mut d, &SaveOptions { draft, ..SaveOptions::default() }, &mut c).unwrap();
                assert_eq!(families(&b).contains(&"Yu Mincho".to_string()), kept, "{now} {version} {draft}");
            }
        }
        for names in [["游明朝", "Yu Mincho"], ["Yu Mincho", "游明朝"]] {
            let mut d = doc();
            d.fonts.body = Some("游明朝".into());
            d.embedding = FontEmbedding::Chosen;
            d.embed_fonts = vec!["游明朝".into()];
            let mut c = carried(&names[..1], false);
            c.take_fonts(carried(&names[1..], false));
            assert_eq!(c.carried_fonts(), [names[1], names[1]]);
            // A document in which an earlier version included both
            for mut c in [c, carried(&names, false)] {
                let b = save_with(&mut d, &SaveOptions::default(), &mut c).unwrap();
                let fonts: Vec<(String, u16)> = load(&b).unwrap().layout.carried.fonts.into_iter().map(|f| (f.family, f.weight)).collect();
                let mut once = fonts.clone();
                once.dedup();
                assert!(once == fonts && fonts.iter().any(|f| f.0 == "Yu Mincho"), "{fonts:?}");
                for p in ["flow/package.xml", "layout/package.opf"] {
                    let mut r = EpubReader::new(Cursor::new(&b)).unwrap();
                    let Ok(x) = r.read_file(p) else { continue };
                    let x = String::from_utf8(x).unwrap();
                    let mut hrefs: Vec<&str> = x.split("href=\"").skip(1).map(|s| s.split('"').next().unwrap()).filter(|h| h.contains("shared/fonts/")).collect();
                    let n = hrefs.len();
                    hrefs.sort_unstable();
                    hrefs.dedup();
                    assert_eq!(hrefs.len(), n, "{x}");
                }
            }
        }
    }

    /// Different fonts with the same file name that came from another version keep their own contents, also
    /// when saving without laying out pages (autosave and versions).
    #[test]
    fn fonts_of_a_version_do_not_take_over_the_names() {
        let font = |family: &str, weight: u16, byte: u8| EmbeddedFont {
            family: family.into(),
            weight,
            name: format!("f1-{weight}.ttf"),
            data: vec![0, 1, 0, 0, byte, weight as u8],
            license: Some(("f1-license.txt".into(), vec![byte])),
        };
        let (a, b) = ("Lenpitsu No Such Font A", "Lenpitsu No Such Font B");
        let carried = |name: &str, byte: u8| LayoutCache {
            carried: Carried { fonts: vec![font(name, 400, byte), font(name, 700, byte)], auto: [name.to_string()].into() },
            ..LayoutCache::default()
        };
        for embedding in [FontEmbedding::Auto, FontEmbedding::Chosen] {
            for (draft, reflow_only, broken) in [(true, false, false), (true, true, false), (false, true, false), (false, false, false), (false, false, true)] {
                if embedding == FontEmbedding::Auto && reflow_only {
                    continue;
                }
                let mut d = doc();
                d.fonts = BaseFonts { body: Some(a.into()), heading: Some(b.into()), math: None };
                d.embedding = embedding;
                if embedding == FontEmbedding::Chosen {
                    d.embed_fonts = vec![a.into(), b.into()];
                }
                let mut c = carried(a, 7);
                c.take_fonts(carried(b, 8));
                c.break_layout = broken;
                let opts = SaveOptions { draft, reflow_only, ..SaveOptions::default() };
                let case = format!("{embedding:?} {draft} {reflow_only} {broken}");
                let first = save_with(&mut d, &opts, &mut c).unwrap();
                // The same after going back to what was kept as a version and keeping it once more
                let mut l = load(&first).unwrap();
                l.layout.break_layout = broken;
                let again = save_with(&mut l.doc, &opts, &mut l.layout).unwrap();
                for bytes in [first, again] {
                    let mut got: Vec<_> = load(&bytes).unwrap().layout.carried.fonts.into_iter().map(|f| (f.family, f.weight, f.data, f.license.unwrap().1)).collect();
                    got.sort();
                    // When pages are laid out, redistributable fonts used as substitutes (such as Noto on
                    // Linux) also go in, as the rules say
                    let others: Vec<_> = got.extract_if(.., |f| f.0 != a && f.0 != b).map(|f| f.0).collect();
                    assert!(others.is_empty() || embedding == FontEmbedding::Auto && !draft && !reflow_only && !broken, "{case} {others:?}");
                    let want: Vec<_> = [(a, 7), (b, 8)].into_iter().flat_map(|(n, x)| [400u16, 700].map(|w| (n.to_string(), w, vec![0, 1, 0, 0, x, w as u8], vec![x]))).collect();
                    assert_eq!(got, want, "{case}");
                    for p in ["flow/package.xml", "flow/package.opf", "layout/package.opf"] {
                        let mut r = EpubReader::new(Cursor::new(&bytes)).unwrap();
                        let Ok(x) = r.read_file(p) else { continue };
                        let x = String::from_utf8(x).unwrap();
                        let mut hrefs: Vec<&str> = x.split("href=\"").skip(1).map(|s| s.split('"').next().unwrap()).collect();
                        let n = hrefs.len();
                        hrefs.sort_unstable();
                        hrefs.dedup();
                        assert_eq!(hrefs.len(), n, "{case} {x}");
                    }
                }
            }
        }
    }

    /// Fonts that an earlier version recorded under Japanese names also go in once they can be included.
    #[cfg(windows)]
    #[test]
    fn old_records_in_japanese_are_the_same_font() {
        if crate::fonts::book().get("游明朝", 400).is_none() {
            return;
        }
        let mut d = doc();
        d.fonts.body = Some("游明朝".into());
        d.embedding = FontEmbedding::Auto;
        let bytes = save(&mut d, &SaveOptions::default()).unwrap();
        assert!(!load(&bytes).unwrap().layout.carried_fonts().contains(&"Yu Mincho".into()));
        let old = rewrite(&bytes, |n, s| {
            Some(if n == MANIFEST {
                let mut v: serde_json::Value = serde_json::from_str(&s).unwrap();
                let names: Vec<String> = v["page_fonts"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().replace("Yu Mincho", "游明朝")).collect();
                assert!(names.iter().any(|n| n == "游明朝"));
                v["page_fonts"] = serde_json::json!(names);
                v.to_string()
            } else {
                s
            })
        });
        let opts = SaveOptions { free_fonts: ["Yu Mincho".to_string()].into(), ..SaveOptions::default() };
        for from in [bytes, old] {
            let mut l = load(&from).unwrap();
            let b = save_with(&mut l.doc, &opts, &mut l.layout).unwrap();
            assert!(load(&b).unwrap().layout.carried_fonts().contains(&"Yu Mincho".into()));
        }
    }

    /// A broken variable font whose smallest weight is larger than its largest does not cause a crash.
    #[cfg(windows)]
    #[test]
    fn upside_down_weights_are_refused() {
        let book = crate::fonts::book();
        let Some(l) = ["Noto Serif JP", "Bahnschrift"].iter().find_map(|n| book.get(n, 400)) else { return };
        let mut data = std::fs::read(&l.font.path).unwrap();
        if !data.starts_with(&[0, 1, 0, 0]) || !pw_page::variable::is_variable(&data, 0) {
            return;
        }
        let u32_at = |d: &[u8], i: usize| u32::from_be_bytes(d[i..i + 4].try_into().unwrap()) as usize;
        let entry = (0..).map(|i| 12 + 16 * i).find(|i| &data[*i..*i + 4] == b"fvar").unwrap();
        let axis = u32_at(&data, entry + 8) + 16;
        assert_eq!(&data[axis..axis + 4], b"wght");
        assert!(pw_page::variable::instance(&data, 0, 400).is_some());
        let (min, max) = (data[axis + 4..axis + 8].to_vec(), data[axis + 12..axis + 16].to_vec());
        data[axis + 4..axis + 8].copy_from_slice(&max);
        data[axis + 12..axis + 16].copy_from_slice(&min);
        assert!(pw_page::variable::instance(&data, 0, 400).is_none());
    }

    /// Even when written with a Japanese name such as "游明朝", it goes in as the same font, and both versions
    /// point to it.
    #[cfg(windows)]
    #[test]
    fn fonts_named_in_japanese_go_in() {
        let book = crate::fonts::book();
        if book.get("游明朝", 400).is_none() {
            return;
        }
        let css = |b: &[u8], f: &str| String::from_utf8(EpubReader::new(Cursor::new(b)).unwrap().read_file(f).unwrap()).unwrap();
        for embedding in [FontEmbedding::Chosen, FontEmbedding::Auto] {
            let mut d = doc();
            d.fonts.body = Some("游明朝".into());
            d.embedding = embedding;
            d.embed_fonts = vec!["Yu Mincho".into()];
            let opts = SaveOptions { free_fonts: ["Yu Mincho".to_string()].into(), ..SaveOptions::default() };
            let mut cache = LayoutCache::default();
            let bytes = save_with(&mut d, &opts, &mut cache).unwrap();
            let l = load(&bytes).unwrap();
            assert!(l.layout.carried.fonts.iter().any(|f| f.family == "Yu Mincho"), "{embedding:?}");
            assert!(!cache.left_out().iter().any(|n| n == "Yu Mincho" || n == "游明朝"));
            assert_eq!(l.doc.fonts.body.as_deref(), Some("游明朝"), "文書の名前は変えない");
            assert!(css(&bytes, "flow/css/theme.css").contains("@font-face { font-family: '游明朝'; src: url(\"../../shared/fonts/"), "{}", css(&bytes, "flow/css/theme.css"));
            assert!(css(&bytes, "layout/css/page.css").contains("url('../../shared/fonts/"));
            // What an earlier version included under the Japanese name also remains (even if it is not marked
            // as redistributable on this PC)
            let mut l = load(&bytes).unwrap();
            l.layout.carried.fonts.iter_mut().for_each(|f| f.family = "游明朝".into());
            let again = save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
            assert!(load(&again).unwrap().layout.carried.fonts.iter().any(|f| f.family == "Yu Mincho"), "{embedding:?}");
        }
    }

    /// The location of the license text is also right in autosaved drafts.
    #[test]
    fn licenses_stay_in_place_in_drafts() {
        let family = "Lenpitsu No Such Font";
        let mut d = doc();
        d.fonts.body = Some(family.into());
        d.embedding = FontEmbedding::Chosen;
        d.embed_fonts = vec![family.into()];
        let font = EmbeddedFont { family: family.into(), weight: 400, name: "old-400.ttf".into(), data: vec![0, 1, 0, 0, 7, 7], license: Some(("old.txt".into(), b"OFL".to_vec())) };
        let mut cache = LayoutCache { carried: Carried { fonts: vec![font], ..Carried::default() }, ..LayoutCache::default() };
        let bytes = save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        for embedding in [FontEmbedding::Chosen, FontEmbedding::Auto] {
            let mut l = load(&bytes).unwrap();
            l.doc.embedding = embedding;
            let draft = save_with(&mut l.doc, &SaveOptions { draft: true, ..SaveOptions::default() }, &mut l.layout.for_draft()).unwrap();
            let names = EpubReader::new(Cursor::new(draft)).unwrap().file_names();
            assert!(names.iter().any(|n| n.ends_with(".txt")) && !names.iter().any(|n| n.contains("fonts/shared")), "{names:?}");
        }
    }

    /// For fonts not on this PC, take over what was in the opened file, for the reflowable version. Not
    /// included when exporting only the author's layout version (it is laid out with substitute fonts, so
    /// they would not be used).
    #[test]
    fn fonts_missing_from_this_pc_are_carried_over() {
        let family = "Lenpitsu No Such Font";
        let mut d = doc();
        d.fonts.body = Some(family.into());
        d.embedding = FontEmbedding::Chosen;
        d.embed_fonts = vec![family.into()];
        let font = EmbeddedFont { family: family.into(), weight: 400, name: "old-400.ttf".into(), data: vec![0, 1, 0, 0, 7, 7], license: Some(("old.txt".into(), b"OFL".to_vec())) };
        let mut cache = LayoutCache { carried: Carried { fonts: vec![font.clone()], ..Carried::default() }, ..LayoutCache::default() };
        let both = save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        // License texts were put in by Lenpitsu too
        assert_eq!(load(&both).unwrap().notes.package, []);
        let mut r = EpubReader::new(Cursor::new(both)).unwrap();
        let files: Vec<String> = r.file_names().into_iter().filter(|n| n.starts_with("shared/fonts/")).collect();
        let files: Vec<String> = files.into_iter().filter(|n| n.ends_with(".ttf")).collect();
        assert_eq!(files.len(), 1, "{files:?}");
        assert_eq!(r.read_file(&files[0]).unwrap(), font.data);
        let css = |r: &mut EpubReader<Cursor<Vec<u8>>>, f: &str| String::from_utf8(r.read_file(f).unwrap()).unwrap();
        assert!(css(&mut r, "flow/css/theme.css").contains(&files[0]));
        let fixed = save_fixed_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        let mut r = EpubReader::new(Cursor::new(fixed)).unwrap();
        assert!(!r.file_names().iter().any(|n| n.starts_with("shared/fonts/")));
        assert!(!css(&mut r, "layout/css/page.css").contains("shared/fonts/"), "ないファイルを指さない");
    }

    /// Even if the record by Lenpitsu remains, what other software added is reported as something that would
    /// be lost. What Lenpitsu wrote is not counted.
    #[test]
    fn parts_added_by_other_software_are_reported() {
        let mut d = doc();
        let bytes = save(&mut d, &SaveOptions::default()).unwrap();
        assert_eq!(load(&bytes).unwrap().notes.package, []);
        let more = rewrite(&bytes, |n, s| {
            Some(if n == "flow/package.xml" {
                s.replacen("<manifest>", "<manifest><item id=\"zz\" href=\"css/mine.css\" media-type=\"text/css\"/>", 1)
            } else {
                s
            })
        });
        assert_eq!(load(&more).unwrap().notes.package, [PackagePart::Style]);
        // When the CSS written by Lenpitsu was changed
        let edited = rewrite(&bytes, |n, s| Some(if n == "flow/css/theme.css" { format!("{s}p {{ color: red; }}") } else { s }));
        assert_eq!(load(&edited).unwrap().notes.package, [PackagePart::Style]);
    }

    /// Even if part of the record by Lenpitsu cannot be read, the readable part is used, and the failure is
    /// reported.
    #[test]
    fn partly_broken_manifest_keeps_the_rest() {
        let mut d = doc();
        let opts = SaveOptions { reflow_only: true, ai_policy: Some("read_only".into()), ..SaveOptions::default() };
        let bytes = save(&mut d, &opts).unwrap();
        let bad = rewrite(&bytes, |n, s| Some(if n == MANIFEST { s.replacen('{', "{\"page\": \"A5\",", 1) } else { s }));
        let l = load(&bad).unwrap();
        assert_eq!(l.manifest.as_ref().unwrap().ai_policy.as_deref(), Some("read_only"));
        assert!(l.doc.blocks()[1].attrs.protected);
        assert!(l.notes.settings_lost);
        assert!(!load(&bytes).unwrap().notes.settings_lost);
        // It opens even if nothing can be read
        let l = load(&rewrite(&bytes, |n, s| Some(if n == MANIFEST { "x".into() } else { s }))).unwrap();
        assert!(l.notes.settings_lost && l.manifest.is_some());
    }

    /// For an EPUB made by other software, finds what Lenpitsu does not write back.
    #[test]
    fn foreign_package_parts_are_reported() {
        let mut d = doc();
        let bytes = save(&mut d, &SaveOptions { reflow_only: true, ..SaveOptions::default() }).unwrap();
        assert!(load(&bytes).unwrap().notes.package.is_empty());
        let foreign = rewrite(&bytes, |n, s| match n {
            MANIFEST => None,
            FLOW_ONLY_OPF => Some(
                s.replace("</metadata>", "<dc:publisher>出版社</dc:publisher></metadata>")
                    .replace("</manifest>", "<item id='c' href='c.jpg' media-type='image/jpeg'/><item id='s' href='s.svg' media-type='image/svg+xml'/></manifest>")
                    .replace("<spine>", "<spine page-progression-direction='rtl'><itemref idref='s'/>"),
            ),
            _ if n.ends_with(".xhtml") => Some(s.replace("段落", "<a href='ch-002.xhtml#x'>段落</a>")),
            _ => Some(s),
        });
        let l = load(&foreign).unwrap();
        let mut got = l.notes.package.clone();
        got.sort();
        use PackagePart::*;
        assert_eq!(got, [Style, Media, Metadata, Vertical, Chapters, Links]);
    }

    /// A picture used nowhere is reported even if its name is the same as the end of another picture's name,
    /// or the same in another folder. Used ones are not reported.
    #[test]
    fn unused_media_are_found_by_their_whole_path() {
        let mut d = doc();
        let bytes = save(&mut d, &SaveOptions { reflow_only: true, ..SaveOptions::default() }).unwrap();
        let lost = |href: &str, used: &str| {
            let b = rewrite(&bytes, |n, s| match n {
                FLOW_ONLY_OPF => Some(s.replace("</manifest>", &format!("<item id='c' href='{href}' media-type='image/jpeg'/></manifest>"))),
                _ if n.ends_with("ch-001.xhtml") => Some(s.replace("</body>", &format!("{used}</body>"))),
                _ => Some(s),
            });
            load(&b).unwrap().notes.package.contains(&PackagePart::Media)
        };
        assert!(lost("img/1.jpg", "<p><img src='../img/fig1.jpg' alt=''/></p>"));
        assert!(lost("img/1.jpg", "<p><img src='../other/1.jpg' alt=''/></p>"));
        assert!(lost("img/1.jpg", "<p>img/1.jpg</p>"));
        for used in ["<img src='../img/1.jpg'/>", "<img src=\"../img/%31.jpg#x\"/>", "<svg><image xlink:href='../img/1.jpg'/></svg>", "<p style='background: url(../img/1.jpg)'>x</p>", "<img src='a' srcset='b.jpg 1x, ../img/1.jpg 2x'/>"] {
            assert!(!lost("img/1.jpg", used), "{used}");
        }
        assert!(!lost("img/a%20&amp;%20(b).jpg", "<img src='../img/a & (b).jpg'/>".replace(" & ", " &amp; ").as_str()));
    }

    use pw_model::{BlockAttrs, BlockKind, Op, Transaction};

    fn doc() -> Document {
        let mut d = Document::with_id_gen(IdGen::fixed(1));
        d.meta.title = "保存の確認".into();
        d.meta.author = "筆者".into();
        let first = d.blocks()[0].id.clone();
        let mut ops = vec![d.insert_text_op(&first, 0, "第一章", &[])];
        let a = d.blocks()[0].attrs.clone();
        ops.push(d.set_attrs_op(&first, BlockAttrs { kind: BlockKind::Heading(1), ..a }).unwrap());
        let mut p = BlockAttrs::new(BlockKind::Paragraph);
        p.protected = true;
        let b = d.new_block(p, "守られた段落");
        ops.push(Op::InsertBlock { after: Some(first), block: b });
        d.apply(Transaction { ops, ..Transaction::user() }).unwrap();
        let id = d.blocks()[1].id.clone();
        let op = d.set_mark_op(&id, 0..2, MarkKind::Bold, true).unwrap();
        d.apply(Transaction { ops: vec![op], ..Transaction::user() }).unwrap();
        d
    }

    #[test]
    fn save_and_load_round_trip() {
        let mut d = doc();
        let bytes = save(&mut d, &SaveOptions { app_version: "0.1.0".into(), ai_policy: Some("auto".into()), ..SaveOptions::default() }).unwrap();
        assert!(d.meta.identifier.starts_with("urn:uuid:"), "{}", d.meta.identifier);
        let l = load(&bytes).unwrap();
        assert_eq!(l.doc.meta.title, "保存の確認");
        assert_eq!(l.doc.meta.author, "筆者");
        assert_eq!(l.doc.meta.identifier, d.meta.identifier);
        assert_eq!(l.doc.plain_text(), "第一章\n守られた段落");
        assert!(l.doc.blocks()[1].attrs.protected);
        assert_eq!(l.doc.blocks()[1].id, d.blocks()[1].id);
        assert_eq!(l.doc.blocks()[1].marks().ranges_of(&MarkKind::Bold), vec![0..2]);
        let m = l.manifest.unwrap();
        assert_eq!(m.ai_policy.as_deref(), Some("auto"));
        assert!(m.flow_hash.starts_with("sha256:"));
        // The identifier does not change in the 2nd save
        let id = d.meta.identifier.clone();
        save(&mut d, &SaveOptions::default()).unwrap();
        assert_eq!(d.meta.identifier, id);
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        pw_image::Pixels { width: w, height: h, rgba: vec![90; (w * h * 4) as usize] }.to_png().unwrap()
    }

    /// A document with pictures after a paragraph.
    fn with_pictures(p: Vec<pw_model::Picture>) -> Document {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let mut blocks = vec![m.new_block(BlockAttrs::new(BlockKind::Paragraph), "前")];
        blocks.extend(p.into_iter().map(|p| m.new_block(BlockAttrs::picture(p), "")));
        blocks.push(m.new_block(BlockAttrs::new(BlockKind::Paragraph), "後"));
        let mut d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        d.meta.title = "画像".into();
        d
    }

    /// The text can be saved even if the pages cannot be laid out. Once they can, it goes back to its former
    /// form.
    #[test]
    fn the_manuscript_is_saved_even_if_the_layout_fails() {
        let mut d = Document::new();
        let id = d.blocks()[0].id.clone();
        let op = d.insert_text_op(&id, 0, "本文", &[]);
        d.apply(pw_model::Transaction { ops: vec![op], ..pw_model::Transaction::user() }).unwrap();
        let opts = SaveOptions::default();
        let mut cache = LayoutCache { break_layout: true, ..LayoutCache::default() };
        let l = load(&save_with(&mut d, &opts, &mut cache).unwrap()).unwrap();
        assert!(cache.failed() && cache.pages().is_none());
        assert_eq!(l.doc.plain_text(), "本文");
        let m = l.manifest.unwrap();
        assert!(!l.has_fixed && m.layout_failed && !m.reflow_only);
        cache.break_layout = false;
        let l = load(&save_with(&mut d, &opts, &mut cache).unwrap()).unwrap();
        assert!(l.has_fixed && !l.manifest.unwrap().layout_failed && !cache.failed());
    }

    /// It can be told that a file made by a newer Lenpitsu may contain things this version cannot read.
    #[test]
    fn files_from_newer_versions_are_noticed() {
        let mut d = Document::new();
        let bytes = save(&mut d, &SaveOptions::default()).unwrap();
        let newer = |v: u32| {
            let mut from = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
            let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for i in 0..from.len() {
                use std::io::{Read, Write};
                let mut f = from.by_index(i).unwrap();
                let mut data = Vec::new();
                f.read_to_end(&mut data).unwrap();
                if f.name().unwrap() == MANIFEST {
                    data = String::from_utf8(data).unwrap().replace("\"format_version\": 1", &format!("\"format_version\": {v}")).into_bytes();
                }
                to.start_file(f.name().unwrap().to_string(), zip::write::SimpleFileOptions::default().compression_method(f.compression())).unwrap();
                to.write_all(&data).unwrap();
            }
            load(&to.finish().unwrap().into_inner()).unwrap().notes.package
        };
        assert_eq!(newer(FORMAT_VERSION), []);
        assert_eq!(newer(FORMAT_VERSION + 1), [PackagePart::Newer]);
    }

    /// Both versions use one file per picture, and data, width and description are the same after reopening.
    #[cfg(windows)]
    #[test]
    fn pictures_round_trip() {
        use crate::images::image_data;
        use pw_model::Picture;
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec();
        let same = image_data("同じ.png", None, png(30, 20));
        let list = vec![
            Picture { alt: "\"窓\" & <本>".into(), ..Picture::new(same.clone(), 635) },
            Picture { decorative: true, ..Picture::new(same, 1000) },
            Picture::new(image_data("a.png", None, png(8, 8)), 50),
            Picture { alt: "地図".into(), ..Picture::new(image_data("map.svg", None, svg.clone()), 400) },
        ];
        let mut d = with_pictures(list.clone());
        let bytes = save(&mut d, &SaveOptions::default()).unwrap();
        let mut r = EpubReader::new(Cursor::new(&bytes[..])).unwrap();
        let mut files: Vec<String> = r.file_names().into_iter().filter(|n| n.starts_with("shared/images/")).collect();
        files.sort();
        assert_eq!(files, ["shared/images/a.png", "shared/images/image-1.png", "shared/images/map.svg"]);
        assert_eq!(r.read_file("shared/images/map.svg").unwrap(), svg, "表示できない画像も、元のデータのまま残す");
        // Listed in both versions (if it is missing, other readers do not show the picture)
        let packages: Vec<String> = r.file_names().into_iter().filter(|n| n.ends_with(".opf") || n.ends_with("/package.xml")).collect();
        assert_eq!(packages.len(), 2, "{packages:?}");
        for p in &packages {
            let xml = r.read_string(p).unwrap();
            for f in &files {
                assert!(xml.contains(&format!("href=\"../{f}\"")), "{p} に {f} がない: {xml}");
            }
        }
        let mut l = load(&bytes).unwrap();
        assert_eq!(l.notes, ReadNotes::default());
        assert_eq!(l.doc.blocks().len(), 6);
        for (b, want) in l.doc.blocks()[1..5].iter().zip(&list) {
            let p = b.picture().unwrap();
            assert_eq!((p.width, &p.alt, p.decorative), (want.width, &want.alt, want.decorative));
            assert_eq!((p.image.bytes(), p.image.size()), (want.image.bytes(), want.image.size()));
        }
        assert_eq!(crate::images::unshown(&l.doc), 1);
        // Without a change it is not laid out again, and the same pictures remain
        save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
        assert_eq!(l.layout.builds(), 0);
        // Even with the same name, a change in contents lays it out again
        let id = l.doc.blocks()[3].id.clone();
        let p = Picture::new(image_data("a.png", None, png(9, 8)), 50);
        let op = l.doc.set_attrs_op(&id, BlockAttrs::picture(p)).unwrap();
        l.doc.apply(Transaction { ops: vec![op], ..Transaction::user() }).unwrap();
        save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
        assert_eq!(l.layout.builds(), 1);
    }

    /// It opens even with missing pictures, and their descriptions remain after saving again.
    #[test]
    fn missing_pictures_stay_as_frames() {
        let p = pw_model::Picture { alt: "説明".into(), ..pw_model::Picture::new(crate::images::image_data("a.png", None, png(4, 4)), 500) };
        let mut d = with_pictures(vec![p]);
        let opts = SaveOptions { reflow_only: true, ..SaveOptions::default() };
        let bytes = save(&mut d, &opts).unwrap();
        // `rewrite` handles only text files, so change the target of the picture instead
        let mut r = EpubReader::new(Cursor::new(&bytes[..])).unwrap();
        let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
        use std::io::Write;
        for n in r.file_names() {
            if n.ends_with("a.png") {
                continue;
            }
            let method = if n == "mimetype" { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
            to.start_file(n.as_str(), zip::write::SimpleFileOptions::default().compression_method(method)).unwrap();
            to.write_all(&r.read_file(&n).unwrap()).unwrap();
        }
        let mut l = load(&to.finish().unwrap().into_inner()).unwrap();
        let p = l.doc.blocks()[1].picture().unwrap().clone();
        assert_eq!((p.alt.as_str(), p.image.size(), p.image.bytes().len()), ("説明", None, 0));
        let again = load(&save(&mut l.doc, &opts).unwrap()).unwrap();
        assert_eq!(again.doc.blocks()[1].picture().unwrap().alt, "説明");
    }

    /// The title of a document without one comes from the save options. "NewDocument" if there is neither.
    #[test]
    fn untitled_document_gets_the_given_title() {
        let mut d = doc();
        d.meta.title.clear();
        let opts = SaveOptions { untitled: "Sans titre".into(), ..SaveOptions::default() };
        let l = load(&save(&mut d, &opts).unwrap()).unwrap();
        assert_eq!(l.doc.meta.title, "Sans titre");
        let mut d = doc();
        d.meta.title.clear();
        let l = load(&save(&mut d, &SaveOptions { reflow_only: true, ..SaveOptions::default() }).unwrap()).unwrap();
        assert_eq!(l.doc.meta.title, UNTITLED);
    }

    #[test]
    fn zip_has_one_opf_and_mimetype_first() {
        let mut d = doc();
        // Both versions: the only .opf is the author's layout version (Kindle fails to convert with two .opf
        // files)
        let bytes = save(&mut d, &SaveOptions::default()).unwrap();
        let r = EpubReader::new(Cursor::new(&bytes[..])).unwrap();
        let names = r.file_names();
        assert_eq!(names[0], "mimetype");
        let opfs: Vec<&String> = names.iter().filter(|n| n.ends_with(".opf")).collect();
        assert_eq!(opfs, [&LAYOUT_OPF.to_string()], "{names:?}");
        assert!(names.contains(&"flow/text/ch-001.xhtml".to_string()));
        assert!(names.contains(&"layout/page-0001.xhtml".to_string()), "{names:?}");
        // Reflowable version only
        let bytes = save(&mut d, &SaveOptions { reflow_only: true, ..SaveOptions::default() }).unwrap();
        let r = EpubReader::new(Cursor::new(&bytes[..])).unwrap();
        let names = r.file_names();
        assert!(!names.iter().any(|n| n.starts_with("layout/")));
        let opfs: Vec<_> = names.iter().filter(|n| n.contains("/package.")).collect();
        assert_eq!(opfs, [FLOW_ONLY_OPF], "{names:?}");
        // The name written by earlier versions (`flow/package.xml`) opens in the same way
        let old = rename(&bytes, FLOW_ONLY_OPF, FLOW_OPF);
        let (a, b) = (load(&bytes).unwrap(), load(&old).unwrap());
        assert_eq!(a.doc.blocks(), b.doc.blocks());
        assert_eq!((a.notes, a.has_fixed), (b.notes, b.has_fixed));
    }

    /// Renames a file inside (and where container.xml points).
    fn rename(bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
        use std::io::{Read, Write};
        let mut src = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..src.len() {
            let mut f = src.by_index(i).unwrap();
            let name = if f.name().unwrap() == from { to.to_string() } else { f.name().unwrap().to_string() };
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            if name == "META-INF/container.xml" {
                data = String::from_utf8(data).unwrap().replace(from, to).into_bytes();
            }
            out.start_file(name, zip::write::SimpleFileOptions::default().compression_method(f.compression())).unwrap();
            out.write_all(&data).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn layout_rendition_comes_first_and_is_reused() {
        let mut d = doc();
        let mut cache = LayoutCache::default();
        let bytes = save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        let mut r = EpubReader::new(Cursor::new(&bytes[..])).unwrap();
        let roots = &r.container().rootfiles;
        assert_eq!(roots.len(), 2);
        assert_eq!(roots[0].full_path, LAYOUT_OPF);
        assert_eq!(roots[1].full_path, FLOW_OPF);
        let page = r.read_string("layout/page-0001.xhtml").unwrap();
        let mut shown = String::new();
        let mut inside = false;
        for c in page.split_once("<body").unwrap().1.chars() {
            match c {
                '<' => inside = true,
                '>' => inside = false,
                c if !inside && !c.is_whitespace() => shown.push(c),
                _ => {}
            }
        }
        assert!(shown.contains("第一章守られた段落"), "本文が文字のまま入る: {shown}");
        let m: AppManifest = serde_json::from_str(&r.read_string(MANIFEST).unwrap()).unwrap();
        assert_eq!(m.layout_built_from, m.flow_hash);
        assert_eq!(m.layout_engine, crate::layout::engine_name(Mode::Yokogaki));
        // Reading uses the reflowable version
        assert_eq!(load(&bytes).unwrap().doc.plain_text(), "第一章\n守られた段落");
        // The same text is not laid out again (same contents as the reused version)
        let built = cache.built.as_ref().unwrap().files.clone();
        save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        assert_eq!(cache.built.as_ref().unwrap().files, built);
        // It is laid out again if the text changes
        let id = d.blocks()[1].id.clone();
        let op = d.insert_text_op(&id, 0, "新しく", &[]);
        d.apply(Transaction { ops: vec![op], ..Transaction::user() }).unwrap();
        let old_hash = cache.built.as_ref().unwrap().flow_hash.clone();
        save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        assert_ne!(cache.built.as_ref().unwrap().flow_hash, old_hash);
    }

    #[test]
    fn opened_layout_is_reused_until_edited() {
        let mut d = doc();
        let bytes = save(&mut d, &SaveOptions::default()).unwrap();
        let mut l = load(&bytes).unwrap();
        assert!(l.layout.is_loaded(), "ファイルの筆者レイアウト版を受け継ぐ");
        // Saving again without a change does not lay it out again
        let again = save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
        assert_eq!(l.layout.builds(), 0);
        let mut r = EpubReader::new(Cursor::new(&again[..])).unwrap();
        assert_eq!(r.container().rootfiles.len(), 2);
        assert!(r.read_string("layout/page-0001.xhtml").is_ok());
        // Changing the text lays it out again
        let id = l.doc.blocks()[0].id.clone();
        let op = l.doc.insert_text_op(&id, 0, "新", &[]);
        l.doc.apply(Transaction { ops: vec![op], ..Transaction::user() }).unwrap();
        save_with(&mut l.doc, &SaveOptions::default(), &mut l.layout).unwrap();
        assert_eq!(l.layout.builds(), 1);
        // Nothing is taken over from a file with only the reflowable version
        let reflow = save(&mut d, &SaveOptions { reflow_only: true, ..SaveOptions::default() }).unwrap();
        assert!(!load(&reflow).unwrap().layout.is_loaded());
        assert!(!load(&reflow).unwrap().has_fixed);
        assert!(load(&bytes).unwrap().has_fixed);
    }

    /// Paper and grid of each layout. A change to a setting that the layout does not use does not cause a new
    /// layout.
    #[test]
    fn both_directions_are_saved() {
        let mut d = doc();
        let mut cache = LayoutCache::default();
        let mine = d.page_setup().with_paper("B5");
        d.page = Some(mine);
        d.body_text = Some(BodyText { size: 120, pitch: 240 });
        // In a file of an earlier version with only one paper, it belongs to the layout of that file
        let l = load(&save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap()).unwrap().doc;
        assert_eq!((l.page_for(Mode::Yokogaki), l.page_for(Mode::Genko)), (mine, PageSetup::default_for(Mode::Genko)));
        let grid = GridSetup { chars: 30, lines: 15, size: Some(105), ruled: false, hang: false, strict: true };
        d.grid = Some(grid);
        save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        assert_eq!(cache.builds(), 1, "横書きでは、マス目は使わない");
        d.set_mode(Mode::Genko);
        let genko = d.page_setup().with_paper("A4");
        d.page = Some(genko);
        let bytes = save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        assert_eq!(cache.builds(), 2);
        let css = EpubReader::new(Cursor::new(&bytes[..])).unwrap().read_string("flow/css/theme.css").unwrap();
        assert!(css.contains("line-height: 1.8;"), "横書きの行送りは使わない: {css}");
        assert!(css.contains(".tcy {") && css.contains("text-combine-upright: all;"), "{css}");
        let l = load(&bytes).unwrap().doc;
        assert_eq!((l.mode, l.page, l.other_page, l.grid), (Mode::Genko, Some(genko), Some(mine), Some(grid)));
        assert_eq!(l.body_text, d.body_text);
        d.grid = None;
        save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        assert_eq!(cache.builds(), 3, "マス目が変われば組み直す");
        d.other_page = None;
        save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        assert_eq!(cache.builds(), 3);
    }

    #[test]
    fn page_setup_is_saved_and_rebuilds_layout() {
        let mut d = doc();
        let mut cache = LayoutCache::default();
        save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        let p = d.page_setup().with_paper("B5");
        d.page = Some(p);
        let bytes = save_with(&mut d, &SaveOptions { title_from_file: true, ..SaveOptions::default() }, &mut cache).unwrap();
        assert_eq!(cache.builds(), 2, "用紙が変われば組み直す");
        let l = load(&bytes).unwrap();
        assert_eq!(l.doc.page, Some(p));
        assert_eq!(l.manifest.unwrap().title_from_file, Some(true));
        // The character size of the body text is the same. Only the line spacing ratio goes into the
        // reflowable version
        assert_eq!(l.doc.body_text, None);
        d.body_text = Some(BodyText { size: 120, pitch: 240 });
        let bytes = save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        assert_eq!(cache.builds(), 3, "文字の大きさが変われば組み直す");
        assert_eq!(load(&bytes).unwrap().doc.body_text, d.body_text);
        let css = EpubReader::new(Cursor::new(&bytes[..])).unwrap().read_string("flow/css/theme.css").unwrap();
        let body = css.lines().find(|l| l.starts_with("body {")).unwrap();
        assert!(body.contains("line-height: 2;") && !body.contains("font-size"), "{css}");
        // A file with a different layout version is laid out again even if the text is the same
        cache.built.as_mut().unwrap().engine = "yokogumi 0.0.1".into();
        save_with(&mut d, &SaveOptions::default(), &mut cache).unwrap();
        assert_eq!(cache.builds(), 4);
    }

    #[test]
    fn fixed_only_has_one_rendition() {
        let bytes = save_fixed(&mut doc(), &SaveOptions::default()).unwrap();
        let r = EpubReader::new(Cursor::new(&bytes[..])).unwrap();
        assert_eq!(r.container().rootfiles.len(), 1);
        let names = r.file_names();
        assert!(names.contains(&"layout/page-0001.xhtml".to_string()));
        assert!(!names.iter().any(|n| n.starts_with("flow/") || n.starts_with("postword/")), "{names:?}");
        assert!(load(&bytes).unwrap().has_fixed);
    }

    #[test]
    fn utc_format() {
        for (secs, want) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_767_225_599, "2025-12-31T23:59:59Z"),
            (1_772_323_445, "2026-03-01T00:04:05Z"),
        ] {
            assert_eq!(utc(secs), want);
        }
    }

    /// If a chapter cannot be read, refuses instead of silently skipping it (if it were skipped, saving would
    /// delete that chapter).
    #[test]
    fn an_unreadable_chapter_is_refused() {
        let bytes = save(&mut doc(), &SaveOptions::default()).unwrap();
        for broken in [None, Some("<html><body><p>途中</div></body></html>")] {
            let mut from = zip::ZipArchive::new(Cursor::new(&bytes[..])).unwrap();
            let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for i in 0..from.len() {
                let f = from.by_index_raw(i).unwrap();
                if !f.name().unwrap().ends_with("ch-001.xhtml") {
                    to.raw_copy_file(f).unwrap();
                } else if let Some(s) = broken {
                    let name = f.name().unwrap().to_string();
                    to.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
                    std::io::Write::write_all(&mut to, s.as_bytes()).unwrap();
                }
            }
            let made = to.finish().unwrap().into_inner();
            assert!(load(&made).is_err(), "{broken:?}");
        }
    }

    /// If a picture is there but cannot be read, report it as something that is lost when saving over the
    /// file.
    #[test]
    fn an_unreadable_picture_is_told() {
        let p = pw_model::Picture::new(crate::images::image_data("a.png", None, png(9, 8)), 500);
        let data = p.image.bytes().to_vec();
        let mut bytes = save(&mut with_pictures(vec![p]), &SaveOptions::default()).unwrap();
        assert_eq!(load(&bytes).unwrap().notes, ReadNotes::default());
        // The picture is stored as it is. Change only the contents so that they do not match the checksum
        let mut hit = 0;
        for at in 0..bytes.len() - data.len() {
            if bytes[at..].starts_with(&data) {
                bytes[at + data.len() - 1] ^= 1;
                hit += 1;
            }
        }
        assert!(hit > 0);
        assert_eq!(load(&bytes).unwrap().notes.skipped, ["img"]);
    }

    /// Half-width spaces used for indents stay after opening again, and apply on the pages and in the CSS for
    /// other readers too.
    #[cfg(windows)]
    #[test]
    fn leading_spaces_are_kept_everywhere() {
        let make = |t: &str| {
            let mut m = Document::with_id_gen(pw_model::IdGen::fixed(1));
            let b = m.new_block(pw_model::BlockAttrs::new(pw_model::BlockKind::Paragraph), t);
            Document::from_blocks(vec![b], pw_model::IdGen::fixed(2)).unwrap()
        };
        let css = |d: &mut Document| {
            let bytes = save(d, &SaveOptions::default()).unwrap();
            assert_eq!(load(&bytes).unwrap().doc.blocks()[0].text(), d.blocks()[0].text());
            EpubReader::new(Cursor::new(&bytes[..])).unwrap().read_string("flow/css/theme.css").unwrap()
        };
        assert!(css(&mut make("    let x = 1;")).contains("pre-wrap"));
        assert!(!css(&mut make("let x = 1;")).contains("pre-wrap"));
        let left = |t: &str| {
            let p = crate::layout::layout(&make(t), "T").unwrap();
            p.pages[0].items.iter().find_map(|i| match i {
                pw_page::Item::Glyphs(r) => r.glyphs.iter().find(|g| g.text == "l").map(|g| g.x),
                _ => None,
            })
        };
        assert!(left("    let x = 1;").unwrap() > left("let x = 1;").unwrap() + 5.0);
    }
}
