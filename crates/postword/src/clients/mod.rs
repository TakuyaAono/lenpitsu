//! Registration in AI clients (the buttons in the "Connecting AI" window). `mcp-connect` does the registering
//! itself. Here are the name and the location of Lenpitsu, and the texts of the screen.

mod panel;

use std::path::PathBuf;

use mcp_connect::{App, Error};
use pw_i18n::t;
use pw_mcp::location::RELAY_EXE;

pub use mcp_connect::{Definition, Status, Training, system_env};
pub use panel::Panel;
pub(crate) use panel::step;

/// Extensions from this version on hand over to the relay next to Lenpitsu, so they need not be reinstalled.
const EXTENSION_SINCE: [u64; 3] = [2026, 1226, 2];

/// The Lenpitsu to register. If the relay is not found, an empty location.
pub fn app(relay: Option<PathBuf>) -> App {
    let mut app = App::new("lenpitsu", relay.unwrap_or_default());
    app.definitions_dir = pw_dirs::config().map(|d| d.join("clients"));
    app.extension_since = Some(EXTENSION_SINCE);
    app
}

/// Only the embedded definitions (for samples and tests).
pub fn built_in() -> Vec<Definition> {
    let mut app = app(None);
    app.definitions_dir = None;
    app.definitions().0
}

/// Turns the name an AI app gives into the name in the list. If it is not in the list, the name it gives as
/// is. If it gives none, says so.
pub fn display_name(reported: &str) -> String {
    if reported == pw_mcp::UNNAMED || reported.trim().is_empty() {
        return t!("ai-app-unnamed");
    }
    static DEFS: std::sync::OnceLock<Vec<Definition>> = std::sync::OnceLock::new();
    let defs = DEFS.get_or_init(|| app(None).definitions().0);
    mcp_connect::name_of(defs, reported).unwrap_or(reported).to_string()
}

/// Why registering or removing failed, in the words of the screen.
fn told(e: &Error) -> String {
    match e {
        Error::NotFound(client) => t!("client-not-found", client = client.as_str()),
        Error::NotAnObject => t!("client-config-not-object"),
        Error::BadServers(key) => t!("client-config-bad-servers", key = key.as_str()),
        Error::Backup(e) => t!("client-backup-failed", error = e.as_str()),
        Error::Run { client, error } => t!("client-run-failed", client = client.as_str(), error = error.as_str()),
        Error::OldRemoved(e) => t!("client-old-removed", error = told(e)),
        Error::Files(all) => {
            let each: Vec<_> = all.iter().map(|(p, e)| format!("{}: {}", p.display(), told(e))).collect();
            each.join(" / ")
        }
        Error::Command(e) | Error::File(e) => e.clone(),
    }
}

/// The Lenpitsu extension file (next to `lenpitsu.exe` in the distribution).
const EXTENSION_FILE: &str = "lenpitsu.mcpb";

/// The extension file in the same folder as the running `lenpitsu.exe`.
fn extension_file() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name(EXTENSION_FILE)).filter(|p| p.is_file())
}

/// The relay of this Lenpitsu (`lenpitsu-mcp.exe` in the same folder as `lenpitsu.exe`).
pub fn relay_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    // When run from tests or examples, it is one level up (target\debug)
    [dir.join(RELAY_EXE), dir.parent()?.join(RELAY_EXE)]
        .into_iter()
        .find(|p| p.is_file())
        .or_else(|| Some(dir.join(RELAY_EXE)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every language of the screen has the note shown after connecting.
    #[test]
    fn every_language_has_a_note() {
        for d in built_in() {
            assert!(pw_i18n::EMBEDDED.iter().all(|(l, _)| d.note.contains_key(*l)), "{}", d.id);
        }
    }

    /// The name of the registration does not change, so that it works without connecting again.
    #[test]
    fn the_registered_name_stays_the_same() {
        assert_eq!(app(None).name(), "lenpitsu");
    }
}
