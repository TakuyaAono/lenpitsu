//! UI languages of Lenpitsu.
//!
//! - Language files are Fluent (`.ftl`). Japanese and English are embedded in the application
//!   (`locales/<language tag>/lenpitsu.ftl`)
//! - Other languages are read when placed at `%APPDATA%\PostWord\locales\<language tag>\*.ftl`. With the same
//!   tag as an embedded language, the text of the placed file takes precedence (for improving a translation)
//! - Missing text is filled in from English, and from Japanese if English lacks it too
//! - Text is looked up with `t!("<key>")` and `t!("<key>", name = value, ...)`. Attributes are
//!   `t!("<key>.attribute")`
//!
//! Text passed to the AI (descriptions of the MCP tools and so on) does not go here. It is English whatever
//! the UI language.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};
use unic_langid::LanguageIdentifier;

pub use fluent_bundle::FluentValue;

/// Embedded language files (language tag, contents).
pub const EMBEDDED: &[(&str, &str)] = &[
    ("ja", include_str!("../locales/ja/lenpitsu.ftl")),
    ("en", include_str!("../locales/en/lenpitsu.ftl")),
    ("zh-Hans", include_str!("../locales/zh-Hans/lenpitsu.ftl")),
];

/// The order in which missing text is filled in (after the chosen language).
pub const FALLBACK: [&str; 2] = ["en", "ja"];

/// Where a language file came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Embedded in the application.
    Embedded,
    /// A file placed by the user.
    User(PathBuf),
}

/// The texts of one language (as read, not assembled yet).
#[derive(Clone, Debug)]
struct LangFiles {
    tag: String,
    /// Earlier ones have lower priority (those added later override them).
    texts: Vec<(Source, String)>,
}

/// The languages that can be chosen, and their language files.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    langs: Vec<LangFiles>,
    /// Files that could not be read, and syntax errors (startup is not stopped; shown for developers).
    pub problems: Vec<String>,
}

/// The languages that can be chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Language {
    /// Language tag (`ja`, `en`, `zh-Hans` and so on).
    pub tag: String,
    /// Name of the language in that language (`language-name` of the language file).
    pub name: String,
    /// Whether it includes a file placed by the user.
    pub from_user: bool,
}

impl Catalog {
    /// Only the built-in languages.
    pub fn embedded() -> Self {
        let mut c = Self::default();
        for (tag, text) in EMBEDDED {
            c.add(tag, Source::Embedded, text.to_string());
        }
        c
    }

    /// Adds the user's location for language files (`<dir>\<language tag>\*.ftl`) to the embedded ones. Does
    /// nothing if the location is missing.
    pub fn with_user_dir(mut self, dir: &Path) -> Self {
        let Ok(rd) = std::fs::read_dir(dir) else { return self };
        let mut dirs: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for d in dirs {
            let Some(name) = d.file_name().map(|n| n.to_string_lossy().to_string()) else { continue };
            let tag = match name.parse::<LanguageIdentifier>() {
                Ok(id) => id.to_string(),
                Err(_) => {
                    self.problems.push(format!("{}: not a language tag", d.display()));
                    continue;
                }
            };
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            let mut files: Vec<PathBuf> = rd
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ftl")))
                .collect();
            files.sort();
            for f in files {
                match std::fs::read_to_string(&f) {
                    Ok(text) => self.add(&tag, Source::User(f), text),
                    Err(e) => self.problems.push(format!("{}: {e}", f.display())),
                }
            }
        }
        self
    }

    /// The default location (`%APPDATA%\PostWord\locales`).
    pub fn default_user_dir() -> Option<PathBuf> {
        pw_dirs::config().map(|d| d.join("locales"))
    }

    fn add(&mut self, tag: &str, src: Source, text: String) {
        match self.langs.iter_mut().find(|l| l.tag.eq_ignore_ascii_case(tag)) {
            Some(l) => l.texts.push((src, text)),
            None => self.langs.push(LangFiles { tag: tag.to_string(), texts: vec![(src, text)] }),
        }
    }

    /// The languages that can be chosen (embedded ones first, the rest in order of tag).
    pub fn languages(&self) -> Vec<Language> {
        let mut v: Vec<Language> = self
            .langs
            .iter()
            .map(|l| {
                let b = self.bundle(l);
                Language {
                    tag: l.tag.clone(),
                    name: message(&b, "language-name", None).unwrap_or_else(|| l.tag.clone()),
                    from_user: l.texts.iter().any(|(s, _)| matches!(s, Source::User(_))),
                }
            })
            .collect();
        let order = |t: &str| EMBEDDED.iter().position(|(e, _)| *e == t).unwrap_or(usize::MAX);
        v.sort_by(|a, b| order(&a.tag).cmp(&order(&b.tag)).then(a.tag.cmp(&b.tag)));
        v
    }

    /// The tag of the available language closest to the requested tag. Tries an exact match → a match without
    /// the region (`zh-Hans-CN` → `zh-Hans`) → the same language only (`en-US` → `en`), and falls back to
    /// English.
    pub fn negotiate(&self, requested: &str) -> String {
        let tags: Vec<&str> = self.langs.iter().map(|l| l.tag.as_str()).collect();
        if let Some(t) = tags.iter().find(|t| t.eq_ignore_ascii_case(requested)) {
            return t.to_string();
        }
        if let Ok(req) = requested.parse::<LanguageIdentifier>() {
            let parsed: Vec<(&str, LanguageIdentifier)> =
                tags.iter().filter_map(|t| t.parse().ok().map(|id| (*t, id))).collect();
            // The script matches too (any region)
            if let Some((t, _)) = parsed.iter().find(|(_, id)| {
                id.language == req.language && id.script == req.script && id.region.is_none()
            }) {
                return t.to_string();
            }
            // Only the language matches, without a script or region specified
            if let Some((t, _)) = parsed
                .iter()
                .find(|(_, id)| id.language == req.language && id.script.is_none() && id.region.is_none())
            {
                return t.to_string();
            }
            if let Some((t, _)) = parsed.iter().find(|(_, id)| id.language == req.language) {
                return t.to_string();
            }
        }
        "en".to_string()
    }

    /// Chooses a language and makes its text available. Text is filled in from the chosen language → English
    /// → Japanese.
    pub fn localizer(&self, requested: &str) -> Localizer {
        let tag = self.negotiate(requested);
        let mut order = vec![tag.clone()];
        for f in FALLBACK {
            if !order.iter().any(|t| t == f) {
                order.push(f.to_string());
            }
        }
        let chain = order
            .iter()
            .filter_map(|t| self.langs.iter().find(|l| &l.tag == t))
            .map(|l| self.bundle(l))
            .collect();
        Localizer { tag, chain }
    }

    fn bundle(&self, l: &LangFiles) -> FluentBundle<FluentResource> {
        let id: LanguageIdentifier = l.tag.parse().unwrap_or_default();
        let mut b = FluentBundle::new_concurrent(vec![id]);
        // Do not put directional control characters (U+2068, U+2069) into UI text (they disturb egui drawing
        // and text comparison)
        b.set_use_isolating(false);
        for (_, text) in &l.texts {
            let res = match FluentResource::try_new(text.clone()) {
                Ok(r) => r,
                // Drop only the parts with syntax errors and use the rest
                Err((r, _)) => r,
            };
            b.add_resource_overriding(res);
        }
        b
    }

    /// Syntax errors of a language file (language tag, origin, number of errors).
    pub fn syntax_errors(&self) -> Vec<(String, Source, usize)> {
        let mut v = Vec::new();
        for l in &self.langs {
            for (src, text) in &l.texts {
                if let Err((_, errs)) = FluentResource::try_new(text.clone()) {
                    v.push((l.tag.clone(), src.clone(), errs.len()));
                }
            }
        }
        v
    }

    /// Keys in the language files of the language (messages, and `key.attribute`).
    pub fn keys(&self, tag: &str) -> Vec<String> {
        let mut v = Vec::new();
        for l in self.langs.iter().filter(|l| l.tag == tag) {
            for (_, text) in &l.texts {
                let res = match FluentResource::try_new(text.clone()) {
                    Ok(r) => r,
                    Err((r, _)) => r,
                };
                for e in res.entries() {
                    if let fluent_syntax::ast::Entry::Message(m) = e {
                        let id = m.id.name.to_string();
                        if m.value.is_some() {
                            v.push(id.clone());
                        }
                        for a in &m.attributes {
                            v.push(format!("{id}.{}", a.id.name));
                        }
                    }
                }
            }
        }
        v.sort();
        v.dedup();
        v
    }
}

/// Looks up text in the chosen language.
pub struct Localizer {
    tag: String,
    chain: Vec<FluentBundle<FluentResource>>,
}

impl Localizer {
    /// Tag of the chosen language.
    pub fn tag(&self) -> &str {
        &self.tag
    }

    /// Looks up text. `key.attribute` gives an attribute. If no language has it, returns the key itself (easy
    /// to notice during development).
    pub fn get(&self, key: &str, args: Option<&FluentArgs>) -> String {
        self.chain.iter().find_map(|b| message(b, key, args)).unwrap_or_else(|| key.to_string())
    }

    /// Whether the chosen language (without filling in) has the key.
    pub fn has_own(&self, key: &str) -> bool {
        self.chain.first().is_some_and(|b| message(b, key, None).is_some())
    }
}

fn message(b: &FluentBundle<FluentResource>, key: &str, args: Option<&FluentArgs>) -> Option<String> {
    let (id, attr) = match key.split_once('.') {
        Some((i, a)) => (i, Some(a)),
        None => (key, None),
    };
    let m = b.get_message(id)?;
    let pattern = match attr {
        Some(a) => m.get_attribute(a)?.value(),
        None => m.value()?,
    };
    let mut errs = Vec::new();
    Some(b.format_pattern(pattern, args, &mut errs).into_owned())
}

static CURRENT: RwLock<Option<Arc<Localizer>>> = RwLock::new(None);

/// Sets the language to use (at startup, and when the language is changed in the settings).
pub fn install(l: Localizer) {
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(l));
}

thread_local! {
    static THREAD: std::cell::RefCell<Option<Arc<Localizer>>> = const { std::cell::RefCell::new(None) };
}

/// Changes the language for this thread only. Dropping the return value restores it. For tests, so that the
/// language of other tests running in parallel is not disturbed.
pub fn override_for_thread(l: Localizer) -> ThreadOverride {
    let prev = THREAD.with(|t| t.borrow_mut().replace(Arc::new(l)));
    ThreadOverride { prev }
}

/// Return value of [`override_for_thread`].
pub struct ThreadOverride {
    prev: Option<Arc<Localizer>>,
}

impl Drop for ThreadOverride {
    fn drop(&mut self) {
        let prev = self.prev.take();
        THREAD.with(|t| *t.borrow_mut() = prev);
    }
}

fn current() -> Arc<Localizer> {
    if let Some(l) = THREAD.with(|t| t.borrow().clone()) {
        return l;
    }
    if let Some(l) = CURRENT.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return l.clone();
    }
    // If not set yet, start with the embedded Japanese (in tests, or when called before startup)
    let l = Arc::new(Catalog::embedded().localizer("ja"));
    let mut w = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    w.get_or_insert(l).clone()
}

/// Tag of the current language.
pub fn language() -> String {
    current().tag().to_string()
}

/// Looks up text.
pub fn tr(key: &str) -> String {
    current().get(key, None)
}

/// Looks up text with variables.
pub fn tr_args(key: &str, args: &[(&str, FluentValue<'_>)]) -> String {
    let mut a = FluentArgs::new();
    for (k, v) in args {
        a.set(*k, v.clone());
    }
    current().get(key, Some(&a))
}

/// Looks up text: `t!("<key>")`, `t!("<key>", count = 3, title = name)`.
#[macro_export]
macro_rules! t {
    ($key:expr) => {
        $crate::tr($key)
    };
    ($key:expr, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::tr_args($key, &[$((stringify!($name), $crate::FluentValue::from($value))),+])
    };
}

/// The display language of the OS (the first in order of preference; outside Windows, decided by `LANGUAGE`,
/// `LC_ALL`, `LC_MESSAGES` and `LANG`). `None` if it cannot be obtained.
pub fn system_language() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
        let mut num = 0u32;
        let mut len = 0u32;
        // SAFETY: the first call only asks for the length, and the second writes into an area of that length
        unsafe {
            GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut num, None, &mut len).ok()?;
            let mut buf = vec![0u16; len as usize];
            GetUserPreferredUILanguages(
                MUI_LANGUAGE_NAME,
                &mut num,
                Some(windows::core::PWSTR(buf.as_mut_ptr())),
                &mut len,
            )
            .ok()?;
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..end]);
            (!s.is_empty()).then_some(s)
        }
    }
    #[cfg(not(windows))]
    {
        posix_language(&|k| std::env::var(k).ok())
    }
}

/// The language of the OS locale (on Windows, the regional format in "Time & language", a setting separate
/// from the display language). Used for the language of new documents. `None` if it cannot be obtained.
/// Outside Windows, decided by `LC_ALL`, `LC_CTYPE` and `LANG`.
pub fn system_locale_language() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::GetUserDefaultLocaleName;
        // LOCALE_NAME_MAX_LENGTH
        let mut buf = [0u16; 85];
        // SAFETY: writes into an area of fixed length. The return value is the length including the final 0
        // (0 on failure)
        let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
        let n = usize::try_from(n).ok()?.checked_sub(1)?;
        language_of_locale(&String::from_utf16_lossy(&buf[..n]))
    }
    #[cfg(not(windows))]
    {
        language_of_locale(&posix_locale(&["LC_ALL", "LC_CTYPE", "LANG"], &|k| std::env::var(k).ok())?)
    }
}

/// Makes a language tag from the environment variables that decide the UI language.
#[cfg(any(not(windows), test))]
fn posix_language(env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let locale = posix_locale(&["LC_ALL", "LC_MESSAGES", "LANG"], env)?;
    // LANGUAGE is a list in order of preference, such as "ja:en". It is not used when the locale is C (a rule
    // of gettext)
    let first = env("LANGUAGE").and_then(|l| l.split(':').find_map(locale_tag));
    Some(first.unwrap_or(locale))
}

/// Turns the locale in the first environment variable that is not empty into a language tag. `C` and `POSIX`
/// are `None`.
#[cfg(any(not(windows), test))]
fn posix_locale(names: &[&str], env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    locale_tag(&names.iter().find_map(|n| env(n).filter(|v| !v.is_empty()))?)
}

/// `ja_JP.UTF-8` → `ja-JP`.
#[cfg(any(not(windows), test))]
fn locale_tag(name: &str) -> Option<String> {
    let base = name.split(['.', '@']).next()?;
    if matches!(base, "C" | "POSIX") { None } else { normalize_tag(&base.replace('_', "-")) }
}

/// Makes a document language tag from a locale name. The region is dropped (`ja-JP` → `ja`). Chinese is
/// written differently depending on the script, so the script is filled in from the region (`zh-TW` →
/// `zh-Hant`).
pub fn language_of_locale(name: &str) -> Option<String> {
    // Windows may append the sort order with `_` (`de-DE_phoneb`)
    let id: LanguageIdentifier = name.split('_').next()?.parse().ok()?;
    let lang = id.language.as_str();
    if lang == "und" {
        return None;
    }
    let script = match (id.script, lang) {
        (Some(s), _) => Some(s.as_str().to_string()),
        (None, "zh") => {
            let hant = id.region.is_some_and(|r| matches!(r.as_str(), "TW" | "HK" | "MO"));
            Some(if hant { "Hant" } else { "Hans" }.to_string())
        }
        _ => None,
    };
    Some(match script {
        Some(s) => format!("{lang}-{s}"),
        None => lang.to_string(),
    })
}

/// Normalizes the notation of a language tag (`JA-jp` → `ja-JP`). `None` if it cannot be read as a language
/// tag.
pub fn normalize_tag(tag: &str) -> Option<String> {
    let id: LanguageIdentifier = tag.trim().parse().ok()?;
    (id.language.as_str() != "und").then(|| id.to_string())
}

#[cfg(test)]
mod tests;
