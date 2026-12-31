//! Settings file `%APPDATA%\PostWord\settings.toml` (`~/.config/lenpitsu/settings.toml` on Linux). Holds the
//! language and the widths of the side panels.
//!
//! If it cannot be read or is broken, the defaults are used (startup is not stopped). Unknown entries are
//! kept when saving again.

use crate::print::Placing;
use crate::proof_kinds::Kinds;
use crate::update::{Found, Version};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// Tag of the UI language (`ja`, `en` and so on). `None` follows the display language of Windows.
    pub language: Option<String>,
    pub panels: PanelWidths,
    pub pages: PagePrefs,
    /// Font categories chosen by the user (by English family name).
    pub font_classes: BTreeMap<String, FontClass>,
    /// Paper and placement chosen for printing (per document paper. Not stored if the paper is the same as
    /// the document).
    pub print: BTreeMap<String, PrintPref>,
    pub proofread: ProofreadPrefs,
    pub updates: UpdatePrefs,
    pub embed: EmbedPrefs,
    /// Getting fonts was suggested on the first start.
    pub fonts_offered: bool,
}

/// How to tell about fonts that could not be included (for each document identifier; not written in the
/// document).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmbedPrefs {
    /// Documents set to show no warnings (any number are remembered, so that the warnings do not come back
    /// unnoticed).
    pub quiet: BTreeSet<String>,
    /// Documents that were told about, and the fonts (newest first, up to [`EmbedPrefs::MAX`]).
    pub told: Vec<(String, Vec<String>)>,
}

impl EmbedPrefs {
    /// The number of documents for which it is remembered what was told.
    pub const MAX: usize = 200;

    /// The fonts that were told for this document.
    pub fn told_of(&self, id: &str) -> &[String] {
        self.told.iter().find(|t| t.0 == id).map_or(&[], |t| &t.1)
    }

    /// Remembers the fonts that were told again.
    pub fn tell(&mut self, id: &str, fonts: Vec<String>) {
        self.told.retain(|t| t.0 != id);
        if !fonts.is_empty() {
            self.told.insert(0, (id.to_string(), fonts));
            self.told.truncate(Self::MAX);
        }
    }
}

/// How to check for a new version, and the result of the last check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdatePrefs {
    /// Check at startup.
    pub auto: bool,
    /// The time of the last check (seconds since 1970).
    pub checked: Option<u64>,
    pub found: Found,
    /// The version whose notice was closed, and when.
    pub closed: Option<(Version, u64)>,
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        Self { auto: true, checked: None, found: Found::default(), closed: None }
    }
}

/// The choices for "Ask AI to proofread".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProofreadPrefs {
    /// The AI to ask.
    pub ai: Option<Helper>,
    /// The AIs the user agreed to give the text to.
    pub agreed: Vec<Helper>,
    /// The model of ChatGPT (`None` for automatic).
    pub model: Option<String>,
    /// Also corrects readability, besides errors.
    pub readability: bool,
    /// The message to the AI (per document identifier).
    pub requests: BTreeMap<String, String>,
    /// The presets of proofreading instructions.
    pub kinds: Kinds,
}

/// AIs that can be asked to proofread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Helper {
    /// Opens Claude Desktop with the request filled in.
    Claude,
    /// Asks ChatGPT directly, after a login.
    ChatGpt,
}

impl Helper {
    pub const ALL: [Self; 2] = [Self::Claude, Self::ChatGpt];

    /// The name written in the settings file.
    fn key(self) -> &'static str {
        match self {
            Self::Claude => "claude-desktop",
            Self::ChatGpt => "chatgpt",
        }
    }

    /// Name shown on screen.
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::ChatGpt => "ChatGPT",
        }
    }

    fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|h| h.key() == s)
    }
}

/// Paper and placement chosen for printing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintPref {
    /// Name of the paper.
    pub paper: String,
    pub placing: Option<Placing>,
}

/// The way of viewing "See as pages".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PagePrefs {
    /// Spreads (if false, one page at a time).
    pub spread: bool,
    /// Show the whole page (if false, fit the width).
    pub whole: bool,
}

/// A font category the user checked and chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontClass {
    Free,
    Commercial,
}

/// Panel widths dragged by the user (logical pixels). `None` computes them from the contents.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PanelWidths {
    /// The outline.
    pub outline: Option<f32>,
    /// The right panel (proposals and so on).
    pub right: Option<f32>,
}

/// When the place for settings cannot be decided (no environment variable).
pub(crate) const NO_PLACE: &str = if cfg!(windows) { "APPDATA is not set" } else { "HOME is not set" };

impl Settings {
    /// The default location.
    pub fn path() -> Option<PathBuf> {
        pw_dirs::config().map(|d| d.join("settings.toml"))
    }

    /// Reads from the default location.
    pub fn load() -> Self {
        Self::path().map(|p| Self::load_from(&p)).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(text) = read(path) else { return Self::default() };
        let Ok(table) = text.parse::<toml::Table>() else { return Self::default() };
        Self {
            language: table.get("language").and_then(|v| v.as_str()).map(str::to_string).filter(|s| !s.is_empty()),
            panels: PanelWidths { outline: width(&table, "outline"), right: width(&table, "right") },
            pages: PagePrefs { spread: flag(&table, "spread"), whole: flag(&table, "whole") },
            font_classes: classes(&table),
            print: print_prefs(&table),
            proofread: proofread_prefs(&table),
            updates: update_prefs(&table),
            embed: embed_prefs(&table),
            fonts_offered: table.get("fonts_offered").and_then(|v| v.as_bool()).unwrap_or(false),
        }
    }

    /// Writes to the default location.
    pub fn save(&self) -> std::io::Result<()> {
        let p = Self::path().ok_or_else(|| std::io::Error::other(NO_PLACE))?;
        self.save_to(&p)
    }

    /// Writes. The other items in the file stay. If the file cannot be parsed, a copy (`settings.toml.bak`)
    /// is left next to it.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        use std::io::ErrorKind::{InvalidData, NotFound};
        let old = match read(path) {
            Ok(t) => Some(t.parse::<toml::Table>().ok()),
            Err(e) if e.kind() == NotFound => None,
            Err(e) if e.kind() == InvalidData => Some(None),
            // It may just be unreadable for now. Do not erase the contents
            Err(e) => return Err(e),
        };
        if old == Some(None) {
            std::fs::copy(path, path.with_extension("toml.bak"))?;
        }
        let mut table = old.flatten().unwrap_or_default();
        match &self.language {
            Some(l) => {
                table.insert("language".into(), toml::Value::String(l.clone()));
            }
            None => {
                table.remove("language");
            }
        }
        let mut panels = table.remove("panels").and_then(|v| v.try_into::<toml::Table>().ok()).unwrap_or_default();
        for (key, w) in [("outline", self.panels.outline), ("right", self.panels.right)] {
            match w {
                Some(w) => panels.insert(key.into(), toml::Value::Float(f64::from(w.round()))),
                None => panels.remove(key),
            };
        }
        if !panels.is_empty() {
            table.insert("panels".into(), toml::Value::Table(panels));
        }
        let mut pages = table.remove("pages").and_then(|v| v.try_into::<toml::Table>().ok()).unwrap_or_default();
        for (key, on) in [("spread", self.pages.spread), ("whole", self.pages.whole)] {
            if on {
                pages.insert(key.into(), toml::Value::Boolean(true));
            } else {
                pages.remove(key);
            }
        }
        if !pages.is_empty() {
            table.insert("pages".into(), toml::Value::Table(pages));
        }
        if self.font_classes.is_empty() {
            table.remove("font_classes");
        } else {
            let name = |c: &FontClass| if *c == FontClass::Free { "free" } else { "commercial" };
            let t = self.font_classes.iter().map(|(k, c)| (k.clone(), toml::Value::String(name(c).into()))).collect();
            table.insert("font_classes".into(), toml::Value::Table(t));
        }
        if self.print.is_empty() {
            table.remove("print");
        } else {
            let one = |p: &PrintPref| {
                let place = p.placing.map(|x| ("placing".to_string(), toml::Value::String(x.name().into())));
                toml::Value::Table([("paper".to_string(), toml::Value::String(p.paper.clone()))].into_iter().chain(place).collect())
            };
            table.insert("print".into(), toml::Value::Table(self.print.iter().map(|(k, p)| (k.clone(), one(p))).collect()));
        }
        let mut p = table.remove("proofread").and_then(|v| v.try_into::<toml::Table>().ok()).unwrap_or_default();
        let text = |s: &str| toml::Value::String(s.into());
        // Names of AIs unknown to this version are kept
        let known = |v: &toml::Value| v.as_str().is_some_and(|s| Helper::from_key(s).is_some());
        match self.proofread.ai {
            Some(ai) => drop(p.insert("ai".into(), text(ai.key()))),
            None if p.get("ai").is_some_and(known) => drop(p.remove("ai")),
            None => {}
        }
        let mut agreed = p.remove("agreed").and_then(|v| v.as_array().cloned()).unwrap_or_default();
        agreed.retain(|v| !known(v));
        agreed.extend(self.proofread.agreed.iter().map(|h| text(h.key())));
        p.insert("agreed".into(), toml::Value::Array(agreed.clone()));
        match &self.proofread.model {
            Some(m) => p.insert("chatgpt_model".into(), text(m)),
            None => p.remove("chatgpt_model"),
        };
        p.insert("readability".into(), toml::Value::Boolean(self.proofread.readability));
        p.insert("requests".into(), toml::Value::Table(self.proofread.requests.iter().map(|(k, v)| (k.clone(), text(v))).collect()));
        self.proofread.kinds.write(&mut p);
        if agreed.is_empty() {
            p.remove("agreed");
        }
        if !self.proofread.readability {
            p.remove("readability");
        }
        if self.proofread.requests.is_empty() {
            p.remove("requests");
        }
        if !p.is_empty() {
            table.insert("proofread".into(), toml::Value::Table(p));
        }
        let mut u = table.remove("updates").and_then(|v| v.try_into::<toml::Table>().ok()).unwrap_or_default();
        let (up, time) = (&self.updates, |s: u64| i64::try_from(s).ok().map(toml::Value::Integer));
        let version = |v: Option<Version>| v.map(|v| toml::Value::String(v.to_string()));
        for (key, v) in [
            ("auto", (!up.auto).then_some(toml::Value::Boolean(false))),
            ("checked", up.checked.and_then(time)),
            ("latest", version(up.found.latest)),
            ("guard", version(up.found.guard)),
            ("closed", version(up.closed.map(|c| c.0))),
            ("closed_at", up.closed.and_then(|c| time(c.1))),
        ] {
            match v {
                Some(v) => u.insert(key.into(), v),
                None => u.remove(key),
            };
        }
        if !u.is_empty() {
            table.insert("updates".into(), toml::Value::Table(u));
        }
        if self.fonts_offered {
            table.insert("fonts_offered".into(), toml::Value::Boolean(true));
        }
        let mut e = table.remove("font_warnings").and_then(|v| v.try_into::<toml::Table>().ok()).unwrap_or_default();
        let list = |v: &mut dyn Iterator<Item = &String>| toml::Value::Array(v.map(|s| text(s)).collect());
        let told = self.embed.told.iter().map(|(id, f)| list(&mut std::iter::once(id).chain(f))).collect();
        for (key, v) in [("quiet", list(&mut self.embed.quiet.iter())), ("told", toml::Value::Array(told))] {
            if v.as_array().is_some_and(Vec::is_empty) {
                e.remove(key);
            } else {
                e.insert(key.into(), v);
            }
        }
        if !e.is_empty() {
            table.insert("font_warnings".into(), toml::Value::Table(e));
        }
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let text = toml::to_string(&table).map_err(std::io::Error::other)?;
        crate::app::files::write_atomic(path, text.as_bytes())
    }
}

/// Reads. While another app is using it, wait a little and try again.
fn read(path: &Path) -> std::io::Result<String> {
    use std::io::ErrorKind::{InvalidData, NotFound};
    let mut got = std::fs::read_to_string(path);
    for _ in 0..10 {
        if !got.as_ref().is_err_and(|e| ![InvalidData, NotFound].contains(&e.kind())) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        got = std::fs::read_to_string(path);
    }
    got
}

/// Font categories. Unknown values count as not chosen.
fn classes(table: &toml::Table) -> BTreeMap<String, FontClass> {
    let all = table.get("font_classes").and_then(|v| v.as_table()).into_iter().flatten();
    all.filter_map(|(k, v)| match v.as_str()? {
        "free" => Some((k.clone(), FontClass::Free)),
        "commercial" => Some((k.clone(), FontClass::Commercial)),
        _ => None,
    })
    .collect()
}

/// The choices for "Ask AI to proofread". Unknown AIs are not read.
fn proofread_prefs(table: &toml::Table) -> ProofreadPrefs {
    let Some(p) = table.get("proofread").and_then(|v| v.as_table()) else { return ProofreadPrefs::default() };
    let requests = p.get("requests").and_then(|v| v.as_table()).into_iter().flatten();
    ProofreadPrefs {
        ai: p.get("ai").and_then(|v| v.as_str()).and_then(Helper::from_key),
        agreed: p.get("agreed").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| Helper::from_key(v.as_str()?)).collect(),
        model: p.get("chatgpt_model").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string),
        readability: p.get("readability").and_then(|v| v.as_bool()).unwrap_or(false),
        requests: requests.filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect(),
        kinds: Kinds::read(p),
    }
}

/// Font warnings. Values that cannot be read are treated as missing.
fn embed_prefs(table: &toml::Table) -> EmbedPrefs {
    let Some(e) = table.get("font_warnings").and_then(|v| v.as_table()) else { return EmbedPrefs::default() };
    let list = |v: &toml::Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect() };
    let told = e.get("told").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| {
        let mut l = list(v).into_iter();
        Some((l.next()?, l.collect()))
    });
    EmbedPrefs { quiet: e.get("quiet").map(list).unwrap_or_default().into_iter().collect(), told: told.take(EmbedPrefs::MAX).collect() }
}

/// How to check for a new version. A value that cannot be read counts as missing.
fn update_prefs(table: &toml::Table) -> UpdatePrefs {
    let Some(u) = table.get("updates").and_then(|v| v.as_table()) else { return UpdatePrefs::default() };
    let time = |key| u.get(key).and_then(|v| u64::try_from(v.as_integer()?).ok());
    let version = |key| u.get(key).and_then(|v| Version::parse(v.as_str()?));
    UpdatePrefs {
        auto: u.get("auto").and_then(|v| v.as_bool()).unwrap_or(true),
        checked: time("checked"),
        found: Found { latest: version("latest"), guard: version("guard") },
        closed: version("closed").zip(time("closed_at")),
    }
}

/// Paper and placement for printing.
fn print_prefs(table: &toml::Table) -> BTreeMap<String, PrintPref> {
    let all = table.get("print").and_then(|v| v.as_table()).into_iter().flatten();
    all.filter_map(|(k, v)| {
        let placing = v.get("placing").and_then(|p| p.as_str()).and_then(Placing::from_name);
        Some((k.clone(), PrintPref { paper: v.get("paper")?.as_str()?.to_string(), placing }))
    })
    .collect()
}

/// On/off values of "See as pages".
fn flag(table: &toml::Table, key: &str) -> bool {
    table.get("pages").and_then(|p| p.get(key)).and_then(|v| v.as_bool()).unwrap_or(false)
}

/// Remembered widths. Strange values count as none.
fn width(table: &toml::Table, key: &str) -> Option<f32> {
    let v = table.get("panels")?.get(key)?;
    let w = v.as_float().or_else(|| v.as_integer().map(|i| i as f64))? as f32;
    (w.is_finite() && (50.0..=4000.0).contains(&w)).then_some(w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_file_is_kept_beside() {
        let dir = std::env::temp_dir().join(format!("pw-settings-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.toml");
        for broken in [&b"language = \"en\"\n[proofread\n"[..], b"language = \"\xff\"\n"] {
            std::fs::write(&p, broken).unwrap();
            assert_eq!(Settings::load_from(&p), Settings::default());
            let s = Settings { language: Some("ja".into()), ..Settings::default() };
            s.save_to(&p).unwrap();
            assert_eq!(Settings::load_from(&p), s);
            assert_eq!(std::fs::read(dir.join("settings.toml.bak")).unwrap(), broken);
        }
        // What cannot be read is not rewritten
        std::fs::remove_file(&p).unwrap();
        std::fs::create_dir(&p).unwrap();
        assert!(Settings::default().save_to(&p).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn language_is_saved_and_other_items_are_kept() {
        let dir = std::env::temp_dir().join(format!("pw-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = dir.join("settings.toml");
        assert_eq!(Settings::load_from(&p), Settings::default());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&p, "theme = \"kinari\"\n").unwrap();
        Settings { language: Some("en".into()), ..Settings::default() }.save_to(&p).unwrap();
        assert_eq!(Settings::load_from(&p).language.as_deref(), Some("en"));
        assert!(std::fs::read_to_string(&p).unwrap().contains("theme = \"kinari\""));
        let panels = PanelWidths { outline: Some(260.0), right: None };
        Settings { language: None, panels, ..Settings::default() }.save_to(&p).unwrap();
        assert_eq!(Settings::load_from(&p), Settings { language: None, panels, ..Settings::default() });
        Settings::default().save_to(&p).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap().trim(), "theme = \"kinari\"");
        let font_classes = BTreeMap::from([("Example Pro".to_string(), FontClass::Commercial)]);
        let with = Settings { font_classes, ..Settings::default() };
        with.save_to(&p).unwrap();
        assert_eq!(Settings::load_from(&p), with);
        let print = BTreeMap::from([("A5".to_string(), PrintPref { paper: "A4".into(), placing: Some(Placing::TwoUp) })]);
        let with = Settings { print, ..Settings::default() };
        with.save_to(&p).unwrap();
        assert_eq!(Settings::load_from(&p), with);
        let v = |s| Version::parse(s);
        let updates = UpdatePrefs {
            auto: false,
            checked: Some(1_798_000_000),
            found: Found { latest: v("2026.12.28.01"), guard: v("2026.12.27.09") },
            closed: v("2026.12.28.01").map(|v| (v, 5)),
        };
        let with = Settings { updates, ..Settings::default() };
        with.save_to(&p).unwrap();
        assert_eq!(Settings::load_from(&p), with);
        // The choices for proofreading. The name of an AI that this version does not know is kept
        std::fs::write(&p, "[proofread]\nai = \"later\"\nagreed = [\"later\", \"chatgpt\"]\n").unwrap();
        let mut with = Settings::load_from(&p);
        assert_eq!((with.proofread.ai, &with.proofread.agreed[..]), (None, &[Helper::ChatGpt][..]));
        with.proofread.model = Some("one".into());
        with.save_to(&p).unwrap();
        assert_eq!(Settings::load_from(&p), with);
        assert_eq!(std::fs::read_to_string(&p).unwrap().matches("later").count(), 2);
        // Strange widths are not used
        std::fs::write(&p, "[panels]\noutline = -3\nright = \"x\"\n").unwrap();
        assert_eq!(Settings::load_from(&p).panels, PanelWidths::default());
        // A broken file gives the defaults
        std::fs::write(&p, "language = [").unwrap();
        assert_eq!(Settings::load_from(&p), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
