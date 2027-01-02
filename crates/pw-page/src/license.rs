//! Whether a font may be embedded in documents (`fsType` of the `OS/2` table), and the license text written
//! in the font.

use skrifa::raw::TableProvider;
use skrifa::string::StringId;

use crate::Face;

/// Whether it may be embedded in documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Embedding {
    /// May be embedded in editable documents (EPUB by Lenpitsu).
    pub epub: bool,
    /// May be embedded in PDF.
    pub pdf: bool,
    /// Extracting only the characters in use is allowed (if false, embed the whole font).
    pub subset: bool,
    /// Must not be embedded in any document (if this is false and `epub` is false too, it may be embedded in
    /// read-only documents).
    pub restricted: bool,
}

/// Meaning of `fsType`. `version` is the version of the `OS/2` table.
fn from_fs_type(fs: u16, version: u16) -> Embedding {
    let (restricted, preview, editable) = (fs & 2 != 0, fs & 4 != 0, fs & 8 != 0);
    // In versions 0 to 2, when two or more bits are set, follow the less restrictive one. From version 3 only
    // one may be set, so take the more restrictive one
    let level = if version <= 2 {
        if editable || fs & 0xE == 0 { 3 } else if preview { 2 } else { 1 }
    } else if restricted {
        1
    } else if preview {
        2
    } else {
        3
    };
    // 0x0200 means that only bitmaps may be embedded. It cannot be embedded as an outline font
    let level = if fs & 0x200 != 0 { 1 } else { level };
    Embedding { epub: level == 3, pdf: level >= 2, subset: fs & 0x100 == 0, restricted: level == 1 }
}

/// The maker and the license written in the font.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct License {
    pub copyright: String,
    pub maker: String,
    pub license: String,
    pub url: String,
}

impl License {
    /// Whether it says SIL Open Font License.
    pub fn is_ofl(&self) -> bool {
        let t = format!("{} {}", self.license, self.url).to_lowercase();
        ["sil open font license", "openfontlicense.org", "scripts.sil.org/ofl"].iter().any(|k| t.contains(k))
    }

    /// Joins everything into one text (leaving out empty items).
    pub fn text(&self) -> String {
        let v: Vec<&str> = [&self.maker, &self.copyright, &self.license, &self.url].into_iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        v.join("\n")
    }
}

impl Face<'_> {
    pub fn embedding(&self) -> Embedding {
        match self.font.os2() {
            Ok(t) => from_fs_type(t.fs_type(), t.version()),
            // Without the table, treat it as not embeddable
            Err(_) => Embedding { epub: false, pdf: false, subset: false, restricted: true },
        }
    }

    /// Whether an EPUB can include only the characters used. Glyphs that are not TrueType (many .otf files)
    /// cannot be taken out, so the font is included whole.
    pub fn cuts_for_epub(&self) -> bool {
        self.embedding().subset && self.font.data_for_tag(skrifa::Tag::new(b"glyf")).is_some()
    }

    pub fn license(&self) -> License {
        let one = |id: StringId| {
            // The Japanese one if there is one
            let all = self.names(id);
            all.iter().find(|s| !s.is_ascii()).or(all.first()).cloned().unwrap_or_default()
        };
        License {
            copyright: one(StringId::COPYRIGHT_NOTICE),
            maker: one(StringId::MANUFACTURER),
            license: one(StringId::LICENSE_DESCRIPTION),
            url: one(StringId::LICENSE_URL),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fs_type_follows_the_table() {
        let get = |fs, v| {
            let e = from_fs_type(fs, v);
            (e.epub, e.pdf, e.subset)
        };
        assert_eq!(get(0, 4), (true, true, true));
        assert_eq!(get(8, 4), (true, true, true));
        assert_eq!(get(4, 4), (false, true, true));
        assert_eq!(get(2, 4), (false, false, true));
        assert_eq!(get(0x100, 4), (true, true, false));
        assert_eq!(get(0x208, 4), (false, false, true));
        // If two are set in an old version, the less restrictive one
        assert_eq!(get(2 | 8, 2), (true, true, true));
        assert_eq!(get(2 | 4, 1), (false, true, true));
        assert_eq!(get(2 | 8, 3), (false, false, true));
    }
}
