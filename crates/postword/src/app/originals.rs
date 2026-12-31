//! Copies of original files: before saving for the first time over a file that Lenpitsu did not write, or one
//! with things Lenpitsu cannot handle, it is copied inside this PC (`%LOCALAPPDATA%\PostWord\originals\`), so
//! that it can be brought back even if a warning was missed.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::App;
use super::files::{same_file, write_atomic};

/// How many are always kept, from the newest.
const KEEP: usize = 20;
/// Those newer than this are kept whatever their number.
const KEEP_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);

impl App {
    /// Where the copies are (next to the autosaves). `None` where autosaves cannot be placed either.
    pub fn originals_dir(&self) -> Option<PathBuf> {
        Some(self.autosave_root.as_ref()?.parent()?.join("originals"))
    }

    /// Before saving over `path`, copies the original file if needed. Returns where the copy is. An error if
    /// it cannot be copied (the file is then not saved over).
    pub(super) fn keep_original(&self, path: &Path) -> Result<Option<PathBuf>, String> {
        let Some(dir) = self.originals_dir().filter(|_| path.is_file()) else { return Ok(None) };
        let lossy = self.losses.as_ref().is_some_and(|l| same_file(l.file(), path));
        let known = self.on_disk.as_ref().is_some_and(|d| d.is_safe(path));
        if known && !lossy {
            return Ok(None);
        }
        let failed = |e: std::io::Error| pw_i18n::t!("file-original-not-kept", error = e.to_string());
        let bytes = std::fs::read(path).map_err(failed)?;
        // One that was changed elsewhere after it was opened is copied even if it is a file of Lenpitsu
        let changed = self.on_disk.as_ref().is_some_and(|d| d.changed(path));
        if !lossy && !changed && pw_export::is_ours(&bytes) {
            return Ok(None);
        }
        keep(&dir, path, &bytes, SystemTime::now()).map(Some).map_err(failed)
    }
}

/// Makes the copy, and clears away old ones. If there is a copy with the same contents, uses that.
fn keep(dir: &Path, path: &Path, bytes: &[u8], now: SystemTime) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let list = || -> std::io::Result<Vec<(SystemTime, u64, PathBuf)>> {
        let files = std::fs::read_dir(dir)?.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "epub"));
        Ok(files.filter_map(|f| f.metadata().ok().and_then(|m| Some((m.modified().ok()?, m.len(), f.path())))).collect())
    };
    let same = list()?.into_iter().find(|f| f.1 == bytes.len() as u64 && std::fs::read(&f.2).is_ok_and(|b| b == bytes));
    let kept = match same {
        Some((_, _, p)) => p,
        None => {
            let stem: String = path.file_stem().map(|s| s.to_string_lossy().chars().take(80).collect()).unwrap_or_default();
            let at = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now());
            let name = format!("{stem} {}", format_args!("{} {:02}{:02}{:02}", at.date(), at.hour(), at.minute(), at.second()));
            let free = (1..).map(|i| dir.join(if i == 1 { format!("{name}.epub") } else { format!("{name}-{i}.epub") })).find(|p| !p.exists());
            let to = free.expect("番号はいくらでもある");
            write_atomic(&to, bytes)?;
            // Before saving over the file, checks that the copy can be read
            if std::fs::read(&to)? != bytes {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            to
        }
    };
    // The time of the copy. Used for the order of clearing away
    if let Ok(f) = std::fs::File::options().write(true).open(&kept) {
        let _ = f.set_modified(now);
    }
    let mut old = list().unwrap_or_default();
    old.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (at, _, p) in old.into_iter().skip(KEEP) {
        if p != kept && now.duration_since(at).is_ok_and(|d| d > KEEP_FOR) {
            let _ = std::fs::remove_file(p);
        }
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_are_kept_long_enough() {
        let dir = std::env::temp_dir().join(format!("pw-originals-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let start = SystemTime::now();
        let day = Duration::from_secs(24 * 60 * 60);
        let src = Path::new("x/本.epub");
        let put = |i: u8, at: SystemTime| keep(&dir, src, &[i], at).unwrap();
        // A deleted file can stay in the list for a moment under a .tmp name (Windows)
        let count = || std::fs::read_dir(&dir).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "epub")).count();
        let first = put(0, start);
        assert!(first.file_name().unwrap().to_string_lossy().starts_with("本 "));
        assert_eq!(put(0, start), first, "同じ中身は 1 つ");
        // Does not remove an earlier copy even if the time is the same
        for i in 1..30 {
            put(i, start);
        }
        assert_eq!(count(), 30, "30 日の間は、数にかかわらず残す");
        put(0, start + day * 20);
        put(100, start + day * 31);
        assert_eq!(count(), KEEP);
        assert!(first.is_file(), "もう一度写したものは新しい");
        put(101, start + day * 1000);
        assert_eq!(count(), KEEP);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
