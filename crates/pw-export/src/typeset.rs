//! Typesetting definitions for each language (`typeset/*.toml`), chosen by the language of the document.
//!
//! With different definitions, the same document would break into lines and pages differently on each PC. So
//! they are only embedded in the application, and never read from outside files. To add a language, add a
//! file and list it in [`SOURCES`].

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use genko_grid::KinsokuRules;
use pw_model::Document;
use serde::Deserialize;
use yokogumi::Rules;
pub use yokogumi::apostrophes;

/// The definitions. The first (Japanese) is also used for languages without a definition.
const SOURCES: [&str; 3] = [include_str!("../typeset/ja.toml"), include_str!("../typeset/zh-Hans.toml"), include_str!("../typeset/en.toml")];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Typeset {
    pub language: String,
    shaping_language: String,
    characters: Characters,
    punctuation: Punctuation,
    spacing: Spacing,
    pub paragraph: Paragraph,
    ruby: Ruby,
    grid: Grid,
    pub fonts: Fonts,
    pub output: Output,
    diff: Diff,
    #[serde(skip)]
    rules: Arc<Rules>,
    #[serde(skip)]
    index: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Characters {
    open: String,
    close: String,
    comma: String,
    stop: String,
    middle: String,
    exclam: String,
    small_kana: String,
    no_start: String,
    no_end: String,
    inseparable: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Punctuation {
    exclam_space: bool,
    middle_any_width: bool,
    narrow_keeps_rules: bool,
    trim_open_at_line_start: bool,
    stop_shrinks_in_line: bool,
    pair_width: f32,
    latin_apostrophe: bool,
    lone_slash: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spacing {
    natural: f32,
    minimum: f32,
    maximum: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paragraph {
    /// Characters put in when Tab is pressed in a paragraph.
    pub tab: String,
    first_line_indent: f32,
    keep_indent: bool,
    /// Bullets of lists (in order of depth. The last is also used for anything deeper). For the page and the
    /// writing view.
    pub bullets_page: Vec<String>,
    pub bullets_editor: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ruby {
    latin: LatinRuby,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum LatinRuby {
    Spread,
    Center,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Grid {
    hanging: String,
    closing: String,
    line_start: String,
    small_kana: String,
    line_end: String,
    inseparable: String,
    vertical_forms: BTreeMap<char, char>,
}

/// How to choose fonts. In each of these, earlier ones are looked for first.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fonts {
    /// A font that has all of these characters can be used for this language.
    pub coverage: String,
    pub serif: Vec<String>,
    /// For the alphanumerics that go with it. If missing, the same as `serif`.
    pub serif_latin: Vec<String>,
    /// Words that tell the typeface by name.
    pub serif_words: Vec<String>,
    pub sans: Vec<String>,
    pub sans_latin: Vec<String>,
    pub sans_words: Vec<String>,
    /// Order of looking for characters that the font of the body text does not have.
    pub fallback: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    /// List of fonts for the writing view (written as in CSS).
    pub editor_serif: String,
    pub editor_sans: String,
    pub css_serif: String,
    pub css_sans: String,
    /// The list of fonts for fixed pages on devices without the font used for the layout.
    pub page_serif: String,
    pub page_sans: String,
    pub docx_east_asia: String,
    pub docx_serif: String,
    pub docx_sans: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Diff {
    max_expand: usize,
}

/// All the definitions.
pub fn all() -> &'static [Typeset] {
    static ALL: OnceLock<Vec<Typeset>> = OnceLock::new();
    ALL.get_or_init(|| {
        SOURCES
            .iter()
            .enumerate()
            .map(|(index, s)| {
                let mut t: Typeset = toml::from_str(s).expect("埋め込みの定義は、テストで確かめてある");
                (t.index, t.rules) = (index, Arc::new(t.make_rules()));
                t
            })
            .collect()
    })
}

impl Typeset {
    /// The definition that matches a language tag. Japanese if there is none.
    pub fn of(language: &str) -> &'static Typeset {
        let all = all();
        if language == all[0].language || language.is_empty() {
            return &all[0];
        }
        // For `zh` and `zh-CN`, the script is filled in before looking up
        let tag = pw_i18n::language_of_locale(language);
        all.iter().find(|t| Some(&t.language) == tag.as_ref()).unwrap_or(&all[0])
    }

    pub fn of_doc(doc: &Document) -> &'static Typeset {
        Self::of(&doc.meta.language)
    }

    /// Number within [`all`].
    pub fn index(&self) -> usize {
        self.index
    }

    /// Rules for horizontal writing.
    pub fn rules(&self) -> &Arc<Rules> {
        &self.rules
    }

    fn make_rules(&self) -> Rules {
        let (c, p, s) = (&self.characters, &self.punctuation, &self.spacing);
        assert_eq!(self.paragraph.first_line_indent, 0.0, "自動の字下げは、まだない");
        Rules {
            language: self.shaping_language.clone(),
            open: c.open.clone(),
            close: c.close.clone(),
            comma: c.comma.clone(),
            stop: c.stop.clone(),
            middle: c.middle.clone(),
            exclam: c.exclam.clone(),
            small_kana: c.small_kana.clone(),
            no_start: c.no_start.clone(),
            no_end: c.no_end.clone(),
            inseparable: c.inseparable.clone(),
            exclam_space: p.exclam_space,
            middle_any_width: p.middle_any_width,
            narrow_keeps_rules: p.narrow_keeps_rules,
            trim_open_at_line_start: p.trim_open_at_line_start,
            stop_shrinks_in_line: p.stop_shrinks_in_line,
            pair_width: p.pair_width,
            latin_apostrophe: p.latin_apostrophe,
            lone_slash: p.lone_slash,
            keep_indent: self.paragraph.keep_indent,
            latin_space: [s.natural, s.minimum, s.maximum],
            center_latin_ruby: self.ruby.latin == LatinRuby::Center,
        }
    }

    /// Whether a ’ between Latin letters is part of an English word.
    pub fn latin_apostrophe(&self) -> bool {
        self.punctuation.latin_apostrophe
    }

    /// Settings for horizontal layout.
    pub fn options(&self) -> yokogumi::Options {
        yokogumi::Options { rules: self.rules.clone(), ..Default::default() }
    }

    /// Language tag used for choosing glyph shapes.
    pub fn shaping_language(&self) -> &str {
        &self.shaping_language
    }

    /// Kinsoku of manuscript paper.
    pub fn kinsoku(&self, strict: bool) -> KinsokuRules {
        let set = |s: &str| s.chars().map(String::from).collect();
        let g = &self.grid;
        KinsokuRules {
            hanging: set(&g.hanging),
            closing: set(&g.closing),
            line_start: set(&g.line_start),
            small_kana: set(&g.small_kana),
            line_end: set(&g.line_end),
            inseparable: set(&g.inseparable),
            ..if strict { KinsokuRules::strong() } else { KinsokuRules::default() }
        }
    }

    /// Tool that makes the glyphs put in the cells of vertical writing.
    pub fn cell_shaper(&self) -> pw_page::CellShaper {
        pw_page::CellShaper::new(&self.shaping_language, self.grid.vertical_forms.iter().map(|(a, b)| (*a, *b)))
    }

    /// Bullet of a list at depth `depth`.
    pub fn bullet(list: &[String], depth: u8) -> &str {
        &list[usize::from(depth).min(list.len() - 1)]
    }

    /// Number of characters for widening the diff to phrases.
    pub fn diff_expand(&self) -> usize {
        self.diff.max_expand
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The definition for Japanese is the same as the defaults of the typesetting crates (the look until
    /// now).
    #[test]
    fn japanese_is_the_default() {
        let ja = Typeset::of("ja");
        assert_eq!(**ja.rules(), Rules::default());
        assert_eq!((ja.kinsoku(false), ja.kinsoku(true)), (KinsokuRules::default(), KinsokuRules::strong()));
        assert_eq!(ja.diff_expand(), ja_diff::MAX_EXPAND);
        // The Mincho and Gothic fonts of BIZ UD and MS have no vertical glyph for "—" (U+2014)
        assert_eq!(ja.grid.vertical_forms, BTreeMap::from([('—', '―')]));
    }

    #[test]
    fn picked_by_document_language() {
        for (tag, want) in [
            ("ja", "ja"),
            ("", "ja"),
            ("zh-Hans", "zh-Hans"),
            ("zh", "zh-Hans"),
            ("zh-CN", "zh-Hans"),
            ("zh-SG", "zh-Hans"),
            ("zh-Hans-CN", "zh-Hans"),
            ("zh-Hant", "ja"),
            ("zh-TW", "ja"),
            ("en", "en"),
            ("en-US", "en"),
            ("fr", "ja"),
            ("ko-KR", "ja"),
            ("?", "ja"),
        ] {
            assert_eq!(Typeset::of(tag).language, want, "{tag}");
        }
        assert!(all().iter().enumerate().all(|(i, t)| t.index() == i));
    }

    /// The tables for horizontal writing and for manuscript paper do not miss anything that the other has
    /// (punctuation that cannot start a line).
    #[test]
    fn both_tables_agree() {
        for t in all() {
            let grid = t.kinsoku(true);
            for c in [&t.characters.close, &t.characters.comma, &t.characters.stop].iter().flat_map(|s| s.chars()).filter(|c| !"｠»".contains(*c)) {
                assert!(grid.forbids_line_start(&c.to_string()), "{} {c}", t.language);
            }
            for c in t.characters.open.chars().chain(t.characters.no_end.chars()).filter(|c| !"｟«".contains(*c)) {
                assert!(grid.forbids_line_end(&c.to_string()), "{} {c}", t.language);
            }
        }
    }
}
