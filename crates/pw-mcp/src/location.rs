//! The record of the location of Lenpitsu (`%LOCALAPPDATA%\PostWord\app-path.txt`, or
//! `~/.local/share/lenpitsu/app-path.txt` on Linux).
//!
//! Lenpitsu writes its own location at every start, and the relay uses the Lenpitsu that was opened last and
//! the relay next to it (`mcp-desk` does the work).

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
    mcp_desk::App { location_file: Some(file.into()), ..crate::app() }.record_location(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names do not change, so that they match relays and registrations of earlier versions.
    #[test]
    fn the_names_stay_the_same() {
        let app = crate::app();
        assert_eq!((app.exe_file().as_str(), app.relay_file().as_str()), (APP_EXE, RELAY_EXE));
        #[cfg(windows)]
        assert!(app.address().unwrap().starts_with(r"\\.\pipe\postword-S-1-"));
        assert_eq!(app.location_file, default_file());
        assert_eq!(mcp_desk::calllog::FILE, "relay.log");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_socket_stays_in_the_same_place() {
        assert!(crate::app().address().unwrap().ends_with("/mcp.sock") && crate::app().address().unwrap().contains("lenpitsu"));
    }
}
