//! Files: new, open, save, save as, confirmation on closing, and autosave.
//!
//! Saving writes a temporary file, fsyncs it and then replaces the original (a crash while writing does not
//! damage the original). Autosave writes a working file separate from the document
//! (`%LOCALAPPDATA%\PostWord\autosave\`).

use pw_i18n::t;
use std::path::{Path, PathBuf};

use pw_canvas::Canvas;
use pw_core::AiPolicy;
use pw_export::UNTITLED;
use pw_model::{Document, FontEmbedding, Session};
use pw_ui::theme;

use super::{App, font_embed, math, ruby};

/// Autosave interval (seconds).
pub const AUTOSAVE_SECS: f64 = 30.0;

/// An autosave being written on another thread, and the document revision at that time.
pub(super) struct Autosaving {
    thread: std::thread::JoinHandle<Option<PathBuf>>,
    rev: u64,
    format: super::DocFormat,
}

/// The operation to perform after asking, when there are unsaved changes or pending proposals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pending {
    New,
    Open,
    Close,
}

/// Things in the opened file that Lenpitsu cannot read and that overwriting would lose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Losses {
    file: PathBuf,
    /// Kinds shown on screen (numbers in [`LOSS_KEYS`]; ascending, no duplicates).
    kinds: Vec<usize>,
}

/// Names of the kinds of things that would be lost.
const LOSS_KEYS: [&str; 20] =
    ["loss-image", "loss-math", "loss-aside", "loss-rule", "loss-text", "loss-format",
     "loss-style", "loss-media", "loss-metadata", "loss-vertical", "loss-chapters", "loss-links", "loss-newer", "loss-settings",
     "loss-script", "loss-embed", "loss-files", "loss-rendition", "loss-toc", "loss-details"];

impl Losses {
    pub(super) fn new(file: &Path, notes: &pw_export::ReadNotes) -> Option<Self> {
        let skipped = notes.skipped.iter().map(|n| match n.as_str() {
            "figure" | "img" | "svg" => Some(0),
            "math" => Some(1),
            "aside" => Some(2),
            "hr" => Some(3),
            "style" => Some(6),
            "script" => Some(14),
            _ => Some(4),
        });
        use pw_export::PackagePart as P;
        let package = notes.package.iter().map(|p| match p {
            P::Style => 6,
            P::Media => 7,
            P::Metadata => 8,
            P::Vertical => 9,
            P::Chapters => 10,
            P::Links => 11,
            P::Newer => 12,
            P::Files => 16,
            P::Rendition => 17,
            P::Toc => 18,
            P::Details => 19,
        });
        let flattened = notes.flattened.iter().map(|n| match n.as_str() {
            "input" | "button" | "select" | "textarea" | "form" | "option" | "dialog" => 14,
            "video" | "audio" | "source" | "track" | "iframe" | "object" | "embed" | "canvas" | "picture" => 15,
            _ => 5,
        });
        let mut kinds: Vec<usize> = skipped.flatten().chain(flattened).chain(notes.settings_lost.then_some(13)).chain(package).collect();
        kinds.sort_unstable();
        kinds.dedup();
        (!kinds.is_empty()).then(|| Self { file: file.to_path_buf(), kinds })
    }

    pub(super) fn file(&self) -> &Path {
        &self.file
    }

    fn names(&self) -> Vec<String> {
        self.kinds.iter().map(|&k| pw_i18n::tr(LOSS_KEYS[k])).collect()
    }
}

/// Time and size of the file when opened or saved (to tell whether it changed elsewhere).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct OnDisk {
    path: PathBuf,
    modified: Option<std::time::SystemTime>,
    len: u64,
    /// Written by Lenpitsu, and all of it can be read by this version.
    safe: bool,
}

impl OnDisk {
    pub(super) fn of(path: &Path) -> Option<Self> {
        let m = std::fs::metadata(path).ok()?;
        Some(Self { path: path.to_path_buf(), modified: m.modified().ok(), len: m.len(), safe: false })
    }

    /// Whether the file is as it was when opened or saved, and needs no copy.
    pub(super) fn is_safe(&self, path: &Path) -> bool {
        self.safe && same_file(&self.path, path) && !self.changed(path)
    }

    /// `path` is this file, and its time or size differs. False if it is gone, since there is nothing to
    /// lose.
    pub(super) fn changed(&self, path: &Path) -> bool {
        same_file(&self.path, path) && Self::of(path).is_some_and(|now| (now.modified, now.len) != (self.modified, self.len))
    }
}

/// An overwrite being confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overwrite {
    path: PathBuf,
    reflow_only: bool,
    /// Asking about a change made elsewhere after opening (if false, asking about things that would be lost).
    changed: bool,
    /// The operation to continue with once saved.
    then: Option<Pending>,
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

pub(super) fn policy_from(s: &str) -> Option<AiPolicy> {
    match s {
        "read_only" => Some(AiPolicy::ReadOnly),
        "approval" => Some(AiPolicy::Approval),
        "auto" => Some(AiPolicy::Auto),
        _ => None,
    }
}

/// Export format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Export {
    Pdf,
    Docx,
    Markdown,
    /// EPUB with only the author's layout version.
    EpubFixed,
    /// EPUB with only the reflowable version.
    EpubReflow,
}

impl Export {
    fn extension(self) -> &'static str {
        match self {
            Export::Pdf => "pdf",
            Export::Docx => "docx",
            Export::Markdown => "md",
            Export::EpubFixed | Export::EpubReflow => "epub",
        }
    }

    fn filter_name(self) -> String {
        match self {
            Export::Pdf => t!("file-filter-pdf"),
            Export::Docx => t!("file-filter-docx"),
            Export::Markdown => t!("file-filter-md"),
            Export::EpubFixed | Export::EpubReflow => t!("file-filter-epub"),
        }
    }
}

/// Whether the title came from the file name (on opening). For files of older Lenpitsu versions without a
/// record, a title equal to the file name or "Untitled" is taken to come from the file name. The title of a
/// file made by another tool is kept as set by the author.
pub(super) fn title_is_from_file(title: &str, manifest: Option<&pw_export::AppManifest>, path: Option<&Path>) -> bool {
    if title.is_empty() {
        return true;
    }
    let Some(m) = manifest else { return false };
    m.title_from_file.unwrap_or_else(|| {
        let stem = path.and_then(Path::file_stem).map(|s| s.to_string_lossy());
        // 「無題」 and "Untitled" are temporary titles set by versions up to 2026-12-22
        stem.is_some_and(|s| s == title) || ["無題", "Untitled", UNTITLED].contains(&title)
    })
}

/// Turns a title into a form usable as a Windows file name (characters not allowed become full-width ones or
/// `_`).
pub(super) fn file_stem_for(title: &str) -> String {
    let s: String = title
        .chars()
        .map(|c| match c {
            '\\' => '＼',
            '/' => '／',
            ':' => '：',
            '*' => '＊',
            '?' => '？',
            '"' => '”',
            '<' => '＜',
            '>' => '＞',
            '|' => '｜',
            c if c.is_control() => '_',
            c => c,
        })
        .take(120)
        .collect();
    // On Linux and others, the length of a name is counted in bytes (up to 255; room is left for the mark of
    // the form and the extension)
    let s = if cfg!(windows) { &s[..] } else { &s[..s.floor_char_boundary(230)] };
    let s = s.trim().trim_end_matches(['.', ' ']);
    let base = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let numbered = |p: &str| base.strip_prefix(p).is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()));
    if s.is_empty() {
        UNTITLED.into()
    } else if ["CON", "PRN", "AUX", "NUL"].contains(&base.as_str()) || numbered("COM") || numbered("LPT") {
        format!("_{s}")
    } else {
        s.to_string()
    }
}

/// Whether they are the same file (regardless of case and notation).
pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()),
    }
}

/// Writes a temporary file, fsyncs it and replaces the original.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    // For a link, keep the link and rewrite the file it points to
    let linked = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    let real = linked.then(|| std::fs::canonicalize(path).ok()).flatten();
    let path = real.as_deref().unwrap_or(path);
    // Files set to read-only are not replaced
    let was = std::fs::metadata(path).ok().map(|m| m.permissions());
    if was.as_ref().is_some_and(|p| p.readonly()) {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    // Adding to a long name goes over the limit of the length of names
    let name: String = path.file_name().map(|n| n.to_string_lossy().chars().take(40).collect()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    {
        let mut f = std::fs::File::create(&tmp)?;
        // Do not change who can read the original file (on Windows it is inherited from the folder)
        #[cfg(unix)]
        if let Some(p) = was {
            let _ = f.set_permissions(p);
        }
        let done = f.write_all(bytes).and_then(|()| f.sync_all());
        drop(f);
        // Do not leave a partly written file (such as when there is not enough space)
        done.inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
    }
    // The file cannot be replaced while an antivirus or sync program is reading it. Wait a little and try
    // again
    let mut done = std::fs::rename(&tmp, path);
    for _ in 0..10 {
        if done.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        done = std::fs::rename(&tmp, path);
    }
    done.inspect_err(|_| {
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
    pub fn replace_document(&mut self, mut doc: Document, path: Option<PathBuf>) {
        // Delete the autosave of the discarded document too
        self.discard_autosave();
        self.save_hint = None;
        self.title = path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().to_string())
            .or_else(|| (!doc.meta.title.is_empty()).then(|| doc.meta.title.clone()))
            .unwrap_or_else(|| UNTITLED.into());
        doc.meta.title_from_file = doc.meta.title.is_empty();
        // Keep what was copied, so that it can be pasted after switching documents
        let copied = self.canvas.take_copied();
        let overwrite = self.canvas.overwrite();
        let clip = self.canvas.clip_link();
        self.canvas = Canvas::new(&doc);
        self.canvas.set_overwrite(overwrite);
        self.save_secs = None;
        self.canvas.set_copied(copied);
        self.canvas.set_clip_link(clip);
        self.canvas_fonts = None;
        // Always start in the writing view when opening
        self.page_view = None;
        self.told_same_look = false;
        self.font_panel = None;
        self.look_list = None;
        self.style_panel = None;
        self.find.next_document();
        self.forget_versions();
        self.session = Session::new(doc);
        self.check_missing_fonts();
        // Permissions are per document. Do not carry over those of the previous document
        self.ai.next_document();
        self.proof.next_document();
        self.layout_cache = pw_export::LayoutCache::default();
        self.reflow_only = false;
        self.losses = None;
        self.on_disk = None;
        self.overwrite = None;
        self.embed_before = None;
        self.saved_format = self.format();
        self.autosaved_format = self.format();
        self.doc_settings = None;
        self.saved_rev = self.session.doc().rev();
        self.autosaved_rev = self.saved_rev;
        self.ai_seen_rev = self.saved_rev;
        self.path = path;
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
            ids::SAVE => self.save(false, None),
            ids::SAVE_AS => self.save(true, None),
            ids::EXPORT_PDF => self.export_dialog(Export::Pdf),
            ids::EXPORT_DOCX => self.export_dialog(Export::Docx),
            ids::EXPORT_MD => self.export_dialog(Export::Markdown),
            ids::EXPORT_EPUB_FIXED => self.export_dialog(Export::EpubFixed),
            ids::EXPORT_EPUB_REFLOW => self.export_dialog(Export::EpubReflow),
            _ => {}
        }
    }

    pub(super) fn do_pending(&mut self, p: Pending) {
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

    fn file_dialog(&self, filter: String, extension: &str) -> rfd::FileDialog {
        self.file_dialog_for(filter, &[extension])
    }

    pub(super) fn file_dialog_for(&self, filter: String, extensions: &[&str]) -> rfd::FileDialog {
        let d = rfd::FileDialog::new().add_filter(filter, extensions);
        #[cfg(windows)]
        let d = match self.hwnd {
            Some(h) => d.set_parent(&Parent(h)),
            None => d,
        };
        d
    }

    fn open_dialog(&mut self) {
        let Some(path) = self.file_dialog(t!("file-filter-epub"), "epub").pick_file() else { return };
        self.open_path(&path);
    }

    /// Opens a file.
    pub fn open_path(&mut self, path: &Path) {
        // Remember the time and size from before reading, so that a change during reading is noticed too
        let on_disk = OnDisk::of(path);
        let r = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| pw_export::load(&b));
        match r {
            Ok(l) => {
                let notes = l.notes.clone();
                let policy = l.manifest.as_ref().and_then(|m| m.ai_policy.as_deref()).and_then(policy_from);
                let from_file = title_is_from_file(&l.doc.meta.title, l.manifest.as_ref(), Some(path));
                self.replace_document(with_language(l.doc), Some(path.to_path_buf()));
                self.session.doc_for_ops().meta.title_from_file = from_file;
                self.losses = Losses::new(path, &notes);
                let safe = l.manifest.is_some() && self.losses.is_none();
                self.on_disk = on_disk.map(|d| OnDisk { safe, ..d });
                // Take over the author's layout version of the file (saving again without changing the text
                // does not lay it out again)
                self.layout_cache = l.layout;
                // Keep the form of the opened file. If it has only a reflowable version, keep it reflowable
                // even if another tool made it (a fixed version is added only when the user switches to fixed
                // and saves) A file that has only a reflowable version because its pages could not be laid
                // out goes back to its former form
                self.reflow_only = !l.has_fixed && !l.manifest.as_ref().is_some_and(|m| m.layout_failed);
                // Automatic approval applies only to files known to have been given it on this PC.
                // Permissions that restrict are taken as they are
                let untrusted = policy == Some(AiPolicy::Auto) && !self.is_trusted(&self.session.doc().meta.identifier, path);
                self.ai.policy = policy.filter(|_| !untrusted).unwrap_or_default();
                self.saved_format = self.format();
                self.autosaved_format = self.format();
                let mut msg = t!("file-opened", path = path.display().to_string());
                if let Some(l) = &self.losses {
                    // Use only the file name, so that the names of what would be lost fit in the bar
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    msg = t!("file-opened", path = name);
                    msg.push_str(&t!("file-opened-skipped", elements = l.names().join(&t!("list-separator"))));
                }
                if notes.settings_lost {
                    msg.push_str(&t!("file-opened-settings-lost"));
                }
                if untrusted {
                    msg.push_str(&t!("file-opened-auto-refused"));
                }
                self.notify(msg);
            }
            Err(e) => self.notify(t!("file-open-failed", error = e.to_string())),
        }
    }

    /// Saves. Asks for the destination if `ask` is set or there is none yet. Continues with `then` if saved.
    /// If overwriting would lose something from the original file, asks first.
    pub(super) fn save(&mut self, ask: bool, then: Option<Pending>) {
        let (path, reflow_only) = match (&self.path, ask) {
            (Some(p), false) => (p.clone(), self.reflow_only),
            _ => {
                let request = crate::save_dialog::Request {
                    file_name: format!("{}.epub", file_stem_for(&self.title)),
                    dir: self.save_hint.as_ref().or(self.path.as_ref()).and_then(|h| h.parent()).map(Path::to_path_buf),
                    reflow_only: self.reflow_only,
                    fonts: self.session.doc().embedding != FontEmbedding::Never,
                    parent: self.hwnd,
                };
                match crate::save_dialog::ask(&request) {
                    Ok(Some(c)) => {
                        self.take_font_check(c.reflow_only, c.fonts);
                        (c.path, c.reflow_only)
                    }
                    Ok(None) => return,
                    Err(e) => {
                        self.notify(t!("file-save-failed", error = e));
                        return;
                    }
                }
            }
        };
        self.save_checked(path, reflow_only, then);
    }

    /// Takes the format and the check box chosen in "Save as". With only the reflowable version, a check box
    /// left checked changes nothing (it is checked by default, so it does not count as a request to include
    /// fonts). If it is cleared, no fonts are included in either format.
    pub fn take_font_check(&mut self, reflow_only: bool, on: bool) {
        if !reflow_only || !on {
            self.choose_embedding(on);
        }
    }

    /// Puts the check box of "Save as" into the settings of the document. It goes back if the document is not
    /// saved.
    pub fn choose_embedding(&mut self, on: bool) {
        self.embed_before = Some(self.session.doc().embedding);
        self.embed_on_save(on);
    }

    /// Puts the check box of "Save as" into the settings of the document. Cleared means "None"; checked in a
    /// document set to "None" means "Redistributable fonts". Otherwise nothing changes.
    pub fn embed_on_save(&mut self, on: bool) {
        let doc = self.session.doc_for_ops();
        match (on, doc.embedding) {
            (false, _) => doc.embedding = FontEmbedding::Never,
            (true, FontEmbedding::Never) => doc.embedding = FontEmbedding::Auto,
            (true, _) => {}
        }
    }

    /// The document was not saved, so the setting changed with the check box of the save dialog goes back.
    fn restore_embedding(&mut self) {
        if let Some(e) = self.embed_before.take() {
            self.session.doc_for_ops().embedding = e;
        }
    }

    /// Saves to the known destination. If that overwrites a file changed elsewhere after it was opened, or a
    /// file with things that would be lost, opens the confirmation window instead of saving.
    pub fn save_checked(&mut self, path: PathBuf, reflow_only: bool, then: Option<Pending>) {
        if self.on_disk.as_ref().is_some_and(|d| d.changed(&path)) {
            self.overwrite = Some(Overwrite { path, reflow_only, changed: true, then });
        } else {
            self.save_over(path, reflow_only, then);
        }
    }

    /// If this overwrites a file with things that would be lost, open the confirmation window instead of
    /// saving.
    fn save_over(&mut self, path: PathBuf, reflow_only: bool, then: Option<Pending>) {
        if self.losses.as_ref().is_some_and(|l| same_file(&l.file, &path)) {
            self.overwrite = Some(Overwrite { path, reflow_only, changed: false, then });
        } else {
            self.start_save(super::status::Saving { path, reflow_only, then, drop_losses: false, got: None, shown: false });
        }
    }

    /// Saves. If it is likely to take time, draws "Saving" once before starting (because the screen stops
    /// while saving).
    fn start_save(&mut self, s: super::status::Saving) {
        if self.saves_slowly() {
            self.saving = Some(s);
        } else {
            self.finish_save(s);
        }
    }

    /// If "Saving" has been drawn, saves.
    pub(super) fn finish_shown_save(&mut self) {
        if let Some(s) = self.saving.take_if(|s| s.shown) {
            self.finish_save(s);
        }
    }

    /// Saves to the same place again after getting fonts. If the file changed elsewhere, the usual
    /// confirmation appears.
    pub(super) fn save_with_got(&mut self, path: PathBuf, then: Option<Pending>, got: super::font_warn::Got) {
        if self.on_disk.as_ref().is_some_and(|d| d.changed(&path)) {
            self.save_checked(path, self.reflow_only, then);
        } else {
            self.start_save(super::status::Saving { path, reflow_only: self.reflow_only, then, drop_losses: false, got: Some(got), shown: false });
        }
    }

    fn finish_save(&mut self, s: super::status::Saving) {
        let named = self.path.as_deref() != Some(&s.path);
        let saved = self.save_as(&s.path, s.reflow_only);
        if saved {
            self.embed_before = None;
        } else {
            self.restore_embedding();
        }
        if saved {
            if s.drop_losses {
                // The original contents are gone
                self.losses = None;
            }
            if let Some(g) = &s.got {
                self.tell_got(g);
            }
            if self.warn_left_fonts(named || s.got.is_some(), s.path, s.then.clone()) {
                if let Some(g) = s.got {
                    self.show_get_failure(g);
                }
            } else if let Some(p) = s.then {
                self.do_pending(p);
            }
        }
    }

    /// Window that tells the user overwriting would lose something (changes made elsewhere, or things
    /// Lenpitsu cannot handle).
    pub(super) fn overwrite_window(&mut self, ctx: &egui::Context) {
        use pw_ui::dialog::{Dialog, FooterButton, Header, show};
        use pw_ui::widgets::ButtonKind;
        let Some(o) = self.overwrite.clone() else { return };
        let names = self.losses.as_ref().filter(|_| !o.changed).map(Losses::names).unwrap_or_default();
        let name = o.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let title = if o.changed { t!("overwrite-changed-title") } else { t!("overwrite-title") };
        let (other, over, cancel) = (t!("overwrite-other-name"), t!("overwrite-anyway"), t!("confirm-cancel"));
        let b = |kind, text| FooterButton { kind, text, enabled: true };
        let buttons =
            [b(ButtonKind::Primary, &other), b(ButtonKind::Danger, &over), b(ButtonKind::Normal, &cancel)];
        let d = Dialog {
            id: egui::Id::unique("pw-overwrite"),
            title: &title,
            header: Header::Plain,
            body: None,
            width: 500.0,
            note: "",
            left_button: None,
            buttons: &buttons,
            focus_button: Some(0),
        };
        let out = show(ctx, &d, |ui, _| {
            let body = if o.changed { t!("overwrite-changed-body", file = name) } else { t!("overwrite-body", file = name) };
            ui.add(egui::Label::new(theme::body(body)).wrap());
            ui.add_space(4.0);
            // Scrolls, so that the buttons at the bottom can be seen even in a low window
            let room = (ui.ctx().content_rect().height() - 300.0).max(48.0);
            egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for n in &names {
                    ui.add(egui::Label::new(theme::body(format!("・ {n}"))).wrap());
                }
            });
            ui.add_space(4.0);
            ui.add(egui::Label::new(theme::body(t!("overwrite-hint")).color(theme::INK_SOFT)).wrap());
        });
        match out.button {
            Some(0) => {
                self.overwrite = None;
                self.restore_embedding();
                self.save(true, o.then);
            }
            Some(1) => {
                self.overwrite = None;
                if o.changed {
                    // If there are also things Lenpitsu cannot handle, ask about those next
                    self.save_over(o.path, o.reflow_only, o.then);
                } else {
                    self.start_save(super::status::Saving { path: o.path, reflow_only: o.reflow_only, then: o.then, drop_losses: true, got: None, shown: false });
                }
            }
            _ if out.cancelled || out.button.is_some() => {
                self.overwrite = None;
                self.restore_embedding();
            }
            _ => {}
        }
    }

    /// Saves to the destination and in the format chosen in the save dialog. The format also goes into the
    /// document format settings (unchanged if saving fails).
    pub fn save_as(&mut self, path: &Path, reflow_only: bool) -> bool {
        let before = std::mem::replace(&mut self.reflow_only, reflow_only);
        let started = std::time::Instant::now();
        let saved = self.save_to(path);
        self.save_secs = Some(started.elapsed().as_secs_f32());
        match saved {
            Ok(()) => {
                self.path = Some(path.to_path_buf());
                self.title = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| self.title.clone());
                self.title_changed = true;
                let pages = if self.reflow_only {
                    t!("file-saved-reflow-only")
                } else if self.layout_cache.failed() {
                    t!("file-saved-layout-failed")
                } else {
                    self.layout_cache.pages().map(|n| t!("file-saved-pages", count = n)).unwrap_or_default()
                };
                let mut msg = t!("file-saved", path = path.display().to_string(), pages = pages.clone());
                if let Some(p) = &self.kept_original {
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    msg = t!("file-saved-original-kept", file = name, pages = pages, path = p.display().to_string());
                }
                self.notify(msg);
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
        // For a document whose title the author did not set, uses the destination file name as the title.
        // Saving under another name changes the title too (a title set by the author does not change).
        let before = (self.title.clone(), self.session.doc().meta.title.clone());
        if self.session.doc().meta.title_from_file
            && let Some(stem) = path.file_stem()
        {
            self.title = stem.to_string_lossy().to_string();
            self.session.doc_for_ops().meta.title = self.title.clone();
        }
        self.kept_original = None;
        let written = self.serialize(false).and_then(|b| {
            self.kept_original = self.keep_original(path)?;
            write_atomic(path, &b).map_err(|e| e.to_string())
        });
        if let Err(e) = written {
            self.title = before.0;
            self.session.doc_for_ops().meta.title = before.1;
            return Err(e);
        }
        self.saved_rev = self.session.doc().rev();
        self.saved_format = self.format();
        self.on_disk = OnDisk::of(path).map(|d| OnDisk { safe: true, ..d });
        // The original contents are gone, because the file was saved over
        self.losses.take_if(|l| same_file(&l.file, path));
        self.remember_trust(path);
        self.discard_autosave();
        self.save_hint = None;
        Ok(())
    }

    /// Whether the document has a name (it has a file, or a title was set).
    fn is_named(&self) -> bool {
        self.path.is_some() || self.title != UNTITLED
    }

    /// The file name first shown in the export dialog. EPUB gets a mark of its form so that it can be told
    /// from the original document (the same in every UI language).
    pub fn export_name(&self, form: Export) -> String {
        let mark = match form {
            Export::EpubFixed if self.is_named() => "-fixed",
            Export::EpubReflow if self.is_named() => "-reflow",
            _ => "",
        };
        format!("{}{mark}.{}", file_stem_for(&self.title), form.extension())
    }

    /// Matches the file name and the window title after the title changed through undo or an AI proposal.
    pub(super) fn sync_title(&mut self) {
        let stem = self.path.as_deref().and_then(Path::file_stem).map(|s| s.to_string_lossy().to_string());
        let meta = &mut self.session.doc_for_ops().meta;
        match stem {
            // A title restored by undo may be the previous file name
            Some(s) if meta.title_from_file => meta.title = s,
            Some(_) => {}
            None if self.save_hint.is_none() => {
                let title = if meta.title.is_empty() { UNTITLED.to_string() } else { meta.title.clone() };
                self.title_changed |= title != self.title;
                self.title = title;
            }
            None => {}
        }
    }

    /// The text shown in the bottom bar after exporting. `dropped` holds the fonts that could not be used
    /// because including them is forbidden.
    #[doc(hidden)]
    pub fn exported(&self, form: Export, path: &Path, dropped: &[String]) -> String {
        let mut notes = Vec::new();
        if !dropped.is_empty() {
            let names: Vec<String> = dropped.iter().map(|n| super::font_list::shown_name(n)).collect();
            notes.push(t!("file-exported-fonts", fonts = names.join(&t!("list-separator"))));
        }
        let frames = pw_export::images::unshown(self.session.doc());
        if frames > 0 && matches!(form, Export::Pdf | Export::Docx) {
            notes.push(t!("file-exported-pictures", count = frames));
        }
        if form == Export::EpubFixed {
            notes.extend(self.left_fonts_note());
        }
        if form == Export::Docx && self.has_shown_toc() {
            notes.push(t!("toc-docx-note"));
        }
        // The path can be long, and what does not fit in the bar is cut off. Put what people should read
        // first
        notes.push(t!("file-exported", path = path.display().to_string()));
        notes.join(" / ")
    }

    fn export_dialog(&mut self, form: Export) {
        let ext = form.extension();
        let mut d = self.file_dialog(form.filter_name(), ext).set_file_name(self.export_name(form));
        if let Some(dir) = self.path.as_deref().and_then(Path::parent) {
            d = d.set_directory(dir);
        }
        let Some(path) = d.save_file() else { return };
        match self.export(form, &path) {
            Ok(dropped) => self.notify(self.exported(form, &path, &dropped)),
            Err(e) => self.notify(t!("file-export-failed", error = e)),
        }
    }

    /// Exports a copy. Does not change the destination, the format or the saved state of the current
    /// document. Returns the names of fonts that must not be embedded and were replaced with another font
    /// (PDF only).
    pub fn export(&mut self, form: Export, path: &Path) -> Result<Vec<String>, String> {
        let mut dropped = Vec::new();
        if self.path.as_deref().is_some_and(|p| same_file(p, path)) {
            return Err(t!("file-export-onto-self"));
        }
        let title = match self.session.doc().meta.title.as_str() {
            // For a document without a name, use the name of the exported file as the title (do not leave
            // "NewDocument" as the title)
            "" if !self.is_named() => path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
            "" => self.title.clone(),
            s => s.to_string(),
        };
        let bytes = match form {
            Export::Pdf => {
                let (bytes, d) = pw_export::layout::pdf_with_notes(self.session.doc(), &title)?;
                dropped = d;
                bytes
            }
            Export::Docx => pw_export::docx::write(self.session.doc(), &title)?,
            Export::Markdown => {
                let folder = format!("{}_images", path.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default());
                let images = self.write_picture_folder(&path.with_file_name(&folder))?;
                pw_export::markdown::write_with(self.session.doc(), &folder, &images).into_bytes()
            }
            Export::EpubFixed => {
                let opts = pw_export::SaveOptions { untitled: title, free_fonts: self.free_fonts(), ..Default::default() };
                pw_export::save_fixed_with(self.session.doc_for_ops(), &opts, &mut self.layout_cache)?
            }
            Export::EpubReflow => self.serialize_as(true, false, title)?,
        };
        if matches!(form, Export::EpubFixed | Export::EpubReflow) {
            self.keep_original(path)?;
        }
        write_atomic(path, &bytes).map_err(|e| e.to_string())?;
        Ok(dropped)
    }

    /// Writes the picture folder next to the Markdown file. Not created when there are no pictures. If a file
    /// of the same name with different contents exists, uses another name instead of overwriting it. Returns
    /// the names used.
    fn write_picture_folder(&self, dir: &Path) -> Result<pw_export::images::Images, String> {
        let differs = |name: &str, image: &pw_model::ImageData| {
            let to = dir.join(name);
            to.exists() && std::fs::read(&to).ok().as_deref() != Some(image.bytes())
        };
        let images = pw_export::images::Images::avoiding(self.session.doc(), differs);
        if images.files().next().is_none() {
            return Ok(images);
        }
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        for (image, name) in images.files() {
            // If a file with the same contents already exists, do not write
            if !dir.join(name).exists() {
                write_atomic(&dir.join(name), image.bytes()).map_err(|e| e.to_string())?;
            }
        }
        Ok(images)
    }

    /// Writes an EPUB. For `draft` (autosave), or a document set to the reflowable version only, writes only
    /// the reflowable version. Otherwise includes the author's layout version too (laid out again only if the
    /// text changed).
    fn serialize(&mut self, draft: bool) -> Result<Vec<u8>, String> {
        self.serialize_as(self.reflow_only, draft, UNTITLED.into())
    }

    fn serialize_as(&mut self, reflow_only: bool, draft: bool, untitled: String) -> Result<Vec<u8>, String> {
        let opts = self.save_options(reflow_only, draft, untitled);
        self.titled_doc();
        pw_export::save_with(self.session.doc_for_ops(), &opts, &mut self.layout_cache)
    }

    pub(super) fn save_options(&self, reflow_only: bool, draft: bool, untitled: String) -> pw_export::SaveOptions {
        pw_export::SaveOptions {
            app_version: env!("LENPITSU_VERSION").into(),
            ai_policy: (self.ai.policy != AiPolicy::default()).then(|| policy_name(self.ai.policy).to_string()),
            reflow_only,
            draft,
            title_from_file: self.session.doc().meta.title_from_file,
            untitled,
            free_fonts: self.free_fonts(),
        }
    }

    /// The document to export. If the title is empty and there is a file name, put that in the title.
    pub(super) fn titled_doc(&mut self) -> &mut Document {
        let named = self.is_named();
        let doc = self.session.doc_for_ops();
        if doc.meta.title.is_empty() && named {
            doc.meta.title = self.title.clone();
        }
        doc
    }

    /// Autosave (when there are changes and the interval since the last autosave has passed).
    pub(super) fn autosave(&mut self) {
        self.autosave_at(self.start.elapsed().as_secs_f64());
    }

    /// Moves the clock forward by `secs` seconds (for tests, to avoid waiting 30 seconds for autosave).
    pub fn pass_time(&mut self, secs: f64) {
        self.start -= std::time::Duration::from_secs_f64(secs);
    }

    /// Autosave at time `now` (seconds since startup). Writing takes time for documents with many pictures,
    /// so it is written on another thread, and the next call after it finishes receives the result.
    pub fn autosave_at(&mut self, now: f64) {
        // After switching to another window, nothing is drawn unless asked for. Schedule the next time to
        // look
        let later = |ctx: &Option<egui::Context>, secs: f64| {
            if let Some(ctx) = ctx {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(secs.clamp(0.1, AUTOSAVE_SECS)));
            }
        };
        let rev = self.session.doc().rev();
        if let Some(s) = self.autosaving.as_ref().filter(|s| !s.thread.is_finished()) {
            if s.rev != rev || s.format != self.format() {
                later(&self.ctx, 1.0);
            }
            return;
        }
        self.finish_autosave();
        if (rev == self.autosaved_rev && self.format() == self.autosaved_format) || !self.is_dirty() {
            return;
        }
        let left = self.autosaved_at + AUTOSAVE_SECS - now;
        if left > 0.0 {
            later(&self.ctx, left);
            return;
        }
        self.autosaved_at = now;
        let Some(job) = self.autosave_job() else { return };
        let ctx = self.ctx.clone();
        let thread = std::thread::spawn(move || {
            let file = job();
            // Report the write failure without waiting for user input
            if let Some(ctx) = ctx.filter(|_| file.is_none()) {
                ctx.request_repaint();
            }
            file
        });
        self.autosaving = Some(Autosaving { thread, rev, format: self.format() });
    }

    /// If an autosave is being written, waits for it to finish and receives the result.
    pub fn finish_autosave(&mut self) {
        let Some(s) = self.autosaving.take() else { return };
        // Mark it as done only if it was written. If not, try again at the next interval
        if s.thread.join().ok().flatten().is_some() {
            self.autosaved_rev = s.rev;
            self.autosaved_format = s.format;
            self.autosave_failed = false;
        } else if !std::mem::replace(&mut self.autosave_failed, true) {
            self.notify(t!("autosave-failed"));
        }
    }

    /// Writes the current document to the autosave location (ignoring the interval, and waiting until it is
    /// written). Returns the file written.
    pub fn autosave_now(&mut self) -> Option<PathBuf> {
        self.finish_autosave();
        self.autosave_job()?()
    }

    /// The job of writing the current document to the autosave location. It uses a copy of the document, so
    /// it can run on another thread.
    fn autosave_job(&mut self) -> Option<impl FnOnce() -> Option<PathBuf> + Send + use<>> {
        let dir = self.own_autosave_dir()?;
        // Autosave writes only the text (the reflowable version). Layout is done only on a real save
        let opts = self.save_options(self.reflow_only, true, UNTITLED.into());
        // Decide the identifier of a new document here (it is used in the file name)
        let doc = self.titled_doc();
        if doc.meta.identifier.is_empty() {
            doc.meta.identifier = pw_export::new_uuid_urn();
        }
        let mut doc = doc.clone();
        let mut cache = self.layout_cache.for_draft();
        let file = self.own_autosave_file(&dir);
        // Also write the original location (to show which document it was on recovery)
        let hint = self.path.clone().or_else(|| self.save_hint.clone());
        Some(move || {
            std::fs::create_dir_all(&dir).ok()?;
            let bytes = pw_export::save_with(&mut doc, &opts, &mut cache).ok()?;
            super::recover::claim(&file);
            write_atomic(&file, &bytes).ok()?;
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
        })
    }

    /// Deletes the autosave of the current document (when saved or discarded).
    pub(super) fn discard_autosave(&mut self) {
        // If one is being written, delete after it finishes (so that it is not written after the deletion)
        if let Some(s) = self.autosaving.take() {
            let _ = s.thread.join();
        }
        let Some(dir) = self.own_autosave_dir() else { return };
        let file = self.own_autosave_file(&dir);
        if super::recover::is_ours(&file) {
            let _ = std::fs::remove_file(&file);
            let _ = std::fs::remove_file(file.with_extension("path"));
        }
        // Remove the folder too once it is empty (if it is not empty, this simply fails)
        let _ = std::fs::remove_dir(&dir);
    }

    /// Autosave location of this process (`autosave\<process ID>`). It is separate per process so that the
    /// autosave of another running Lenpitsu is not mistaken for a document that ended without being saved.
    pub(super) fn own_autosave_dir(&self) -> Option<PathBuf> {
        Some(self.autosave_root.as_ref()?.join(std::process::id().to_string()))
    }

    /// The autosave file of the current document. If there is one left by an earlier Lenpitsu with the same
    /// number, another name is used (it may be the only copy).
    fn own_autosave_file(&self, dir: &Path) -> PathBuf {
        let stem = self.autosave_stem();
        let names = || (0..100).map(|n| dir.join(format!("{stem}{}.epub", "-".repeat(n))));
        let own = names().find(|f| f.exists() && super::recover::is_ours(f));
        own.or_else(|| names().find(|f| !f.exists())).unwrap_or_else(|| dir.join(format!("{}.epub", pw_export::new_uuid_urn().trim_start_matches("urn:uuid:"))))
    }

    fn autosave_stem(&self) -> String {
        let id = &self.session.doc().meta.identifier;
        let id = if id.is_empty() { "untitled" } else { id.trim_start_matches("urn:uuid:") };
        // Remove characters that cannot be used in file names
        id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
    }

    /// When a close request arrives. If there are unsaved changes or pending proposals, stop closing and ask.
    pub(super) fn on_close_request(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) || self.close_confirmed {
            return;
        }
        // Closing while a print job is being sent would lose the remaining pages
        if self.is_printing() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            return;
        }
        self.print = None;
        // If something was changed in the settings window, have the user choose "OK" or "Cancel" first (never
        // discard silently)
        let math = self.math.as_ref().is_some_and(math::MathWindow::changed);
        let fonts = self.font_embed.as_ref().is_some_and(font_embed::FontEmbed::changed);
        if self.doc_settings_changed() || math || fonts || self.ruby.as_ref().is_some_and(ruby::RubyWindow::typed) || self.footnote.as_ref().is_some_and(super::footnote::FootnoteWindow::typed) || self.picture_note.as_ref().is_some_and(super::picture::PictureNote::typed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            return;
        }
        self.doc_settings = None;
        self.math = None;
        self.ruby = None;
        self.close_footnote();
        self.font_embed = None;
        self.settings = None;
        self.about = None;
        // The document is not saved, so what was changed in the save dialog goes back too
        if self.overwrite.take().is_some() {
            self.restore_embedding();
        }
        // Close it so that it does not overlap the message after saving (the download goes on)
        self.font_get.open = false;
        if self.font_first.take().is_some() {
            self.mark_fonts_offered();
        }
        // Commit first so that the text being composed is not lost (that text alone makes an unsaved change)
        self.commit_ime();
        if self.needs_confirm() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Close);
        } else {
            // A document that was changed and then changed back. It closes as it is, so the autosaved file
            // written on the way is no longer needed
            self.discard_autosave();
        }
    }

    /// Confirmation window for unsaved changes and pending proposals.
    pub(super) fn confirm_window(&mut self, ctx: &egui::Context) {
        use pw_ui::dialog::{Dialog, FooterButton, Header, show};
        use pw_ui::widgets::{ButtonKind, Icon, icon_text};
        let Some(p) = self.pending.clone() else { return };
        let [save, dont_save, lose, lost] = match p {
            Pending::New => ["confirm-save-new", "confirm-dont-save-new", "confirm-lose-new", "confirm-lost-new"],
            Pending::Open => ["confirm-save-open", "confirm-dont-save-open", "confirm-lose-open", "confirm-lost-open"],
            Pending::Close => ["confirm-save-close", "confirm-dont-save-close", "confirm-lose-close", "confirm-lost-close"],
        }
        .map(pw_i18n::tr);
        let dirty = self.is_dirty();
        let proposals = self.ai.queue.pending_count();
        let title = if dirty {
            t!("confirm-save-title", title = self.title.as_str())
        } else {
            t!("confirm-pending-proposals", count = proposals)
        };
        let cancel = t!("confirm-cancel");
        let b = |kind, text| FooterButton { kind, text, enabled: true };
        // What each button does (0 = save and go on, 1 = go on without saving, 2 = cancel)
        let (buttons, acts): (Vec<_>, &[u8]) = if dirty {
            let v = vec![b(ButtonKind::Primary, &save), b(ButtonKind::Normal, &dont_save), b(ButtonKind::Normal, &cancel)];
            (v, &[0, 1, 2])
        } else {
            // There are no changes to save. Only the proposals would be lost, so the initial choice is
            // "Cancel"
            (vec![b(ButtonKind::Danger, &lose), b(ButtonKind::Normal, &cancel)], &[1, 2])
        };
        let d = Dialog {
            // When the question changes, treat it as another window (start over with the initial choice)
            id: egui::Id::unique(("pw-confirm-save", dirty)),
            title: &title,
            header: Header::Plain,
            body: None,
            width: 500.0,
            note: "",
            left_button: None,
            buttons: &buttons,
            focus_button: Some(if dirty { 0 } else { 1 }),
        };
        let out = show(ctx, &d, |ui, _| {
            if dirty {
                ui.label(theme::body(t!("confirm-unsaved")).color(theme::INK_SOFT));
                if proposals > 0 {
                    let text = theme::body(t!("confirm-proposals-not-saved", count = proposals));
                    icon_text(ui, Icon::Error, theme::DELETE_RED, text);
                }
            } else {
                ui.label(theme::body(lost).color(theme::INK_SOFT));
            }
        });
        let choice = out.button.map(|i| acts[i]).or(out.cancelled.then_some(2));
        match choice {
            Some(0) => {
                self.pending = None;
                self.save(false, Some(p));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_become_usable_file_names() {
        assert_eq!(file_stem_for("春の記録"), "春の記録");
        assert_eq!(file_stem_for("A/B: なぜ?"), "A／B： なぜ？");
        assert_eq!(file_stem_for("終わり... "), "終わり");
        assert_eq!(file_stem_for("con"), "_con");
        assert_eq!(file_stem_for("COM1.txt"), "_COM1.txt");
        assert_eq!(file_stem_for("Company"), "Company");
        assert_eq!(file_stem_for(" . "), UNTITLED);
        let long = file_stem_for(&"長い題名".repeat(60));
        assert!(if cfg!(windows) { long.chars().count() == 120 } else { (200..=230).contains(&long.len()) }, "{long}");
    }

    #[test]
    fn writing_keeps_links_and_refuses_read_only_files() {
        let dir = std::env::temp_dir().join(format!("pw-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("x")).unwrap();
        let real = dir.join("x/本.epub");
        write_atomic(&real, b"1").unwrap();
        // A read-only file stays as it is
        let set = |on: bool| {
            let mut p = std::fs::metadata(&real).unwrap().permissions();
            #[cfg(unix)]
            std::os::unix::fs::PermissionsExt::set_mode(&mut p, if on { 0o400 } else { 0o600 });
            #[cfg(not(unix))]
            p.set_readonly(on);
            std::fs::set_permissions(&real, p).unwrap();
        };
        set(true);
        assert_eq!(write_atomic(&real, b"2").unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
        set(false);
        // Long name
        let long = dir.join(format!("{}.epub", file_stem_for(&"長い題名".repeat(60))));
        write_atomic(&long, b"3").unwrap();
        // A link (on Windows, it can only be made in developer mode)
        let link = dir.join("link.epub");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&real, &link);
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(&real, &link);
        if made.is_ok() {
            write_atomic(&link, b"4").unwrap();
            assert_eq!(std::fs::read(&real).unwrap(), b"4");
            assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        }
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&real).unwrap().permissions()) & 0o777, 0o600);
        let left = std::fs::read_dir(&dir).unwrap().chain(std::fs::read_dir(dir.join("x")).unwrap()).flatten();
        assert!(!left.into_iter().any(|f| f.path().extension().is_some_and(|e| e == "tmp")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
