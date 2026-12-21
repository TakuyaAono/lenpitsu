//! Chooses the UI language (at startup and when changed in the settings).
//!
//! Order: the `--lang` argument → the settings (`language` in `settings.toml`) → the display language of
//! Windows → English. The language files are the embedded Japanese and English plus
//! `%APPDATA%\PostWord\locales\<language tag>\*.ftl`.

use pw_i18n::{Catalog, Language};

/// The list of language files (embedded plus the user's location).
pub fn catalog() -> Catalog {
    let c = Catalog::embedded();
    match Catalog::default_user_dir() {
        Some(d) => c.with_user_dir(&d),
        None => c,
    }
}

/// Decides the language and makes it available. Returns the tag of the language.
pub fn init(requested: Option<&str>) -> String {
    let wanted = requested
        .map(str::to_string)
        .or_else(|| crate::settings::Settings::load().language)
        .or_else(pw_i18n::system_language)
        .unwrap_or_else(|| "en".into());
    set(&wanted)
}

/// Changes the language (takes effect from the next frame, without a restart). Returns the tag of the
/// language.
pub fn set(tag: &str) -> String {
    let l = catalog().localizer(tag);
    let t = l.tag().to_string();
    pw_i18n::install(l);
    t
}

/// The languages that can be chosen.
pub fn languages() -> Vec<Language> {
    catalog().languages()
}
