//! Record of the location of Lenpitsu (`%LOCALAPPDATA%\PostWord\app-path.txt`, and
//! `~/.local/share/lenpitsu/app-path.txt` on Linux).
//!
//! The relay starts `lenpitsu.exe` in the same folder, but a relay installed as a Claude Desktop extension
//! (.mcpb) is placed in the extension folder, without Lenpitsu next to it. So Lenpitsu writes its own
//! location at every startup, and the relay uses that. The place can be written only by the same user, and
//! only an existing file named `lenpitsu.exe` is accepted.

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

/// The relay that a relay `me`, placed alone in the extension folder, runs in its place: the one next to the
/// recorded Lenpitsu. An extension stays old unless reinstalled, so the one updated together with Lenpitsu is
/// used. When Lenpitsu is next to it, `me` is the relay to use.
pub fn find_relay(me: &Path, file: Option<&Path>) -> Option<PathBuf> {
    if me.with_file_name(APP_EXE).is_file() {
        return None;
    }
    let relay = read(file?)?.with_file_name(RELAY_EXE);
    let same = |a: &Path, b: &Path| std::fs::canonicalize(a).ok() == std::fs::canonicalize(b).ok();
    (relay.is_file() && !same(&relay, me)).then_some(relay)
}

/// The Lenpitsu to start: the one in `dir` (the folder of the relay) if there is one, otherwise the recorded
/// location.
pub fn find_app(dir: &Path, file: Option<&Path>) -> Option<PathBuf> {
    let next = dir.join(APP_EXE);
    if next.is_file() { Some(next) } else { file.and_then(read) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_app_next_to_the_relay_or_at_the_recorded_place() {
        let d = std::env::temp_dir().join(format!("pw-location-{}", std::process::id()));
        let (relay, app) = (d.join("ext"), d.join("app"));
        std::fs::create_dir_all(&relay).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        let (exe, file) = (app.join(APP_EXE), d.join("state").join("app-path.txt"));
        std::fs::write(&exe, "").unwrap();
        assert_eq!(find_app(&relay, Some(&file)), None);
        record(&file, &exe).unwrap();
        assert_eq!(find_app(&relay, Some(&file)), Some(exe.clone()));
        // The relay of the extension hands over to the relay next to Lenpitsu. If there is none, it does the
        // work itself
        let (me, newer) = (relay.join(RELAY_EXE), app.join(RELAY_EXE));
        std::fs::write(&me, "").unwrap();
        assert_eq!(find_relay(&me, Some(&file)), None);
        std::fs::write(&newer, "").unwrap();
        assert_eq!(find_relay(&me, Some(&file)), Some(newer.clone()));
        assert_eq!(find_relay(&newer, Some(&file)), None, "自分には任せない");
        assert_eq!(find_relay(&me, None), None);
        // If it is next to the relay, use that
        std::fs::write(relay.join(APP_EXE), "").unwrap();
        assert_eq!(find_app(&relay, Some(&file)), Some(relay.join(APP_EXE)));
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
