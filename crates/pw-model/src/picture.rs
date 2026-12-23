//! Picture paragraphs. One picture is one block ([`crate::BlockKind::Picture`]), with its contents held in
//! the attributes.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock};

/// Data of a picture. The contents never change, and copies refer to the same thing (it takes no extra space
/// however often it is in the undo history).
#[derive(Clone)]
pub struct ImageData(Arc<Inner>);

struct Inner {
    name: String,
    media_type: String,
    bytes: Vec<u8>,
    size: Option<(u32, u32)>,
    digest: OnceLock<String>,
}

impl ImageData {
    /// `size` is the pixel size when shown according to the orientation. `None` for a picture that cannot be
    /// shown.
    pub fn new(name: impl Into<String>, media_type: impl Into<String>, bytes: Vec<u8>, size: Option<(u32, u32)>) -> Self {
        let size = size.filter(|s| s.0 > 0 && s.1 > 0);
        Self(Arc::new(Inner { name: name.into(), media_type: media_type.into(), bytes, size, digest: OnceLock::new() }))
    }

    /// Name of the original file (without the folder).
    pub fn name(&self) -> &str {
        &self.0.name
    }

    pub fn media_type(&self) -> &str {
        &self.0.media_type
    }

    /// Contents of the file. Empty for pictures not found in the opened document.
    pub fn bytes(&self) -> &[u8] {
        &self.0.bytes
    }

    /// Pixel size when shown. `None` for a picture that cannot be shown.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.0.size
    }

    /// Height ÷ width. For a picture that cannot be shown, 9:16 as the shape of the frame.
    pub fn ratio(&self) -> f32 {
        self.size().map_or(9.0 / 16.0, |(w, h)| h as f32 / w as f32)
    }

    /// Whether both refer to the same data (the contents are not compared).
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// A number that tells this data apart (valid only while the data exists).
    pub fn key(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    /// Digest of the contents. Computed with `f` on the first call and remembered.
    pub fn digest(&self, f: impl FnOnce(&[u8]) -> String) -> &str {
        self.0.digest.get_or_init(|| f(&self.0.bytes))
    }
}

impl PartialEq for ImageData {
    fn eq(&self, o: &Self) -> bool {
        self.same(o) || (self.0.name == o.0.name && self.0.media_type == o.0.media_type && self.0.bytes == o.0.bytes)
    }
}

impl Eq for ImageData {}

impl Hash for ImageData {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.0.name.hash(h);
        self.0.bytes.len().hash(h);
    }
}

impl fmt::Debug for ImageData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ImageData({:?}, {} バイト, {:?})", self.0.name, self.0.bytes.len(), self.0.size)
    }
}

/// Contents of a picture paragraph.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Picture {
    pub image: ImageData,
    /// Ratio to the width of the text (in units of 0.1 %).
    pub width: u16,
    /// Description (alternative text). Contains no line breaks.
    pub alt: String,
    /// A decorative picture, so no description is needed.
    pub decorative: bool,
}

impl Picture {
    /// Lower and upper limits of the width (in units of 0.1 %).
    pub const MIN_WIDTH: u16 = 50;
    pub const MAX_WIDTH: u16 = 1000;

    pub fn new(image: ImageData, width: u16) -> Self {
        Self { image, width: Self::clamp_width(width), alt: String::new(), decorative: false }
    }

    pub fn clamp_width(w: u16) -> u16 {
        w.clamp(Self::MIN_WIDTH, Self::MAX_WIDTH)
    }

    /// Initial width (in units of 0.1 %). The size at 96 pixels per inch, no wider than the text, with a
    /// height of up to 70% of the text area. `area` is the width and height of the text area (pt).
    pub fn initial_width(image: &ImageData, area: (f32, f32)) -> u16 {
        let Some((w, _)) = image.size() else { return 600 };
        let natural = w as f32 * 72.0 / 96.0 / area.0.max(1.0);
        let tall = area.1 * 0.7 / (area.0.max(1.0) * image.ratio());
        Self::clamp_width((natural.min(tall).min(1.0) * 1000.0).floor() as u16)
    }

    /// Whether it prints coarser than 150 pixels per inch when the text width is `measure` (pt).
    pub fn is_coarse(&self, measure: f32) -> bool {
        let inches = measure * f32::from(self.width) / 1000.0 / 72.0;
        self.image.size().is_some_and(|(w, _)| w as f32 / inches.max(0.01) < 150.0)
    }

    /// Puts text into a form usable as a description (runs of whitespace such as line breaks become one
    /// space).
    pub fn clean_alt(s: &str) -> String {
        crate::block::strip_newlines(&s.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    /// Writes the description. Once written, the decorative flag is cleared.
    pub fn with_alt(&self, alt: &str) -> Self {
        let alt = Self::clean_alt(alt);
        Self { decorative: self.decorative && alt.is_empty(), alt, ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_width_follows_the_dots() {
        let img = |w, h| ImageData::new("a.png", "image/png", vec![1], Some((w, h)));
        // Text width 300pt = 400 pixels
        assert_eq!(Picture::initial_width(&img(200, 100), (300.0, 500.0)), 500);
        assert_eq!(Picture::initial_width(&img(4000, 1000), (300.0, 500.0)), 1000);
        // If tall, the width at which the height fits in 350pt
        assert_eq!(Picture::initial_width(&img(1000, 3500), (300.0, 500.0)), 333);
        assert_eq!(Picture::initial_width(&img(1, 1), (300.0, 500.0)), Picture::MIN_WIDTH);
        assert!(Picture::new(img(400, 100), 1000).is_coarse(300.0));
        assert!(!Picture::new(img(400, 100), 600).is_coarse(300.0));
    }

    #[test]
    fn descriptions_are_one_line() {
        let p = Picture { decorative: true, ..Picture::new(ImageData::new("a.png", "image/png", vec![], None), 500) };
        assert_eq!(p.with_alt(" 窓\r\n本棚 ").alt, "窓 本棚");
        assert!(!p.with_alt("窓").decorative && p.with_alt("").decorative);
    }
}
