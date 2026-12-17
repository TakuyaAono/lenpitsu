//! Classification of characters (a simplified version of the character classes of jlreq) and kinsoku
//! decisions.

/// Character class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Opening brackets (cl-01). Half-em character with half an em of space before it. Must not end a line.
    Open,
    /// Closing brackets (cl-02). Half-em character with half an em of space after it. Must not start a line.
    Close,
    /// Commas (cl-07). Treated the same as closing brackets.
    Comma,
    /// Full stops (cl-06). The half em of space after them is not shrunk within a line.
    Stop,
    /// Middle dots (cl-05). Half-em character with a quarter em of space before and after it. Must not start
    /// a line.
    Middle,
    /// Dividing punctuation (cl-04: ？！). Full width without space. Must not start a line.
    Exclam,
    /// Japanese characters that must not start a line (part of cl-03, iteration marks, small kana and
    /// prolonged sound marks of cl-11). Must not start a line only with `strict`. Iteration marks and hyphens
    /// must never start a line.
    SmallKana,
    /// Japanese characters that must never start a line (iteration marks, hyphens).
    NoStart,
    /// Must not be split (―― …… ‥‥ as one unit).
    Inseparable,
    /// Kanji, kana and so on (ordinary full-width characters).
    Ideographic,
    /// Full-width symbols (→ ※ 〒 ○ and so on) and the full-width space. Set at 1em as Japanese characters,
    /// but without spacing next to Latin text.
    FullSymbol,
    /// Latin text (handled by word).
    Latin,
    /// Space between Latin words.
    Space,
    /// Something placed in a line (math and so on). Spacing around it is the same as for Latin text.
    /// Expressed as U+FFFC in the text.
    Object,
}

impl Class {
    /// Classes that use the model of punctuation spacing (half-em character + space).
    pub fn is_punct(self) -> bool {
        matches!(self, Class::Open | Class::Close | Class::Comma | Class::Stop | Class::Middle)
    }

    /// Classes with space on the closing side.
    pub fn is_closing(self) -> bool {
        matches!(self, Class::Close | Class::Comma | Class::Stop)
    }

    /// Japanese characters (those that get spacing next to Latin text). Does not include brackets, commas,
    /// full stops, middle dots and dividing punctuation.
    pub fn is_cjk_letter(self) -> bool {
        matches!(self, Class::Ideographic | Class::SmallKana | Class::NoStart | Class::Inseparable)
    }
}

/// The character that marks the position of something in a line ([`crate::InlineObject`]).
pub const OBJECT: char = '\u{FFFC}';

const OPEN: &str = "「『（［｛〈《【〔〘〖‘“｟«";
const CLOSE: &str = "」』）］｝〉》】〕〙〗’”｠»";
const COMMA: &str = "、，";
const STOP: &str = "。．";
const MIDDLE: &str = "・：；";
const EXCLAM: &str = "？！‼⁇⁈⁉";
const SMALL_KANA: &str = "ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿー";
const NO_START: &str = "ヽヾゝゞ々〻‐゠–〜～";
const INSEPARABLE: &str = "―…‥";

/// Whether the character is treated as Latin text (becomes part of a Latin word).
pub fn is_latin_char(c: char) -> bool {
    if c == ' ' || c == '\t' || c == OBJECT {
        return false;
    }
    // Everything outside the ranges of full-width and Japanese characters is Latin text
    let u = c as u32;
    !(is_cjk_range(u) || OPEN.contains(c) || CLOSE.contains(c) || COMMA.contains(c) || STOP.contains(c))
}

fn is_cjk_range(u: u32) -> bool {
    matches!(u,
        0x1100..=0x11FF       // Hangul Jamo
        | 0x2010..=0x2027     // Part of General Punctuation (―, …, ‥ and so on)
        | 0x203B              // ※
        | 0x2190..=0x21FF     // Arrows
        | 0x2460..=0x24FF     // Circled numbers
        | 0x2500..=0x257F     // Box drawing
        | 0x25A0..=0x27BF     // Shapes and other symbols
        | 0x2E80..=0x2FFF     // Radicals
        | 0x3000..=0x30FF     // Japanese symbols and kana
        | 0x3100..=0x9FFF     // Bopomofo and kanji
        | 0xA960..=0xA97F
        | 0xAC00..=0xD7FF     // Hangul
        | 0xF900..=0xFAFF     // Compatibility ideographs
        | 0xFE30..=0xFE4F     // CJK compatibility forms
        | 0xFF00..=0xFF60     // Full-width alphanumerics and symbols
        | 0xFFE0..=0xFFE6
        | 0x1F000..=0x1FAFF   // Emoji (treated as full width)
        | 0x20000..=0x3FFFF) // Extended kanji
}

fn is_symbol(u: u32) -> bool {
    matches!(u, 0x203B | 0x2190..=0x21FF | 0x2460..=0x24FF | 0x2500..=0x257F | 0x25A0..=0x27BF | 0x3012 | 0x3020)
}

/// Class of one character (the first code point of a grapheme). The caller joins Latin characters and spaces
/// into words.
pub fn classify(c: char) -> Class {
    if c == ' ' || c == '\t' {
        Class::Space
    } else if c == OBJECT {
        Class::Object
    } else if OPEN.contains(c) {
        Class::Open
    } else if CLOSE.contains(c) {
        Class::Close
    } else if COMMA.contains(c) {
        Class::Comma
    } else if STOP.contains(c) {
        Class::Stop
    } else if MIDDLE.contains(c) {
        Class::Middle
    } else if EXCLAM.contains(c) {
        Class::Exclam
    } else if SMALL_KANA.contains(c) {
        Class::SmallKana
    } else if NO_START.contains(c) {
        Class::NoStart
    } else if INSEPARABLE.contains(c) {
        Class::Inseparable
    } else if is_latin_char(c) {
        Class::Latin
    } else if c == '\u{3000}' || is_symbol(c as u32) {
        Class::FullSymbol
    } else {
        Class::Ideographic
    }
}

/// Whether it must not start a line.
pub fn forbids_line_start(c: Class, strict: bool) -> bool {
    match c {
        Class::Close | Class::Comma | Class::Stop | Class::Middle | Class::Exclam | Class::NoStart => true,
        Class::SmallKana => strict,
        _ => false,
    }
}

/// Whether it must not end a line.
pub fn forbids_line_end(c: Class) -> bool {
    c == Class::Open
}
