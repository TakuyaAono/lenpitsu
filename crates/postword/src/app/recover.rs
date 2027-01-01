//! Recovery of documents that ended without being saved last time (reported at startup).
//!
//! An autosave is `autosave\<process ID>\<document identifier>.epub` (with a `.path` holding the original
//! location). At startup, whatever remains in the folders of processes that are no longer running is shown as
//! a document that ended without being saved.

use pw_i18n::t;
use std::path::{Path, PathBuf};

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

/// The places where this Lenpitsu wrote autosaved files.
static WRITTEN: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Remembers a place this process decided to write to.
pub(super) fn claim(file: &Path) {
    WRITTEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(file.to_path_buf());
}

/// Even in the location for its own number, a file it does not remember was left by an earlier Lenpitsu with
/// the same number. It must be neither deleted nor overwritten.
pub(super) fn is_ours(file: &Path) -> bool {
    WRITTEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(file)
}

/// Whether the executable of the running process is called `name`, the same as this one. When the clock of
/// the PC goes back, the time does not tell them apart, so with the same number and the same name, the
/// Lenpitsu that wrote the autosave counts as still running (if that is wrong, the file is found the next
/// time, after that process ends).
fn same_program(name: Option<String>) -> bool {
    let own = std::env::current_exe().ok().and_then(|p| Some(p.file_name()?.to_string_lossy().to_lowercase()));
    name.is_some() && name.map(|n| n.trim_end_matches(" (deleted)").to_lowercase()) == own
}

/// Whether the process that wrote the autosave at `written` (UNIX seconds) is still running. Another program
/// that started after the writing is not the same, even with the same number.
#[cfg(windows)]
fn process_alive(pid: u32, written: u64) -> bool {
    use windows::Win32::Foundation::{CloseHandle, FILETIME, STILL_ACTIVE};
    use windows::Win32::System::Threading::{GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            // Cannot be opened: it has ended (lack of permission alone would mean it is running, but that
            // does not happen for our own folder)
            return false;
        };
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code).is_ok();
        let (mut made, mut x, mut y, mut z) = <(FILETIME, FILETIME, FILETIME, FILETIME)>::default();
        let known = GetProcessTimes(h, &mut made, &mut x, &mut y, &mut z).is_ok();
        let (mut path, mut n) = (vec![0u16; 32_768], 32_768u32);
        let named = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(path.as_mut_ptr()), &mut n).is_ok();
        let name = named.then(|| String::from_utf16_lossy(&path[..n as usize]).rsplit('\\').next().unwrap_or_default().to_string());
        let _ = CloseHandle(h);
        // A time counted in 100 nanoseconds from 1601, to UNIX seconds
        let started = ((u64::from(made.dwHighDateTime) << 32 | u64::from(made.dwLowDateTime)) / 10_000_000).saturating_sub(11_644_473_600);
        ok && code == STILL_ACTIVE.0 as u32 && (same_program(name) || !(known && started > written + 1))
    }
}

#[cfg(target_os = "linux")]
fn process_alive(pid: u32, written: u64) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { return false };
    // The name (in parentheses) may contain spaces, so count from after the last parenthesis. The start time
    // is counted in 1/100 seconds from the start of the OS
    let ticks = stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().nth(19)?.parse::<u64>().ok());
    let boot = std::fs::read_to_string("/proc/stat").ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("btime "))?.trim().parse::<u64>().ok());
    let name = std::fs::read_link(format!("/proc/{pid}/exe")).ok().and_then(|p| Some(p.file_name()?.to_string_lossy().to_string()));
    same_program(name) || !ticks.zip(boot).is_some_and(|(t, b)| b + t / 100 > written + 1)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn process_alive(_pid: u32, _written: u64) -> bool {
    false
}

/// Looks under `root` for autosaved files left by processes that are no longer running (newest first).
///
/// The process may have the same number as a Lenpitsu that crashed earlier, so the location for its own
/// number is also searched, except for what it wrote itself.
pub fn find(root: &Path) -> Vec<Recoverable> {
    let mut out = Vec::new();
    let Ok(dirs) = std::fs::read_dir(root) else { return out };
    for d in dirs.flatten() {
        let Some(pid) = d.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        let Ok(files) = std::fs::read_dir(d.path()) else { continue };
        let mut files: Vec<_> = files.flatten().collect();
        let time = |f: &std::fs::DirEntry| {
            let t = f.metadata().and_then(|m| m.modified()).ok()?;
            t.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs())
        };
        if pid == std::process::id() {
            files.retain(|f| !is_ours(&f.path()));
        } else if process_alive(pid, files.iter().filter_map(time).max().unwrap_or(u64::MAX - 1)) {
            continue;
        }
        if files.is_empty() {
            // An empty place that could not be removed
            let _ = std::fs::remove_dir(d.path());
        }
        for f in files {
            let p = f.path();
            if p.extension().is_none_or(|e| e != "epub") {
                continue;
            }
            let original = std::fs::read_to_string(p.with_extension("path"))
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(|s| PathBuf::from(s.trim()));
            let modified = time(&f).unwrap_or(0);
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
            Some(root) => find(root),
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
            // The "NewDocument" of a document not saved yet is a temporary title used for writing the file
            loaded.doc.meta.title.clear();
        }
        self.replace_document(with_language(loaded.doc), None);
        self.session.doc_for_ops().meta.title_from_file = from_file;
        // Take over the embedded fonts (fonts not on this PC cannot be made again)
        self.layout_cache = loaded.layout;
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
        // An autosave has only what Lenpitsu could read. Check the original file again for things that
        // overwriting it would lose
        self.losses = r.original.as_ref().and_then(|o| {
            let old = pw_export::load(&std::fs::read(o).ok()?).ok()?;
            super::files::Losses::new(o, &old.notes)
        });
        // The autosave was written by Lenpitsu on this PC, so take its permissions as they are
        self.ai.policy = loaded.manifest.as_ref().and_then(|m| m.ai_policy.as_deref()).and_then(super::files::policy_from).unwrap_or_default();
        // Keep it marked as having unsaved changes until it is saved
        self.saved_rev = u64::MAX;
        // From now on, autosave goes to the folder of this process
        let copied = self.autosave_now();
        self.recoverable.remove(i);
        self.title_changed = true;
        if let Some(now) = copied {
            self.autosaved_rev = self.session.doc().rev();
            self.autosaved_format = self.format();
            if now != r.file {
                remove(&r);
            }
            self.notify(t!("recover-done", name = r.name()));
        } else {
            // Until a new copy can be written, do not delete the only copy (it is reported again at the next
            // startup)
            self.autosave_failed = true;
            self.autosaved_rev = u64::MAX;
            self.notify(t!("recover-done-not-copied", name = r.name()));
        }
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
        use pw_ui::dialog::{Dialog, FooterButton, Header, show};
        use pw_ui::widgets::{ButtonKind, NoticeKind, button, notice, row, row_list};
        // Confirmations such as the one on closing come first (windows are shown one at a time)
        if self.recoverable.is_empty() || self.pending.is_some() {
            return;
        }
        enum Act {
            Restore(usize),
            Ask(PathBuf),
            Keep,
            Discard(usize),
        }
        let mut act = None;
        let (title, later, note) = (t!("recover-title"), t!("recover-later"), t!("recover-later-note"));
        let d = Dialog {
            id: egui::Id::unique("pw-recover"),
            title: &title,
            header: Header::Bar,
            body: None,
            width: 640.0,
            note: &note,
            left_button: None,
            buttons: &[FooterButton { kind: ButtonKind::Normal, text: &later, enabled: true }],
            focus_button: None,
        };
        // One primary button per window: "Recover" of the newest document. Not shown while "Discard" is being
        // confirmed
        let main = self.discarding.is_none().then_some(0);
        let height = (ctx.content_rect().height() - 260.0).max(120.0);
        let out = show(ctx, &d, |ui, opened| {
            ui.spacing_mut().item_spacing.y = 16.0;
            ui.label(theme::body(t!("recover-intro")));
            if let Some(e) = &self.recover_error {
                notice(ui, NoticeKind::Error, e);
            }
            egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                row_list(ui, |ui| {
                    for (i, r) in self.recoverable.iter().enumerate() {
                        let asking = self.discarding.as_ref() == Some(&r.file);
                        let id = egui::Id::unique(("pw-recover-row", &r.file, asking));
                        let fill = if asking { theme::DELETE_TINT } else { theme::PAPER };
                        let left = |ui: &mut egui::Ui| {
                            ui.add(egui::Label::new(theme::heading(r.name())).wrap());
                            // Replace only the line with the time, so that the row height does not change
                            if asking {
                                ui.label(theme::note(t!("recover-discard-warning")).color(theme::DELETE_RED));
                            } else {
                                ui.label(theme::note(t!("recover-autosaved", when = ago(r.modified))));
                            }
                            if let Some(o) = &r.original {
                                ui.add(egui::Label::new(theme::note(o.display().to_string())).wrap());
                            }
                        };
                        let right = |ui: &mut egui::Ui| {
                            if asking {
                                if button(ui, ButtonKind::Danger, &t!("recover-discard")).clicked() {
                                    act = Some(Act::Discard(i));
                                }
                                let keep = button(ui, ButtonKind::Normal, &t!("recover-keep"));
                                // It cannot be undone, so the initial choice is "Keep"
                                let first = egui::Id::unique("pw-recover-asked");
                                let seen: Option<PathBuf> = ui.data(|d| d.get_temp(first));
                                if seen.as_ref() != Some(&r.file) {
                                    keep.request_focus();
                                    ui.data_mut(|d| d.insert_temp(first, r.file.clone()));
                                }
                                if keep.clicked() {
                                    act = Some(Act::Keep);
                                }
                                return;
                            }
                            let kind = if main == Some(i) { ButtonKind::Primary } else { ButtonKind::Normal };
                            let restore = button(ui, kind, &t!("recover-restore"));
                            if opened && main == Some(i) {
                                restore.request_focus();
                            }
                            if restore.clicked() {
                                act = Some(Act::Restore(i));
                            }
                            if button(ui, ButtonKind::Normal, &t!("recover-discard")).clicked() {
                                act = Some(Act::Ask(r.file.clone()));
                            }
                        };
                        row(ui, id, i == 0, fill, left, right);
                    }
                });
            });
        });
        if act.is_some() {
            // Start over with the initial choice the next time "Discard" is pressed too
            ctx.data_mut(|d| d.remove::<PathBuf>(egui::Id::unique("pw-recover-asked")));
            self.recover_error = None;
        }
        match act {
            Some(Act::Restore(i)) => match self.recover(i) {
                Ok(()) => {
                    // Recovering another one now would let go of the document just recovered. The rest are
                    // reported at the next startup
                    let rest = self.recoverable.len();
                    if rest > 0 {
                        self.recoverable.clear();
                        self.notify(t!("recover-done-rest", title = self.title.as_str(), count = rest));
                    }
                }
                Err(e) => self.recover_error = Some(t!("recover-failed", error = e.as_str())),
            },
            Some(Act::Ask(file)) => self.discarding = Some(file),
            Some(Act::Keep) => self.discarding = None,
            Some(Act::Discard(i)) => {
                self.discarding = None;
                self.discard_recoverable(i);
            }
            None if out.cancelled || out.button.is_some() => {
                self.recoverable.clear();
                self.discarding = None;
                self.recover_error = None;
            }
            None => {}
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
        claim(&root.join(own.to_string()).join("a.epub"));
        std::fs::write(root.join("4000000001").join("a.path"), Path::new("文書").join("原稿.epub").to_str().unwrap()).unwrap();
        let found = find(&root);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name(), "原稿.epub");
        remove(&found[0]);
        assert!(!root.join("4000000001").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Even with the same number as a Lenpitsu that ended, everything except what it wrote itself is found,
    /// whatever the time of writing. Empty locations are removed.
    #[test]
    fn finds_files_of_a_reused_process_number() {
        let root = std::env::temp_dir().join(format!("pw-recover-reused-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let d = root.join(std::process::id().to_string());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.epub"), b"x").unwrap();
        std::fs::write(d.join("b.epub"), b"x").unwrap();
        claim(&d.join("b.epub"));
        let found = find(&root);
        assert!(found.len() == 1 && found[0].file == d.join("a.epub"));
        let empty = root.join("4000000001");
        std::fs::create_dir_all(&empty).unwrap();
        find(&root);
        assert!(!empty.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
