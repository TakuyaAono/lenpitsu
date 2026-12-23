//! Record of the documents given "automatic approval" on this PC.
//!
//! Automatic approval is also kept in the document file (manifest), but being written in a file received from
//! someone is not enough to trust it. This PC remembers pairs of document identifier and location, and opens
//! with automatic approval only when both match.

use std::path::{Path, PathBuf};

use super::App;

/// Number to remember. The oldest are forgotten first (a forgotten one merely opens with approval required).
const LIMIT: usize = 500;

fn line(id: &str, path: &Path) -> String {
    // Windows paths are case-insensitive
    let p = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    format!("{}\t{}", id.replace(['\t', '\n', '\r'], " "), p.to_string_lossy().to_lowercase())
}

impl App {
    /// The record file (placed in the autosave location).
    fn trust_file(&self) -> Option<PathBuf> {
        Some(self.autosave_root.as_ref()?.join("auto-approve.txt"))
    }

    /// Whether the document was saved with automatic approval chosen on this PC.
    pub(super) fn is_trusted(&self, id: &str, path: &Path) -> bool {
        let want = line(id, path);
        !id.is_empty()
            && self.trust_file().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|s| s.lines().any(|l| l == want))
    }

    /// On saving, adds or removes the record to match the current permission. If it cannot be written, the
    /// next open requires approval.
    pub(super) fn remember_trust(&self, path: &Path) {
        let Some(file) = self.trust_file() else { return };
        let mine = line(&self.session.doc().meta.identifier, path);
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let mut lines: Vec<&str> = old.lines().filter(|l| *l != mine).collect();
        if self.ai.policy == pw_core::AiPolicy::Auto {
            lines.push(&mine);
        }
        let skip = lines.len().saturating_sub(LIMIT);
        let new: String = lines[skip..].iter().map(|l| format!("{l}\n")).collect();
        if new != old {
            if let Some(d) = file.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = super::files::write_atomic(&file, new.as_bytes());
        }
    }
}
