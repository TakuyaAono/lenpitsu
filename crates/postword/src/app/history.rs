//! "Version history": the right panel for keeping the current contents as a version, comparing with an
//! earlier version and going back to it.
//!
//! Versions are kept on the PC ([`pw_history`]), not in the EPUB. Reading and writing happen in another
//! thread and do not stop the writing view.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use egui::{Align, Key, Layout, Modifiers, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use pw_history::{Entry, History, Info};
use pw_i18n::t;
use pw_model::{Document, Mark, MarkKind, text};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;
use super::doc_settings::DocFormat;
use super::history_compare::Compare;

/// Length of the note.
const NOTE_MAX: usize = 80;

/// State of the list.
#[derive(Default)]
pub(super) struct Versions {
    /// The place for the history (with a folder per document below it).
    root: Option<PathBuf>,
    open: bool,
    /// The folder `list` was read from.
    dir: Option<PathBuf>,
    list: Vec<Entry>,
    /// The history cannot be read.
    failed: bool,
    /// A version whose contents could not be read.
    broken: HashSet<String>,
    selected: Option<String>,
    note: String,
    /// Could not be kept.
    keep_failed: bool,
    /// The current digest of the document, with the revision number and settings when it was computed.
    digest: Option<(u64, DocFormat, String)>,
    job: Option<Job>,
    pub(super) compare: Option<Compare>,
    /// Move to the "Note" field.
    focus_note: bool,
    note_id: Option<egui::Id>,
    /// Composing in the field.
    composing: bool,
    /// Rows of the list (widget ids).
    rows: Vec<egui::Id>,
    /// Selects and shows this row the next time it is drawn.
    focus_row: Option<usize>,
}

/// Work in another thread. When dropped, waits for the writing to finish.
struct Job {
    dir: PathBuf,
    kind: Kind,
    thread: Option<JoinHandle<Done>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    List,
    Keep,
    Back,
}

enum Done {
    List(std::io::Result<Vec<Entry>>),
    /// The note, and the version kept.
    Keep(String, std::io::Result<Entry>),
    Back(Box<Back>),
}

/// The result of going back.
struct Back {
    id: String,
    /// The document when it started.
    rev: u64,
    format: DocFormat,
    /// The contents of the version. `None` if they cannot be read.
    loaded: Option<pw_export::Loaded>,
    /// The version kept before going back. `None` if there already was the same version.
    kept: Option<std::io::Result<Entry>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

enum Act {
    Close,
    Keep,
    Save,
    Retry,
    OpenFolder,
    Select(usize),
    Compare,
    Back,
}

impl App {
    /// Replaces the place for the history (for tests).
    pub fn set_history_root(&mut self, root: Option<PathBuf>) {
        self.versions.root = root;
    }

    pub(super) fn history_shown(&self) -> bool {
        self.versions.open
    }

    /// Whether it is going back to an earlier version. The document must not change meanwhile.
    pub(super) fn is_going_back(&self) -> bool {
        self.versions.job.as_ref().is_some_and(|j| j.kind == Kind::Back)
    }

    pub(super) fn show_history(&mut self, on: bool) {
        if on == self.versions.open {
            return;
        }
        if on {
            self.close_find(false);
            self.show_fonts(false);
            self.show_proposals = false;
            // Another Lenpitsu may have kept versions too, so read every time it opens
            self.versions.dir = None;
            self.versions.selected = None;
            self.versions.keep_failed = false;
        } else if self.ai.queue.wants_attention() {
            // So that proposals that arrive while it is open are not missed
            self.show_proposals = true;
        }
        self.versions.open = on;
    }

    /// The command "Keep this version": opens the panel and moves to the note field.
    pub(super) fn open_keep_version(&mut self) {
        self.show_history(true);
        self.versions.focus_note = true;
        self.canvas.yield_focus();
    }

    /// When the document was switched.
    pub(super) fn forget_versions(&mut self) {
        let old = std::mem::take(&mut self.versions);
        self.versions = Versions { root: old.root.clone(), open: old.open, ..Default::default() };
    }

    /// The history folder of the current document. `None` for a document without a file.
    fn history_dir(&self) -> Option<PathBuf> {
        let id = &self.session.doc().meta.identifier;
        if self.path.is_none() || id.is_empty() {
            return None;
        }
        Some(self.versions.root.as_ref()?.join(folder_name(id)))
    }

    /// The versions in the list (newest first; for inspection and tests).
    pub fn versions(&self) -> &[Entry] {
        &self.versions.list
    }

    /// Waits for the reading or writing under way and takes the result (for tests).
    pub fn finish_history(&mut self) {
        while self.versions.job.is_some() {
            self.take_history_job(true);
        }
        if let Some(c) = &mut self.versions.compare {
            c.finish();
        }
    }

    /// Care for each frame: takes the result of finished work, and reads the list if not read yet.
    pub(super) fn history_frame(&mut self) {
        self.take_history_job(false);
        if !self.versions.open || self.versions.job.is_some() {
            return;
        }
        let dir = self.history_dir();
        if dir != self.versions.dir {
            let v = &mut self.versions;
            v.dir.clone_from(&dir);
            v.list.clear();
            v.broken.clear();
            v.failed = false;
            if let Some(d) = dir {
                self.start_history_job(d, Kind::List, |h| Done::List(h.list()));
            }
        }
    }

    fn start_history_job(&mut self, dir: PathBuf, kind: Kind, work: impl FnOnce(&History) -> Done + Send + 'static) {
        let ctx = self.ctx.clone();
        let h = History::at(&dir);
        let thread = std::thread::spawn(move || {
            let done = work(&h);
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
            done
        });
        self.versions.job = Some(Job { dir, kind, thread: Some(thread) });
    }

    fn take_history_job(&mut self, wait: bool) {
        let ready = |j: &mut Job| wait || j.thread.as_ref().is_none_or(JoinHandle::is_finished);
        let Some(mut job) = self.versions.job.take_if(ready) else { return };
        let done = job.thread.take().and_then(|t| t.join().ok());
        let here = self.versions.dir.as_ref() == Some(&job.dir);
        let v = &mut self.versions;
        match done {
            Some(Done::List(r)) if here => match r {
                Ok(l) => v.list = l,
                Err(_) => v.failed = true,
            },
            Some(Done::Keep(note, Ok(e))) => {
                if v.note == note {
                    v.note.clear();
                }
                if here {
                    v.add(e);
                }
                self.notify(t!("history-kept"));
            }
            Some(Done::Keep(_, Err(_))) => v.keep_failed = true,
            Some(Done::Back(b)) => self.finish_going_back(*b),
            Some(Done::List(_)) => {}
            // It crashed
            None => match job.kind {
                Kind::List => v.failed = true,
                Kind::Keep => v.keep_failed = true,
                Kind::Back => self.warn(t!("history-back-failed")),
            },
        }
    }

    /// The work of keeping the current contents as a version.
    fn snapshot(&mut self, note: &str, before_back: bool) -> impl FnOnce(&History) -> std::io::Result<Entry> + Send + use<> {
        let digest = self.digest();
        let opts = self.save_options(self.reflow_only, true, pw_export::UNTITLED.into());
        let mut doc = self.titled_doc().clone();
        let mut cache = self.layout_cache.for_draft();
        let info = Info {
            note: note.to_string(),
            chars: super::status::count_chars(&doc),
            digest,
            file: self.file_name(),
            before_back,
        };
        move |h| {
            let bytes = pw_export::save_with(&mut doc, &opts, &mut cache).map_err(std::io::Error::other)?;
            h.keep(&bytes, &info, now_ms())
        }
    }

    fn file_name(&self) -> String {
        self.path.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
    }

    /// The digest of the current contents.
    fn digest(&mut self) -> String {
        let (rev, format) = (self.session.doc().rev(), self.format());
        if let Some((r, f, d)) = &self.versions.digest
            && *r == rev
            && *f == format
        {
            return d.clone();
        }
        let d = digest(self.session.doc(), &format);
        self.versions.digest = Some((rev, format, d.clone()));
        d
    }

    /// The version that is the same as the current contents. Versions with a different number of characters
    /// are different, so the digest is computed only when some version has the same number.
    fn same_versions(&mut self) -> HashSet<String> {
        let chars = super::status::count_chars(self.session.doc());
        let same_len = |e: &&Entry| e.info.as_ref().is_some_and(|i| i.chars == chars);
        if !self.versions.list.iter().any(|e| same_len(&e)) {
            return HashSet::new();
        }
        let now = self.digest();
        let v = &self.versions;
        let same = v.list.iter().filter(same_len).filter(|e| e.info.as_ref().is_some_and(|i| i.digest == now));
        same.filter(|e| !v.broken.contains(&e.id)).map(|e| e.id.clone()).collect()
    }

    fn keep_version(&mut self) {
        self.commit_ime();
        let Some(dir) = self.history_dir() else { return };
        self.versions.keep_failed = false;
        let note = text::graphemes(self.versions.note.trim()).into_iter().take(NOTE_MAX).collect::<String>();
        let keep = self.snapshot(&note, false);
        let typed = self.versions.note.clone();
        self.start_history_job(dir, Kind::Keep, move |h| Done::Keep(typed, keep(h)));
    }

    /// Goes back to the selected version. The current contents are first kept as a version marked "Before
    /// going back".
    pub(super) fn go_back(&mut self, id: String) {
        self.commit_ime();
        let Some(dir) = self.history_dir() else { return };
        let (rev, format) = (self.session.doc().rev(), self.format());
        let same: Vec<String> = self.same_versions().into_iter().collect();
        let keep = self.snapshot("", true);
        self.start_history_job(dir, Kind::Back, move |h| {
            let loaded = h.read(&id).ok().and_then(|b| pw_export::load(&b).ok());
            // Even if there is the same version, keep it again if it cannot be read
            let kept = if loaded.is_none() || same.iter().any(|s| h.read(s).is_ok()) { None } else { Some(keep(h)) };
            Done::Back(Box::new(Back { id, rev, format, loaded, kept }))
        });
    }

    fn finish_going_back(&mut self, b: Back) {
        let kept = match b.kept {
            Some(Ok(e)) => {
                self.versions.add(e);
                true
            }
            Some(Err(_)) => return self.warn(t!("history-back-failed")),
            None => false,
        };
        let Some(loaded) = b.loaded else {
            self.versions.broken.insert(b.id);
            return;
        };
        if self.session.doc().rev() != b.rev || self.format() != b.format {
            // The AI changed the document while reading. Keep those contents too before going back
            return self.go_back(b.id);
        }
        let Some(entry) = self.versions.list.iter().find(|e| e.id == b.id).cloned() else { return };

        self.reflow_only = loaded.manifest.as_ref().is_some_and(|m| m.reflow_only);
        // Take over the fonts that were in that version (fonts not on this PC cannot be made again)
        self.layout_cache.take_fonts(loaded.layout);
        let from_file = super::files::title_is_from_file(&loaded.doc.meta.title, loaded.manifest.as_ref(), self.path.as_deref());
        let mut doc = super::files::with_language(loaded.doc).in_place_of(self.session.doc());
        doc.meta.identifier.clone_from(&self.session.doc().meta.identifier);
        doc.meta.title_from_file = from_file;
        self.ruby = None;
        self.close_footnote();
        self.picture_note = None;
        self.table_picker = None;
        self.font_picker = None;
        self.close_look_list();
        self.pasted_table = None;
        self.typed = None;
        let caret = self.canvas.selection().focus.clone();
        self.session.replace(doc);
        self.sync_title();
        // If the paragraph is gone, it falls back to the start of the document
        self.canvas.set_selection(self.session.doc(), pw_model::Selection::caret(caret));
        self.canvas.reveal(pw_canvas::Reveal::Caret);
        self.canvas_fonts = None;
        self.check_missing_fonts();
        self.ai.went_back();
        self.ai.refresh(self.session.doc());
        // Even if writing and reading back makes small differences, it counts as the same version right after
        // going back
        if let Some(i) = entry.info {
            self.versions.digest = Some((self.session.doc().rev(), self.format(), i.digest));
        }
        self.versions.selected = Some(entry.id);
        self.versions.compare = None;
        self.versions.keep_failed = false;
        let when = Clock::now().when(entry.at);
        self.notify(if kept { t!("history-back-done", when = when) } else { t!("history-back-done-plain", when = when) });
    }

    /// The notice about proposals that can no longer be used after going back.
    pub(super) fn pending_note(&self) -> Option<String> {
        let n = self.ai.queue.pending_count();
        (n > 0).then(|| t!("history-pending", count = n))
    }

    /// Whether keeping, comparing and going back are all unavailable for now (while saving, printing, reading
    /// or writing).
    pub(super) fn history_busy(&self) -> bool {
        self.versions.job.is_some() || self.saving.is_some() || self.is_printing()
    }

    fn compare_with(&mut self, id: String) {
        self.commit_ime();
        let (Some(dir), Some(entry)) = (self.history_dir(), self.versions.list.iter().find(|e| e.id == id).cloned()) else { return };
        let compare = Compare::start(History::at(dir), entry, self.session.doc(), self.format(), self.ctx.clone());
        self.versions.compare = Some(compare);
    }

    /// The version being compared could not be read.
    pub(super) fn version_unreadable(&mut self, id: String) {
        self.versions.compare = None;
        self.versions.broken.insert(id);
    }

    pub(super) fn close_compare(&mut self) {
        self.versions.compare = None;
        // Return to the row that was selected
        self.versions.focus_row = self.versions.selected.as_ref().and_then(|s| self.versions.list.iter().position(|e| e.id == *s));
    }

    pub(super) fn history_panel_body(&mut self, ui: &mut Ui) {
        theme::apply_dialog(ui.style_mut());
        let mut act = None;
        let can_keep = self.history_dir().is_some() && !self.versions.failed;
        let same = if can_keep { self.same_versions() } else { HashSet::new() };
        self.history_keys(ui, &same, &mut act);

        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(theme::heading(t!("history-title")));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, Icon::Close, &t!("dialog-close")).clicked() {
                    act = Some(Act::Close);
                }
            });
        });
        ui.add_space(4.0);
        let place = t!("history-place");
        let foot = |ui: &mut Ui| {
            ui.add_space(4.0);
            ui.add(egui::Label::new(theme::note(&place)).wrap());
        };
        let foot_h = {
            let font = egui::FontId::proportional(13.0);
            ui.painter().layout(place.clone(), font, theme::INK_SOFT, ui.available_width()).size().y + 16.0
        };
        if ui.available_height() < 330.0 {
            // When not even 2 rows of the list fit, the whole panel scrolls
            egui::ScrollArea::vertical().id_salt("pw-history-all").auto_shrink([false, true]).show(ui, |ui| {
                self.keep_card(ui, &same, &mut act);
                if can_keep {
                    self.version_list(ui, &same, &mut act);
                }
                foot(ui);
            });
        } else {
            self.keep_card(ui, &same, &mut act);
            if can_keep {
                let room = ui.available_height() - foot_h;
                self.version_card(ui, room, &same, &mut act);
            }
            foot(ui);
        }

        let selected = self.versions.selected.clone();
        match act {
            Some(Act::Close) => {
                self.show_history(false);
                self.canvas.focus();
            }
            Some(Act::Keep) => self.keep_version(),
            Some(Act::Save) => self.save(false, None),
            Some(Act::Retry) => self.versions.dir = None,
            Some(Act::OpenFolder) => {
                if let Some(Err(e)) = self.history_dir().map(|d| crate::folder::open(&d)) {
                    self.warn(e.to_string());
                }
            }
            Some(Act::Select(i)) => {
                self.versions.selected = self.versions.list.get(i).map(|e| e.id.clone());
                self.versions.focus_row = Some(i);
            }
            Some(Act::Compare) => {
                if let Some(id) = selected {
                    self.compare_with(id);
                }
            }
            Some(Act::Back) => {
                if let Some(id) = selected {
                    self.go_back(id);
                }
            }
            None => return,
        }
        ui.ctx().request_repaint();
    }

    /// Enter in the field, and up, down and Enter in the list.
    fn history_keys(&mut self, ui: &mut Ui, same: &HashSet<String>, act: &mut Option<Act>) {
        let v = &mut self.versions;
        let focused = ui.memory(|m| m.focused());
        let on_note = focused.is_some() && focused == v.note_id;
        let was = v.composing;
        ui.input(|i| {
            for e in &i.events {
                if let egui::Event::Ime(e) = e {
                    v.composing = matches!(e, egui::ImeEvent::Preedit { text, .. } if !text.is_empty());
                }
            }
        });
        v.composing &= on_note;
        if on_note {
            // Enter during composition belongs to the composition (passed to the field, it would lose focus
            // in the middle of composing)
            let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            if enter && !was && !v.composing && v.job.is_none() && same.is_empty() {
                *act = Some(Act::Keep);
            }
            return;
        }
        let Some((id, at)) = focused.and_then(|f| Some((f, v.rows.iter().position(|r| *r == f)?))) else { return };
        let filter = egui::EventFilter { vertical_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        let (up, down) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown)));
        if up || down {
            let to = if up { at.saturating_sub(1) } else { (at + 1).min(v.rows.len() - 1) };
            *act = Some(Act::Select(to));
        }
        let chosen = v.list.get(at).filter(|e| v.selected.as_ref() == Some(&e.id)).cloned();
        if let Some(e) = chosen
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            && self.can_use(&e, same)
        {
            *act = Some(Act::Compare);
        }
    }

    /// Whether the version can be compared or gone back to.
    fn can_use(&self, e: &Entry, same: &HashSet<String>) -> bool {
        e.info.is_some() && !self.versions.broken.contains(&e.id) && !same.contains(&e.id) && !self.history_busy()
    }

    /// The upper box: the field for keeping. If a version cannot be kept, the reason.
    fn keep_card(&mut self, ui: &mut Ui, same: &HashSet<String>, act: &mut Option<Act>) {
        let named = self.path.is_some() && !self.session.doc().meta.identifier.is_empty();
        let failed = self.versions.failed || (named && self.versions.root.is_none());
        let busy = self.history_busy();
        let v = &mut self.versions;
        let card = egui::Frame::new().fill(theme::PAPER).stroke(Stroke::new(1.0, theme::RULE)).corner_radius(8).inner_margin(12);
        card.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            if failed {
                widgets::marked_text(ui, Icon::Error, theme::DELETE_RED, theme::body(t!("history-unreadable")).color(theme::DELETE_RED));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    if widgets::small_button(ui, &t!("history-retry")).clicked() {
                        *act = Some(Act::Retry);
                    }
                    if v.root.is_some() && widgets::small_button(ui, &t!("history-open-folder")).clicked() {
                        *act = Some(Act::OpenFolder);
                    }
                });
                return;
            }
            if !named {
                ui.add(egui::Label::new(theme::body(t!("history-save-first"))).wrap());
                if widgets::wide_button_enabled(ui, !busy, ButtonKind::Primary, &pw_i18n::tr("cmd-file-save")).clicked() {
                    *act = Some(Act::Save);
                }
                return;
            }
            let hint = t!("history-note-field");
            let r = widgets::text_field(ui, ui.available_width(), &mut v.note, &hint, &hint, false);
            v.note_id = Some(r.id);
            if r.changed() && !v.composing && text::grapheme_len(&v.note) > NOTE_MAX {
                v.note = text::graphemes(&v.note).into_iter().take(NOTE_MAX).collect();
            }
            if std::mem::take(&mut v.focus_note) {
                r.request_focus();
                self.canvas.yield_focus();
            }
            if widgets::wide_button_enabled(ui, same.is_empty() && !busy, ButtonKind::Primary, &t!("history-keep")).clicked() {
                *act = Some(Act::Keep);
            }
            if v.keep_failed {
                widgets::marked_text(ui, Icon::Error, theme::DELETE_RED, theme::note(t!("history-keep-failed")).color(theme::DELETE_RED));
            } else if !same.is_empty() {
                ui.add(egui::Label::new(theme::note(t!("history-already"))).wrap());
            }
        });
        ui.add_space(8.0);
    }

    /// Shows the list in a frame up to the height `room`.
    fn version_card(&mut self, ui: &mut Ui, room: f32, same: &HashSet<String>, act: &mut Option<Act>) {
        let r = egui::Frame::new().fill(theme::PAPER).corner_radius(8).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("pw-history-list").max_height(room.max(80.0)).auto_shrink([false, true]).show(ui, |ui| {
                self.version_list(ui, same, act);
            });
        });
        ui.painter().rect_stroke(r.response.rect, 8, Stroke::new(1.0, theme::RULE), StrokeKind::Inside);
    }

    fn version_list(&mut self, ui: &mut Ui, same: &HashSet<String>, act: &mut Option<Act>) {
        ui.spacing_mut().item_spacing.y = 0.0;
        if self.versions.list.is_empty() {
            let reading = self.versions.job.as_ref().is_some_and(|j| j.kind == Kind::List);
            egui::Frame::new().fill(theme::PAPER).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let text = if reading { t!("history-reading") } else { t!("history-empty") };
                ui.add(egui::Label::new(theme::body(text)).wrap());
            });
            return;
        }
        let clock = Clock::now();
        let list = self.versions.list.clone();
        let file = self.file_name();
        let focus = self.versions.focus_row.take();
        let mut day = None;
        self.versions.rows.clear();
        for (i, e) in list.iter().enumerate() {
            let this = clock.day(e.at);
            if day.as_ref() != Some(&this) {
                let head = egui::Frame::new().fill(theme::FOOTER).inner_margin(egui::Margin::symmetric(12, 4));
                let r = head.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(theme::note(&this));
                });
                ui.painter().hline(r.response.rect.x_range(), r.response.rect.bottom(), Stroke::new(1.0, theme::RULE));
                day = Some(this);
            }
            let r = self.version_row(ui, e, &clock, &file, same, act);
            self.versions.rows.push(r.id);
            if focus == Some(i) {
                // When moving here from the field, the text tries to take the focus back. If it did, the next
                // Enter would go into the text
                self.canvas.yield_focus();
                r.request_focus();
                r.scroll_to_me(None);
            }
            if r.clicked() {
                *act = Some(Act::Select(i));
            }
        }
    }

    fn version_row(&self, ui: &mut Ui, e: &Entry, clock: &Clock, file: &str, same: &HashSet<String>, act: &mut Option<Act>) -> egui::Response {
        let chosen = self.versions.selected.as_ref() == Some(&e.id);
        let info = e.info.as_ref();
        let back = ui.painter().add(egui::Shape::Noop);
        let fixed = egui::UiBuilder::new().scope_id(egui::Id::unique(("pw-history-row", &e.id))).sense(Sense::click());
        let quiet = |t: egui::RichText| egui::Label::new(t).selectable(false);
        let r = ui.scope_builder(fixed, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 2.0;
                let tag = info.is_some_and(|i| i.before_back).then(|| t!("history-before-back"));
                let paint_tag = |ui: &mut Ui, s: &str| {
                    let tag = egui::Frame::new().stroke(Stroke::new(1.0, theme::RULE_STRONG)).corner_radius(4).inner_margin(egui::Margin::symmetric(6, 1));
                    tag.show(ui, |ui| ui.add(quiet(theme::note(s).size(12.0))));
                };
                // If too narrow to fit between the time and the character count, put it on the next line
                let chars = info.map(|i| t!("history-chars", count = i.chars));
                let need: f32 = [Some(clock.time(e.at)), chars, tag.clone()].iter().flatten().map(|s| widgets::small_button_width(ui, s)).sum();
                let below = need > ui.available_width() + 24.0;
                let usual = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 18.0);
                ui.horizontal(|ui| {
                    ui.add(quiet(theme::heading(clock.time(e.at))));
                    if let Some(s) = tag.as_deref().filter(|_| !below) {
                        paint_tag(ui, s);
                    }
                    if let Some(i) = info {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(quiet(theme::note(t!("history-chars", count = i.chars))));
                        });
                    }
                });
                if let Some(s) = tag.as_deref().filter(|_| below) {
                    ui.horizontal(|ui| paint_tag(ui, s));
                }
                ui.spacing_mut().interact_size.y = usual;
                if let Some(i) = info {
                    if !i.file.is_empty() && i.file != file {
                        ui.add(quiet(theme::note(&i.file)).truncate());
                    }
                    if !i.note.is_empty() {
                        ui.add(quiet(theme::body(&i.note)).wrap());
                    }
                }
                if info.is_none() || self.versions.broken.contains(&e.id) {
                    ui.add(quiet(theme::note(t!("history-one-unreadable")).color(theme::DELETE_RED)).wrap());
                    return;
                }
                if !chosen {
                    return;
                }
                if same.contains(&e.id) {
                    ui.add(quiet(theme::note(t!("history-same"))).wrap());
                } else if let Some(text) = self.pending_note() {
                    widgets::marked_text(ui, Icon::Warn, theme::WARN, theme::note(text).color(theme::WARN_INK));
                }
                if self.is_going_back() {
                    ui.add(quiet(theme::note(t!("history-going-back"))));
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    let on = self.can_use(e, same);
                    if widgets::small_button_enabled(ui, on, &t!("history-compare")).clicked() {
                        *act = Some(Act::Compare);
                    }
                    if widgets::small_button_enabled(ui, on, &t!("history-back")).clicked() {
                        *act = Some(Act::Back);
                    }
                });
            });
        });
        let resp = r.response;
        let name = [Some(clock.when(e.at)), info.filter(|i| i.before_back).map(|_| t!("history-before-back")), info.map(|i| i.note.clone())];
        let name = name.into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, chosen, &name));
        let rect = resp.rect;
        if chosen || resp.hovered() {
            let fill = if chosen { theme::AI_TINT } else { theme::FOOTER };
            ui.painter().set(back, egui::Shape::rect_filled(rect, 0, fill));
        }
        if chosen {
            ui.painter().rect_filled(egui::Rect::from_min_max(rect.min, pos2(rect.left() + 3.0, rect.bottom())), 0, theme::AI_BLUE);
        }
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, theme::RULE));
        if resp.has_focus() {
            widgets::focus_ring(ui, rect.shrink(4.0));
        }
        resp
    }
}

impl Versions {
    pub(super) fn new(root: Option<PathBuf>) -> Self {
        Self { root, ..Default::default() }
    }

    fn add(&mut self, e: Entry) {
        self.list.push(e);
        self.list.sort_by(|a, b| b.id.cmp(&a.id));
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Folder name for each identifier. An identifier given by Lenpitsu (UUID) is used as is; others are changed
/// to usable characters, with a digest added so that they are not mixed up.
fn folder_name(id: &str) -> String {
    let s = id.trim_start_matches("urn:uuid:");
    if s.len() == 36 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-') {
        return s.to_string();
    }
    let safe: String = s.chars().take(40).map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    format!("{safe}-{}", &sha256(id.as_bytes())[..16])
}

fn sha256(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// The contents of a paragraph other than its characters (kind, formatting, page break, picture). What only
/// tells things apart within the document, such as table numbers, is excluded.
pub(super) fn looks(doc: &Document, i: usize) -> String {
    let b = &doc.blocks()[i];
    let mut s = String::new();
    match b.kind().cell() {
        Some(c) => {
            let first = i == 0 || doc.blocks()[i - 1].kind().cell().is_none_or(|p| p.table != c.table);
            let _ = write!(s, "Cell {} {} {} {} {} {first}", c.row, c.col, c.rows, c.cols, c.header);
        }
        None => {
            let _ = write!(s, "{:?}", b.kind());
        }
    }
    let _ = write!(s, "|{:?}|{}|", b.attrs.style, doc.page_break_at(i));
    let mut marks: Vec<Mark> = b.marks().iter().cloned().collect();
    for m in &mut marks {
        match &mut m.kind {
            MarkKind::Ruby { alt, .. } => *alt = false,
            MarkKind::Tcy(n) => *n = 0,
            _ => {}
        }
    }
    marks.sort_by(|a, b| (a.range.start, a.range.end, &a.kind).cmp(&(b.range.start, b.range.end, &b.kind)));
    for m in marks {
        let _ = write!(s, "{:?}{:?};", m.range, m.kind);
    }
    if let Some(p) = b.picture() {
        let _ = write!(s, "|{} {} {:?} {}", p.width, p.decorative, p.alt, pw_export::images::digest(&p.image));
    }
    s
}

/// The digest of the contents of a document: the characters, the formatting and all settings stored in the
/// document. The names of paragraphs, protection, AI permission and the place of the file are not included.
fn digest(doc: &Document, f: &DocFormat) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    let mut add = |s: &str| {
        h.update((s.len() as u64).to_le_bytes());
        h.update(s.as_bytes());
    };
    add(&format!("{:?}", DocFormat { policy: Default::default(), ..f.clone() }));
    for (i, b) in doc.blocks().iter().enumerate() {
        add(b.text());
        add(&looks(doc, i));
    }
    h.finalize().iter().map(|x| format!("{x:02x}")).collect()
}

/// How times and dates are said (by the PC clock and the UI language).
pub(super) struct Clock {
    zone: TimeZone,
    now: Timestamp,
}

impl Clock {
    pub(super) fn now() -> Self {
        Self { zone: TimeZone::system(), now: Timestamp::now() }
    }

    fn at(&self, ms: u64) -> jiff::civil::DateTime {
        let t = i64::try_from(ms).ok().and_then(|ms| Timestamp::from_millisecond(ms).ok()).unwrap_or(self.now);
        self.zone.to_datetime(t)
    }

    fn today(&self) -> jiff::civil::Date {
        self.zone.to_datetime(self.now).date()
    }

    /// How many days ago (0 is today).
    fn kind(&self, ms: u64) -> &'static str {
        let (d, today) = (self.at(ms).date(), self.today());
        if d == today {
            "today"
        } else if today.yesterday().is_ok_and(|y| y == d) {
            "yesterday"
        } else {
            "date"
        }
    }

    /// "Today", "Yesterday", "December 20". With the year if it differs.
    fn day(&self, ms: u64) -> String {
        match self.kind(ms) {
            "today" => return t!("history-today"),
            "yesterday" => return t!("history-yesterday"),
            _ => {}
        }
        let d = self.at(ms).date();
        if d.year() == self.today().year() {
            t!("history-date", month = i64::from(d.month()), day = i64::from(d.day()))
        } else {
            t!("history-date-year", year = d.year().to_string(), month = i64::from(d.month()), day = i64::from(d.day()))
        }
    }

    fn time(&self, ms: u64) -> String {
        let z = self.at(ms);
        let h = z.hour();
        let (hour12, half) = ((h + 11) % 12 + 1, if h < 12 { "am" } else { "pm" });
        t!("history-time", hour = h.to_string(), hour12 = hour12.to_string(), minute = format!("{:02}", z.minute()), half = half)
    }

    /// "today 18:20", for use within a sentence.
    pub(super) fn when(&self, ms: u64) -> String {
        t!("history-when", kind = self.kind(ms), day = self.day(ms), time = self.time(ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names() {
        assert_eq!(folder_name("urn:uuid:0f8fad5b-d9cb-469f-a165-70867728950e"), "0f8fad5b-d9cb-469f-a165-70867728950e");
        let (a, b) = (folder_name("http://example.com/a?b"), folder_name("http://example.com/a:b"));
        assert_ne!(a, b, "使えない字だけが違っても、別のフォルダーになる");
        assert!(folder_name(&"長".repeat(500)).len() < 80);
        assert!(folder_name("CON").len() > 3 && !folder_name("../..").contains('.'));
    }

    #[test]
    fn days_and_times() {
        let clock = |now: &str| Clock { zone: TimeZone::get("Asia/Tokyo").unwrap(), now: now.parse().unwrap() };
        let ms = |s: &str| s.parse::<Timestamp>().unwrap().as_millisecond() as u64;
        // 2027-01-01 00:30 in Japan time
        let c = clock("2026-12-31T15:30:00Z");
        let say = |lang: &str, at: &str| {
            let _g = pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer(lang));
            c.when(ms(at))
        };
        assert_eq!(say("ja", "2026-12-31T15:05:00Z"), "きょう 0:05");
        assert_eq!(say("ja", "2026-12-31T09:20:00Z"), "きのう 18:20");
        assert_eq!(say("ja", "2026-12-20T01:12:00Z"), "2026 年 12 月 20 日 10:12");
        assert_eq!(say("en", "2026-12-31T15:05:00Z"), "today, 12:05 AM");
        assert_eq!(say("en", "2026-12-20T03:12:00Z"), "December 20, 2026, 12:12 PM");
        assert_eq!(say("zh-Hans", "2026-12-31T09:20:00Z"), "昨天 18:20");
    }
}
