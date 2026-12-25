//! The list of commands.
//!
//! Buttons, shortcuts, context menus, command search and operations from MCP all execute the same command
//! through its [`CommandId`].
//!
//! The display names (`label`) are Lenpitsu's own. The names used in Word are kept in `aliases`
//! so that command search finds them (tab names and arrangement follow Word;
//! command names are our own).
//!
//! Display names, icon characters, descriptions and aliases are in the language files (`pw-i18n`) as
//! `cmd-<tab>-<name>` (for example, `home.bold` is `cmd-home-bold`, with the attributes `.tip` and
//! `.aliases`).

use std::fmt;

/// Command ID. A "tab.name" string such as `"home.bold"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CommandId(pub &'static str);

impl fmt::Display for CommandId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// Keys (only those used in shortcuts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// A letter (written in upper case).
    Letter(char),
    /// A digit.
    Digit(u8),
    Enter,
    Equals,
    /// A function key (1 to 12).
    F(u8),
}

/// A shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

impl Shortcut {
    pub const fn ctrl(key: Key) -> Self {
        Self {
            ctrl: true,
            shift: false,
            alt: false,
            key,
        }
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        match self.key {
            Key::Letter(c) => write!(f, "{c}"),
            Key::Digit(d) => write!(f, "{d}"),
            Key::Enter => f.write_str("Enter"),
            Key::Equals => f.write_str("="),
            Key::F(n) => write!(f, "F{n}"),
        }
    }
}

/// Description of a command.
#[derive(Clone, Copy, Debug)]
pub struct CommandInfo {
    pub id: CommandId,
    pub shortcut: Option<Shortcut>,
}

impl CommandInfo {
    /// Key in the language files (`home.bold` → `cmd-home-bold`).
    pub fn key(&self) -> String {
        format!("cmd-{}", self.id.0.replace('.', "-"))
    }

    /// Display name (our own name).
    pub fn label(&self) -> String {
        pw_i18n::tr(&self.key())
    }

    /// Text shown when the mouse is over the button.
    pub fn tip(&self) -> String {
        pw_i18n::tr(&format!("{}.tip", self.key()))
    }

    /// Aliases for search (names used in Word, common wordings). Separated by `|` in the language files.
    pub fn aliases(&self) -> Vec<String> {
        pw_i18n::tr(&format!("{}.aliases", self.key()))
            .split('|')
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .collect()
    }
}

macro_rules! cmds {
    ($( $name:ident = $id:literal, $sc:expr; )*) => {
        /// Constants of command IDs.
        pub mod ids {
            use super::CommandId;
            $( pub const $name: CommandId = CommandId($id); )*
        }
        /// All commands.
        pub const COMMANDS: &[CommandInfo] = &[
            $( CommandInfo { id: ids::$name, shortcut: $sc }, )*
        ];
    };
}

const fn c(k: char) -> Option<Shortcut> {
    Some(Shortcut::ctrl(Key::Letter(k)))
}

const fn ctrl_alt_digit(d: u8) -> Option<Shortcut> {
    Some(Shortcut {
        ctrl: true,
        shift: false,
        alt: true,
        key: Key::Digit(d),
    })
}

cmds! {
    // File
    NEW = "file.new", c('N');
    OPEN = "file.open", c('O');
    SAVE = "file.save", c('S');
    SAVE_AS = "file.save_as", None;
    EXPORT_PDF = "file.export_pdf", None;
    EXPORT_DOCX = "file.export_docx", None;
    EXPORT_MD = "file.export_md", None;
    EXPORT_EPUB_FIXED = "file.export_epub_fixed", None;
    EXPORT_EPUB_REFLOW = "file.export_epub_reflow", None;
    PRINT = "file.print", c('P');
    HISTORY = "file.history", None;
    KEEP_VERSION = "file.keep_version", None;
    ABOUT = "file.about", None;

    // Home
    UNDO = "home.undo", c('Z');
    REDO = "home.redo", c('Y');
    PASTE = "home.paste", c('V');
    CUT = "home.cut", c('X');
    COPY = "home.copy", c('C');
    HOME_FONT = "home.font", None;
    BOLD = "home.bold", c('B');
    ITALIC = "home.italic", c('I');
    UNDERLINE = "home.underline", c('U');
    STRIKE = "home.strike", None;
    SUPERSCRIPT = "home.superscript", None;
    SUBSCRIPT = "home.subscript", None;
    BULLETS = "home.bullets", None;
    NUMBERING = "home.numbering", None;
    INDENT_LESS = "home.indent_less", None;
    INDENT_MORE = "home.indent_more", None;
    STYLE_BODY = "home.style_body", None;
    HEADING1 = "home.heading1", ctrl_alt_digit(1);
    HEADING2 = "home.heading2", ctrl_alt_digit(2);
    HEADING3 = "home.heading3", ctrl_alt_digit(3);
    FIND = "home.find", c('F');
    REPLACE = "home.replace", c('H');
    SELECT_ALL = "home.select_all", c('A');

    // Insert
    INSERT_TABLE = "insert.table", None;
    INSERT_IMAGE = "insert.image", None;
    INSERT_MATH = "insert.math", Some(Shortcut { ctrl: false, shift: true, alt: true, key: Key::Equals });
    INSERT_FOOTNOTE = "insert.footnote", Some(Shortcut { ctrl: true, shift: false, alt: true, key: Key::Letter('F') });
    INSERT_RUBY = "insert.ruby", None;
    INSERT_TCY = "insert.tcy", None;
    PAGE_BREAK = "insert.page_break", Some(Shortcut { ctrl: true, shift: false, alt: false, key: Key::Enter });
    INSERT_TOC = "insert.toc", None;

    // Design
    THEME = "design.theme", None;
    COLORS = "design.colors", None;
    FONTS = "design.fonts", None;
    USED_FONTS = "design.used_fonts", None;
    EDIT_STYLES = "design.edit_styles", None;

    // Layout
    PAPER = "layout.paper", None;
    MARGINS = "layout.margins", None;
    ORIENTATION = "layout.orientation", None;
    YOKOGAKI = "layout.yokogaki", None;
    GENKO = "layout.genko", None;
    GRID = "layout.grid", None;
    COLUMNS = "layout.columns", None;
    DOCUMENT_FORMAT = "layout.document_format", None;

    // Review
    ACCEPT = "review.accept", None;
    REJECT = "review.reject", None;
    PREV_PROPOSAL = "review.prev", None;
    NEXT_PROPOSAL = "review.next", None;
    ACCEPT_ALL_BUT_DELETE = "review.accept_all_but_delete", None;
    WORD_COUNT = "review.word_count", None;
    PROOFREAD = "review.proofread", Some(Shortcut { ctrl: false, shift: false, alt: false, key: Key::F(7) });
    PROOFREAD_OPTIONS = "review.proofread_options", None;

    // AI
    AI_CONNECT = "ai.connect", None;
    AI_READ_ONLY = "ai.read_only", None;
    AI_APPROVAL = "ai.approval", None;
    AI_AUTO = "ai.auto", None;
    AI_PROTECT = "ai.protect", None;
    AI_LOG = "ai.log", None;
    AI_REVERT = "ai.revert", None;

    // View
    VIEW_EDIT = "view.edit", None;
    VIEW_PAGE = "view.page", None;
    VIEW_OUTLINE = "view.outline", None;
    VIEW_PROPOSALS = "view.proposals", None;
    ZOOM_IN = "view.zoom_in", None;
    ZOOM_OUT = "view.zoom_out", None;
    ZOOM_100 = "view.zoom_100", None;
    RIBBON_COMPACT = "view.ribbon_compact", None;
    LANGUAGE = "view.language", None;
    COMMAND_SEARCH = "view.command_search", Some(Shortcut { ctrl: false, shift: false, alt: true, key: Key::Letter('Q') });
}

/// Looks up the description of a command by ID.
pub fn info(id: CommandId) -> Option<&'static CommandInfo> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// Normalizes a string for search: letters to lower case, full-width alphanumerics to half-width, katakana to
/// hiragana, spaces removed.
pub fn normalize_for_search(s: &str) -> String {
    s.chars()
        .filter_map(|c| {
            let c = match c {
                '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
                '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
                _ => c,
            };
            (!c.is_whitespace()).then(|| c.to_lowercase().next().unwrap_or(c))
        })
        .collect()
}

/// A search match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub id: CommandId,
    /// The alias, when an alias matched (`None` when the display name matched).
    pub via_alias: Option<String>,
}

/// Finds commands by name, in the order: prefix of the display name → part of the display name → prefix of an
/// alias → part of an alias.
pub fn search(query: &str) -> Vec<SearchHit> {
    let q = normalize_for_search(query);
    if q.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(u8, usize, SearchHit)> = Vec::new();
    for (i, c) in COMMANDS.iter().enumerate() {
        let label = normalize_for_search(&c.label());
        let score = if label.starts_with(&q) {
            Some((0, None))
        } else if label.contains(&q) {
            Some((1, None))
        } else {
            c.aliases().into_iter().find_map(|a| {
                let n = normalize_for_search(&a);
                if n.starts_with(&q) {
                    Some((2, Some(a)))
                } else if n.contains(&q) {
                    Some((3, Some(a)))
                } else {
                    None
                }
            })
        };
        if let Some((s, via)) = score {
            scored.push((
                s,
                i,
                SearchHit {
                    id: c.id,
                    via_alias: via,
                },
            ));
        }
    }
    scored.sort_by_key(|(s, i, _)| (*s, *i));
    scored.into_iter().map(|(_, _, h)| h).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_unique() {
        let mut v: Vec<_> = COMMANDS.iter().map(|c| c.id).collect();
        v.sort();
        let n = v.len();
        v.dedup();
        assert_eq!(v.len(), n);
    }

    #[test]
    fn shortcuts_unique() {
        let mut v: Vec<_> = COMMANDS.iter().filter_map(|c| c.shortcut).collect();
        let n = v.len();
        v.sort_by_key(|s| s.to_string());
        v.dedup();
        assert_eq!(v.len(), n);
    }

    #[test]
    fn search_by_word_name() {
        // Found by the name used in Word
        let hits = search("太字");
        assert_eq!(hits[0].id, ids::BOLD);
        assert_eq!(hits[0].via_alias.as_deref(), Some("太字"));
        // Found by our own display name
        assert_eq!(search("太く")[0].id, ids::BOLD);
        // Ignores the difference between katakana and hiragana, and between full and half width
        assert_eq!(search("ぺーすと")[0].id, ids::PASTE);
        assert_eq!(search("ＰＤＦ")[0].id, ids::EXPORT_PDF);
        assert_eq!(search("見出し 2")[0].id, ids::HEADING2);
        assert!(search("   ").is_empty());
    }

    #[test]
    fn labels_differ_from_word_names() {
        // Display names must be our own (never the names used in Word as they are), in every language
        let cat = pw_i18n::Catalog::embedded();
        for (tag, _) in pw_i18n::EMBEDDED {
            let l = cat.localizer(tag);
            for c in COMMANDS {
                let k = c.key();
                let label = l.get(&k, None);
                let aliases = l.get(&format!("{k}.aliases"), None);
                assert!(
                    !aliases.split('|').any(|a| a.trim().eq_ignore_ascii_case(&label)),
                    "{tag} {}: 表示名 {label} が別名（Word の機能名）と同じ",
                    c.id
                );
            }
        }
    }

    #[test]
    fn every_command_has_text_in_every_language() {
        let cat = pw_i18n::Catalog::embedded();
        for (tag, _) in pw_i18n::EMBEDDED {
            let keys = cat.keys(tag);
            for c in COMMANDS {
                let k = c.key();
                for want in [k.clone(), format!("{k}.tip"), format!("{k}.aliases")] {
                    assert!(keys.contains(&want), "{tag}: {want} がない");
                }
            }
        }
    }

    #[test]
    fn search_in_english_uses_word_names() {
        let cat = pw_i18n::Catalog::embedded();
        let _en = pw_i18n::override_for_thread(cat.localizer("en"));
        let hits = search("bold");
        assert_eq!(hits[0].id, ids::BOLD);
        assert_eq!(hits[0].via_alias, None);
        assert_eq!(search("Heading 2")[0].id, ids::HEADING2);
        assert_eq!(search("Heading 2")[0].via_alias.as_deref(), Some("Heading 2"));
        assert_eq!(search("paste")[0].id, ids::PASTE);
    }
}
