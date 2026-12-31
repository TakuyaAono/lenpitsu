//! Location of fonts added to Lenpitsu. Downloading (the list is in [`crate::font_catalog`]), adding from
//! files and removing. Nothing is installed into Windows.
//!
//! Inside the location, downloaded fonts are in `<ID>/` (with the license text `OFL.txt` and a record of
//! where they came from), and fonts added from files are in `files/`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::fetch::FetchError;
use crate::font_catalog::{Entry, catalog};

/// The name of the record made when a font is downloaded. It stays so that the font is known to come from
/// Lenpitsu even after it leaves the list.
const RECORD: &str = "lenpitsu-font.json";

/// Where it was downloaded from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub name: String,
    pub source: String,
    pub license: String,
    pub license_url: String,
    pub files: Vec<RecordFile>,
    /// Downloaded through the user's list.
    #[serde(default)]
    pub own: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordFile {
    pub url: String,
    pub sha256: String,
}

impl Record {
    fn of(e: &Entry) -> Self {
        Self {
            id: e.id.clone(),
            name: e.name().to_string(),
            source: e.source.name.clone(),
            license: e.license.clone(),
            license_url: e.license_url.clone(),
            files: e.files.iter().map(|f| RecordFile { url: f.url.clone(), sha256: f.sha256.clone() }).collect(),
            own: e.own,
        }
    }
}

/// The record made when it was downloaded. Fonts downloaded in earlier versions have none.
pub fn record(dir: &Path) -> Option<Record> {
    serde_json::from_slice(&std::fs::read(dir.join(RECORD)).ok()?).ok()
}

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

/// Whether it is a file of a font downloaded from Lenpitsu. True if there is a record, even if it is no
/// longer in the list.
pub fn is_from_catalog(file: &Path) -> bool {
    let Some(dir) = file.parent() else { return false };
    let id = dir.file_name().and_then(|d| d.to_str()).unwrap_or_default();
    dir.join("OFL.txt").is_file() && (record(dir).is_some_and(|r| r.id == id) || catalog().get(id).is_some())
}

/// Downloaded fonts that are not in the current list (the folder and the record).
pub fn leftovers(dir: &Path) -> Vec<(PathBuf, Record)> {
    let mut out: Vec<(PathBuf, Record)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter_map(|p| Some((p.clone(), record(&p)?)))
        .filter(|(p, r)| p.file_name().is_some_and(|n| n == r.id.as_str()) && catalog().get(&r.id).is_none())
        .collect();
    out.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    out
}

/// The size of a folder or file.
pub fn size_of(path: &Path) -> u64 {
    match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| size_of(&e.path())).sum(),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

/// Whether it has been downloaded.
pub fn installed(dir: &Path, e: &Entry) -> bool {
    e.files.iter().all(|f| dir.join(&e.id).join(f.file_name()).is_file())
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
    let mut found: Vec<String> = Vec::new();
    for f in &e.files {
        let data = one(&f.url, f.bytes, true)?;
        let hash: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
        if data.len() as u64 != f.bytes || !hash.eq_ignore_ascii_case(&f.sha256) {
            return Err(StoreError::Mismatch);
        }
        // Whether the font with the name in the list is inside (if not, it cannot be used after downloading)
        found.extend(pw_export::fonts::all_names_in_file(&data));
        std::fs::write(tmp.join(f.file_name()), data)?;
    }
    if !e.families.iter().all(|n| found.iter().any(|f| f.eq_ignore_ascii_case(n))) {
        return Err(StoreError::Mismatch);
    }
    std::fs::write(tmp.join(RECORD), serde_json::to_vec_pretty(&Record::of(e)).map_err(|e| StoreError::Disk(e.to_string()))?)?;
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
    clean_older(dir, Duration::from_secs(60 * 60));
}

fn clean_older(dir: &Path, age: Duration) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        // A new one may be in the middle of a download by another window
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d >= age));
        if old && e.file_name().to_string_lossy().ends_with(".part") && e.path().is_dir() {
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
        assert!(t.dir().join("x.part").exists(), "ほかの窓が入手しているところかもしれない");
        clean_older(&t.dir(), Duration::ZERO);
        assert!(!t.dir().join("x.part").exists() && t.dir().join("y").exists());
    }

    fn entry(sha: &str) -> Entry {
        Entry::for_test("t", &[("a.ttf", ABC), ("b.ttf", sha)])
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
        // Even fonts not in the list are known to come from Lenpitsu
        let r = record(&t.dir().join("t")).unwrap();
        assert_eq!((r.id.as_str(), r.license.as_str(), r.files.len()), ("t", "OFL-1.1", 2));
        assert!(is_from_catalog(&t.dir().join("t/a.ttf")) && leftovers(&t.dir()).len() == 1);
        remove_path(&t.dir(), &t.dir().join("t")).unwrap();
        assert!(names(&t.dir()).is_empty());

        // Contents of the 2nd file differ, stopped partway, cannot connect: none of them leaves anything
        assert_eq!(install(&t.dir(), &entry("00"), &get, &|_| true), Err(StoreError::Mismatch));
        // The font with the name in the list is not inside
        let other = Entry { families: vec!["X".into()], ..e.clone() };
        assert_eq!(install(&t.dir(), &other, &get, &|_| true), Err(StoreError::Mismatch));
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

}
