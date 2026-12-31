//! The look of a document: the theme, the color set, and the form of headings and paragraphs.
//!
//! A document where nothing was chosen has `None` (standard) and is shown with the look it always had. A
//! document where one was chosen holds not only the name of the theme but all the values, so that changing
//! the values of a theme in a later version does not change the look of earlier documents.

/// The look. Sizes and spaces are ratios to the size of the body text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    /// The name of the theme ([`Look::THEMES`]). Even with an unknown name, its values are used if there are
    /// any.
    pub theme: String,
    pub colors: Colors,
    /// When the heading font is "Automatic", uses the font of the text.
    pub body_heading: bool,
    /// The space between paragraphs of the text (in steps of 0.1 of a character).
    pub gap: u16,
    /// Large, medium and small headings.
    pub heads: [Head; 3],
}

/// The form of a heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Head {
    /// The size compared to the text (%).
    pub size: u16,
    pub bold: bool,
    pub color: Tone,
    /// The space before and after (in steps of 0.1 of a character).
    pub before: u16,
    pub after: u16,
    pub center: bool,
}

/// The color used for the heading.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tone {
    #[default]
    Black,
    Dark,
    Light,
}

/// A color set (red, green, blue).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Colors {
    /// The name ([`Colors::NAMES`]).
    pub name: String,
    pub dark: [u8; 3],
    pub light: [u8; 3],
    /// The lines of tables.
    pub line: [u8; 3],
    /// The background of table headings.
    pub ground: [u8; 3],
}

impl Default for Colors {
    fn default() -> Self {
        Self::named("black").expect("黒だけ")
    }
}

impl Colors {
    pub const NAMES: [&str; 6] = ["black", "indigo", "green", "crimson", "brown", "purple"];

    pub fn named(name: &str) -> Option<Self> {
        let c = |v: u32| [(v >> 16) as u8, (v >> 8) as u8, v as u8];
        let (dark, light, line, ground) = match name {
            "black" => (0, 0, 0x8A867C, 0xF0EEE8),
            "indigo" => (0x1F3A6E, 0x3E5C96, 0x8492AE, 0xE9EEF6),
            "green" => (0x1E5A3C, 0x3A7356, 0x7C9A8A, 0xE8F1EC),
            "crimson" => (0x7E2436, 0x9C4354, 0xB08C93, 0xF6EAEC),
            "brown" => (0x6A4320, 0x86603A, 0x9F8B74, 0xF4EEE6),
            "purple" => (0x553078, 0x73509A, 0x9A8BAB, 0xF0EBF5),
            _ => return None,
        };
        Some(Self { name: name.into(), dark: c(dark), light: c(light), line: c(line), ground: c(ground) })
    }

    /// Stays black even if a color is chosen for headings.
    pub fn is_black(&self) -> bool {
        self.dark == [0; 3] && self.light == [0; 3]
    }
}

impl Default for Look {
    /// Standard (the look it always had).
    fn default() -> Self {
        let h = |size, before, after| Head { size, bold: true, color: Tone::Black, before, after, center: false };
        Self { theme: "standard".into(), colors: Colors::default(), body_heading: false, gap: 4, heads: [h(160, 12, 10), h(130, 10, 6), h(110, 8, 4)] }
    }
}

impl Look {
    pub const THEMES: [&str; 5] = ["standard", "report", "letter", "novel", "large"];
    /// The ranges that can be chosen.
    pub const SIZES: std::ops::RangeInclusive<u16> = 80..=300;
    pub const SPACES: std::ops::RangeInclusive<u16> = 0..=60;
    pub const GAPS: std::ops::RangeInclusive<u16> = 0..=30;

    /// The initial form of the theme.
    pub fn themed(name: &str) -> Option<Self> {
        let std = Self::default();
        let head = |size, bold, before, after| Head { size, bold, color: Tone::Black, before, after, center: false };
        let (gap, heads) = match name {
            "standard" => (std.gap, std.heads),
            "report" => {
                let tone = |h: Head, color| Head { color, ..h };
                (5, [tone(head(160, true, 18, 10), Tone::Dark), tone(head(130, true, 14, 6), Tone::Dark), tone(head(110, true, 10, 4), Tone::Light)])
            }
            "letter" => (6, [Head { center: true, ..head(130, false, 10, 14) }, head(115, false, 10, 6), head(100, true, 8, 4)]),
            "novel" => (0, [head(150, false, 30, 24), head(120, false, 18, 10), head(100, true, 10, 6)]),
            "large" => (5, [head(150, true, 12, 8), head(125, true, 10, 6), head(110, true, 8, 4)]),
            _ => return None,
        };
        let colors = Colors::named(if name == "report" { "indigo" } else { "black" })?;
        Some(Self { theme: name.into(), colors, body_heading: matches!(name, "letter" | "novel"), gap, heads })
    }

    /// Brings it into the ranges that can be chosen. `None` if the form is the same as standard.
    pub fn normalized(mut self) -> Option<Self> {
        let within = |v: u16, r: std::ops::RangeInclusive<u16>| v.clamp(*r.start(), *r.end());
        self.gap = within(self.gap, Self::GAPS);
        for h in &mut self.heads {
            h.size = within(h.size, Self::SIZES);
            h.before = within(h.before, Self::SPACES);
            h.after = within(h.after, Self::SPACES);
        }
        let std = Self::default();
        let same = Self { theme: std.theme.clone(), ..self.clone() };
        // The assignment is kept even without a color (used when a color is chosen later)
        (same != std).then_some(self)
    }

    /// The form of a heading of `level` (1 to 6). Those deeper than a small heading are the same as a small
    /// heading.
    pub fn head(&self, level: u8) -> &Head {
        &self.heads[usize::from(level.clamp(1, 3)) - 1]
    }

    /// The color of a heading.
    pub fn color(&self, level: u8) -> [u8; 3] {
        match self.head(level).color {
            Tone::Black => [0; 3],
            Tone::Dark => self.colors.dark,
            Tone::Light => self.colors.light,
        }
    }

    /// Changes the color set. If all headings are black, the large and medium ones get the dark color and the
    /// small one the light color (so that choosing never changes nothing).
    pub fn with_colors(mut self, colors: Colors) -> Self {
        if !colors.is_black() && self.heads.iter().all(|h| h.color == Tone::Black) {
            for (h, t) in self.heads.iter_mut().zip([Tone::Dark, Tone::Dark, Tone::Light]) {
                h.color = t;
            }
        }
        self.colors = colors;
        self
    }

    /// The initial form of the current theme with the current colors. The standard form if the theme is
    /// unknown.
    pub fn as_themed(&self) -> Self {
        let l = Self::themed(&self.theme).unwrap_or_default().with_colors(self.colors.clone());
        Self { theme: self.theme.clone(), body_heading: self.body_heading, ..l }
    }

    /// What was changed by hand from the form of the theme (0 is the text, 1 to 3 are large, medium and small
    /// headings).
    pub fn restyled(&self, which: usize) -> bool {
        let std = self.as_themed();
        let Some(i) = which.checked_sub(1) else { return self.gap != std.gap };
        let (a, b) = (self.heads[i], std.heads[i]);
        // When it is only black, the look is the same whichever color is assigned
        a != Head { color: if self.colors.is_black() { a.color } else { b.color }, ..b }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_is_none() {
        assert_eq!(Look::default().normalized(), None);
        assert_eq!(Look::themed("standard").unwrap().normalized(), None);
        for t in &Look::THEMES[1..] {
            let l = Look::themed(t).unwrap();
            assert_eq!(l.clone().normalized(), Some(l));
        }
        // Going back to the same form by hand from another theme is standard too
        assert_eq!(Look { theme: "report".into(), ..Look::default() }.normalized(), None);
        assert_eq!(Look::themed("ない"), None);
    }

    #[test]
    fn values_stay_in_range() {
        let mut l = Look { gap: 99, ..Look::default() };
        l.heads[0].size = 9999;
        l.heads[2].size = 0;
        l.heads[1].before = 999;
        let l = l.normalized().unwrap();
        assert_eq!((l.gap, l.heads[0].size, l.heads[2].size, l.heads[1].before), (30, 300, 80, 60));
        assert_eq!(l.head(6), &l.heads[2]);
    }

    /// On white paper, the dark color is at least 8:1 and the light color at least 5.5:1.
    #[test]
    fn colors_are_readable() {
        let part = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        let ratio = |c: [u8; 3]| 1.05 / (0.2126 * part(c[0]) + 0.7152 * part(c[1]) + 0.0722 * part(c[2]) + 0.05);
        for n in Colors::NAMES {
            let c = Colors::named(n).unwrap();
            assert!(ratio(c.dark) >= 8.0 && ratio(c.light) >= 5.5, "{n} {} {}", ratio(c.dark), ratio(c.light));
        }
    }

    #[test]
    fn choosing_colors_shows_on_headings() {
        let l = Look::default().with_colors(Colors::named("green").unwrap());
        assert_eq!(l.heads.map(|h| h.color), [Tone::Dark, Tone::Dark, Tone::Light]);
        assert_eq!(l.color(1), [0x1E, 0x5A, 0x3C]);
        // Choosing black keeps the assignment, and the next color goes to the same places
        let mut l = l.with_colors(Colors::default());
        assert_eq!((l.color(1), l.heads[0].color), ([0; 3], Tone::Dark));
        l.heads[1].color = Tone::Black;
        assert_eq!(l.with_colors(Colors::named("brown").unwrap()).heads.map(|h| h.color), [Tone::Dark, Tone::Black, Tone::Light]);
    }
}
