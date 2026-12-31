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

/// The typesetting rules that differ by language. `Default` is Japanese.
#[derive(Debug, Clone, PartialEq)]
pub struct Rules {
    /// Language passed to shaping (BCP 47). In some fonts the same Chinese character has a different shape in
    /// each language.
    pub language: String,
    // Character classes. Those written first have priority
    pub open: String,
    pub close: String,
    pub comma: String,
    pub stop: String,
    pub middle: String,
    pub exclam: String,
    pub small_kana: String,
    pub no_start: String,
    /// Characters that cannot end a line (besides opening brackets). Characters also in `no_start` follow
    /// both.
    pub no_end: String,
    pub inseparable: String,
    /// Handles ？ and ！ as "half em + space after" too.
    pub exclam_space: bool,
    /// Places middle dots at the center of half an em whatever the width of the glyph (without space around).
    pub middle_any_width: bool,
    /// Treats punctuation that is not full width as the same class as full width. If false, it is set as
    /// ordinary symbols (kinsoku at line starts and ends is kept).
    pub narrow_keeps_rules: bool,
    /// Drops the space before an opening bracket at the start of a line.
    pub trim_open_at_line_start: bool,
    /// Tightens the space after a full stop in the middle of a line.
    pub stop_shrinks_in_line: bool,
    /// Width of a pair of inseparable characters (em). The glyphs are placed at its center. 0 keeps the
    /// glyphs as they are.
    pub pair_width: f32,
    /// Makes every `’` between Latin letters or spaces part of an English word. If false, only those for
    /// which [`apostrophes`] is true.
    pub latin_apostrophe: bool,
    /// No space around a `/` between Chinese characters, and it is not put at the start or end of a line.
    pub lone_slash: bool,
    /// Full-width spaces at the start of a line are not stretched by justification.
    pub keep_indent: bool,
    /// Between Japanese characters and Latin text (em). Natural amount, when shrunk, when stretched.
    pub latin_space: [f32; 3],
    /// Ruby of Latin letters only is centered on the base characters without character spacing, with a space
    /// between it and the neighboring reading.
    pub center_latin_ruby: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            language: "ja".into(),
            open: "「『（［｛〈《【〔〘〖‘“｟«".into(),
            close: "」』）］｝〉》】〕〙〗’”｠»".into(),
            comma: "、，".into(),
            stop: "。．".into(),
            middle: "・：；".into(),
            exclam: "？！‼⁇⁈⁉".into(),
            small_kana: "ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿー".into(),
            no_start: "ヽヾゝゞ々〻‐゠–〜～".into(),
            no_end: String::new(),
            inseparable: "―—…‥".into(),
            exclam_space: false,
            middle_any_width: false,
            narrow_keeps_rules: false,
            trim_open_at_line_start: false,
            stop_shrinks_in_line: false,
            pair_width: 0.0,
            latin_apostrophe: false,
            lone_slash: false,
            keep_indent: false,
            latin_space: [0.25, 0.125, 0.5],
            center_latin_ruby: false,
        }
    }
}

/// The class of a character, and the kinsoku it has besides the class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Kind {
    pub class: Class,
    pub no_start: bool,
    pub no_end: bool,
}

/// Full-width symbols written with numbers or characters (％ ／ and currencies).
fn is_sign(c: char) -> bool {
    matches!(c, '％' | '／' | '＄' | '￡' | '￥')
}

impl Rules {
    /// Class of one character (the first code point of a grapheme). The caller joins Latin characters and
    /// spaces into words.
    pub fn classify(&self, c: char) -> Class {
        if c == ' ' || c == '\t' {
            Class::Space
        } else if c == OBJECT {
            Class::Object
        } else if self.open.contains(c) {
            Class::Open
        } else if self.close.contains(c) {
            Class::Close
        } else if self.comma.contains(c) {
            Class::Comma
        } else if self.stop.contains(c) {
            Class::Stop
        } else if self.middle.contains(c) {
            Class::Middle
        } else if self.exclam.contains(c) {
            // Same width and space as a comma, so handled in the same way
            if self.exclam_space && matches!(c, '？' | '！') { Class::Comma } else { Class::Exclam }
        } else if self.small_kana.contains(c) {
            Class::SmallKana
        } else if is_sign(c) && (self.no_start.contains(c) || self.no_end.contains(c)) {
            // No space between it and a number
            Class::FullSymbol
        } else if self.no_start.contains(c) {
            Class::NoStart
        } else if self.inseparable.contains(c) {
            Class::Inseparable
        } else if !is_cjk_range(c as u32) {
            Class::Latin
        } else if c == '\u{3000}' || is_symbol(c as u32) {
            Class::FullSymbol
        } else {
            Class::Ideographic
        }
    }

    /// Classes of a run of characters. Those that depend on the characters around them are decided here.
    pub(crate) fn kinds(&self, text: &[(usize, &str)]) -> Vec<Kind> {
        let first = |i: usize| text.get(i).and_then(|g| g.1.chars().next());
        let plain: Vec<Class> = (0..text.len()).map(|i| self.classify(first(i).unwrap_or(' '))).collect();
        let class = |i: Option<usize>| i.and_then(|i| plain.get(i).copied());
        let in_words = apostrophes(text.iter().map(|g| g.1));
        (0..text.len())
            .map(|i| {
                let c = first(i).unwrap_or(' ');
                let mut k = Kind { class: plain[i], no_start: self.no_start.contains(c), no_end: self.no_end.contains(c) };
                let (before, after) = (class(i.checked_sub(1)), class(Some(i + 1)));
                if in_words.contains(&i) || (self.latin_apostrophe && c == '’' && (before, after) == (Some(Class::Latin), Some(Class::Latin))) {
                    k = Kind { class: Class::Latin, no_start: false, no_end: false };
                } else if self.lone_slash && c == '/' && [before, after].iter().all(|x| x.is_some_and(Class::is_cjk_letter)) {
                    k = Kind { class: Class::NoStart, no_start: true, no_end: true };
                } else if self.pair_width > 0.0 && c == '—' && first(i + 1) != Some(c) && (i == 0 || first(i - 1) != Some(c)) {
                    // A single one is a connecting mark
                    k.class = Class::NoStart;
                }
                k
            })
            .collect()
    }
}

/// The indexes of each `’` that is part of an English word (don’t, students’, ’n’), not a closing quotation
/// mark. `text` is one character per item.
pub fn apostrophes<'a>(text: impl IntoIterator<Item = &'a str>) -> Vec<usize> {
    let chars: Vec<char> = text.into_iter().map(|g| g.chars().next().unwrap_or(' ')).collect();
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric() && !is_cjk_range(*c as u32));
    // There is a ‘ before it that is not closed yet
    let mut open = false;
    // As in "‘the students’ books’", a ’ taken for a closing quotation mark may be a plural possessive
    let mut early = false;
    let mut out = Vec::new();
    for (i, c) in chars.iter().enumerate() {
        if *c == '‘' {
            open = true;
            early = false;
        }
        if *c != '’' {
            continue;
        }
        let (before, after) = (i.checked_sub(1).and_then(|p| chars.get(p)), chars.get(i + 1));
        // Digits right after a quotation mark may be a footnote number
        let edge = before.is_none_or(|c| !"。、．，」』）］｝〉》】〕〙〗”’".contains(*c));
        let goes_on = after.is_some_and(|c| *c == ' ') && word(chars.get(i + 2));
        if early && !goes_on && !word(after) {
            early = false;
        } else if word(before) && after.is_some_and(|c| c.is_alphabetic()) && word(after) || !open && (word(before) || edge && word(after)) {
            out.push(i);
        } else {
            early = open && goes_on && before.is_some_and(|c| *c == 's');
            open = false;
        }
    }
    out
}

/// Whether it is in the range of full-width or Japanese characters. Whatever is not in it is treated as
/// Latin.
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

#[cfg(test)]
mod tests {
    #[test]
    fn which_quotes_are_apostrophes() {
        for (text, want) in [
            ("don’t", vec![3]),
            ("’90s’の", vec![0, 4]),
            ("‘yes’ to", vec![]),
            ("‘yes’1。", vec![]),
            ("‘don’t’ と’", vec![4]),
            ("走’了", vec![]),
            ("（’90s）と“’90s”と漢字’90s", vec![1, 8, 16]),
            ("‘the students’ books’ と", vec![]),
            ("‘yes’ to the students’ books", vec![21]),
            ("‘a’。’1", vec![]),
        ] {
            let chars: Vec<String> = text.chars().map(String::from).collect();
            assert_eq!(super::apostrophes(chars.iter().map(String::as_str)), want, "{text}");
        }
    }
}
