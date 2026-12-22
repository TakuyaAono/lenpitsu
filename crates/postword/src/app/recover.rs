//! Recovery of documents that ended without being saved last time (reported at startup).
//!
//! An autosave is `autosave\<process ID>\<document identifier>.epub` (with a `.path` holding the original
//! location). At startup, whatever remains in the folders of processes that are no longer running is shown as
//! a document that ended without being saved.

use pw_i18n::t;
use std::path::{Path, PathBuf};

use egui::RichText;
use pw_ui::theme;

use super::App;
use super::files::{title_is_from_file, with_language};

/// One document that can be recovered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recoverable {
    /// The autosave file.
    pub file: PathBuf,
    /// Original location (None for a document that had not been saved yet).
    pub original: Option<PathBuf>,
    /// Time of the autosave (UNIX seconds).
    pub modified: u64,
}

impl Recoverable {
    /// Name shown on screen.
    pub fn name(&self) -> String {
        match &self.original {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| p.display().to_string()),
            None => t!("recover-unsaved-document"),
        }
    }
}

/// Whether the process is running.
#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            // Cannot be opened: it has ended (lack of permission alone would mean it is running, but that
            // does not happen for our own folder)
            return false;
        };
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code).is_ok();
        let _ = CloseHandle(h);
        ok && code == STILL_ACTIVE.0 as u32
    }
}

#[cfg(not(windows))]
fn process_alive(_pid: u32) -> bool {
    false
}

/// Looks under `root` for autosaves left by processes that are not running (newest first).
pub fn find(root: &Path, own_pid: u32) -> Vec<Recoverable> {
    let mut out = Vec::new();
    let Ok(dirs) = std::fs::read_dir(root) else { return out };
    for d in dirs.flatten() {
        let Some(pid) = d.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        if pid == own_pid || process_alive(pid) {
            continue;
        }
        let Ok(files) = std::fs::read_dir(d.path()) else { continue };
        for f in files.flatten() {
            let p = f.path();
            if p.extension().is_none_or(|e| e != "epub") {
                continue;
            }
            let original = std::fs::read_to_string(p.with_extension("path"))
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(|s| PathBuf::from(s.trim()));
            let modified = f
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            out.push(Recoverable { file: p, original, modified });
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.modified));
    out
}

/// Deletes an autosave file and the `.path` next to it. If the folder becomes empty, deletes it too.
fn remove(r: &Recoverable) {
    let _ = std::fs::remove_file(&r.file);
    let _ = std::fs::remove_file(r.file.with_extension("path"));
    if let Some(dir) = r.file.parent() {
        let _ = std::fs::remove_dir(dir);
    }
}

/// When it was autosaved ("N minutes ago" and so on).
fn ago(modified: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let s = now.saturating_sub(modified);
    match s {
        0..60 => t!("within-a-minute"),
        60..3600 => t!("minutes-ago", count = s / 60),
        3600..86_400 => t!("hours-ago", count = s / 3600),
        _ => t!("days-ago", count = s / 86_400),
    }
}

impl App {
    /// Replaces the autosave location (for tests).
    pub fn set_autosave_root(&mut self, root: Option<PathBuf>) {
        self.autosave_root = root;
    }

    /// Looks for documents that ended without being saved last time (called at startup). Returns the number
    /// found.
    pub fn find_recoverable(&mut self) -> usize {
        self.recoverable = match &self.autosave_root {
            Some(root) => find(root, std::process::id()),
            None => Vec::new(),
        };
        self.recoverable.len()
    }

    pub fn recoverable(&self) -> &[Recoverable] {
        &self.recoverable
    }

    /// Recovers a document. If the current document has unsaved changes, does not recover.
    pub fn recover(&mut self, i: usize) -> Result<(), String> {
        if self.is_dirty() {
            return Err(t!("recover-save-first"));
        }
        let r = self.recoverable.get(i).cloned().ok_or_else(|| t!("recover-missing"))?;
        let bytes = std::fs::read(&r.file).map_err(|e| e.to_string())?;
        let mut loaded = pw_export::load(&bytes)?;
        let from_file = title_is_from_file(&loaded.doc.meta.title, loaded.manifest.as_ref(), r.original.as_deref());
        if from_file && r.original.is_none() {
            // The "Untitled" of a document not saved yet is a temporary title used for writing the file
            loaded.doc.meta.title.clear();
        }
        self.replace_document(with_language(loaded.doc), None);
        self.title_from_file = from_file;
        // An autosave always has only the reflowable version, but the save format the user chose is kept in
        // the manifest
        self.reflow_only = loaded.manifest.as_ref().is_some_and(|m| m.reflow_only);
        if let Some(o) = &r.original {
            self.title = o
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| self.title.clone());
        }
        self.save_hint = r.original.clone();
        // Keep it marked as having unsaved changes until it is saved
        self.saved_rev = u64::MAX;
        // From now on, autosave goes to the folder of this process
        self.autosaved_rev = self.session.doc().rev();
        self.autosaved_format = self.format();
        self.autosave_now();
        remove(&r);
        self.recoverable.remove(i);
        self.title_changed = true;
        self.notify(t!("recover-done", name = r.name()));
        Ok(())
    }

    /// Discards without recovering.
    pub fn discard_recoverable(&mut self, i: usize) {
        if i < self.recoverable.len() {
            let r = self.recoverable.remove(i);
            remove(&r);
        }
    }

    /// Window for documents that ended without being saved.
    pub(super) fn recover_window(&mut self, ctx: &egui::Context) {
        if self.recoverable.is_empty() {
            return;
        }
        let mut act: Option<(usize, bool)> = None;
        let mut later = false;
        egui::Window::new(t!("recover-title"))
            .id(egui::Id::unique("pw-recover"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(t!("recover-intro"));
                ui.add_space(6.0);
                for (i, r) in self.recoverable.iter().enumerate() {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(r.name()).strong());
                        let mut info = t!("recover-autosaved", when = ago(r.modified));
                        if let Some(o) = &r.original {
                            info.push_str(&t!("recover-original", path = o.display().to_string()));
                        }
                        ui.label(RichText::new(info).size(12.0).color(theme::INK_SOFT));
                        ui.horizontal(|ui| {
                            if ui.button(t!("recover-restore")).clicked() {
                                act = Some((i, true));
                            }
                            if ui.button(t!("recover-discard")).clicked() {
                                act = Some((i, false));
                            }
                        });
                    });
                }
                ui.add_space(4.0);
                if ui.button(t!("recover-later")).on_hover_text(t!("recover-later.tip")).clicked() {
                    later = true;
                }
            });
        match act {
            Some((i, true)) => {
                if let Err(e) = self.recover(i) {
                    self.notify(t!("recover-failed", error = e.as_str()));
                }
            }
            Some((i, false)) => self.discard_recoverable(i),
            None => {}
        }
        if later {
            self.recoverable.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_dead_processes() {
        let root = std::env::temp_dir().join(format!("pw-recover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let own = std::process::id();
        // Our own folder, and the folder of an ended process (an impossible ID)
        for pid in [own, 4_000_000_001] {
            let d = root.join(pid.to_string());
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("a.epub"), b"x").unwrap();
        }
        std::fs::write(root.join("4000000001").join("a.path"), "C:\\文書\\原稿.epub").unwrap();
        let found = find(&root, own);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name(), "原稿.epub");
        remove(&found[0]);
        assert!(!root.join("4000000001").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
