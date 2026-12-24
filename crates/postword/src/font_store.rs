//! Location of fonts added to Lenpitsu. The list of fonts that can be downloaded
//! (`docs/screens/dialogs/fonts-catalog.json`), and downloading, adding from files and removing. Nothing is
//! installed into Windows.
//!
//! Inside the location, downloaded fonts are in `<ID>/` (with the license text `OFL.txt`) and fonts added
//! from files are in `files/`.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::fetch::FetchError;

#[derive(Debug, Deserialize)]
struct Catalog {
    fonts: Vec<Entry>,
}

/// A font that can be downloaded.
#[derive(Debug, Clone, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name_ja: String,
    pub name_en: String,
    pub name_zh: Option<String>,
    /// Document languages it can be used for (the languages of the typesetting definitions).
    #[serde(default = "japanese")]
    pub languages: Vec<String>,
    pub kind: String,
    pub license_url: String,
    pub files: Vec<Remote>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Remote {
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
}

fn japanese() -> Vec<String> {
    vec!["ja".into()]
}

impl Entry {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }

    pub fn name(&self) -> &str {
        let l = pw_i18n::language();
        match &self.name_zh {
            _ if l.starts_with("ja") => &self.name_ja,
            Some(n) if l.starts_with("zh") => n,
            _ => &self.name_en,
        }
    }
}

/// The list of fonts that can be downloaded.
pub static CATALOG: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let c: Catalog =
        serde_json::from_str(include_str!("../../../docs/screens/dialogs/fonts-catalog.json")).expect("fonts-catalog.json の形");
    c.fonts
});

/// Why it could not be added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    Fetch(FetchError),
    /// The fetched file differs from what the list says.
    Mismatch,
    /// Cannot be read as a font.
    NotAFont,
    Disk(String),
}

impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> Self {
        StoreError::Disk(e.to_string())
    }
}

/// Function that fetches a file (replaced in tests).
pub type Get<'a> = &'a dyn Fn(&str, &mut dyn FnMut(&[u8]) -> bool) -> Result<(), FetchError>;

fn file_name(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or(url)
}

/// Whether it is a font file downloaded through Lenpitsu.
pub fn is_from_catalog(file: &Path) -> bool {
    let dir = file.parent().and_then(|d| d.file_name()).and_then(|d| d.to_str());
    CATALOG.iter().any(|e| Some(e.id.as_str()) == dir) && file.with_file_name("OFL.txt").is_file()
}

/// The entry that contains the font of this name (fonts in a set, such as "BIZ UDPMincho", are found by file
/// name too).
pub fn entry_for(family: &str) -> Option<&'static Entry> {
    let name = family.replace(' ', "");
    let stem = |f: &Remote| file_name(&f.url).split('-').next().unwrap_or_default().eq_ignore_ascii_case(&name);
    CATALOG.iter().find(|e| e.files.iter().any(stem))
}

/// Whether it has been downloaded.
pub fn installed(dir: &Path, e: &Entry) -> bool {
    e.files.iter().all(|f| dir.join(&e.id).join(file_name(&f.url)).is_file())
}

/// Downloads a font. `progress` gets the total size received; if it returns false, the download stops. The
/// files are placed only when all are there and their contents match. On failure or stop, nothing partial is
/// left.
pub fn install(dir: &Path, e: &Entry, get: Get<'_>, progress: &dyn Fn(u64) -> bool) -> Result<(), StoreError> {
    let tmp = dir.join(format!("{}.part", e.id));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let r = download(&tmp, e, get, progress).and_then(|()| {
        let to = dir.join(&e.id);
        if to.exists() {
            remove_path(dir, &to)?;
        }
        Ok(std::fs::rename(&tmp, &to)?)
    });
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    r
}

fn download(tmp: &Path, e: &Entry, get: Get<'_>, progress: &dyn Fn(u64) -> bool) -> Result<(), StoreError> {
    let mut total = 0;
    let mut one = |url: &str, limit: u64, count: bool| -> Result<Vec<u8>, StoreError> {
        let mut data = Vec::new();
        let mut over = false;
        let r = get(url, &mut |b| {
            data.extend_from_slice(b);
            over = data.len() as u64 > limit;
            total += if count { b.len() as u64 } else { 0 };
            !over && progress(total)
        });
        if over {
            return Err(StoreError::Mismatch);
        }
        r.map_err(StoreError::Fetch)?;
        Ok(data)
    };
    let license = one(&e.license_url, 1 << 20, false)?;
    // Make sure it is not a notice page or the like
    if !String::from_utf8_lossy(&license).contains("SIL OPEN FONT LICENSE") {
        return Err(StoreError::Mismatch);
    }
    std::fs::write(tmp.join("OFL.txt"), license)?;
    for f in &e.files {
        let data = one(&f.url, f.bytes, true)?;
        let hash: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
        if data.len() as u64 != f.bytes || !hash.eq_ignore_ascii_case(&f.sha256) {
            return Err(StoreError::Mismatch);
        }
        std::fs::write(tmp.join(file_name(&f.url)), data)?;
    }
    Ok(())
}

/// Adds from a file (copies it). Returns the font name. If the same contents are already there, does not
/// copy.
pub fn add_file(dir: &Path, from: &Path) -> Result<Vec<String>, StoreError> {
    let data = std::fs::read(from)?;
    let names = pw_export::fonts::names_in_file(&data);
    if names.is_empty() {
        return Err(StoreError::NotAFont);
    }
    let files = dir.join("files");
    std::fs::create_dir_all(&files)?;
    let stem = from.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = from.extension().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    for n in 1..1000 {
        let to = files.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} {n}.{ext}") });
        match std::fs::read(&to) {
            Ok(old) if old == data => return Ok(names),
            Ok(_) => {}
            Err(_) => {
                std::fs::write(&to, &data)?;
                return Ok(names);
            }
        }
    }
    Err(StoreError::Disk(files.display().to_string()))
}

/// Removes something from the location. Files in use that cannot be deleted are moved to a place that is not
/// read, and deleted at the next startup.
pub fn remove_path(dir: &Path, path: &Path) -> Result<(), StoreError> {
    debug_assert!(path.starts_with(dir) && path != dir);
    let gone = trash(dir);
    std::fs::create_dir_all(&gone)?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    std::fs::rename(path, gone.join(format!("{stamp}-{name}")))?;
    clean(dir);
    Ok(())
}

/// Temporary place for removed items (next to the font location. Fonts in it are not read).
fn trash(dir: &Path) -> PathBuf {
    dir.with_file_name("fonts-removed")
}

/// Cleans up leftovers of removals and of downloads that ended partway.
pub fn clean(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().ends_with(".part") && e.path().is_dir() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    if std::fs::remove_dir_all(trash(dir)).is_err() {
        // Only files in use remain
        for e in std::fs::read_dir(trash(dir)).into_iter().flatten().flatten() {
            let _ = std::fs::remove_dir_all(e.path());
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("pw-font-store-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(d.join("fonts")).unwrap();
            Self(d)
        }
        fn dir(&self) -> PathBuf {
            self.0.join("fonts")
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn unfinished_downloads_are_removed() {
        let t = Tmp::new("part");
        std::fs::create_dir_all(t.dir().join("x.part")).unwrap();
        std::fs::create_dir_all(t.dir().join("y")).unwrap();
        clean(&t.dir());
        assert!(!t.dir().join("x.part").exists() && t.dir().join("y").exists());
    }

    fn entry(sha: &str) -> Entry {
        let f = |n: &str, sha: &str| Remote { url: format!("https://x/{n}"), bytes: 3, sha256: sha.into() };
        Entry {
            id: "t".into(),
            name_ja: "試し".into(),
            name_zh: None,
            languages: japanese(),
            name_en: "T".into(),
            kind: "mincho".into(),
            license_url: "https://x/OFL.txt".into(),
            files: vec![f("a.ttf", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"), f("b.ttf", sha)],
        }
    }

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn get(url: &str, sink: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), FetchError> {
        let data: &[u8] = if url.ends_with("OFL.txt") { b"SIL OPEN FONT LICENSE" } else { b"abc" };
        data.chunks(2).all(sink).then_some(()).ok_or(FetchError::Stopped)
    }

    fn names(d: &Path) -> Vec<String> {
        std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect()
    }

    #[test]
    fn installs_only_what_matches_the_catalog() {
        let t = Tmp::new("install");
        let e = entry(ABC);
        install(&t.dir(), &e, &get, &|_| true).unwrap();
        assert!(installed(&t.dir(), &e) && t.dir().join("t/OFL.txt").is_file());
        remove_path(&t.dir(), &t.dir().join("t")).unwrap();
        assert!(names(&t.dir()).is_empty());

        // Contents of the 2nd file differ, stopped partway, cannot connect: none of them leaves anything
        assert_eq!(install(&t.dir(), &entry("00"), &get, &|_| true), Err(StoreError::Mismatch));
        assert_eq!(install(&t.dir(), &e, &get, &|n| n < 4), Err(StoreError::Fetch(FetchError::Stopped)));
        assert_eq!(
            install(&t.dir(), &e, &|_, _| Err(FetchError::Status(404)), &|_| true),
            Err(StoreError::Fetch(FetchError::Status(404)))
        );
        assert!(names(&t.dir()).is_empty(), "{:?}", names(&t.dir()));
    }

    #[test]
    #[cfg(windows)]
    fn copies_font_files_and_refuses_others() {
        let t = Tmp::new("file");
        let font = PathBuf::from(std::env::var("WINDIR").unwrap()).join("Fonts/arial.ttf");
        assert_eq!(add_file(&t.dir(), &font).unwrap(), ["Arial"]);
        // Adding the same thing again does not add another
        add_file(&t.dir(), &font).unwrap();
        assert_eq!(names(&t.dir().join("files")), ["arial.ttf"]);
        let text = t.0.join("x.ttf");
        std::fs::write(&text, "not a font").unwrap();
        assert_eq!(add_file(&t.dir(), &text), Err(StoreError::NotAFont));
    }

    #[test]
    fn the_catalog_is_https_and_complete() {
        assert_eq!(CATALOG.len(), 8);
        for e in CATALOG.iter() {
            assert!(e.license_url.starts_with("https://"));
            assert!(e.languages.iter().all(|l| pw_export::typeset::Typeset::of(l).language == *l));
            assert!(e.files.iter().all(|f| f.url.starts_with("https://") && f.sha256.len() == 64));
        }
    }
}
