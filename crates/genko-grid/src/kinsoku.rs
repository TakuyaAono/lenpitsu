//! Character tables and tests for kinsoku.
//!
//! On manuscript paper with fixed cells, characters are never squeezed in; only hanging and pushing out are
//! used. The characters concerned are held in the sets of [`KinsokuRules`], and the user can add to them or
//! remove from them.

use std::collections::BTreeSet;

/// Strength of kinsoku.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KinsokuLevel {
    /// Commas, periods and brackets only.
    #[default]
    Weak,
    /// Small kana and the long vowel mark are not allowed at the start of a line either.
    Strong,
}

/// Commas and periods (not allowed at the start of a line. These hang).
pub const DEFAULT_HANGING: &str = "、。，．,.";
/// Closing brackets and so on (not allowed at the start of a line. Handled by pushing out; can hang by
/// setting).
pub const DEFAULT_CLOSING: &str = "」』）】〕〉》］｝〙〗’”)]}";
/// Other characters not allowed at the start of a line (middle dots, exclamation marks, iteration marks and
/// so on).
pub const DEFAULT_LINE_START: &str = "・：；！？ヽヾゝゞ々〻:;!?";
/// Small kana and the long vowel mark (not allowed at the start of a line, only for `Strong`).
pub const DEFAULT_SMALL_KANA: &str =
    "ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿーｧｨｩｪｫｯｬｭｮｰ";
/// Not allowed at the end of a line (opening brackets).
pub const DEFAULT_LINE_END: &str = "「『（【〔〈《［｛〘〖‘“([{";
/// Inseparable symbols (two of the same in a row form one pair).
pub const DEFAULT_INSEPARABLE: &str = "―—…‥";

/// Kinsoku settings. Every set holds strings of one grapheme cluster each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KinsokuRules {
    pub level: KinsokuLevel,
    /// Characters that hang on the previous line when they would start a line (or share its last cell if
    /// `burasage = false`).
    pub hanging: BTreeSet<String>,
    /// Closing brackets not allowed at the start of a line.
    pub closing: BTreeSet<String>,
    /// Whether closing brackets hang too.
    pub hang_closing: bool,
    /// Others not allowed at the start of a line.
    pub line_start: BTreeSet<String>,
    /// Small kana and the long vowel mark. Not allowed at the start of a line only when `level == Strong`.
    pub small_kana: BTreeSet<String>,
    /// Not allowed at the end of a line.
    pub line_end: BTreeSet<String>,
    /// Symbols not split when two come in a row.
    pub inseparable: BTreeSet<String>,
    /// Upper limit on the characters pushed out to the next line. Beyond it, kinsoku is broken and a warning
    /// is issued.
    pub max_push_out: usize,
}

fn set(chars: &str) -> BTreeSet<String> {
    chars.chars().map(String::from).collect()
}

impl Default for KinsokuRules {
    fn default() -> Self {
        Self {
            level: KinsokuLevel::Weak,
            hanging: set(DEFAULT_HANGING),
            closing: set(DEFAULT_CLOSING),
            hang_closing: false,
            line_start: set(DEFAULT_LINE_START),
            small_kana: set(DEFAULT_SMALL_KANA),
            line_end: set(DEFAULT_LINE_END),
            inseparable: set(DEFAULT_INSEPARABLE),
            max_push_out: 3,
        }
    }
}

impl KinsokuRules {
    /// Defaults for strong kinsoku.
    pub fn strong() -> Self {
        Self { level: KinsokuLevel::Strong, ..Self::default() }
    }

    /// Whether the character hangs (or shares the last cell).
    pub fn is_hangable(&self, g: &str) -> bool {
        self.hanging.contains(g) || (self.hang_closing && self.closing.contains(g))
    }

    /// Whether the character cannot start a line.
    pub fn forbids_line_start(&self, g: &str) -> bool {
        self.hanging.contains(g)
            || self.closing.contains(g)
            || self.line_start.contains(g)
            || (self.level == KinsokuLevel::Strong && self.small_kana.contains(g))
    }

    /// Whether the character cannot end a line.
    pub fn forbids_line_end(&self, g: &str) -> bool {
        self.line_end.contains(g)
    }
}
