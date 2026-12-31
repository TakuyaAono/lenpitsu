//! The list of fonts that can be downloaded (`fonts.toml`). The one next to the executable is read; if it
//! cannot be read, the built-in copy is used. The list added by the user (`my-fonts.toml`) is read from the
//! location of the settings. Lenpitsu writes to neither.
//!
//! The lists are edited by people, so they are not trusted. Files come only from https, and since `id`
//! becomes a folder name in the location of the fonts, the characters it may use are limited.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{LazyLock, RwLock};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use toml::{Table, Value};

/// The name of the list that comes with Lenpitsu.
pub const FILE: &str = "fonts.toml";
/// The name of the list the user adds.
pub const OWN_FILE: &str = "my-fonts.toml";
/// Licenses that can be used.
pub const LICENSE: &str = "OFL-1.1";

/// The contents of the copies.
pub const SPARE: &str = include_str!("../assets/fonts.toml");
const FORMAT: i64 = 1;
/// The kind of a font. The windows show mincho, gothic and rounded gothic in this order.
const KINDS: [&str; 7] = ["mincho", "ud-mincho", "serif", "gothic", "ud-gothic", "sans", "maru-gothic"];

/// A source (where the files really come from).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub key: String,
    pub name: String,
    pub site: String,
}

/// A font that can be downloaded.
#[derive(Debug, Clone)]
pub struct Entry {
    pub id: String,
    pub(crate) names: Names,
    /// The family names written in the font.
    pub families: Vec<String>,
    pub source: Source,
    pub maker: Option<String>,
    pub kind: String,
    /// The document languages it suits (the languages of the typesetting definitions).
    pub languages: Vec<String>,
    /// Suggested to people with this UI language.
    pub recommended: Vec<String>,
    pub license: String,
    pub license_url: String,
    /// Some rare kanji are missing.
    pub few_kanji: bool,
    pub files: Vec<Remote>,
    /// It is in the user's list.
    pub own: bool,
}

/// A file to download.
#[derive(Debug, Clone)]
pub struct Remote {
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
}

impl Remote {
    /// The name it is stored under.
    pub fn file_name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or(&self.url)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct Names {
    name: String,
    name_ja: Option<String>,
    name_en: Option<String>,
    name_zh: Option<String>,
}

impl Entry {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }

    /// The name in the UI language.
    pub fn name(&self) -> &str {
        let l = pw_i18n::language();
        let n = &self.names;
        let local = match l.get(..2) {
            Some("ja") => &n.name_ja,
            Some("zh") => &n.name_zh,
            Some("en") => &n.name_en,
            _ => &None,
        };
        local.as_deref().unwrap_or(&n.name)
    }

    #[cfg(test)]
    pub(crate) fn for_test(id: &str, files: &[(&str, &str)]) -> Self {
        Self {
            id: id.into(),
            names: Names { name: id.into(), ..Names::default() },
            families: Vec::new(),
            source: Source { key: "x".into(), name: "X".into(), site: "https://x.example/".into() },
            maker: None,
            kind: "mincho".into(),
            languages: vec!["ja".into()],
            recommended: Vec::new(),
            license: LICENSE.into(),
            license_url: "https://x.example/OFL.txt".into(),
            few_kanji: false,
            files: files.iter().map(|(n, s)| Remote { url: format!("https://x.example/{n}"), bytes: 3, sha256: (*s).into() }).collect(),
            own: false,
        }
    }

    /// Suggested to people with the UI language.
    pub fn is_recommended(&self) -> bool {
        self.recommended.contains(&pw_i18n::language())
    }

    /// Whether it is a font with this family name.
    pub fn has_family(&self, family: &str) -> bool {
        self.families.iter().any(|f| f.eq_ignore_ascii_case(family))
    }
}

/// A part of a list that could not be read. `file` is the name of the list file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The built-in copy is used.
    Spare { file: String },
    Line { file: String, line: usize },
    /// The same `id` as in the Lenpitsu list.
    Same { file: String, id: String },
    License { file: String, id: String },
    /// `key` is not written correctly.
    Item { file: String, id: String, key: String },
}

/// The list.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub sources: Vec<Source>,
    pub fonts: Vec<Entry>,
    pub problems: Vec<Problem>,
}

#[derive(Deserialize)]
struct RawSource {
    name: String,
    site: String,
}

#[derive(Deserialize)]
struct RawFile {
    path: String,
    bytes: u64,
    sha256: String,
}

/// Reads the sources in the order they are written (a table is sorted by name, so the order is taken from the
/// lines).
fn source_order(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("[sources.")?.split(']').next())
        .map(|k| k.trim().trim_matches(['"', '\'']).to_string())
        .collect()
}

/// Names that cannot be used for files on Windows.
fn reserved(stem: &str) -> bool {
    let s = stem.to_ascii_lowercase();
    matches!(s.as_str(), "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"].iter().any(|p| s.strip_prefix(p).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit()))
}

fn good_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        // `files` is where fonts added from files are stored
        && id != "files"
        && !reserved(id)
}

fn https(url: &str) -> bool {
    url.strip_prefix("https://").and_then(|r| r.split('/').next()).is_some_and(|host| {
        host.contains('.') && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    }) && url.bytes().all(|b| b.is_ascii_graphic() && !b"\\\"'<>`{}|^".contains(&b))
}

/// The path that follows `base`. It also becomes the name of the file.
fn good_path(p: &str) -> bool {
    !p.is_empty()
        && !p.starts_with('/')
        && !p.contains("..")
        && p.bytes().all(|b| b.is_ascii_graphic() && !b"\\?#:*\"<>|".contains(&b))
        && p.rsplit('/').next().is_some_and(|n| !n.is_empty() && !n.ends_with('.') && !n.split('.').next().is_some_and(reserved))
}

fn font_path(p: &str) -> bool {
    good_path(p) && p.rsplit_once('.').is_some_and(|(_, e)| ["ttf", "otf", "ttc"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Reads one item. If it cannot be read, returns the name of the item.
fn field<T: DeserializeOwned>(t: &Table, key: &str) -> Result<T, String> {
    t.get(key).cloned().and_then(|v| v.try_into().ok()).ok_or_else(|| key.to_string())
}

fn optional<T: DeserializeOwned>(t: &Table, key: &str) -> Result<Option<T>, String> {
    if t.contains_key(key) { field(t, key).map(Some) } else { Ok(None) }
}

fn check(ok: bool, key: &str) -> Result<(), String> {
    ok.then_some(()).ok_or_else(|| key.to_string())
}

fn text_ok(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 200 && !s.chars().any(char::is_control)
}

fn entry(t: &Table, sources: &[Source], own: bool) -> Result<Entry, String> {
    let id: String = field(t, "id")?;
    check(good_id(&id), "id")?;
    let names = Names { name: field(t, "name")?, name_ja: optional(t, "name_ja")?, name_en: optional(t, "name_en")?, name_zh: optional(t, "name_zh")? };
    check(text_ok(&names.name), "name")?;
    for (k, n) in [("name_ja", &names.name_ja), ("name_en", &names.name_en), ("name_zh", &names.name_zh)] {
        check(n.as_deref().is_none_or(text_ok), k)?;
    }
    let families: Vec<String> = field(t, "families")?;
    check(!families.is_empty() && families.iter().all(|f| text_ok(f)), "families")?;
    let source: String = field(t, "source")?;
    let source = sources.iter().find(|s| s.key == source).cloned().ok_or("source")?;
    let maker: Option<String> = optional(t, "maker")?;
    check(maker.as_deref().is_none_or(text_ok), "maker")?;
    let kind: String = field(t, "kind")?;
    check(KINDS.contains(&kind.as_str()), "kind")?;
    let languages: Vec<String> = field(t, "languages")?;
    check(!languages.is_empty(), "languages")?;
    let base: String = field(t, "base")?;
    check(https(&base) && base.ends_with('/') && !base.contains(['?', '#']) && !base.contains(".."), "base")?;
    let license_file: String = field(t, "license_file")?;
    check(good_path(&license_file), "license_file")?;
    let raw: Vec<RawFile> = field(t, "files")?;
    check((1..=16).contains(&raw.len()), "files")?;
    let mut files: Vec<Remote> = Vec::new();
    for f in raw {
        check(font_path(&f.path), "path")?;
        check((1..=100_000_000).contains(&f.bytes), "bytes")?;
        check(f.sha256.len() == 64 && f.sha256.bytes().all(|b| b.is_ascii_hexdigit()), "sha256")?;
        let f = Remote { url: format!("{base}{}", f.path), bytes: f.bytes, sha256: f.sha256.to_ascii_lowercase() };
        check(!files.iter().any(|x| x.file_name().eq_ignore_ascii_case(f.file_name())), "path")?;
        files.push(f);
    }
    Ok(Entry {
        id,
        names,
        families,
        source,
        maker,
        kind,
        languages,
        recommended: optional(t, "recommended")?.unwrap_or_default(),
        license: LICENSE.into(),
        license_url: format!("{base}{license_file}"),
        few_kanji: optional(t, "few_kanji")?.unwrap_or(false),
        files,
        own,
    })
}

/// The line of an error (from 1).
fn line_of(text: &str, e: &toml::de::Error) -> usize {
    let at = e.span().map_or(0, |s| s.start.min(text.len()));
    text.as_bytes()[..at].iter().filter(|b| **b == b'\n').count() + 1
}

/// Reads while skipping parts that cannot be read. Splits at each line that starts with `[` and joins only
/// the parts that were read.
fn table_leniently(text: &str, file: &str, problems: &mut Vec<Problem>) -> Table {
    let mut parts: Vec<(usize, String)> = vec![(1, String::new())];
    for (i, l) in text.split_inclusive('\n').enumerate() {
        if l.starts_with("[[fonts]]") || l.starts_with("[sources.") {
            parts.push((i + 1, String::new()));
        }
        parts.last_mut().expect("初めの 1 つがある").1.push_str(l);
    }
    let mut out = Table::new();
    for (first, part) in parts {
        match part.parse::<Table>() {
            Ok(t) => {
                for (k, v) in t {
                    match (out.get_mut(&k), v) {
                        (Some(Value::Array(a)), Value::Array(b)) => a.extend(b),
                        (Some(Value::Table(a)), Value::Table(b)) => a.extend(b),
                        (Some(_), _) => {}
                        (None, v) => {
                            out.insert(k, v);
                        }
                    }
                }
            }
            Err(e) => problems.push(Problem::Line { file: file.into(), line: first + line_of(&part, &e) - 1 }),
        }
    }
    out
}

/// Collects the usable items from the table that was read. `base` is the Lenpitsu list (when reading the
/// user's list).
fn collect(t: &Table, text: &str, file: &str, base: Option<&Catalog>, mut problems: Vec<Problem>) -> Catalog {
    let mut item = |id: &str, key: String| problems.push(Problem::Item { file: file.into(), id: id.into(), key });
    let mut sources: Vec<Source> = Vec::new();
    let raw: BTreeMap<&String, &Value> = t.get("sources").and_then(Value::as_table).map(|t| t.iter().collect()).unwrap_or_default();
    let order = source_order(text);
    let mut keys: Vec<&String> = raw.keys().copied().collect();
    keys.sort_by_key(|k| order.iter().position(|o| o == *k).unwrap_or(usize::MAX));
    for k in keys {
        match raw[k].clone().try_into::<RawSource>() {
            Ok(s) if !text_ok(&s.name) => item(k, "name".into()),
            Ok(s) if !https(&s.site) => item(k, "site".into()),
            Ok(s) => sources.push(Source { key: k.clone(), name: s.name, site: s.site }),
            Err(_) => item(k, "sources".into()),
        }
    }
    let known: Vec<Source> = sources.iter().chain(base.iter().flat_map(|b| &b.sources)).cloned().collect();
    let mut fonts: Vec<Entry> = Vec::new();
    let list: &[Value] = match t.get("fonts") {
        Some(Value::Array(a)) => a,
        Some(_) => {
            item("fonts", "fonts".into());
            &[]
        }
        None => &[],
    };
    for (i, v) in list.iter().enumerate() {
        let empty = Table::new();
        let v = v.as_table().unwrap_or(&empty);
        // If the name cannot be read, show which one it is by number
        let id = v.get("id").and_then(Value::as_str).filter(|s| text_ok(s)).map_or_else(|| (i + 1).to_string(), String::from);
        // If the license cannot be used, the other items are not read
        if let Some(l) = v.get("license").and_then(Value::as_str)
            && l != LICENSE
        {
            problems.push(Problem::License { file: file.into(), id });
            continue;
        }
        match field::<String>(v, "license").and_then(|_| entry(v, &known, base.is_some())) {
            Ok(e) if base.is_some_and(|b| b.fonts.iter().any(|f| f.id == e.id)) => problems.push(Problem::Same { file: file.into(), id }),
            Ok(e) if fonts.iter().any(|f| f.id == e.id) => problems.push(Problem::Item { file: file.into(), id, key: "id".into() }),
            Ok(e) => fonts.push(e),
            Err(key) => problems.push(Problem::Item { file: file.into(), id, key }),
        }
    }
    Catalog { sources, fonts, problems }
}

fn format_ok(t: &Table) -> bool {
    t.get("format").and_then(Value::as_integer) == Some(FORMAT)
}

fn clean(text: &str) -> &str {
    text.trim_start_matches('\u{feff}')
}

impl Catalog {
    /// The built-in copy.
    pub fn spare() -> Self {
        Self::shipped(SPARE).expect("fonts.toml の形")
    }

    /// The list that comes with Lenpitsu. `None` if the whole of it cannot be read.
    fn shipped(text: &str) -> Option<Self> {
        let t = clean(text).parse::<Table>().ok().filter(format_ok)?;
        Some(collect(&t, clean(text), FILE, None, Vec::new()))
    }

    /// Reads the two lists. `shipped` is the list that comes with Lenpitsu, `own` the user's list (`None` if
    /// there is no file).
    pub fn read(shipped: Option<&str>, own: Option<&str>) -> Self {
        let mut c = shipped.and_then(Self::shipped).unwrap_or_else(|| Self { problems: vec![Problem::Spare { file: FILE.into() }], ..Self::spare() });
        let Some(text) = own.map(clean) else { return c };
        let mut problems = Vec::new();
        let t = text.parse::<Table>().unwrap_or_else(|_| table_leniently(text, OWN_FILE, &mut problems));
        // If it is not written, it counts as 1. Unknown forms are not read
        if t.contains_key("format") && !format_ok(&t) {
            let line = text.lines().position(|l| l.trim_start().starts_with("format")).map_or(1, |i| i + 1);
            problems.push(Problem::Line { file: OWN_FILE.into(), line });
            c.problems.extend(problems);
            return c;
        }
        let o = collect(&t, text, OWN_FILE, Some(&c), problems);
        c.fonts.extend(o.fonts);
        c.problems.extend(o.problems);
        c
    }

    /// Reads from next to the executable and from the location of the settings.
    fn load(exe: Option<&Path>, config: Option<&Path>) -> Self {
        let read = |p: std::path::PathBuf| std::fs::read(p).map(|b| (b.len() < 1 << 20).then(|| String::from_utf8(b).ok()).flatten());
        let shipped = exe.map(|d| read(d.join(FILE)));
        // During development it is usually not next to it
        let missing = !matches!(&shipped, Some(Ok(_))) && !crate::app::is_release();
        let own = match config.map(|d| read(d.join(OWN_FILE))) {
            // Cannot be read as text, or too large
            Some(Ok(None)) => Some("?".to_string()),
            Some(Ok(s)) => s,
            _ => None,
        };
        let mut c = Self::read(shipped.and_then(Result::ok).flatten().as_deref(), own.as_deref());
        if missing {
            c.problems.retain(|p| !matches!(p, Problem::Spare { .. }));
        }
        c
    }

    /// The one that contains the font with this family name.
    pub fn entry_for(&self, family: &str) -> Option<&Entry> {
        self.fonts.iter().find(|e| e.has_family(family))
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.fonts.iter().find(|e| e.id == id)
    }

    /// Groups by source. Sources with fonts that suit `language` come first; inside, suggested fonts, mincho,
    /// gothic and rounded gothic in this order. What is suggested depends on the UI language `screen`. Fonts
    /// in the user's list are not included.
    pub fn groups(&self, language: &str, screen: &str) -> Vec<(&Source, Vec<&Entry>)> {
        let mut out: Vec<(&Source, Vec<&Entry>)> = self
            .sources
            .iter()
            .map(|s| (s, self.fonts.iter().filter(|e| !e.own && e.source.key == s.key).collect::<Vec<_>>()))
            .filter(|g| !g.1.is_empty())
            .collect();
        out.sort_by_key(|g| !g.1.iter().any(|e| e.languages.iter().any(|l| l == language)));
        for g in &mut out {
            g.1.sort_by_key(|e| (!e.recommended.iter().any(|r| r == screen), kind_order(&e.kind)));
        }
        out
    }

    /// It is in the user's list.
    pub fn own(&self) -> Vec<&Entry> {
        self.fonts.iter().filter(|e| e.own).collect()
    }
}

fn kind_order(kind: &str) -> usize {
    KINDS.iter().position(|k| *k == kind).map_or(3, |i| i / 3)
}

static CHANGED: RwLock<Option<&'static Catalog>> = RwLock::new(None);

/// The current list. Read when it is first needed.
pub fn catalog() -> &'static Catalog {
    static LOADED: LazyLock<Catalog> = LazyLock::new(|| {
        let exe = std::env::current_exe().ok();
        Catalog::load(exe.as_deref().and_then(Path::parent), pw_dirs::config().as_deref())
    });
    CHANGED.read().ok().and_then(|c| *c).unwrap_or(&LOADED)
}

/// Replaces the list (for tests and screenshots).
#[doc(hidden)]
pub fn set_catalog(c: Catalog) {
    *CHANGED.write().expect("一覧") = Some(Box::leak(Box::new(c)));
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINE: &str = r#"
format = 1
[sources.mine]
name = "例"
site = "https://example.com/"
[[fonts]]
id = "gyosho"
name = "例の行書"
families = ["Rei Gyosho"]
source = "mine"
kind = "mincho"
languages = ["ja"]
license = "OFL-1.1"
base = "https://example.com/f/"
license_file = "OFL.txt"
files = [{ path = "a/Rei-Regular.ttf", bytes = 10, sha256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" }]
"#;

    fn own(text: &str) -> Catalog {
        Catalog::read(Some(SPARE), Some(text))
    }

    #[test]
    fn the_shipped_list_is_good() {
        let c = Catalog::spare();
        assert_eq!(c.problems, []);
        assert_eq!(c.fonts.len(), SPARE.lines().filter(|l| *l == "[[fonts]]").count());
        for e in &c.fonts {
            assert!(e.languages.iter().chain(&e.recommended).all(|l| pw_export::typeset::Typeset::of(l).language == *l), "{}", e.id);
        }
        for l in ["ja", "en", "zh-Hans"] {
            assert!(c.fonts.iter().any(|e| e.recommended.iter().any(|r| r == l)), "{l}");
        }
        assert_eq!(c.entry_for("BIZ UDPMincho").unwrap().id, "biz-ud-mincho");
        assert_eq!(c.entry_for("Rounded Mplus 1c").unwrap().id, "m-plus-rounded-1c");
        assert!(c.entry_for("Yu Mincho").is_none());
    }

    #[test]
    fn groups_follow_the_language() {
        let c = Catalog::spare();
        let names = |l: &str| c.groups(l, "ja").iter().map(|g| g.0.key.clone()).collect::<Vec<_>>();
        assert_eq!(names("ja"), ["google", "mplus", "noto"]);
        assert_eq!(names("zh-Hans"), ["noto", "google", "mplus"]);
        assert_eq!(names("en"), ["noto", "google", "mplus"]);
        let ids: Vec<_> = c.groups("ja", "ja")[0].1.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            ["biz-ud-mincho", "biz-ud-gothic", "shippori-mincho", "zen-old-mincho", "zen-kaku-gothic-new", "zen-maru-gothic", "m-plus-rounded-1c"]
        );
    }

    /// If the Lenpitsu list cannot be read, the built-in copy is used.
    #[test]
    fn a_broken_list_falls_back_to_the_spare() {
        let n = Catalog::spare().fonts.len();
        for text in [None, Some(""), Some(&SPARE[..SPARE.len() / 2]), Some(&*SPARE.replace("format = 1", "format = 2"))] {
            let c = Catalog::read(text, None);
            assert_eq!((c.fonts.len(), c.problems), (n, vec![Problem::Spare { file: FILE.into() }]));
        }
        // A mark at the start and Windows line endings can be read
        let c = Catalog::read(Some(&format!("\u{feff}{}", SPARE.replace("\r\n", "\n").replace('\n', "\r\n"))), None);
        assert_eq!((c.fonts.len(), c.problems.len(), c.sources[0].key.as_str()), (n, 0, "google"));
    }

    /// Only wrong items are skipped; they are not filled in from the built-in copy.
    #[test]
    fn a_bad_item_is_skipped_alone() {
        let n = Catalog::spare().fonts.len();
        let sha = "\"468ee6d9b149ca144809e03841bf18740ecf014e055a00da6ecaf1aaf4165af2\"";
        for (from, to, key) in [
            ("id = \"biz-ud-mincho\"", "id = \"../x\"", "id"),
            ("id = \"biz-ud-mincho\"", "id = \"files\"", "id"),
            ("id = \"biz-ud-mincho\"", "id = \"con\"", "id"),
            ("id = \"biz-ud-mincho\"", "id = \"com1\"", "id"),
            ("id = \"biz-ud-mincho\"", "id = \"BIZ\"", "id"),
            ("id = \"biz-ud-mincho\"", "id = \"biz-ud-mincho\"\nfew_kanji = 3", "few_kanji"),
            ("bizudmincho/BIZUDMincho-Regular.ttf", "../BIZUDMincho-Regular.ttf", "path"),
            ("bizudmincho/BIZUDMincho-Regular.ttf", "/BIZUDMincho-Regular.ttf", "path"),
            ("bizudmincho/BIZUDMincho-Regular.ttf", "a\\\\b.ttf", "path"),
            ("bizudmincho/BIZUDMincho-Regular.ttf", "a.ttf?x=b.ttf", "path"),
            ("bizudmincho/BIZUDMincho-Regular.ttf", "a:b.ttf", "path"),
            ("bizudmincho/BIZUDMincho-Regular.ttf", "a/nul.ttf", "path"),
            ("bizudmincho/BIZUDMincho-Regular.ttf", "a/OFL.txt", "path"),
            ("bizudmincho/BIZUDMincho-Regular.ttf", "x/bizudmincho-bold.TTF", "path"),
            (sha, "\"468e\"", "sha256"),
            ("bytes = 6153932", "bytes = 0", "bytes"),
            ("bytes = 6153932", "bytes = 100000001", "bytes"),
            ("bytes = 6153932", "bytes = \"6153932\"", "files"),
        ] {
            let text = SPARE.replacen(from, to, 1);
            assert_ne!(text, SPARE);
            let c = Catalog::read(Some(&text), None);
            assert_eq!(c.fonts.len(), n - 1, "{to}");
            assert!(matches!(&c.problems[..], [Problem::Item { key: k, .. }] if k == key), "{to}: {:?}", c.problems);
        }
        let c = Catalog::read(Some(&SPARE.replacen("license = \"OFL-1.1\"", "license = \"MIT\"", 1)), None);
        assert_eq!(c.problems, [Problem::License { file: FILE.into(), id: "biz-ud-mincho".into() }]);
        for bad in ["http://x.example/", "https://x.example/a", "https://a@x.example/", "https:///", "https://x.example/../"] {
            let c = Catalog::read(Some(&SPARE.replacen("https://raw.githubusercontent.com/coz-m/MPLUS_FONTS/b937c31c1c7f77df63d761a86ec1c609ba968f3e/", bad, 1)), None);
            assert!(matches!(&c.problems[..], [Problem::Item { key, .. }] if key == "base"), "{bad}: {:?}", c.problems);
        }
    }

    #[test]
    fn my_list_adds_fonts() {
        let c = own(MINE);
        assert_eq!(c.problems, []);
        let e = c.get("gyosho").unwrap();
        assert!(e.own && e.name() == "例の行書" && e.files[0].url == "https://example.com/f/a/Rei-Regular.ttf");
        assert_eq!(c.own().len(), 1);
        assert!(c.groups("ja", "ja").iter().all(|g| g.1.iter().all(|e| !e.own)));
        // It may point to a source of Lenpitsu
        assert_eq!(own(&MINE.replace("source = \"mine\"", "source = \"google\"")).get("gyosho").unwrap().source.name, "Google Fonts");
        // If the name is the same, the user's one is not read
        let c = own(&MINE.replace("gyosho", "m-plus-1"));
        assert_eq!(c.problems, [Problem::Same { file: OWN_FILE.into(), id: "m-plus-1".into() }]);
        assert!(!c.get("m-plus-1").unwrap().own);
    }

    /// Even if a part in the middle cannot be read, what was read is shown and the line is reported.
    #[test]
    fn my_broken_list_shows_what_can_be_read() {
        let second = MINE[MINE.find("[[fonts]]").unwrap()..].replace("gyosho", "second").replace("kind = \"mincho\"", "kind = mincho");
        let text = format!("{MINE}{second}{}", MINE[MINE.find("[[fonts]]").unwrap()..].replace("gyosho", "third"));
        let c = own(&text);
        assert!(c.get("gyosho").is_some() && c.get("third").is_some() && c.get("second").is_none());
        let line = text.lines().position(|l| l == "kind = mincho").unwrap() + 1;
        assert_eq!(c.problems, [Problem::Line { file: OWN_FILE.into(), line }]);
        let c = own(&MINE.replace("format = 1", "format = 9"));
        assert_eq!(c.problems, [Problem::Line { file: OWN_FILE.into(), line: 2 }]);
        assert!(c.own().is_empty());
        assert_eq!(own("?").problems.len(), 1);
    }
}
