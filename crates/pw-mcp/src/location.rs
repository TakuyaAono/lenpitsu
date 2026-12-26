//! Record of the location of Lenpitsu (`%LOCALAPPDATA%\PostWord\app-path.txt`, and
//! `~/.local/share/lenpitsu/app-path.txt` on Linux).
//!
//! Lenpitsu writes its own location at every startup, and the relay uses the Lenpitsu opened last and the
//! relay next to it. A relay installed as a Claude Desktop extension (.mcpb) has no Lenpitsu next to it. For
//! people who extracted a new version to another folder, the AI app keeps running the relay in the earlier
//! folder. In both cases, following the record leads to the newer one. The place can be written only by the
//! same user, and only an existing file named `lenpitsu.exe` is accepted.

use std::io;
use std::path::{Path, PathBuf};

/// Name of the Lenpitsu executable.
pub const APP_EXE: &str = if cfg!(windows) { "lenpitsu.exe" } else { "lenpitsu" };
/// Name of the relay executable.
pub const RELAY_EXE: &str = if cfg!(windows) { "lenpitsu-mcp.exe" } else { "lenpitsu-mcp" };

/// The default location of the record file.
pub fn default_file() -> Option<PathBuf> {
    pw_dirs::local_shared().map(|d| d.join("app-path.txt"))
}

/// Writes the location of Lenpitsu (only when it changed).
pub fn record(file: &Path, exe: &Path) -> io::Result<()> {
    if read(file).as_deref() == Some(exe) {
        return Ok(());
    }
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(file, exe.to_string_lossy().as_bytes())
}

/// The recorded location of Lenpitsu. `None` if it is not usable.
pub fn read(file: &Path) -> Option<PathBuf> {
    let p = PathBuf::from(std::fs::read_to_string(file).ok()?.trim());
    let named = p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(APP_EXE));
    (p.is_absolute() && named && p.is_file()).then_some(p)
}

/// The relay that the relay `me` runs in its place: the one next to the recorded Lenpitsu. `None` if that is
/// `me`.
pub fn find_relay(me: &Path, file: Option<&Path>) -> Option<PathBuf> {
    let relay = read(file?)?.with_file_name(RELAY_EXE);
    let same = |a: &Path, b: &Path| std::fs::canonicalize(a).ok() == std::fs::canonicalize(b).ok();
    (relay.is_file() && !same(&relay, me)).then_some(relay)
}

/// The Lenpitsu to start: the recorded location. If it is not usable, the one in `dir` (the folder of the
/// relay).
pub fn find_app(dir: &Path, file: Option<&Path>) -> Option<PathBuf> {
    file.and_then(read).or_else(|| Some(dir.join(APP_EXE)).filter(|p| p.is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_app_at_the_recorded_place_or_next_to_the_relay() {
        let d = std::env::temp_dir().join(format!("pw-location-{}", std::process::id()));
        let (relay, app) = (d.join("ext"), d.join("app"));
        std::fs::create_dir_all(&relay).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        let (exe, file) = (app.join(APP_EXE), d.join("state").join("app-path.txt"));
        std::fs::write(&exe, "").unwrap();
        assert_eq!(find_app(&relay, Some(&file)), None);
        record(&file, &exe).unwrap();
        assert_eq!(find_app(&relay, Some(&file)), Some(exe.clone()));
        // The relay hands over to the relay next to the recorded Lenpitsu. If there is none, it does the work
        // itself
        let (me, newer) = (relay.join(RELAY_EXE), app.join(RELAY_EXE));
        std::fs::write(&me, "").unwrap();
        assert_eq!(find_relay(&me, Some(&file)), None);
        std::fs::write(&newer, "").unwrap();
        assert_eq!(find_relay(&me, Some(&file)), Some(newer.clone()));
        assert_eq!(find_relay(&newer, Some(&file)), None, "自分には任せない");
        assert_eq!(find_relay(&me, None), None);
        // Even if Lenpitsu remains in the earlier folder, the one opened last is used. If that is gone, the
        // one next to the relay is used
        let old = relay.join(APP_EXE);
        std::fs::write(&old, "").unwrap();
        assert_eq!(find_app(&relay, Some(&file)), Some(exe.clone()));
        assert_eq!(find_relay(&me, Some(&file)), Some(newer));
        std::fs::remove_file(&exe).unwrap();
        assert_eq!(find_app(&relay, Some(&file)), Some(old));
        assert_eq!(find_relay(&me, Some(&file)), None);
        // Other names, places that are gone and relative paths are not used
        std::fs::write(app.join("other.exe"), "").unwrap();
        for bad in [app.join("other.exe"), app.join("none").join(APP_EXE), PathBuf::from(APP_EXE)] {
            std::fs::write(&file, bad.to_string_lossy().as_bytes()).unwrap();
            assert_eq!(read(&file), None, "{}", bad.display());
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
