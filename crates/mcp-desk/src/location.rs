//! The record of the location of the app.
//!
//! The app writes its own location at every start, and the relay uses the app that was opened last and the
//! relay next to it. A relay installed as an extension of an AI app (.mcpb) has no app next to it. For
//! someone who extracted a new version to another folder, the AI app keeps running the relay in the old
//! folder. In both cases, following the record leads to the newer one.
//! Only the same user can write to the location, and only an existing file with the name of the app's
//! executable is accepted.

use std::io;
use std::path::{Path, PathBuf};

use crate::App;

impl App {
    /// The name of the executable of the app (with `.exe` on Windows).
    pub fn exe_file(&self) -> String {
        format!("{}{}", self.exe, std::env::consts::EXE_SUFFIX)
    }

    /// The name of the executable of the relay (with `.exe` on Windows).
    pub fn relay_file(&self) -> String {
        format!("{}{}", self.relay, std::env::consts::EXE_SUFFIX)
    }

    /// Writes the location of the app to [`App::location_file`] (only when it changed). The app calls this at
    /// every start.
    pub fn record_location(&self, exe: &Path) -> io::Result<()> {
        let Some(file) = &self.location_file else { return Ok(()) };
        if self.recorded().as_deref() == Some(exe) {
            return Ok(());
        }
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(file, exe.to_string_lossy().as_bytes())
    }

    /// The recorded location of the app. `None` if it cannot be used.
    pub fn recorded(&self) -> Option<PathBuf> {
        let p = PathBuf::from(std::fs::read_to_string(self.location_file.as_ref()?).ok()?.trim());
        let named = p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(self.exe_file()));
        (p.is_absolute() && named && p.is_file()).then_some(p)
    }

    /// The relay to run in place of the relay `me`: the one next to the recorded app. `None` if that is `me`.
    pub(crate) fn newer_relay(&self, me: &Path) -> Option<PathBuf> {
        let relay = self.recorded()?.with_file_name(self.relay_file());
        let same = |a: &Path, b: &Path| std::fs::canonicalize(a).ok() == std::fs::canonicalize(b).ok();
        (relay.is_file() && !same(&relay, me)).then_some(relay)
    }

    /// The app to start: the recorded location. If it cannot be used, the one in `dir` (the folder of the
    /// relay).
    pub(crate) fn find_app(&self, dir: &Path) -> Option<PathBuf> {
        self.recorded().or_else(|| Some(dir.join(self.exe_file())).filter(|p| p.is_file()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_app_at_the_recorded_place_or_next_to_the_relay() {
        let d = std::env::temp_dir().join(format!("mcp-desk-location-{}", std::process::id()));
        let (relay, app) = (d.join("ext"), d.join("app"));
        std::fs::create_dir_all(&relay).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        let file = d.join("state").join("app-path.txt");
        let it = App { location_file: Some(file.clone()), ..App::new("Notes", "notes", "notes-mcp") };
        let exe = app.join(it.exe_file());
        std::fs::write(&exe, "").unwrap();
        assert_eq!(it.find_app(&relay), None);
        it.record_location(&exe).unwrap();
        assert_eq!(it.find_app(&relay), Some(exe.clone()));
        // The relay hands over to the relay next to the recorded app. If there is none next to it, it works
        // by itself
        let (me, newer) = (relay.join(it.relay_file()), app.join(it.relay_file()));
        std::fs::write(&me, "").unwrap();
        assert_eq!(it.newer_relay(&me), None);
        std::fs::write(&newer, "").unwrap();
        assert_eq!(it.newer_relay(&me), Some(newer.clone()));
        assert_eq!(it.newer_relay(&newer), None, "自分には任せない");
        assert_eq!(App { location_file: None, ..it.clone() }.newer_relay(&me), None);
        // Even if an app is left in the old folder, the one opened last is used. If that is gone, the one
        // next to the relay is used
        let old = relay.join(it.exe_file());
        std::fs::write(&old, "").unwrap();
        assert_eq!(it.find_app(&relay), Some(exe.clone()));
        assert_eq!(it.newer_relay(&me), Some(newer));
        std::fs::remove_file(&exe).unwrap();
        assert_eq!(it.find_app(&relay), Some(old));
        assert_eq!(it.newer_relay(&me), None);
        // Other names, places that are gone and relative paths are not used
        std::fs::write(app.join("other.exe"), "").unwrap();
        for bad in [app.join("other.exe"), app.join("none").join(it.exe_file()), PathBuf::from(it.exe_file())] {
            std::fs::write(&file, bad.to_string_lossy().as_bytes()).unwrap();
            assert_eq!(it.recorded(), None, "{}", bad.display());
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
