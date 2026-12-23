//! Pictures to include in exported files. The same picture is included only once, and both versions use the
//! same file.

use pw_model::{Document, ImageData};
use sha2::{Digest, Sha256};

/// Location in the EPUB.
pub(crate) const DIR: &str = "shared/images/";

/// Pictures and file names.
#[derive(Clone, Debug, Default)]
pub struct Images {
    files: Vec<(ImageData, String)>,
}

impl Images {
    /// Pictures used in the document (in order of appearance, no duplicates).
    pub fn of(doc: &Document) -> Self {
        Self::avoiding(doc, |_, _| false)
    }

    /// The same, avoiding names for which `used` (name and picture) returns true (when the destination has a
    /// file of the same name with different contents).
    pub fn avoiding(doc: &Document, used: impl Fn(&str, &ImageData) -> bool) -> Self {
        let mut out = Self::default();
        for p in doc.blocks().iter().filter_map(|b| b.picture()) {
            if out.name(&p.image).is_none() {
                let name = out.new_name(&p.image, &used);
                out.files.push((p.image.clone(), name));
            }
        }
        out
    }

    /// If the original name is alphanumeric only, use it as it is (other characters are avoided, since some
    /// devices cannot read them).
    fn new_name(&self, i: &ImageData, used: impl Fn(&str, &ImageData) -> bool) -> String {
        let ext = extension(i);
        let stem = i.name().rsplit_once('.').map_or(i.name(), |n| n.0);
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
        let base = if !stem.is_empty() && stem.len() <= 60 && stem.chars().all(plain) { stem.to_string() } else { "image".into() };
        let taken = |n: &str| self.files.iter().any(|f| f.1.eq_ignore_ascii_case(n)) || used(n, i);
        let first = if base == "image" { format!("image-1.{ext}") } else { format!("{base}.{ext}") };
        std::iter::once(first).chain((2..).map(|k| format!("{base}-{k}.{ext}"))).find(|n| !taken(n)).expect("名前はいくらでも作れる")
    }

    /// File name.
    pub fn name(&self, i: &ImageData) -> Option<&str> {
        self.files.iter().find(|f| f.0 == *i).map(|f| f.1.as_str())
    }

    /// Those with contents (excluding pictures not found in the opened document).
    pub fn files(&self) -> impl Iterator<Item = (&ImageData, &str)> {
        self.files.iter().filter(|f| !f.0.bytes().is_empty()).map(|f| (&f.0, f.1.as_str()))
    }

    /// The target written in XHTML. `up` is the `../` up to the level with the location. Pictures on the
    /// internet keep their original target.
    pub(crate) fn href(&self, i: &ImageData, up: &str) -> String {
        if i.name().contains("://") {
            return i.name().to_string();
        }
        format!("{up}{DIR}{}", self.name(i).unwrap_or_default())
    }
}

fn extension(i: &ImageData) -> String {
    if let Some(f) = pw_image::Format::of(i.bytes()) {
        return f.extension().into();
    }
    let own = i.name().rsplit_once('.').map(|n| n.1.to_ascii_lowercase());
    own.filter(|e| (1..=5).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or_else(|| "img".into())
}

/// Digest of the contents (for checking whether the text changed).
pub(crate) fn digest(i: &ImageData) -> &str {
    i.digest(|b| Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect())
}

/// Number of pictures that cannot be shown.
pub fn unshown(doc: &Document) -> usize {
    doc.blocks().iter().filter_map(|b| b.picture()).filter(|p| p.image.size().is_none()).count()
}

/// Makes a picture for the document from its name (with the file type) and contents. The contents do not
/// change.
pub fn image_data(name: &str, media_type: Option<&str>, bytes: Vec<u8>) -> ImageData {
    let size = pw_image::probe(&bytes).ok();
    let media = match (pw_image::Format::of(&bytes), media_type) {
        (Some(f), _) => f.media_type(),
        (None, Some(m)) => m,
        (None, None) if name.to_ascii_lowercase().ends_with(".svg") => "image/svg+xml",
        (None, None) => "application/octet-stream",
    };
    ImageData::new(name, media, bytes, size)
}
