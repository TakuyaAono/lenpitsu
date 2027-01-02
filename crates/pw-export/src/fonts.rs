//! Finds the fonts used in the layout and on screen.
//!
//! Uses the fonts of the running system and those added to Lenpitsu ([`set_added_dir`]). The product bundles
//! no fonts. Fonts that were read once are reused.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use pw_model::BaseFonts;
use pw_page::system_fonts::{SystemFont, SystemFonts};

use crate::typeset::Typeset;

/// Candidates for a typeface: Japanese (Chinese), the Latin font that goes with it, and words for telling by
/// name.
type Style = (&'static [String], &'static [String], &'static [String]);

fn serif(t: &'static Typeset) -> Style {
    (&t.fonts.serif, &t.fonts.serif_latin, &t.fonts.serif_words)
}

fn sans(t: &'static Typeset) -> Style {
    (&t.fonts.sans, &t.fonts.sans_latin, &t.fonts.sans_words)
}

/// Languages it can be used for (bits by the numbers of [`crate::typeset::all`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Languages(u8);

impl Languages {
    fn of(f: &pw_page::Face<'_>) -> Self {
        Self(crate::typeset::all().iter().filter(|t| t.fonts.coverage.chars().all(|c| f.has_char(c))).fold(0, |n, t| n | 1 << t.index()))
    }

    pub fn has(self, t: &Typeset) -> bool {
        self.0 >> t.index() & 1 == 1
    }

    /// Has no characters for any language (fonts with only alphanumerics and so on).
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// A font that was read.
#[derive(Debug)]
pub struct Loaded {
    pub font: SystemFont,
    /// The number in the original file. A variable font is kept fixed as a font with one face, so
    /// `font.index` becomes 0.
    pub face: u32,
    pub data: Arc<Vec<u8>>,
    pub languages: Languages,
    pub latin: bool,
}

/// One entry of the font list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Family {
    /// Name shown on screen (the Japanese name if there is one).
    pub name: String,
    /// All names, including the others.
    pub names: Vec<String>,
    pub languages: Languages,
    pub latin: bool,
    /// Usable for math (has an OpenType MATH table).
    pub math: bool,
    /// Added to Lenpitsu.
    pub added: bool,
    pub path: PathBuf,
    pub index: u32,
}

impl Family {
    /// Whether it can be used for the language of this definition.
    pub fn covers(&self, t: &Typeset) -> bool {
        self.languages.has(t)
    }

    pub fn is(&self, name: &str) -> bool {
        self.names.iter().any(|n| n.eq_ignore_ascii_case(name))
    }
}

/// An image with one line of sample text.
pub struct Sample {
    pub size: [usize; 2],
    /// Black characters on a transparent background (RGBA, premultiplied).
    pub rgba: Vec<u8>,
}

impl Sample {
    /// From a PNG image.
    pub fn from_png(data: &[u8]) -> Option<Self> {
        let map = pw_page::decode_png(data)?;
        Some(Sample { size: [map.width() as usize, map.height() as usize], rgba: map.take() })
    }
}

/// Whether these are the contents of a font file (readable and with names). Returns the names of the fonts in
/// the file.
pub fn names_in_file(data: &[u8]) -> Vec<String> {
    // A .ttc contains two or more
    let mut out: Vec<String> = (0..64).map_while(|i| pw_page::Face::new(data, i)).filter_map(|f| f.family_name()).collect();
    out.dedup();
    out
}

/// All the family names written in the file (names in English, Japanese and so on).
pub fn all_names_in_file(data: &[u8]) -> Vec<String> {
    (0..64).map_while(|i| pw_page::Face::new(data, i)).flat_map(|f| f.family_names()).collect()
}

impl Loaded {
    /// Whether it can be used for the language of this definition.
    pub fn covers(&self, t: &Typeset) -> bool {
        self.languages.has(t)
    }

    /// Draws `text` in this font. `size` is the character size (pixels).
    pub fn sample(&self, text: &str, size: f32) -> Option<Sample> {
        let map = pw_page::render_line(&pw_page::Face::new(&self.data, self.font.index)?, text, size)?;
        Some(Sample { size: [map.width() as usize, map.height() as usize], rgba: map.take() })
    }
}

/// From name and weight to the font read (`None` if missing).
type LoadedMap = HashMap<(String, u16), Option<Arc<Loaded>>>;

pub struct FontBook {
    sys: SystemFonts,
    added: Option<PathBuf>,
    loaded: Mutex<LoadedMap>,
    fallback: Mutex<HashMap<(usize, char), Option<String>>>,
    families: OnceLock<Vec<Family>>,
}

static BOOK: RwLock<Option<Arc<FontBook>>> = RwLock::new(None);
static ADDED: RwLock<Option<PathBuf>> = RwLock::new(None);
static ONLY: RwLock<Option<Vec<PathBuf>>> = RwLock::new(None);

/// Sets the location of added fonts (at startup, and when fonts are added or removed). They are read again on
/// the next use.
pub fn set_added_dir(dir: Option<PathBuf>) {
    *ADDED.write().unwrap_or_else(|e| e.into_inner()) = dir;
    *BOOK.write().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Uses only these files instead of the fonts of this PC (for tests that try a PC with few fonts. Affects the
/// whole process).
#[doc(hidden)]
pub fn use_only(files: Option<Vec<PathBuf>>) {
    *ONLY.write().unwrap_or_else(|e| e.into_inner()) = files;
    *BOOK.write().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The current list of fonts.
pub fn book() -> Arc<FontBook> {
    if let Some(b) = &*BOOK.read().unwrap_or_else(|e| e.into_inner()) {
        return b.clone();
    }
    let mut slot = BOOK.write().unwrap_or_else(|e| e.into_inner());
    if let Some(b) = &*slot {
        return b.clone();
    }
    let b = Arc::new(load());
    *slot = Some(b.clone());
    b
}

/// Reloads after fonts were added or removed. The list is swapped only after everything has been examined, so
/// calling it from a background thread does not block the UI.
pub fn reload() {
    let b = Arc::new(load());
    b.families();
    *BOOK.write().unwrap_or_else(|e| e.into_inner()) = Some(b);
}

fn load() -> FontBook {
    load_with(ADDED.read().unwrap_or_else(|e| e.into_inner()).clone())
}

fn load_with(added: Option<PathBuf>) -> FontBook {
    let mut sys = match &*ONLY.read().unwrap_or_else(|e| e.into_inner()) {
        Some(files) => SystemFonts::from_files(files),
        None => SystemFonts::load(),
    };
    if let Some(d) = &added {
        sys.add_dir(d);
        // Fonts downloaded through Lenpitsu (with the license text next to them) take precedence over fonts
        // of the same name on this PC. The BIZ UD fonts that come with Windows cannot be embedded in EPUB,
        // but the Google Fonts version can
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            if e.path().join("OFL.txt").is_file() {
                sys.prefer_dir(&e.path());
            }
        }
    }
    FontBook { sys, added, loaded: Default::default(), fallback: Default::default(), families: OnceLock::new() }
}

impl FontBook {
    /// Finds and reads a font by name and weight (the closest weight).
    pub fn get(&self, family: &str, weight: u16) -> Option<Arc<Loaded>> {
        let key = (family.to_string(), weight);
        let mut map = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(key)
            .or_insert_with(|| {
                let mut font = self.sys.find_weight(&[family], weight)?;
                // "メイリオ" is treated as "Meiryo" (if the names differed, it would not be known to be the same
                // as the chosen font)
                font.family = self.sys.first_name(family).unwrap_or(font.family);
                let face = font.index;
                let mut data = font.read().ok()?;
                // Variable fonts are fixed to this weight (the default weight can be the thinnest)
                if pw_page::variable::is_variable(&data, font.index) {
                    let i = pw_page::variable::instance(&data, font.index, weight)?;
                    (data, font.index, font.weight) = (i.data, 0, i.weight);
                }
                let data = Arc::new(data);
                let (languages, latin) = coverage(&pw_page::Face::new(&data, font.index)?);
                Some(Arc::new(Loaded { font, face, data, languages, latin }))
            })
            .clone()
    }

    fn first(&self, names: &[String], weight: u16) -> Option<Arc<Loaded>> {
        names.iter().find_map(|n| self.get(n, weight))
    }

    /// Fonts of the body text (Japanese or Chinese, Latin). If the font set in the document is not on this PC
    /// or has no characters for the language of the document, "Automatic" chooses. Without Mincho it is
    /// replaced by Gothic, and without any font for the language by another font (`None` only when there is
    /// no usable font at all).
    pub fn body(&self, t: &'static Typeset, f: &BaseFonts, weight: u16) -> Option<(Arc<Loaded>, Arc<Loaded>)> {
        self.base(t, f.body.as_deref(), serif(t), sans(t), weight)
    }

    /// Whether there is a Mincho (Song) font for the body text (one set in the document or one "Automatic"
    /// can choose).
    pub fn has_serif(&self, t: &'static Typeset, f: &BaseFonts) -> bool {
        let named = f.body.as_deref().and_then(|n| self.get(n, 400)).is_some_and(|l| l.covers(t));
        named || self.pair(t, serif(t), 400).is_some()
    }

    /// Heading fonts.
    pub fn heading(&self, t: &'static Typeset, f: &BaseFonts) -> Option<(Arc<Loaded>, Arc<Loaded>)> {
        self.base(t, f.heading.as_deref(), sans(t), serif(t), 700)
    }

    /// The heading font of the document. If the look is set to "Same as the text", the font of the text (the
    /// font chosen by name, if there is one).
    pub fn heading_of(&self, t: &'static Typeset, doc: &pw_model::Document, weight: u16) -> Option<(Arc<Loaded>, Arc<Loaded>)> {
        self.heading_for(t, &doc.fonts, doc.look.as_ref().is_some_and(|l| l.body_heading), weight)
    }

    /// The same as [`FontBook::heading_of`]. `as_body` is "Same as the text".
    pub fn heading_for(&self, t: &'static Typeset, f: &BaseFonts, as_body: bool, weight: u16) -> Option<(Arc<Loaded>, Arc<Loaded>)> {
        if as_body && f.heading.is_none() {
            return self.body(t, f, weight);
        }
        self.base(t, f.heading.as_deref(), sans(t), serif(t), weight)
    }

    fn base(&self, t: &Typeset, name: Option<&str>, auto: Style, other: Style, weight: u16) -> Option<(Arc<Loaded>, Arc<Loaded>)> {
        if let Some(l) = name.and_then(|n| self.get(n, weight)).filter(|l| l.covers(t)) {
            return Some((l.clone(), l));
        }
        self.pair(t, auto, weight).or_else(|| self.pair(t, other, weight)).or_else(|| {
            let l = self.any(weight, |f| f.covers(t)).or_else(|| self.first(&t.fonts.fallback, weight)).or_else(|| self.any(weight, |_| true))?;
            Some((l.clone(), l))
        })
    }

    /// From the candidates of this typeface. If none of those names exists, a font for the language whose
    /// name shows that it is of this typeface.
    fn pair(&self, t: &Typeset, (auto, latin, words): Style, weight: u16) -> Option<(Arc<Loaded>, Arc<Loaded>)> {
        let styled = |f: &Family| f.covers(t) && f.names.iter().any(|n| words.iter().any(|w| n.contains(w.as_str())));
        let cjk = self.first(auto, weight).or_else(|| self.any(weight, styled))?;
        let latin = self.first(latin, weight).unwrap_or_else(|| cjk.clone());
        Some((cjk, latin))
    }

    fn any(&self, weight: u16, ok: impl Fn(&Family) -> bool) -> Option<Arc<Loaded>> {
        self.families().iter().filter(|f| ok(f)).find_map(|f| self.get(&f.names[0], weight).filter(|l| crate::embed::may_embed(l).pdf))
    }

    /// The font for characters in math that the math font does not have (such as Japanese words). If the body
    /// font has Latin letters only, a substitute.
    pub fn math_text(&self, t: &'static Typeset, f: &BaseFonts) -> Option<Arc<Loaded>> {
        let body = self.body(t, f, 400)?.0;
        if body.languages.has(Typeset::of("ja")) || body.languages.has(Typeset::of("zh-Hans")) {
            return Some(body);
        }
        self.fallback(t, 'あ').and_then(|n| self.get(&n, 400)).or(Some(body))
    }

    /// Math font.
    pub fn math(&self, f: &BaseFonts) -> Option<Arc<Loaded>> {
        let named = f.math.as_deref().and_then(|n| self.get(n, 400));
        named.filter(|l| pw_page::Face::new(&l.data, l.font.index).is_some_and(|f| f.has_math())).or_else(|| {
            static NAME: Mutex<Option<String>> = Mutex::new(None);
            let mut name = NAME.lock().unwrap_or_else(|e| e.into_inner());
            if name.is_none() {
                *name = self.sys.math_font().map(|f| f.family);
            }
            self.get(name.as_deref()?, 400)
        })
    }

    /// An emoji font that has the character `c`. Used to show joined emoji as one shape.
    pub fn emoji(&self, t: &Typeset, c: char) -> Option<Arc<Loaded>> {
        let usable = |l: &Arc<Loaded>| pw_page::Face::new(&l.data, l.font.index).is_some_and(|f| f.has_char(c) && f.embedding().pdf);
        t.fonts.fallback.iter().filter(|n| n.contains("Emoji")).find_map(|n| self.get(n, 400).filter(usable))
    }

    /// Name of a font with a glyph for this character (for characters missing from the body font).
    pub fn fallback(&self, t: &Typeset, c: char) -> Option<String> {
        let mut map = self.fallback.lock().unwrap_or_else(|e| e.into_inner());
        map.entry((t.index(), c))
            .or_insert_with(|| {
                let has = |n: &str| {
                    self.get(n, 400).is_some_and(|l| pw_page::Face::new(&l.data, l.font.index).is_some_and(|f| f.has_char(c) && f.embedding().pdf))
                };
                if let Some(n) = t.fonts.fallback.iter().find(|n| has(n)) {
                    return Some(n.clone());
                }
                self.sys.faces().find_map(|(names, f)| {
                    self.sys.with_face(&f, |face| face.has_char(c) && face.embedding().pdf).unwrap_or(false).then(|| names[0].clone())
                })
            })
            .clone()
    }

    /// The list of available fonts (in order of name. The first time, all fonts are examined).
    pub fn families(&self) -> &[Family] {
        self.families.get_or_init(|| {
            let mut out: Vec<Family> = Vec::new();
            for (names, f) in self.sys.faces() {
                if names[0].starts_with('@') || out.iter().any(|x| x.is(&names[0])) {
                    continue;
                }
                let Some((languages, latin, math)) = self.sys.with_face(&f, |face| {
                    let c = coverage(face);
                    (c.0, c.1, face.has_math())
                }) else {
                    continue;
                };
                let name = names.iter().find(|n| !n.is_ascii()).unwrap_or(&names[0]).clone();
                let added = self.added.as_ref().is_some_and(|d| f.path.starts_with(d));
                out.push(Family { name, names, languages, latin, math, added, path: f.path, index: f.index });
            }
            out.sort_by_key(|f| f.name.to_lowercase());
            out
        })
    }

    /// Files of the fonts added to Lenpitsu.
    pub fn added_files(&self) -> Vec<PathBuf> {
        let Some(dir) = &self.added else { return Vec::new() };
        let mut out: Vec<PathBuf> = self.sys.faces().map(|(_, f)| f.path).filter(|p| p.starts_with(dir)).collect();
        out.sort();
        out.dedup();
        out
    }

    /// Looks up a font by name (names in another language work too).
    pub fn family(&self, name: &str) -> Option<&Family> {
        self.families().iter().find(|f| f.is(name))
    }
}

/// Which languages it can be used for, and whether it has alphanumerics.
fn coverage(f: &pw_page::Face<'_>) -> (Languages, bool) {
    (Languages::of(f), ['A', 'z', '0'].iter().all(|c| f.has_char(*c)))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Downloaded fonts take precedence over fonts of the same name on this PC. Fonts added from files do not
    /// hide those on this PC.
    #[test]
    fn fonts_got_from_the_catalog_come_first() {
        let src = PathBuf::from(std::env::var("WINDIR").unwrap()).join("Fonts/consola.ttf");
        if !src.is_file() {
            return;
        }
        let root = std::env::temp_dir().join(format!("pw-prefer-{}", std::process::id()));
        let (got, own) = (root.join("got"), root.join("files"));
        for d in [&got, &own] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::copy(&src, own.join("a.ttf")).unwrap();
        let bold = |b: &FontBook| b.get("Consolas", 700).unwrap().font.weight;
        assert_eq!(bold(&load_with(Some(root.clone()))), 700, "この PC の太字を使う");
        std::fs::copy(&src, got.join("b.ttf")).unwrap();
        std::fs::write(got.join("OFL.txt"), "x").unwrap();
        let b = load_with(Some(root.clone()));
        assert_eq!(b.get("Consolas", 400).unwrap().font.path, got.join("b.ttf"));
        assert!(b.family("Consolas").unwrap().added);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finds_families_and_fallbacks() {
        let b = book();
        let start = std::time::Instant::now();
        let t = Typeset::of("ja");
        let n = b.families().len();
        eprintln!("{n} 種類、{:?}", start.elapsed());
        assert!(b.families().iter().any(|f| f.covers(t)));
        assert!(b.math(&BaseFonts::default()).is_some());
        // If the one specified is not on this PC, it is the same as "Automatic"
        let missing = BaseFonts { body: Some("NoSuchFont".into()), ..Default::default() };
        let auto = b.body(t, &BaseFonts::default(), 400).unwrap().0;
        assert_eq!(b.body(t, &missing, 400).unwrap().0.font, auto.font);
        // Mincho fonts have no Hangul, so it is found elsewhere
        assert!(b.fallback(t, '한').is_some());
        assert_eq!(b.fallback(t, '\u{10FFFD}'), None);
    }
}
