//! Chooses the UI language (at startup and when changed in the settings).
//!
//! Order: the `--lang` argument → the settings (`language` in `settings.toml`) → the display language of
//! Windows → English. The language files are the embedded Japanese and English plus
//! `%APPDATA%\PostWord\locales\<language tag>\*.ftl`.

use pw_i18n::{Catalog, Language};
use pw_model::Document;

/// The list of language files (embedded plus the user's location).
pub fn catalog() -> Catalog {
    let c = Catalog::embedded();
    match Catalog::default_user_dir() {
        Some(d) => c.with_user_dir(&d),
        None => c,
    }
}

/// The language of a document without one (new documents, files without `dc:language`): that of the OS locale
/// (not the UI language). If the OS does not give one, the UI language.
pub fn default_document_language() -> String {
    pw_i18n::system_locale_language().unwrap_or_else(pw_i18n::language)
}

/// A new document. Its language (`dc:language` of EPUB) is [`default_document_language`].
pub fn new_document() -> Document {
    let mut d = Document::new();
    d.meta.language = default_document_language();
    d
}

/// The languages listed for documents (tag, and name in that language). Others can be chosen by typing the
/// tag.
pub const DOCUMENT_LANGUAGES: &[(&str, &str)] = &[
    ("ja", "日本語"),
    ("en", "English"),
    ("zh-Hans", "简体中文"),
    ("zh-Hant", "繁體中文"),
    ("ko", "한국어"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("pt", "Português"),
];

/// The title given to a document without one. Looked up in the document language, not the UI language (so
/// that a document made in the English UI does not get the title 「無題」). English if there is no language file
/// for that language.
pub fn untitled_for(doc_language: &str) -> String {
    let tag = if doc_language.is_empty() { "ja" } else { doc_language };
    catalog().localizer(tag).get("untitled", None)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The word used in place of a title is looked up in the document language. English for languages without
    /// a language file.
    #[test]
    fn untitled_follows_document_language() {
        assert_eq!(untitled_for("ja"), "無題");
        assert_eq!(untitled_for("ja-JP"), "無題");
        assert_eq!(untitled_for("en"), "Untitled");
        assert_eq!(untitled_for("en-US"), "Untitled");
        assert_eq!(untitled_for(""), "無題", "言語のない文書は、保存のときと同じく日本語として扱う");
    }

    /// The language of a new document is that of the OS locale. Changing the UI language does not change it
    /// (the UI language is used only when the OS gives none).
    #[test]
    fn new_document_takes_locale_language() {
        for tag in ["ja", "en"] {
            let _g = pw_i18n::override_for_thread(Catalog::embedded().localizer(tag));
            let want = pw_i18n::system_locale_language().unwrap_or_else(|| tag.to_string());
            assert_eq!(new_document().meta.language, want);
        }
    }
}
