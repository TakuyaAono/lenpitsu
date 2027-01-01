//! Finds fonts installed in the running system (OS).
//!
//! The product bundles no fonts. The default fonts are those of the running system, and fonts that may be
//! redistributed (Google Fonts, M+ and so on) are downloaded and used when the user asks for it. The default
//! math font is also one of the running system (Cambria Math on Windows).

use std::path::PathBuf;

/// The order in which math fonts are tried. The first one on the running system is used. Cambria Math comes
/// with Windows. The rest are math fonts that may be redistributed (if the user installed them).
pub const MATH_FONT_CANDIDATES: &[&str] =
    &["Cambria Math", "STIX Two Math", "Latin Modern Math", "Libertinus Math", "Noto Sans Math", "TeX Gyre Termes Math"];

/// A font that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemFont {
    pub path: PathBuf,
    /// Index in a font collection (.ttc).
    pub index: u32,
    /// The family name under which it was found.
    pub family: String,
    /// Weight of the face (400 is regular, 700 bold).
    pub weight: u16,
}

impl SystemFont {
    /// Reads the font file.
    pub fn read(&self) -> std::io::Result<Vec<u8>> {
        std::fs::read(&self.path)
    }
}

/// The list of fonts of the running system.
pub struct SystemFonts {
    db: fontdb::Database,
}

impl std::fmt::Debug for SystemFonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemFonts").field("faces", &self.db.len()).finish()
    }
}

impl SystemFonts {
    /// Reads the font folders of the OS (on Windows, C:\Windows\Fonts and the user's font folder).
    pub fn load() -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        Self { db }
    }

    /// Makes one from the given fonts only (for tests).
    pub fn from_files(paths: &[PathBuf]) -> Self {
        let mut db = fontdb::Database::new();
        for p in paths {
            let _ = db.load_font_file(p);
        }
        Self { db }
    }

    /// Also reads the location of fonts added to Lenpitsu.
    pub fn add_dir(&mut self, dir: &std::path::Path) {
        self.db.load_fonts_dir(dir);
    }

    /// Removes faces with the same family name as those in `dir` from the other locations (those in `dir` are
    /// used).
    pub fn prefer_dir(&mut self, dir: &std::path::Path) {
        let inside = |i: &fontdb::FaceInfo| matches!(&i.source, fontdb::Source::File(p) if p.starts_with(dir));
        let names: std::collections::HashSet<String> =
            self.db.faces().filter(|i| inside(i)).flat_map(|i| i.families.iter().map(|f| f.0.to_lowercase())).collect();
        let hidden: Vec<fontdb::ID> = self
            .db
            .faces()
            .filter(|i| !inside(i) && i.families.iter().any(|f| names.contains(&f.0.to_lowercase())))
            .map(|i| i.id)
            .collect();
        for id in hidden {
            self.db.remove_face(id);
        }
    }

    /// List of faces (their family names, file).
    pub fn faces(&self) -> impl Iterator<Item = (Vec<String>, SystemFont)> {
        self.db.faces().filter_map(|i| {
            let names: Vec<String> = i.families.iter().map(|(n, _)| n.clone()).collect();
            let f = self.to_system_font(i.id, names.first()?)?;
            Some((names, f))
        })
    }

    /// Examines the data of a face without reading all of it.
    pub fn with_face<T>(&self, f: &SystemFont, look: impl FnOnce(&crate::Face<'_>) -> T) -> Option<T> {
        let id = self.db.faces().find(|i| i.index == f.index && matches!(&i.source, fontdb::Source::File(p) if *p == f.path))?.id;
        self.db.with_face_data(id, |data, index| crate::Face::new(data, index).map(|f| look(&f)))?
    }

    /// Number of faces.
    pub fn len(&self) -> usize {
        self.db.len()
    }

    pub fn is_empty(&self) -> bool {
        self.db.is_empty()
    }

    /// Tries candidate family names from the first, and returns the first face of regular weight found.
    pub fn find(&self, families: &[&str]) -> Option<SystemFont> {
        families.iter().find_map(|name| {
            let q = fontdb::Query { families: &[fontdb::Family::Name(name)], ..Default::default() };
            let id = self.db.query(&q)?;
            self.to_system_font(id, name)
        })
    }

    /// [`Self::find`] with a given weight (400 is regular, 700 bold; the closest weight is chosen).
    pub fn find_weight(&self, families: &[&str], weight: u16) -> Option<SystemFont> {
        families.iter().find_map(|name| {
            let q = fontdb::Query {
                families: &[fontdb::Family::Name(name)],
                weight: fontdb::Weight(weight),
                ..Default::default()
            };
            let id = self.db.query(&q)?;
            self.to_system_font(id, name)
        })
    }

    /// The first name of the font with this name (the English name, the same as in the list).
    pub fn first_name(&self, family: &str) -> Option<String> {
        let id = self.db.query(&fontdb::Query { families: &[fontdb::Family::Name(family)], ..Default::default() })?;
        self.db.face(id)?.families.first().map(|f| f.0.clone())
    }

    /// The default math font: tries [`MATH_FONT_CANDIDATES`] in order, and otherwise looks for a face with an
    /// OpenType MATH table.
    pub fn math_font(&self) -> Option<SystemFont> {
        if let Some(f) = self.find(MATH_FONT_CANDIDATES)
            && self.has_math_table(&f)
        {
            return Some(f);
        }
        self.db.faces().find_map(|info| {
            let has_math = self
                .db
                .with_face_data(info.id, |data, index| {
                    crate::Face::new(data, index).is_some_and(|f| f.has_math())
                })
                .unwrap_or(false);
            if !has_math {
                return None;
            }
            let family = info.families.first().map(|(n, _)| n.clone()).unwrap_or_default();
            self.to_system_font(info.id, &family)
        })
    }

    fn has_math_table(&self, f: &SystemFont) -> bool {
        f.read()
            .ok()
            .is_some_and(|d| crate::Face::new(&d, f.index).is_some_and(|face| face.has_math()))
    }

    fn to_system_font(&self, id: fontdb::ID, family: &str) -> Option<SystemFont> {
        let info = self.db.face(id)?;
        let path = match &info.source {
            fontdb::Source::File(p) => p.clone(),
            // Those found in files come as File. Binary and SharedFile (loaded data) are not used
            _ => return None,
        };
        Some(SystemFont { path, index: info.index, family: family.to_string(), weight: info.weight.0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_database_finds_nothing() {
        let fonts = SystemFonts::from_files(&[]);
        assert!(fonts.is_empty());
        assert_eq!(fonts.find(&["Cambria Math"]), None);
        assert_eq!(fonts.math_font(), None);
    }

    /// On Windows, Cambria Math (the 2nd in cambria.ttc) becomes the default math font.
    #[cfg(windows)]
    #[test]
    fn windows_default_math_font_is_cambria_math() {
        let path = PathBuf::from(r"C:\Windows\Fonts\cambria.ttc");
        if !path.exists() {
            return crate::may_skip("cambria.ttc");
        }
        let fonts = SystemFonts::from_files(std::slice::from_ref(&path));
        let f = fonts.math_font().expect("Cambria Math が見つからない");
        assert_eq!(f.family, "Cambria Math");
        assert_eq!(f.index, 1);
    }
}
