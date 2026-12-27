//! How the presets of proofreading instructions (the built-in ones such as standard and letter, and those of
//! the user) are remembered and passed on as files.
//!
//! In the settings they are in `[proofread]`: `kinds` (presets of the user), `kind` (the default) and
//! `document_kinds` (for each document). Earlier versions wrote only one, in `sets` and `set`. With the same
//! names, the presets of the user would be lost when an earlier version rewrote the settings, so the names
//! are different.
//!
//! The exported file is TOML that can be read as it is. The lines are written in the words of the screen, not
//! as numbers; when reading, a built-in line is turned back into its number from the translation in any
//! language.

use std::collections::BTreeMap;

use pw_core::proofread::{CHECKS, HOWS, Line, Sample, Steps, hidden};
use pw_i18n::{t, tr};
use pw_model::text;
use toml::{Table, Value};

/// A preset of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    /// The number that tells it apart in the settings.
    pub id: u64,
    /// The name. Empty for instructions rewritten in an earlier version (the screen supplies a name).
    pub name: String,
    /// What it was copied from. Where "Restore the original contents" goes back to.
    pub base: Sample,
    pub steps: Steps,
}

/// Which preset it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Sample(Sample),
    Own(u64),
}

impl Default for Kind {
    fn default() -> Self {
        Self::Sample(Sample::Standard)
    }
}

impl Kind {
    fn value(self) -> Value {
        match self {
            Self::Sample(s) => Value::String(s.key().into()),
            Self::Own(id) => Value::Integer(i64::try_from(id).unwrap_or(i64::MAX)),
        }
    }

    fn read(v: &Value) -> Option<Self> {
        match v {
            Value::String(s) => Sample::from_key(s).map(Self::Sample),
            Value::Integer(n) => u64::try_from(*n).ok().map(Self::Own),
            _ => None,
        }
    }
}

/// All the remembered presets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kinds {
    pub own: Vec<Own>,
    /// The default preset. If it points to one that is gone, it counts as standard ([`Kinds::usual`]).
    pub usual: Kind,
    /// The documents for which a preset other than the default was chosen (by document identifier).
    pub documents: BTreeMap<String, Kind>,
}

/// The limit of the number of characters in a name.
pub const NAME_CHARS: usize = 40;

/// A deleted preset, and what is needed to restore it.
#[derive(Clone, Debug)]
pub struct Removed {
    own: Own,
    /// Its place in the order.
    at: usize,
    /// Whether it was the default.
    usual: bool,
    /// The documents that had chosen this preset.
    documents: Vec<String>,
}

impl Removed {
    pub fn kind(&self) -> Kind {
        Kind::Own(self.own.id)
    }
}

/// Makes a name that can be used (without line breaks and invisible letters, and cut if it is long).
pub fn tidy_name(s: &str) -> String {
    let line: String = s.chars().filter(|c| !hidden(*c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    let g = text::graphemes(line.trim());
    g[..g.len().min(NAME_CHARS)].concat()
}

impl Kinds {
    /// The number of user presets that can be remembered.
    pub const MAX: usize = 50;

    pub fn find(&self, id: u64) -> Option<&Own> {
        self.own.iter().find(|o| o.id == id)
    }

    /// Name shown on screen.
    pub fn name(&self, k: Kind) -> String {
        match k {
            Kind::Sample(s) => tr(&format!("proof-kind-{}", s.key())),
            Kind::Own(id) => self.find(id).map(|o| o.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| t!("proof-kind-unnamed")),
        }
    }

    /// The order of the list (built-in presets, then the user's).
    pub fn all(&self) -> Vec<Kind> {
        Sample::ALL.into_iter().map(Kind::Sample).chain(self.own.iter().map(|o| Kind::Own(o.id))).collect()
    }

    pub fn full(&self) -> bool {
        self.own.len() >= Self::MAX
    }

    /// If the preset is not deleted, returns it as it is.
    pub fn known(&self, k: Kind) -> Option<Kind> {
        match k {
            Kind::Sample(_) => Some(k),
            Kind::Own(id) => self.find(id).map(|_| k),
        }
    }

    /// The default preset.
    pub fn usual(&self) -> Kind {
        self.known(self.usual).unwrap_or_default()
    }

    /// The preset used for a document. The default if none was chosen.
    pub fn of(&self, document: &str) -> Kind {
        self.documents.get(document).and_then(|k| self.known(*k)).unwrap_or_else(|| self.usual())
    }

    pub fn steps(&self, k: Kind) -> Steps {
        match k {
            Kind::Sample(s) => s.steps(),
            Kind::Own(id) => self.find(id).map(|o| o.steps.clone()).unwrap_or_default(),
        }
    }

    /// Chooses the preset used for a document. One that equals the default is not remembered (if the default
    /// changes, so does this document).
    pub fn choose(&mut self, document: &str, k: Kind) {
        if k == self.usual() {
            self.documents.remove(document);
        } else {
            self.documents.insert(document.into(), k);
        }
    }

    /// Adds a preset of the user, or replaces the one with the same number. If it is full, returns false
    /// without adding.
    pub fn put(&mut self, o: Own) -> bool {
        if let Some(old) = self.own.iter_mut().find(|x| x.id == o.id) {
            *old = o;
            return true;
        }
        let room = !self.full();
        if room {
            self.own.push(o);
        }
        room
    }

    /// Deletes a preset of the user. If it was the default, the default becomes standard. The documents that
    /// had chosen it follow the default.
    pub fn remove(&mut self, id: u64) -> Option<Removed> {
        let at = self.own.iter().position(|o| o.id == id)?;
        let k = Kind::Own(id);
        let usual = self.usual == k;
        if usual {
            self.usual = Kind::default();
        }
        let documents: Vec<String> = self.documents.iter().filter(|(_, d)| **d == k).map(|(d, _)| d.clone()).collect();
        self.documents.retain(|_, d| *d != k);
        Some(Removed { own: self.own.remove(at), at, usual, documents })
    }

    /// Restores a deleted preset, with the default and the records of the documents. Does not touch other
    /// presets. If it is full, returns false without restoring.
    pub fn restore(&mut self, r: &Removed) -> bool {
        if self.full() || self.find(r.own.id).is_some() {
            return false;
        }
        self.own.insert(r.at.min(self.own.len()), r.own.clone());
        if r.usual {
            self.usual = r.kind();
        }
        for d in &r.documents {
            self.documents.entry(d.clone()).or_insert_with(|| r.kind());
        }
        true
    }

    /// Whether another preset (other than `except`) uses that name. Built-in presets are compared in the
    /// current words of the screen.
    pub fn used(&self, name: &str, except: Option<u64>) -> bool {
        self.all().into_iter().any(|k| Some(k) != except.map(Kind::Own) && self.name(k) == name)
    }

    /// The number of a new preset. Made from the time, so that it does not collide when another window adds
    /// one at the same time.
    pub fn new_id(&self) -> u64 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_micros());
        let mut id = u64::try_from(now).unwrap_or(1);
        while self.find(id).is_some() {
            id += 1;
        }
        id
    }

    /// If the same name exists, the name with a number after it.
    pub fn free_name(&self, name: &str) -> String {
        let name = tidy_name(name);
        let used = |n: &str| self.used(n, None);
        if !used(&name) {
            return name;
        }
        (2..).map(|i| {
            let tail = format!(" {i}");
            let g = text::graphemes(&name);
            format!("{}{tail}", g[..g.len().min(NAME_CHARS - tail.len())].concat())
        }).find(|n| !used(n)).unwrap_or(name)
    }

    /// Reads from `[proofread]` in the settings. Presets that cannot be read are dropped.
    pub(crate) fn read(p: &Table) -> Self {
        let all = |key: &str| p.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_table);
        if !p.contains_key("kinds") && !p.contains_key("kind") {
            // Earlier versions. Rewritten instructions become a user preset without a name, and stay the
            // default
            let at = p.get("set").and_then(Value::as_integer).and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
            let steps = all("sets").nth(at).and_then(read_steps).filter(|s| *s != Steps::default());
            let own: Vec<Own> = steps.map(|steps| Own { id: 1, name: String::new(), base: Sample::Standard, steps }).into_iter().collect();
            let usual = if own.is_empty() { Kind::default() } else { Kind::Own(1) };
            return Self { own, usual, documents: BTreeMap::new() };
        }
        let mut out = Self { usual: p.get("kind").and_then(Kind::read).unwrap_or_default(), ..Self::default() };
        for t in all("kinds") {
            let id = t.get("id").and_then(Value::as_integer).and_then(|n| u64::try_from(n).ok());
            if let (Some(id), Some(steps)) = (id, read_steps(t)) {
                out.put(Own { id, name: tidy_name(word(t, "name")), base: Sample::from_key(word(t, "base")).unwrap_or_default(), steps });
            }
        }
        let documents = p.get("document_kinds").and_then(Value::as_table).into_iter().flatten();
        out.documents = documents.filter_map(|(k, v)| Some((k.clone(), Kind::read(v)?))).collect();
        out
    }

    /// Writes to `[proofread]` in the settings. Puts nothing if everything is as at the beginning.
    pub(crate) fn write(&self, p: &mut Table) {
        for key in ["sets", "set", "kinds", "kind", "document_kinds"] {
            p.remove(key);
        }
        if !self.own.is_empty() {
            let one = |o: &Own| {
                let lines = |l: &[Line]| {
                    Value::Array(l.iter().map(|l| match l {
                        Line::Own(n) => Value::Integer(*n as i64),
                        Line::Text(t) => Value::String(t.clone()),
                    }).collect())
                };
                Value::Table(Table::from_iter([
                    ("id".to_string(), Kind::Own(o.id).value()),
                    ("name".into(), Value::String(o.name.clone())),
                    ("base".into(), Value::String(o.base.key().into())),
                    ("checks".into(), lines(&o.steps.checks)),
                    ("hows".into(), lines(&o.steps.hows)),
                ]))
            };
            p.insert("kinds".into(), Value::Array(self.own.iter().map(one).collect()));
        }
        if self.usual() != Kind::default() || !self.own.is_empty() {
            p.insert("kind".into(), self.usual().value());
        }
        let documents: Table = self.documents.iter().filter_map(|(d, k)| Some((d.clone(), self.known(*k)?.value()))).collect();
        if !documents.is_empty() {
            p.insert("document_kinds".into(), Value::Table(documents));
            // Tells it apart from the settings of earlier versions
            p.entry("kind").or_insert_with(|| self.usual().value());
        }
    }
}

fn word<'a>(t: &'a Table, key: &str) -> &'a str {
    t.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn read_steps(t: &Table) -> Option<Steps> {
    let lines = |key: &str| -> Vec<Line> {
        let all = t.get(key).and_then(Value::as_array).into_iter().flatten();
        all.filter_map(|v| match v {
            Value::Integer(n) => Some(Line::Own(usize::try_from(*n).ok()?)),
            v => v.as_str().map(|s| Line::Text(s.into())),
        }).collect()
    };
    Steps { checks: lines("checks"), hows: lines("hows") }.tidy()
}

/// The number of the form of the exchanged file.
const FORMAT: i64 = 1;
const MARK: &str = "lenpitsu_proofreading";
/// The limit of the size of the file to read. Even instructions at their limits are smaller.
pub const MAX_FILE: u64 = 256 * 1024;

/// Why a file could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadFile {
    /// It is not a file of proofreading instructions, or it is damaged.
    NotSteps,
    /// A form made by a newer version of Lenpitsu.
    Newer,
}

/// A preset read from a file. The whole text is shown for checking before it goes in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incoming {
    pub name: String,
    pub base: Sample,
    pub steps: Steps,
    /// Some of it was over the limits and did not go in.
    pub cut: bool,
}

/// The contents of the file to export. `shown` turns a line into the words of the screen.
pub fn to_file(name: &str, base: Sample, steps: &Steps, shown: impl Fn(&Line, &str) -> String) -> String {
    let lines = |l: &[Line], key: &str| Value::Array(l.iter().map(|l| Value::String(shown(l, key))).collect());
    let t = Table::from_iter([
        (MARK.to_string(), Value::Integer(FORMAT)),
        ("name".into(), Value::String(name.into())),
        ("base".into(), Value::String(base.key().into())),
        ("checks".into(), lines(&steps.checks, "proof-check")),
        ("hows".into(), lines(&steps.hows, "proof-how")),
    ]);
    toml::to_string_pretty(&t).unwrap_or_default()
}

/// Reads an exported file.
pub fn from_file(bytes: &[u8]) -> Result<Incoming, BadFile> {
    let s = std::str::from_utf8(bytes).map_err(|_| BadFile::NotSteps)?;
    let t: Table = s.trim_start_matches('\u{feff}').parse().map_err(|_| BadFile::NotSteps)?;
    match t.get(MARK).and_then(Value::as_integer) {
        Some(1..=FORMAT) => {}
        Some(n) if n > FORMAT => return Err(BadFile::Newer),
        _ => return Err(BadFile::NotSteps),
    }
    let catalog = pw_i18n::Catalog::embedded();
    let known: Vec<_> = catalog.languages().iter().map(|l| catalog.localizer(&l.tag)).collect();
    let mut cut = false;
    let mut lines = |key: &str, prefix: &str, own: usize| -> Result<Vec<Line>, BadFile> {
        let all = t.get(key).and_then(Value::as_array).ok_or(BadFile::NotSteps)?;
        cut |= all.len() > Steps::MAX_LINES;
        all.iter().map(|v| {
            let l = v.as_str().ok_or(BadFile::NotSteps)?.trim();
            cut |= text::graphemes(l).len() > Steps::MAX_CHARS;
            let n = (1..=own).find(|n| known.iter().any(|c| c.get(&format!("{prefix}-{n}"), None) == l));
            Ok(n.map_or_else(|| Line::Text(l.into()), Line::Own))
        }).collect()
    };
    let steps = Steps { checks: lines("checks", "proof-check", CHECKS.len())?, hows: lines("hows", "proof-how", HOWS.len())? };
    let steps = steps.tidy().ok_or(BadFile::NotSteps)?;
    Ok(Incoming { name: tidy_name(word(&t, "name")), base: Sample::from_key(word(&t, "base")).unwrap_or_default(), steps, cut })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(id: u64, name: &str) -> Own {
        let mut steps = Sample::Letter.steps();
        steps.checks[1] = Line::Text("部署の名前".into());
        Own { id, name: name.into(), base: Sample::Letter, steps }
    }

    #[test]
    fn kinds_are_remembered() {
        let mut k = Kinds::default();
        let mut p = Table::new();
        k.write(&mut p);
        assert!(p.is_empty(), "初めのままなら何も書かない");
        assert!(k.put(own(7, "社内")) && k.put(own(8, "")));
        k.usual = Kind::Own(7);
        k.choose("a", Kind::Sample(Sample::Novel));
        k.choose("b", Kind::Own(7));
        k.choose("c", Kind::Own(8));
        assert_eq!(k.documents.len(), 2, "既定と同じ型は覚えない");
        k.write(&mut p);
        assert_eq!(Kinds::read(&p), k);
        assert_eq!((k.of("a"), k.of("b"), k.of("c")), (Kind::Sample(Sample::Novel), Kind::Own(7), Kind::Own(8)));
        // If it points to a deleted preset, the default takes its place, and then the standard one
        k.own.retain(|o| o.id != 8);
        assert_eq!(k.of("c"), Kind::Own(7));
        k.own.clear();
        assert_eq!((k.of("c"), k.usual(), k.steps(Kind::Own(7))), (Kind::default(), Kind::default(), Steps::default()));
    }

    /// Restoring what was deleted also restores the default and the records of the documents. Presets added
    /// in between stay.
    #[test]
    fn a_removed_kind_comes_back_with_its_documents() {
        let mut k = Kinds::default();
        k.put(own(7, "社内"));
        k.put(own(8, "下読み"));
        k.choose("a", Kind::Own(7));
        k.choose("b", Kind::Own(8));
        k.usual = Kind::Own(7);
        let first = k.clone();
        let r = k.remove(7).unwrap();
        assert_eq!((k.usual, k.of("a"), k.of("b"), k.documents.len()), (Kind::default(), Kind::default(), Kind::Own(8), 1));
        assert!(k.remove(7).is_none());
        k.put(own(9, "あとから"));
        k.choose("c", Kind::Own(9));
        assert!(k.restore(&r) && !k.restore(&r));
        assert_eq!((k.own.len(), k.own[0].id, k.usual, k.of("a"), k.of("c")), (3, 7, Kind::Own(7), Kind::Own(7), Kind::Own(9)));
        k.remove(9);
        k.documents.remove("c");
        assert_eq!(k, first);
        // If another preset was chosen for that document while it was deleted, that one stays
        let r = k.remove(8).unwrap();
        k.choose("b", Kind::Sample(Sample::Paper));
        assert!(k.restore(&r) && k.of("b") == Kind::Sample(Sample::Paper));
    }

    /// Instructions rewritten in an earlier version become a user preset, and are still used by default. They
    /// are not written under the names that earlier versions read.
    #[test]
    fn the_steps_of_earlier_versions_become_a_kind() {
        let mut p: Table = "set = 0\n[[sets]]\nchecks = [2, 99, \"敬語\", 3.5]\nhows = [1]\n".parse().unwrap();
        let k = Kinds::read(&p);
        assert_eq!(k.usual(), Kind::Own(1));
        assert_eq!(k.steps(k.of("x")), Steps { checks: vec![Line::Own(2), Line::Text("敬語".into())], hows: vec![Line::Own(1)] });
        k.write(&mut p);
        assert!(!p.contains_key("sets") && !p.contains_key("set"));
        assert_eq!(Kinds::read(&p), k);
        // Going back to standard keeps the user preset, and it is not read as the form of an earlier version
        let mut k = k;
        k.usual = Kind::default();
        k.write(&mut p);
        assert_eq!(Kinds::read(&p), k);
        for bad in ["set = 7", "sets = 3", "kind = 5", "kinds = [1]", "[[kinds]]\nid = -1"] {
            let k = Kinds::read(&bad.parse().unwrap());
            assert_eq!((k.own.len(), k.usual()), (0, Kind::default()), "{bad}");
        }
    }

    #[test]
    fn names_do_not_collide() {
        let mut k = Kinds::default();
        let _ja = pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja"));
        k.put(own(1, "社内"));
        k.put(own(2, "社内 2"));
        // It does not collide with the names of the built-in presets in the current words of the screen
        // either
        assert_eq!([" 社\u{200b}内\n", "手紙", "Letter", "下読み"].map(|n| k.free_name(n)), ["社内 3", "手紙 2", "Letter", "下読み"]);
        assert!(k.used("社内", None) && !k.used("社内", Some(1)) && k.used("社内", Some(2)));
        k.put(own(4, ""));
        assert!(k.used("書き換えた手順", None) && !k.used("書き換えた手順", Some(4)));
        let long = "あ".repeat(60);
        k.put(own(3, &k.free_name(&long)));
        assert_eq!(text::graphemes(&k.free_name(&long)).len(), NAME_CHARS);
        assert!(k.find(k.new_id()).is_none());
        for i in 10..100 {
            k.put(own(i, ""));
        }
        assert_eq!(k.own.len(), Kinds::MAX);
        assert!(!k.put(own(1000, "")) && k.put(own(1, "替える")));
    }

    /// Whatever language of the screen it was exported in, built-in lines go back to their numbers.
    #[test]
    fn files_are_read_in_any_language() {
        let o = own(1, "社内");
        for l in pw_i18n::Catalog::embedded().languages() {
            let c = pw_i18n::Catalog::embedded().localizer(&l.tag);
            let shown = |l: &Line, key: &str| match l {
                Line::Own(n) => c.get(&format!("{key}-{n}"), None),
                Line::Text(t) => t.clone(),
            };
            let f = to_file(&o.name, o.base, &o.steps, shown);
            assert!(f.contains("部署の名前") && f.contains(&shown(&Line::Own(8), "proof-check")), "{f}");
            let want = Incoming { name: "社内".into(), base: Sample::Letter, steps: o.steps.clone(), cut: false };
            assert_eq!(from_file(f.as_bytes()), Ok(want.clone()));
            // The mark and the line breaks that Notepad adds
            assert_eq!(from_file(format!("\u{feff}{}", f.replace('\n', "\r\n")).as_bytes()), Ok(want));
        }
    }

    #[test]
    fn bad_files_are_refused_and_hidden_words_are_dropped() {
        let f = |s: &str| from_file(s.as_bytes());
        for bad in ["", "x", "[proofread]\n", "lenpitsu_proofreading = 0", "lenpitsu_proofreading = 1", "lenpitsu_proofreading = 1\nchecks = []\nhows = [\"a\"]", "lenpitsu_proofreading = 1\nchecks = [1]\nhows = [\"a\"]"] {
            assert_eq!(f(bad), Err(BadFile::NotSteps), "{bad}");
        }
        assert_eq!(from_file(&[0xff, 0xfe]), Err(BadFile::NotSteps));
        assert_eq!(f("lenpitsu_proofreading = 2"), Err(BadFile::Newer));
        // Invisible letters and line breaks are dropped. What is too long is cut, and the user is told
        let i = f("lenpitsu_proofreading = 1\nname = \"a\\nb\"\nbase = \"x\"\nchecks = [\"見る\\u202e\\u200b\\U000E0041所\\nです\"]\nhows = [\"b\"]").unwrap();
        assert_eq!((i.name.as_str(), i.base, i.cut), ("a b", Sample::Standard, false));
        assert_eq!(i.steps.checks, [Line::Text("見る所 です".into())]);
        let i = f(&format!("lenpitsu_proofreading = 1\nchecks = [\"{}\"]\nhows = [\"b\"]", "あ".repeat(300))).unwrap();
        assert!(i.cut && i.steps.checks == [Line::Text("あ".repeat(Steps::MAX_CHARS))]);
    }
}
