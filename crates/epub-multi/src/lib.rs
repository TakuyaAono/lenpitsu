//! # epub-multi
//!
//! Reads and writes several renditions (OPF) in one EPUB 3 container. Handles the selection attributes of
//! container.xml (`rendition:layout` and so on) and `META-INF/metadata.xml` of
//! [EPUB Multiple-Rendition Publications](https://www.w3.org/TR/epub-multi-rend-11/).
//!
//! Readers without multiple-rendition support open the first rootfile of container.xml.
//! Put the version you want as the default first.
//!
//! Give the package documents of the second and later renditions an extension other than `.opf` (for example
//! `flow/package.xml`). Kindle (checked with Kindle Previewer 3.107 to 4.0.6) fails to convert when the zip
//! contains two or more `.opf` files, whatever container.xml says. The type of a rootfile is given by
//! `media-type` ([`OPF_MEDIA_TYPE`]), so the specification leaves the extension free, and epubcheck passes.
//!
//! ```
//! use epub_multi::*;
//! use std::io::Cursor;
//!
//! let mut pkg = Package::new("urn:uuid:0", "題名", "ja", "2026-12-17T00:00:00Z");
//! pkg.add_item(Item::new("p1", "p1.xhtml", "application/xhtml+xml"));
//! pkg.add_item(Item::new("nav", "nav.xhtml", "application/xhtml+xml").with_properties("nav"));
//! pkg.spine.push(Itemref::new("p1"));
//!
//! let mut w = EpubWriter::new(Cursor::new(Vec::new())).unwrap();
//! w.add_file("flow/p1.xhtml", b"<html/>").unwrap();
//! w.add_file("flow/nav.xhtml", b"<html/>").unwrap();
//! w.add_file("flow/package.opf", pkg.to_xml().as_bytes()).unwrap();
//! let container = Container { rootfiles: vec![Rootfile::new("flow/package.opf")] };
//! let bytes = w.finish(&container, None).unwrap().into_inner();
//!
//! let mut r = EpubReader::new(Cursor::new(bytes)).unwrap();
//! let (rootfile, pkg) = &r.renditions().unwrap()[0];
//! assert_eq!(rootfile.full_path, "flow/package.opf");
//! assert_eq!(pkg.title, "題名");
//! ```

mod xml;

use std::io::{Read, Seek, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub use xml::escape;

/// The mimetype of EPUB.
pub const MIMETYPE: &str = "application/epub+zip";
/// The media type of OPF.
pub const OPF_MEDIA_TYPE: &str = "application/oebps-package+xml";
const CONTAINER_PATH: &str = "META-INF/container.xml";
const METADATA_PATH: &str = "META-INF/metadata.xml";

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Zip(zip::result::ZipError),
    Xml(String),
    /// Not a valid EPUB (wrong mimetype, no container.xml and so on).
    Invalid(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "入出力エラー: {e}"),
            Error::Zip(e) => write!(f, "ZIP エラー: {e}"),
            Error::Xml(e) => write!(f, "XML エラー: {e}"),
            Error::Invalid(e) => write!(f, "EPUB として不正: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        Error::Zip(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

// ---------------------------------------------------------------------------
// container.xml

/// Selection attributes of a rendition (written on the rootfile in container.xml).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Selection {
    /// `rendition:layout` (`pre-paginated` / `reflowable`).
    pub layout: Option<String>,
    /// `rendition:label` (the name shown to the user).
    pub label: Option<String>,
    /// `rendition:language`.
    pub language: Option<String>,
    /// `rendition:media` (CSS media query).
    pub media: Option<String>,
    /// `rendition:accessMode` (`textual` / `visual` and so on).
    pub access_mode: Option<String>,
}

impl Selection {
    fn fields(&self) -> [(&'static str, &Option<String>); 5] {
        [
            ("rendition:layout", &self.layout),
            ("rendition:label", &self.label),
            ("rendition:language", &self.language),
            ("rendition:media", &self.media),
            ("rendition:accessMode", &self.access_mode),
        ]
    }

    fn is_empty(&self) -> bool {
        self.fields().iter().all(|(_, v)| v.is_none())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rootfile {
    pub full_path: String,
    pub media_type: String,
    pub selection: Selection,
}

impl Rootfile {
    pub fn new(full_path: impl Into<String>) -> Self {
        Self { full_path: full_path.into(), media_type: OPF_MEDIA_TYPE.into(), selection: Selection::default() }
    }

    pub fn with_selection(mut self, selection: Selection) -> Self {
        self.selection = selection;
        self
    }
}

/// `META-INF/container.xml`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Container {
    /// The first one is the default rendition.
    pub rootfiles: Vec<Rootfile>,
}

impl Container {
    pub fn to_xml(&self) -> String {
        let need_ns = self.rootfiles.iter().any(|r| !r.selection.is_empty());
        let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        s.push_str("<container xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"");
        if need_ns {
            s.push_str(" xmlns:rendition=\"http://www.idpf.org/2013/rendition\"");
        }
        s.push_str(" version=\"1.0\">\n  <rootfiles>\n");
        for r in &self.rootfiles {
            s.push_str(&format!(
                "    <rootfile full-path=\"{}\" media-type=\"{}\"",
                escape(&r.full_path),
                escape(&r.media_type)
            ));
            for (k, v) in r.selection.fields() {
                if let Some(v) = v {
                    s.push_str(&format!(" {k}=\"{}\"", escape(v)));
                }
            }
            s.push_str("/>\n");
        }
        s.push_str("  </rootfiles>\n</container>\n");
        s
    }

    pub fn parse(src: &str) -> Result<Self> {
        let root = xml::parse(src)?;
        if root.name != "container" {
            return Err(Error::Invalid("container.xml のルートが container ではない".into()));
        }
        let rootfiles = root.child("rootfiles").ok_or_else(|| Error::Invalid("rootfiles がない".into()))?;
        let mut out = Vec::new();
        for r in rootfiles.children_named("rootfile") {
            let full_path =
                r.attr("full-path").ok_or_else(|| Error::Invalid("rootfile に full-path がない".into()))?;
            // The prefix of the selection attributes can differ between documents, so read by local name
            let get = |local: &str| {
                r.attrs
                    .iter()
                    .find(|(k, _)| k.contains(':') && !k.starts_with("xmlns") && k.rsplit(':').next() == Some(local))
                    .map(|(_, v)| v.clone())
            };
            out.push(Rootfile {
                full_path: full_path.to_string(),
                media_type: r.attr("media-type").unwrap_or(OPF_MEDIA_TYPE).to_string(),
                selection: Selection {
                    layout: get("layout"),
                    label: get("label"),
                    language: get("language"),
                    media: get("media"),
                    access_mode: get("accessMode"),
                },
            });
        }
        if out.is_empty() {
            return Err(Error::Invalid("rootfile がない".into()));
        }
        Ok(Self { rootfiles: out })
    }
}

/// `META-INF/metadata.xml` (metadata of the whole multiple-rendition publication).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerMetadata {
    pub identifier: String,
    /// `dcterms:modified` (for example `2026-12-17T00:00:00Z`).
    pub modified: String,
    pub title: Option<String>,
    pub language: Option<String>,
}

impl ContainerMetadata {
    pub fn to_xml(&self) -> String {
        let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        s.push_str("<metadata xmlns=\"http://www.idpf.org/2013/metadata\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" unique-identifier=\"pub-id\">\n");
        s.push_str(&format!("  <dc:identifier id=\"pub-id\">{}</dc:identifier>\n", escape(&self.identifier)));
        if let Some(t) = &self.title {
            s.push_str(&format!("  <dc:title>{}</dc:title>\n", escape(t)));
        }
        if let Some(l) = &self.language {
            s.push_str(&format!("  <dc:language>{}</dc:language>\n", escape(l)));
        }
        s.push_str(&format!("  <meta property=\"dcterms:modified\">{}</meta>\n", escape(&self.modified)));
        s.push_str("</metadata>\n");
        s
    }
}

// ---------------------------------------------------------------------------
// OPF

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    /// Path relative to the OPF.
    pub href: String,
    pub media_type: String,
    /// Space-separated properties (`nav`, `svg`, `rendition:layout-pre-paginated` and so on).
    pub properties: Option<String>,
}

impl Item {
    pub fn new(id: impl Into<String>, href: impl Into<String>, media_type: impl Into<String>) -> Self {
        Self { id: id.into(), href: href.into(), media_type: media_type.into(), properties: None }
    }

    pub fn with_properties(mut self, p: impl Into<String>) -> Self {
        self.properties = Some(p.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Itemref {
    pub idref: String,
    pub linear: bool,
    /// Space-separated properties (`page-spread-left` and so on).
    pub properties: Option<String>,
}

impl Itemref {
    pub fn new(idref: impl Into<String>) -> Self {
        Self { idref: idref.into(), linear: true, properties: None }
    }

    pub fn with_properties(mut self, p: impl Into<String>) -> Self {
        self.properties = Some(p.into());
        self
    }
}

/// `<meta property="…">value</meta>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub property: String,
    pub value: String,
}

/// Package document (OPF). Holds only the parts needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub identifier: String,
    pub title: String,
    pub language: String,
    /// `dcterms:modified`.
    pub modified: String,
    pub creators: Vec<String>,
    /// Other `<meta property>` entries (`rendition:layout` and so on).
    pub meta: Vec<Meta>,
    pub manifest: Vec<Item>,
    pub spine: Vec<Itemref>,
    /// `ltr` / `rtl`.
    pub page_progression_direction: Option<String>,
    /// Names of information found in the OPF that did not go into another field (`publisher`, `date` and so
    /// on. Not used for writing).
    pub other_metadata: Vec<String>,
}

impl Package {
    pub fn new(
        identifier: impl Into<String>,
        title: impl Into<String>,
        language: impl Into<String>,
        modified: impl Into<String>,
    ) -> Self {
        Self {
            identifier: identifier.into(),
            title: title.into(),
            language: language.into(),
            modified: modified.into(),
            creators: Vec::new(),
            meta: Vec::new(),
            manifest: Vec::new(),
            spine: Vec::new(),
            page_progression_direction: None,
            other_metadata: Vec::new(),
        }
    }

    pub fn add_item(&mut self, item: Item) -> &mut Self {
        self.manifest.push(item);
        self
    }

    pub fn add_meta(&mut self, property: impl Into<String>, value: impl Into<String>) -> &mut Self {
        self.meta.push(Meta { property: property.into(), value: value.into() });
        self
    }

    pub fn meta_value(&self, property: &str) -> Option<&str> {
        self.meta.iter().find(|m| m.property == property).map(|m| m.value.as_str())
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.manifest.iter().find(|i| i.id == id)
    }

    pub fn to_xml(&self) -> String {
        let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        let uses_rendition = self.meta.iter().any(|m| m.property.starts_with("rendition:"))
            || self.manifest.iter().any(|i| i.properties.as_deref().is_some_and(|p| p.contains("rendition:")))
            || self.spine.iter().any(|i| i.properties.as_deref().is_some_and(|p| p.contains("rendition:")));
        s.push_str(&format!(
            "<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"pub-id\" xml:lang=\"{}\"",
            escape(&self.language)
        ));
        if uses_rendition {
            s.push_str(" prefix=\"rendition: http://www.idpf.org/vocab/rendition/#\"");
        }
        s.push_str(">\n  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n");
        s.push_str(&format!("    <dc:identifier id=\"pub-id\">{}</dc:identifier>\n", escape(&self.identifier)));
        s.push_str(&format!("    <dc:title>{}</dc:title>\n", escape(&self.title)));
        s.push_str(&format!("    <dc:language>{}</dc:language>\n", escape(&self.language)));
        for c in &self.creators {
            s.push_str(&format!("    <dc:creator>{}</dc:creator>\n", escape(c)));
        }
        s.push_str(&format!("    <meta property=\"dcterms:modified\">{}</meta>\n", escape(&self.modified)));
        for m in &self.meta {
            s.push_str(&format!("    <meta property=\"{}\">{}</meta>\n", escape(&m.property), escape(&m.value)));
        }
        s.push_str("  </metadata>\n  <manifest>\n");
        for i in &self.manifest {
            s.push_str(&format!(
                "    <item id=\"{}\" href=\"{}\" media-type=\"{}\"",
                escape(&i.id),
                escape(&i.href),
                escape(&i.media_type)
            ));
            if let Some(p) = &i.properties {
                s.push_str(&format!(" properties=\"{}\"", escape(p)));
            }
            s.push_str("/>\n");
        }
        s.push_str("  </manifest>\n  <spine");
        if let Some(d) = &self.page_progression_direction {
            s.push_str(&format!(" page-progression-direction=\"{}\"", escape(d)));
        }
        s.push_str(">\n");
        for r in &self.spine {
            s.push_str(&format!("    <itemref idref=\"{}\"", escape(&r.idref)));
            if !r.linear {
                s.push_str(" linear=\"no\"");
            }
            if let Some(p) = &r.properties {
                s.push_str(&format!(" properties=\"{}\"", escape(p)));
            }
            s.push_str("/>\n");
        }
        s.push_str("  </spine>\n</package>\n");
        s
    }

    pub fn parse(src: &str) -> Result<Self> {
        let root = xml::parse(src)?;
        if root.name != "package" {
            return Err(Error::Invalid("OPF のルートが package ではない".into()));
        }
        let uid = root.attr("unique-identifier").unwrap_or_default();
        let metadata = root.child("metadata").ok_or_else(|| Error::Invalid("metadata がない".into()))?;
        let mut pkg = Package::new("", "", "", "");
        for e in metadata.elements() {
            match e.name.as_str() {
                "identifier" => {
                    if !pkg.identifier.is_empty() {
                        pkg.other_metadata.push("identifier".into());
                    }
                    if pkg.identifier.is_empty() || e.attr("id") == Some(uid) {
                        pkg.identifier = e.text().trim().to_string();
                    }
                }
                "title" if pkg.title.is_empty() => pkg.title = e.text().trim().to_string(),
                "language" if pkg.language.is_empty() => pkg.language = e.text().trim().to_string(),
                "creator" => {
                    pkg.creators.push(e.text().trim().to_string());
                    // The role and the sorting name written the EPUB 2 way
                    if e.attrs.iter().any(|(k, v)| k.ends_with(":file-as") || (k.ends_with(":role") && v != "aut")) {
                        pkg.other_metadata.push("creator".into());
                    }
                }
                "meta" => {
                    if let Some(p) = e.attr("property") {
                        let v = e.text().trim().to_string();
                        if p == "dcterms:modified" {
                            pkg.modified = v;
                        } else {
                            pkg.meta.push(Meta { property: p.to_string(), value: v });
                        }
                        if e.attr("refines").is_none() && p.starts_with("belongs-to-collection") {
                            pkg.other_metadata.push(p.to_string());
                        }
                    } else if let Some(n) = e.attr("name") {
                        // The EPUB 2 form
                        pkg.other_metadata.push(n.to_string());
                    }
                }
                n => pkg.other_metadata.push(n.to_string()),
            }
        }
        // `guide`, `collection` and the like
        let others = root.elements().filter(|e| !["metadata", "manifest", "spine"].contains(&e.name.as_str()));
        pkg.other_metadata.extend(others.map(|e| e.name.clone()));
        if let Some(manifest) = root.child("manifest") {
            for i in manifest.children_named("item") {
                pkg.manifest.push(Item {
                    id: i.attr("id").unwrap_or_default().to_string(),
                    href: i.attr("href").unwrap_or_default().to_string(),
                    media_type: i.attr("media-type").unwrap_or_default().to_string(),
                    properties: i.attr("properties").map(str::to_string),
                });
            }
        }
        if let Some(spine) = root.child("spine") {
            pkg.page_progression_direction = spine.attr("page-progression-direction").map(str::to_string);
            for r in spine.children_named("itemref") {
                pkg.spine.push(Itemref {
                    idref: r.attr("idref").unwrap_or_default().to_string(),
                    linear: r.attr("linear") != Some("no"),
                    properties: r.attr("properties").map(str::to_string),
                });
            }
        }
        Ok(pkg)
    }
}

/// Joins the path of the OPF and an href relative to it into a path inside the container.
pub fn resolve_href(opf_path: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or(href);
    let mut parts: Vec<&str> = match opf_path.rfind('/') {
        Some(i) => opf_path[..i].split('/').collect(),
        None => Vec::new(),
    };
    for seg in href.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.into_iter().map(percent_decode).collect::<Vec<_>>().join("/")
}

/// Turns forms like `%E7%AB%A0` back into characters. Returns the input unchanged if it is not valid UTF-8.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |j: usize| b.get(j).and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// Upper limit on the expanded size of one inner file (so that a broken or crafted zip cannot use up memory).
pub const MAX_FILE: u64 = 256 * 1024 * 1024;

fn read_limited(r: impl Read, claimed: u64, max: u64, path: &str) -> Result<Vec<u8>> {
    // Do not trust the size written there; limit the initial allocation
    let mut buf = Vec::with_capacity(claimed.min(1 << 20) as usize);
    r.take(max + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > max {
        return Err(Error::Invalid(format!("{path} が大きすぎる")));
    }
    Ok(buf)
}

// ---------------------------------------------------------------------------
// Writing

/// EPUB writer. Writes an uncompressed `mimetype` first, as soon as it is created.
pub struct EpubWriter<W: Write + Seek> {
    zip: ZipWriter<W>,
}

impl<W: Write + Seek> EpubWriter<W> {
    pub fn new(inner: W) -> Result<Self> {
        let mut zip = ZipWriter::new(inner);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file("mimetype", stored)?;
        zip.write_all(MIMETYPE.as_bytes())?;
        Ok(Self { zip })
    }

    /// Adds a file (deflate). `path` is the path inside the container.
    pub fn add_file(&mut self, path: &str, data: &[u8]) -> Result<()> {
        self.add(path, data, CompressionMethod::Deflated)
    }

    /// Adds a file without compression. For images and other content that is already compressed.
    pub fn add_stored(&mut self, path: &str, data: &[u8]) -> Result<()> {
        self.add(path, data, CompressionMethod::Stored)
    }

    fn add(&mut self, path: &str, data: &[u8], method: CompressionMethod) -> Result<()> {
        if path == "mimetype" || path == CONTAINER_PATH || path == METADATA_PATH {
            return Err(Error::Invalid(format!("{path} はライブラリが書く")));
        }
        let opts = SimpleFileOptions::default().compression_method(method);
        self.zip.start_file(path, opts)?;
        self.zip.write_all(data)?;
        Ok(())
    }

    /// Writes container.xml (and metadata.xml if there is one) and closes the file.
    pub fn finish(mut self, container: &Container, metadata: Option<&ContainerMetadata>) -> Result<W> {
        if container.rootfiles.is_empty() {
            return Err(Error::Invalid("rootfile がない".into()));
        }
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        self.zip.start_file(CONTAINER_PATH, opts)?;
        self.zip.write_all(container.to_xml().as_bytes())?;
        if let Some(m) = metadata {
            self.zip.start_file(METADATA_PATH, opts)?;
            self.zip.write_all(m.to_xml().as_bytes())?;
        }
        Ok(self.zip.finish()?)
    }
}

// ---------------------------------------------------------------------------
// Reading

pub struct EpubReader<R: Read + Seek> {
    zip: ZipArchive<R>,
    container: Container,
}

impl<R: Read + Seek> EpubReader<R> {
    pub fn new(inner: R) -> Result<Self> {
        let mut zip = ZipArchive::new(inner)?;
        {
            let first = zip.by_index(0)?;
            if first.name()? != "mimetype" {
                return Err(Error::Invalid("先頭のファイルが mimetype ではない".into()));
            }
        }
        let mut mt = String::new();
        zip.by_name("mimetype")?.take(1024).read_to_string(&mut mt)?;
        if mt.trim() != MIMETYPE {
            return Err(Error::Invalid(format!("mimetype が {mt:?}")));
        }
        let mut c = String::new();
        zip.by_name(CONTAINER_PATH)
            .map_err(|_| Error::Invalid("META-INF/container.xml がない".into()))?
            .take(1 << 20)
            .read_to_string(&mut c)?;
        let container = Container::parse(&c)?;
        Ok(Self { zip, container })
    }

    pub fn container(&self) -> &Container {
        &self.container
    }

    /// Names of the files in the container.
    pub fn file_names(&self) -> Vec<String> {
        self.zip.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).collect()
    }

    pub fn read_file(&mut self, path: &str) -> Result<Vec<u8>> {
        let f = self.zip.by_name(path)?;
        let size = f.size();
        read_limited(f, size, MAX_FILE, path)
    }

    pub fn read_string(&mut self, path: &str) -> Result<String> {
        String::from_utf8(self.read_file(path)?).map_err(|_| Error::Invalid(format!("{path} が UTF-8 ではない")))
    }

    /// Rootfile and OPF of every rendition, in the order of container.xml (the first is the default).
    pub fn renditions(&mut self) -> Result<Vec<(Rootfile, Package)>> {
        let rootfiles = self.container.rootfiles.clone();
        let mut out = Vec::with_capacity(rootfiles.len());
        for r in rootfiles {
            let src = self.read_string(&r.full_path)?;
            out.push((r, Package::parse(&src)?));
        }
        Ok(out)
    }

    /// The first rendition whose selection attribute `rendition:layout` matches.
    pub fn rendition_by_layout(&mut self, layout: &str) -> Result<Option<(Rootfile, Package)>> {
        Ok(self.renditions()?.into_iter().find(|(r, _)| r.selection.layout.as_deref() == Some(layout)))
    }
}

// ---------------------------------------------------------------------------
// Helpers

/// Minimal navigation document (`nav.xhtml`). `entries` are (label, href).
pub fn nav_xhtml(title: &str, lang: &str, entries: &[(String, String)]) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n");
    s.push_str(&format!(
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{l}\" lang=\"{l}\">\n",
        l = escape(lang)
    ));
    s.push_str(&format!("<head>\n<meta charset=\"UTF-8\"/>\n<title>{}</title>\n</head>\n<body>\n", escape(title)));
    s.push_str(&format!("<nav epub:type=\"toc\" id=\"toc\">\n<h1>{}</h1>\n<ol>\n", escape(title)));
    for (label, href) in entries {
        s.push_str(&format!("<li><a href=\"{}\">{}</a></li>\n", escape(href), escape(label)));
    }
    s.push_str("</ol>\n</nav>\n</body>\n</html>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_is_limited() {
        // Even if the size is false, do not allocate that much memory up front
        assert_eq!(read_limited(&b"abc"[..], u64::MAX, 10, "x").unwrap(), b"abc");
        assert!(read_limited(std::io::repeat(0), 3, 1000, "x").is_err());
    }
}
