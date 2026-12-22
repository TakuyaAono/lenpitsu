//! Files: new, open, save, save as, confirmation on closing, and autosave.
//!
//! Saving writes a temporary file, fsyncs it and then replaces the original (a crash while writing does not
//! damage the original). Autosave writes a working file separate from the document
//! (`%LOCALAPPDATA%\PostWord\autosave\`).

use pw_i18n::t;
use std::path::{Path, PathBuf};

use egui::RichText;
use pw_canvas::Canvas;
use pw_core::AiPolicy;
use pw_model::{Document, Session};
use pw_ui::theme;

use super::App;

/// Autosave interval (seconds).
pub const AUTOSAVE_SECS: f64 = 30.0;

/// The operation to perform after asking, when there are unsaved changes or pending proposals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pending {
    New,
    Open,
    Close,
}

/// The window that is the parent of dialogs.
#[cfg(windows)]
struct Parent(isize);

#[cfg(windows)]
impl raw_window_handle::HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let h = std::num::NonZeroIsize::new(self.0).ok_or(raw_window_handle::HandleError::Unavailable)?;
        let raw = raw_window_handle::RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(h));
        // SAFETY: the main window lives until the application ends
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(raw) })
    }
}

#[cfg(windows)]
impl raw_window_handle::HasDisplayHandle for Parent {
    fn display_handle(&self) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::windows())
    }
}

fn policy_name(p: AiPolicy) -> &'static str {
    match p {
        AiPolicy::ReadOnly => "read_only",
        AiPolicy::Approval => "approval",
        AiPolicy::Auto => "auto",
    }
}

fn policy_from(s: &str) -> Option<AiPolicy> {
    match s {
        "read_only" => Some(AiPolicy::ReadOnly),
        "approval" => Some(AiPolicy::Approval),
        "auto" => Some(AiPolicy::Auto),
        _ => None,
    }
}

/// Whether they are the same file (regardless of case and notation).
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()),
    }
}

/// Writes a temporary file, fsyncs it and replaces the original.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// For a document without a language, sets the language of the OS locale (leaves it if specified).
pub(super) fn with_language(mut doc: Document) -> Document {
    if doc.meta.language.is_empty() {
        doc.meta.language = crate::lang::default_document_language();
    }
    doc
}

impl App {
    /// Whether there are unsaved changes (in the text or the document format settings).
    pub fn is_dirty(&self) -> bool {
        self.session.doc().rev() != self.saved_rev || self.format() != self.saved_format
    }

    /// Whether to ask before letting go of the document (close, new, open): when there are unsaved changes or
    /// pending AI proposals. Proposals are not saved in the document, so they are lost when it is let go (for
    /// now we only ask).
    pub fn needs_confirm(&self) -> bool {
        self.is_dirty() || self.ai.queue.pending_count() > 0
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Replaces the document (new, open). Proposals are discarded.
    pub fn replace_document(&mut self, doc: Document, path: Option<PathBuf>) {
        // Delete the autosave of the discarded document too
        self.discard_autosave();
        self.save_hint = None;
        self.title = path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().to_string())
            .or_else(|| (!doc.meta.title.is_empty()).then(|| doc.meta.title.clone()))
            .unwrap_or_else(|| t!("untitled"));
        self.canvas = Canvas::new(&doc);
        self.session = Session::new(doc);
        self.layout_cache = pw_export::LayoutCache::default();
        self.reflow_only = false;
        self.saved_format = self.format();
        self.autosaved_format = self.format();
        self.language_input.clear();
        self.saved_rev = self.session.doc().rev();
        self.autosaved_rev = self.saved_rev;
        self.ai_seen_rev = self.saved_rev;
        self.path = path;
        self.ai.queue = pw_core::ProposalQueue::new();
        self.title_changed = true;
        self.canvas.focus();
    }

    /// File commands. If there are unsaved changes or pending proposals, ask first.
    pub(super) fn file_command(&mut self, c: pw_core::CommandId) {
        use pw_core::ids;
        match c {
            ids::NEW | ids::OPEN => {
                let p = if c == ids::NEW { Pending::New } else { Pending::Open };
                if self.needs_confirm() {
                    self.pending = Some(p);
                } else {
                    self.do_pending(p);
                }
            }
            ids::SAVE => {
                self.save(false);
            }
            ids::SAVE_AS => {
                self.save(true);
            }
            ids::EXPORT_EPUB_REFLOW => self.export_reflow_dialog(),
            _ => {}
        }
    }

    fn do_pending(&mut self, p: Pending) {
        match p {
            Pending::New => self.replace_document(crate::lang::new_document(), None),
            Pending::Open => self.open_dialog(),
            Pending::Close => {
                self.discard_autosave();
                self.close_confirmed = true;
                if let Some(ctx) = &self.ctx {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    fn file_dialog(&self) -> rfd::FileDialog {
        let d = rfd::FileDialog::new().add_filter(t!("file-filter-epub"), &["epub"]);
        #[cfg(windows)]
        let d = match self.hwnd {
            Some(h) => d.set_parent(&Parent(h)),
            None => d,
        };
        d
    }

    fn open_dialog(&mut self) {
        let Some(path) = self.file_dialog().pick_file() else { return };
        self.open_path(&path);
    }

    /// Opens a file.
    pub fn open_path(&mut self, path: &Path) {
        let r = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| pw_export::load(&b));
        match r {
            Ok(l) => {
                let notes = l.notes.clone();
                let policy = l.manifest.as_ref().and_then(|m| m.ai_policy.as_deref()).and_then(policy_from);
                self.replace_document(with_language(l.doc), Some(path.to_path_buf()));
                // Take over the author's layout version of the file (saving again without changing the text
                // does not lay it out again)
                self.layout_cache = l.layout;
                // Keep the form of the opened file. If it has only a reflowable version, keep it reflowable
                // even if another tool made it (a fixed version is added only when the user switches to fixed
                // and saves)
                self.reflow_only = !l.has_fixed;
                self.saved_format = self.format();
                self.autosaved_format = self.format();
                if let Some(p) = policy {
                    self.ai.policy = p;
                }
                let mut msg = t!("file-opened", path = path.display().to_string());
                if !notes.skipped.is_empty() {
                    msg.push_str(&t!("file-opened-skipped", elements = notes.skipped.join(", ")));
                }
                self.notify(msg);
            }
            Err(e) => self.notify(t!("file-open-failed", error = e.to_string())),
        }
    }

    /// Saves. Asks for the destination if `ask` is set or there is none yet. True if saved.
    pub(super) fn save(&mut self, ask: bool) -> bool {
        let (path, reflow_only) = match (&self.path, ask) {
            (Some(p), false) => (p.clone(), self.reflow_only),
            _ => {
                let request = crate::save_dialog::Request {
                    file_name: format!("{}.epub", self.title),
                    dir: self.save_hint.as_ref().or(self.path.as_ref()).and_then(|h| h.parent()).map(Path::to_path_buf),
                    reflow_only: self.reflow_only,
                    parent: self.hwnd,
                };
                match crate::save_dialog::ask(&request) {
                    Ok(Some(c)) => (c.path, c.reflow_only),
                    Ok(None) => return false,
                    Err(e) => {
                        self.notify(t!("file-save-failed", error = e));
                        return false;
                    }
                }
            }
        };
        self.save_as(&path, reflow_only)
    }

    /// Saves to the destination and in the format chosen in the save dialog. The format also goes into the
    /// document format settings (unchanged if saving fails).
    pub fn save_as(&mut self, path: &Path, reflow_only: bool) -> bool {
        let before = std::mem::replace(&mut self.reflow_only, reflow_only);
        match self.save_to(path) {
            Ok(()) => {
                self.path = Some(path.to_path_buf());
                self.title = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| self.title.clone());
                self.title_changed = true;
                let pages = if self.reflow_only {
                    t!("file-saved-reflow-only")
                } else {
                    self.layout_cache.pages().map(|n| t!("file-saved-pages", count = n)).unwrap_or_default()
                };
                self.notify(t!("file-saved", path = path.display().to_string(), pages = pages));
                true
            }
            Err(e) => {
                self.reflow_only = before;
                self.notify(t!("file-save-failed", error = e.to_string()));
                false
            }
        }
    }

    /// Saves to the given path (without a dialog).
    pub fn save_to(&mut self, path: &Path) -> Result<(), String> {
        // For a document without a title, use the destination file name as the title (so that the first save
        // does not write "Untitled")
        if self.session.doc().meta.title.is_empty()
            && let Some(stem) = path.file_stem()
        {
            self.title = stem.to_string_lossy().to_string();
        }
        let bytes = self.serialize(false)?;
        write_atomic(path, &bytes).map_err(|e| e.to_string())?;
        self.saved_rev = self.session.doc().rev();
        self.saved_format = self.format();
        self.discard_autosave();
        self.save_hint = None;
        Ok(())
    }

    fn export_reflow_dialog(&mut self) {
        let d = self.file_dialog().set_file_name(format!("{}.epub", self.title));
        let Some(path) = d.save_file() else { return };
        match self.export_reflow(&path) {
            Ok(()) => self.notify(t!("file-exported", path = path.display().to_string())),
            Err(e) => self.notify(t!("file-export-failed", error = e)),
        }
    }

    /// Exports an EPUB with only the reflowable version. Does not change the destination, the format or the
    /// saved state of the current document.
    pub fn export_reflow(&mut self, path: &Path) -> Result<(), String> {
        if self.path.as_deref().is_some_and(|p| same_file(p, path)) {
            return Err(t!("file-export-onto-self"));
        }
        let bytes = self.serialize_as(true, false)?;
        write_atomic(path, &bytes).map_err(|e| e.to_string())
    }

    /// Writes an EPUB. For `draft` (autosave), or a document set to the reflowable version only, writes only
    /// the reflowable version. Otherwise includes the author's layout version too (laid out again only if the
    /// text changed).
    fn serialize(&mut self, draft: bool) -> Result<Vec<u8>, String> {
        self.serialize_as(self.reflow_only, draft)
    }

    fn serialize_as(&mut self, reflow_only: bool, draft: bool) -> Result<Vec<u8>, String> {
        let opts = pw_export::SaveOptions {
            app_version: env!("CARGO_PKG_VERSION").into(),
            ai_policy: (self.ai.policy != AiPolicy::default()).then(|| policy_name(self.ai.policy).to_string()),
            reflow_only,
            draft,
            untitled: crate::lang::untitled_for(&self.session.doc().meta.language),
        };
        let doc = self.session.doc_for_ops();
        if doc.meta.title.is_empty() && self.title != t!("untitled") {
            doc.meta.title = self.title.clone();
        }
        pw_export::save_with(doc, &opts, &mut self.layout_cache)
    }

    /// Autosave (when there are changes and the interval since the last autosave has passed).
    pub(super) fn autosave(&mut self) {
        let now = self.start.elapsed().as_secs_f64();
        let rev = self.session.doc().rev();
        if (rev == self.autosaved_rev && self.format() == self.autosaved_format) || !self.is_dirty() || now - self.autosaved_at < AUTOSAVE_SECS {
            return;
        }
        self.autosaved_at = now;
        self.autosaved_rev = rev;
        self.autosaved_format = self.format();
        self.autosave_now();
    }

    /// Writes the current document to the autosave location (ignoring the interval). Returns the file
    /// written.
    pub fn autosave_now(&mut self) -> Option<PathBuf> {
        let dir = self.own_autosave_dir()?;
        std::fs::create_dir_all(&dir).ok()?;
        // Write out first (this decides the identifier of a new document, which is used in the file name).
        // Autosave writes only the text (the reflowable version). Layout is done only on a real save, so
        // nothing heavy runs while typing
        let bytes = self.serialize(true).ok()?;
        let file = dir.join(format!("{}.epub", self.autosave_stem()));
        write_atomic(&file, &bytes).ok()?;
        // Also write the original location (to show which document it was on recovery)
        let hint = self.path.clone().or_else(|| self.save_hint.clone());
        let side = file.with_extension("path");
        match hint {
            Some(p) => {
                let _ = std::fs::write(&side, p.to_string_lossy().as_bytes());
            }
            None => {
                let _ = std::fs::remove_file(&side);
            }
        }
        Some(file)
    }

    /// Deletes the autosave of the current document (when saved or discarded).
    pub(super) fn discard_autosave(&mut self) {
        let Some(dir) = self.own_autosave_dir() else { return };
        let stem = self.autosave_stem();
        let _ = std::fs::remove_file(dir.join(format!("{stem}.epub")));
        let _ = std::fs::remove_file(dir.join(format!("{stem}.path")));
        // Remove the folder too once it is empty (if it is not empty, this simply fails)
        let _ = std::fs::remove_dir(&dir);
    }

    /// Autosave location of this process (`autosave\<process ID>`). It is separate per process so that the
    /// autosave of another running Lenpitsu is not mistaken for a document that ended without being saved.
    pub(super) fn own_autosave_dir(&self) -> Option<PathBuf> {
        Some(self.autosave_root.as_ref()?.join(std::process::id().to_string()))
    }

    fn autosave_stem(&self) -> String {
        let id = &self.session.doc().meta.identifier;
        let id = if id.is_empty() { "untitled" } else { id.trim_start_matches("urn:uuid:") };
        // Remove characters that cannot be used in file names
        id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
    }

    /// When a close request arrives. If there are unsaved changes or pending proposals, stop closing and ask.
    pub(super) fn on_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_confirmed && self.needs_confirm() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Close);
        }
    }

    /// Confirmation window for unsaved changes and pending proposals.
    pub(super) fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(p) = self.pending.clone() else { return };
        let (what, go) = match p {
            Pending::New => ("confirm-before-new", "confirm-go-new"),
            Pending::Open => ("confirm-before-open", "confirm-go-open"),
            Pending::Close => ("confirm-before-close", "confirm-go-close"),
        };
        let dirty = self.is_dirty();
        let proposals = self.ai.queue.pending_count();
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("pw-confirm-save")).show(ctx, |ui| {
            ui.set_width(380.0);
            if dirty {
                ui.label(RichText::new(t!("confirm-unsaved", title = self.title.as_str())).strong());
            }
            if proposals > 0 {
                ui.label(RichText::new(t!("confirm-pending-proposals", count = proposals)).strong());
                let mut note = t!("confirm-proposals-lost", action = pw_i18n::tr(go));
                if dirty {
                    note.push_str(&t!("confirm-proposals-lost.saved"));
                }
                ui.label(
                    RichText::new(note)
                        .color(theme::INK_SOFT),
                );
            }
            if dirty {
                ui.label(RichText::new(pw_i18n::tr(what)).color(theme::INK_SOFT));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if dirty {
                    if ui.button(t!("confirm-save")).clicked() {
                        choice = Some(0);
                    }
                    if ui.button(t!("confirm-dont-save")).clicked() {
                        choice = Some(1);
                    }
                } else if ui.button(pw_i18n::tr(go)).clicked() {
                    // There are no changes to save. Discard the proposals and go on
                    choice = Some(1);
                }
                if ui.button(t!("confirm-cancel")).clicked() {
                    choice = Some(2);
                }
            });
        });
        match choice {
            Some(0) => {
                self.pending = None;
                if self.save(false) {
                    self.do_pending(p);
                }
            }
            Some(1) => {
                self.pending = None;
                self.do_pending(p);
            }
            Some(2) => self.pending = None,
            _ => {}
        }
    }
}

