//! The "Add fonts" window. Downloads run on a background thread and continue when the window is closed.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Align2, FontId, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use pw_i18n::t;
use pw_ui::dialog::{Dialog, FooterButton, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;
use crate::fetch::FetchError;
use crate::update::Get;
use crate::font_catalog::{Entry, Problem, Source, catalog};
use crate::font_store::{self, StoreError};

/// A download in progress.
struct Getting {
    done: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    result: Receiver<Result<(), StoreError>>,
}

/// State of font downloads (kept when the window is closed).
#[derive(Default)]
pub(super) struct FontGet {
    pub open: bool,
    getting: HashMap<String, Getting>,
    failed: HashMap<String, StoreError>,
    /// What is being downloaded as a batch from the first window (it goes on after the window closes).
    pub batch: Option<Batch>,
    /// The network (replaced in tests).
    fetch: Option<Arc<Get>>,
    /// Error when adding from a file or removing.
    pub file_error: Option<String>,
    /// While fonts are being reloaded in the background, the channel that receives the end.
    reloading: Option<Receiver<()>>,
    /// Sample images.
    samples: HashMap<String, egui::TextureHandle>,
    /// All the parts of the lists that could not be read are shown.
    pub all_problems: bool,
    /// The selected ones in the "Add fonts" window.
    picked: BTreeSet<String>,
    /// Height of the contents of the window (measured in the previous frame).
    height: f32,
}

/// The state of "Select all" of a source. `None` if there is nothing to select, true if everything is
/// selected.
pub(super) fn all_picked(dir: &Path, list: &[&'static Entry], picked: &BTreeSet<String>) -> Option<bool> {
    let mut left = list.iter().filter(|e| !usable(dir, e)).peekable();
    left.peek()?;
    Some(left.all(|e| picked.contains(&e.id)))
}

/// Selecting and clearing.
pub(super) fn pick(dir: &Path, picked: &mut BTreeSet<String>, act: &Act) {
    match act {
        Act::Pick(id) => {
            if !picked.remove(id) {
                picked.insert(id.clone());
            }
        }
        Act::PickAll(list, on) => {
            for e in list.iter().filter(|e| !usable(dir, e)) {
                if *on { picked.insert(e.id.clone()) } else { picked.remove(&e.id) };
            }
        }
        _ => {}
    }
}

impl FontGet {
    /// Whether it is waiting for its turn in a batch.
    pub fn waits(&self, e: &Entry) -> bool {
        self.batch.as_ref().is_some_and(|b| b.list[b.at..].iter().any(|x| x.id == e.id))
    }
}

/// What is downloaded one after another.
pub(super) struct Batch {
    pub list: Vec<&'static Entry>,
    /// The number of the one being downloaded now.
    pub at: usize,
    pub got: Vec<&'static Entry>,
    /// What could not be downloaded, and why.
    pub failed: Vec<(&'static Entry, String)>,
    /// Stopped.
    pub stopped: bool,
}

/// The state of a download.
pub(super) enum Fetch {
    Idle,
    /// The size downloaded so far.
    Running(u64),
    Done,
    /// Why it failed.
    Failed(String),
}

pub(super) enum Act {
    Get(&'static Entry),
    Stop(String),
    Remove(PathBuf, String),
    AddFiles,
    /// Selects or clears it.
    Pick(String),
    /// Selects (true) or clears everything of a source.
    PickAll(Vec<&'static Entry>, bool),
}

/// Whether it can be used already (downloaded, or this PC has a version that can be put into documents). BIZ
/// UD that comes with Windows does not count because it cannot be included.
pub(super) fn usable(dir: &Path, e: &Entry) -> bool {
    font_store::installed(dir, e) || on_pc(e).1
}

/// Whether it is installed on this PC, and whether that one can be put into documents.
fn on_pc(e: &Entry) -> (bool, bool) {
    let book = pw_export::fonts::book();
    let on = book.family(&e.families[0]).is_some_and(|f| !f.added);
    (on, on && book.get(&e.families[0], 400).is_some_and(|l| pw_export::embed::may_embed(&l).epub))
}

fn reason(e: &StoreError) -> String {
    match e {
        StoreError::Fetch(FetchError::Status(n)) => t!("font-get-status", status = *n),
        StoreError::Fetch(_) => t!("font-get-network"),
        StoreError::Mismatch => t!("font-get-mismatch"),
        StoreError::NotAFont => t!("font-get-not-a-font"),
        StoreError::Disk(e) => t!("font-get-disk", error = e.as_str()),
    }
}

fn kind_name(kind: &str) -> String {
    match kind {
        "mincho" => t!("font-kind-mincho"),
        "gothic" => t!("font-kind-gothic"),
        "maru-gothic" => t!("font-kind-maru-gothic"),
        "ud-mincho" => t!("font-kind-ud-mincho"),
        "serif" => t!("font-kind-serif"),
        "sans" => t!("font-kind-sans"),
        _ => t!("font-kind-ud-gothic"),
    }
}

pub(super) fn mb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1e6)
}

/// Fonts added from files (the file, and the name to show).
fn from_files(dir: &Path) -> Vec<(PathBuf, String)> {
    let files = dir.join("files");
    let book = pw_export::fonts::book();
    let mut out: Vec<(PathBuf, String)> = Vec::new();
    for f in book.families().iter().filter(|f| f.path.starts_with(&files)) {
        match out.iter_mut().find(|x| x.0 == f.path) {
            Some(x) => x.1 = format!("{}{}{}", x.1, t!("list-separator"), super::font_list::shown(f)),
            None => out.push((f.path.clone(), super::font_list::shown(f))),
        }
    }
    // Files that are not the representative one shown in the list, such as bold-only files
    for p in book.added_files().into_iter().filter(|p| p.starts_with(&files)) {
        if !out.iter().any(|x| x.0 == p) {
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            out.push((p, name));
        }
    }
    out
}

impl App {
    /// Changes the location of added fonts (for screenshots and tests; normally under `%APPDATA%`).
    pub fn set_font_dir(&mut self, dir: Option<PathBuf>) {
        pw_export::fonts::set_added_dir(dir.clone());
        self.font_dir = dir;
    }

    /// Creates the look of a download in progress and of a failure (for screenshots; no network access).
    #[doc(hidden)]
    pub fn fake_font_get(&mut self, getting: &str, failed: &str) {
        let (tx, result) = channel();
        // Keep the sender instead of dropping it, so that it does not end
        std::mem::forget(tx);
        let done = Arc::new(AtomicU64::new(6_100_000));
        self.font_get.getting.insert(getting.into(), Getting { done, stop: Default::default(), result });
        self.font_get.failed.insert(failed.into(), StoreError::Fetch(FetchError::Network(String::new())));
    }

    pub fn open_font_get(&mut self) {
        self.font_get.open = true;
        self.font_get.file_error = None;
        self.font_get.picked.clear();
    }

    /// Receives the end of background downloads (even while the window is closed).
    pub(super) fn poll_fonts(&mut self, ctx: &egui::Context) {
        let g = &mut self.font_get;
        if let Some(rx) = &g.reloading {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                _ => g.reloading = None,
            }
        }
        let ended: Vec<(String, Result<(), StoreError>)> = g
            .getting
            .iter()
            .filter_map(|(id, x)| match x.result.try_recv() {
                Ok(r) => Some((id.clone(), r)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some((id.clone(), Err(StoreError::Disk("stopped".into())))),
            })
            .collect();
        if !g.getting.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        for (id, r) in ended {
            self.font_get.getting.remove(&id);
            let Some(e) = catalog().get(&id) else { continue };
            // For a batch, tell only once after everything is done
            let together = self.font_warn.is_some() || self.font_get.waits(e);
            match r {
                Ok(()) if together => {}
                Ok(()) => self.notify(t!("font-get-done", font = e.name())),
                // If the user stopped it, show nothing and go back to the initial look
                Err(StoreError::Fetch(FetchError::Stopped)) => {}
                Err(x) => {
                    if !self.font_get.open && !together {
                        self.notify(t!("font-get-failed", font = e.name(), reason = reason(&x)));
                    }
                    self.font_get.failed.insert(id, x);
                }
            }
        }
        if let Some(mut b) = self.font_get.batch.take() {
            if self.step_batch(&mut b, ctx) {
                self.batch_ended(b);
            } else {
                self.font_get.batch = Some(b);
            }
        }
    }

    /// Replaces the network used to download fonts (for tests).
    pub fn set_font_fetch(&mut self, get: Arc<Get>) {
        self.font_get.fetch = Some(get);
    }

    /// Downloads one after another.
    pub(super) fn start_batch(&mut self, list: Vec<&'static Entry>, ctx: &egui::Context) -> Batch {
        // Those that failed before are tried again
        for e in &list {
            self.font_get.failed.remove(&e.id);
        }
        let b = Batch { list, at: 0, got: Vec::new(), failed: Vec::new(), stopped: false };
        self.get_next(&b, ctx);
        b
    }

    /// Starts the next one (those already downloaded or being downloaded are just waited for).
    fn get_next(&mut self, b: &Batch, ctx: &egui::Context) {
        if let Some(e) = b.list.get(b.at).copied()
            && matches!(self.fetch_state(e), Fetch::Idle)
        {
            self.start_get(e, ctx);
        }
    }

    /// Counts finished ones and moves on. True when all are done.
    pub(super) fn step_batch(&mut self, b: &mut Batch, ctx: &egui::Context) -> bool {
        while let Some(e) = b.list.get(b.at).copied() {
            match self.fetch_state(e) {
                Fetch::Running(_) => return false,
                Fetch::Done => b.got.push(e),
                Fetch::Failed(reason) => b.failed.push((e, reason)),
                // Stopped ones
                Fetch::Idle => {}
            }
            if b.stopped {
                return true;
            }
            b.at += 1;
            self.get_next(b, ctx);
        }
        true
    }

    /// The rest is not downloaded either.
    pub(super) fn stop_batch(&self, b: &mut Batch) {
        b.stopped = true;
        if let Some(e) = b.list.get(b.at) {
            self.stop_get(&e.id);
        }
    }

    pub(super) fn start_offered(&mut self, list: Vec<&'static Entry>, ctx: &egui::Context) {
        self.font_get.batch = Some(self.start_batch(list, ctx));
    }

    pub(super) fn stop_offered(&mut self) {
        if let Some(mut b) = self.font_get.batch.take() {
            self.stop_batch(&mut b);
            self.font_get.batch = Some(b);
        }
    }

    /// Downloading, or waiting for its turn in a batch.
    pub(super) fn waiting_for(&self, e: &Entry) -> bool {
        self.font_get.getting.contains_key(&e.id) || self.font_get.waits(e)
    }

    /// The state of a download.
    pub(super) fn fetch_state(&self, e: &Entry) -> Fetch {
        if let Some(g) = self.font_get.getting.get(&e.id) {
            return Fetch::Running(g.done.load(Ordering::Relaxed));
        }
        if let Some(x) = self.font_get.failed.get(&e.id) {
            return Fetch::Failed(reason(x));
        }
        if self.font_dir.as_deref().is_some_and(|d| font_store::installed(d, e)) { Fetch::Done } else { Fetch::Idle }
    }

    pub(super) fn stop_get(&self, id: &str) {
        if let Some(x) = self.font_get.getting.get(id) {
            x.stop.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn start_get(&mut self, e: &'static Entry, ctx: &egui::Context) {
        let Some(dir) = self.font_dir.clone() else { return };
        self.font_get.failed.remove(&e.id);
        let (done, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let (tx, result) = channel();
        let (d, s, ctx) = (done.clone(), stop.clone(), ctx.clone());
        let get = self.font_get.fetch.clone().unwrap_or_else(|| Arc::new(crate::fetch::get));
        std::thread::spawn(move || {
            let progress = |n: u64| {
                d.store(n, Ordering::Relaxed);
                !s.load(Ordering::Relaxed)
            };
            let r = font_store::install(&dir, e, &*get, &progress);
            if r.is_ok() {
                pw_export::fonts::reload();
            }
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.font_get.getting.insert(e.id.clone(), Getting { done, stop, result });
    }

    /// Reloads the fonts in the background after adding or removing.
    fn reload_fonts(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            pw_export::fonts::reload();
            let _ = tx.send(());
            ctx.request_repaint();
        });
        self.font_get.reloading = Some(rx);
    }

    /// Adds from files.
    pub fn add_font_files(&mut self, files: &[PathBuf], ctx: &egui::Context) {
        let Some(dir) = self.font_dir.clone() else { return };
        self.font_get.file_error = None;
        let mut added: Vec<String> = Vec::new();
        for f in files {
            let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            match font_store::add_file(&dir, f) {
                Ok(n) => added.extend(n.into_iter().take(1)),
                Err(e) => self.font_get.file_error = Some(t!("font-add-failed", file = name, reason = reason(&e))),
            }
        }
        if !added.is_empty() {
            added.dedup();
            self.notify(t!("font-get-done", font = added.join(&t!("list-separator"))));
            self.reload_fonts(ctx);
        }
    }

    pub(super) fn font_get_window(&mut self, ctx: &egui::Context) {
        self.poll_fonts(ctx);
        if !self.font_get.open || self.pending.is_some() {
            return;
        }
        let Some(dir) = self.font_dir.clone() else {
            self.font_get.open = false;
            return;
        };
        let (title, close, note) = (t!("font-get-title"), t!("dialog-close"), t!("font-get-note"));
        let own = own_fonts(&dir);
        let t = pw_export::typeset::Typeset::of_doc(self.session.doc());
        let groups = catalog().groups(&t.language, &pw_i18n::language());
        let mine = catalog().own();
        let running = self.font_get.batch.is_some();
        if !running {
            // Downloaded ones do not stay selected (so that they are not still selected after they are
            // removed)
            self.font_get.picked.retain(|id| catalog().get(id).is_some_and(|e| !usable(&dir, e)));
        }
        let picked: Vec<&'static Entry> = groups.iter().flat_map(|g| &g.1).copied().filter(|e| self.font_get.picked.contains(&e.id) && !usable(&dir, e)).collect();
        // While a batch is downloading, it becomes the stop button
        let go = if running {
            t!("font-get-stop")
        } else if picked.is_empty() {
            t!("font-get")
        } else {
            t!("font-first-get", count = picked.len(), size = mb(picked.iter().map(|e| e.bytes()).sum()))
        };
        let d = Dialog {
            id: egui::Id::unique("pw-font-get"),
            title: &title,
            header: Header::Closable(&close),
            width: 816.0,
            body: Some(self.font_get.height),
            note: &note,
            left_button: None,
            buttons: &[
                FooterButton { kind: if running { ButtonKind::Normal } else { ButtonKind::Primary }, text: &go, enabled: running || !picked.is_empty() },
                FooterButton { kind: ButtonKind::Normal, text: &close, enabled: true },
            ],
            focus_button: Some(1),
        };
        let mut act = None;
        let g = &mut self.font_get;
        let out = show(ctx, &d, |ui, _| {
            let r = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 0, bottom: 16 }).show(ui, |ui| {
                    list_problems(ui, &mut g.all_problems);
                    for (source, list) in &groups {
                        let all = if running { None } else { all_picked(&dir, list, &g.picked) };
                        if source_heading(ui, source, true, all) {
                            act = Some(Act::PickAll(list.clone(), all == Some(false)));
                        }
                        widgets::row_list(ui, |ui| {
                            for (i, e) in list.iter().copied().enumerate() {
                                let look = Look { rule: i > 0, waiting: g.waits(e), pick: (!running).then(|| g.picked.contains(&e.id)), ..Look::FULL };
                                act = entry_row(ui, g, &dir, e, look).or(act.take());
                            }
                        });
                    }
                    ui.add_space(20.0);
                    ui.label(theme::heading(t!("font-own-group")));
                    ui.add_space(8.0);
                    if !mine.is_empty() || !own.is_empty() {
                        widgets::row_list(ui, |ui| {
                            for (i, e) in mine.iter().copied().enumerate() {
                                act = entry_row(ui, g, &dir, e, Look { rule: i > 0, ..Look::FULL }).or(act.take());
                            }
                            for (i, f) in own.iter().enumerate() {
                                act = own_row(ui, g, f, i + mine.len() > 0).or(act.take());
                            }
                        });
                        ui.add_space(12.0);
                    }
                    let text = t!("font-add-file");
                    let w = ui.available_width() - widgets::button_width(ui, ButtonKind::Normal, &text) - 16.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            ui.add(egui::Label::new(theme::note(t!("font-own-note"))).wrap());
                        });
                        if widgets::button(ui, ButtonKind::Normal, &text).clicked() {
                            act = Some(Act::AddFiles);
                        }
                    });
                    if let Some(e) = &g.file_error {
                        ui.add_space(8.0);
                        widgets::notice(ui, widgets::NoticeKind::Error, e);
                    }
                });
            });
            r.content_size.y
        });
        // Follow the height of the contents (if it does not fit the screen, the window shrinks)
        if (out.inner - self.font_get.height).abs() > 0.5 {
            self.font_get.height = out.inner;
            ctx.request_discard("font get height");
        }
        if let Some(a) = &act {
            pick(&dir, &mut self.font_get.picked, a);
        }
        self.font_act(act, &dir, ctx);
        if out.button == Some(0) {
            if running {
                self.stop_offered();
            } else {
                self.start_offered(picked, ctx);
            }
        }
        if out.cancelled || out.button == Some(1) {
            self.font_get.open = false;
            if !self.dialog_open() {
                self.canvas.focus();
            }
        }
    }

    /// Runs the action of a row.
    pub(super) fn font_act(&mut self, act: Option<Act>, dir: &Path, ctx: &egui::Context) {
        match act {
            Some(Act::Get(e)) => self.start_get(e, ctx),
            Some(Act::Stop(id)) => {
                self.stop_get(&id);
            }
            Some(Act::Remove(path, name)) => match font_store::remove_path(dir, &path) {
                Ok(()) => {
                    self.font_get.samples.remove(&*path.to_string_lossy());
                    self.notify(t!("font-removed", font = name));
                    self.reload_fonts(ctx);
                }
                Err(e) => self.font_get.file_error = Some(reason(&e)),
            },
            Some(Act::AddFiles) => {
                let files = self.file_dialog_for(t!("file-filter-font"), &["ttf", "otf", "ttc"]).pick_files();
                if let Some(f) = files {
                    self.add_font_files(&f, ctx);
                }
            }
            Some(Act::Pick(_) | Act::PickAll(..)) | None => {}
        }
    }
}

/// The heading of a source. With `link`, the page of the source is shown on the right. `all` comes from
/// [`all_picked`]; if there is one, "Select all" or "Clear selection" is placed. True if that was pressed.
pub(super) fn source_heading(ui: &mut Ui, source: &Source, link: bool, all: Option<bool>) -> bool {
    let mut pressed = false;
    ui.add_space(if link { 20.0 } else { 12.0 });
    ui.horizontal(|ui| {
        ui.label(theme::heading(&source.name));
        if let Some(on) = all {
            ui.add_space(4.0);
            pressed = widgets::small_button(ui, &if on { t!("font-pick-none") } else { t!("font-pick-all") }).clicked();
        }
        if link {
            let shown = source.site.trim_start_matches("https://").trim_end_matches('/');
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::link(ui, shown).on_hover_text(&source.site).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&source.site));
                }
            });
        }
    });
    ui.add_space(8.0);
    pressed
}

/// The parts of the lists that could not be read. If there are two or more, pressing shows them all.
pub(super) fn list_problems(ui: &mut Ui, all: &mut bool) {
    let list = &catalog().problems;
    let shown = if *all { list.len() } else { list.len().min(1) };
    for p in &list[..shown] {
        ui.add_space(12.0);
        widgets::notice(ui, widgets::NoticeKind::Warn, &problem_text(p));
    }
    if shown < list.len() {
        ui.add_space(6.0);
        *all |= widgets::link(ui, &t!("font-list-more", count = list.len() - shown)).clicked();
    }
}

fn problem_text(p: &Problem) -> String {
    match p {
        Problem::Spare { file } => t!("font-list-spare", file = file),
        Problem::Line { file, line } => t!("font-list-line", file = file, line = *line),
        Problem::Same { file, id } => t!("font-list-same", file = file, id = id),
        Problem::License { file, id } => t!("font-list-license", file = file, id = id),
        Problem::Item { file, id, key } => t!("font-list-item", file = file, id = id, reason = t!("font-list-wrong", key = key)),
    }
}

/// A gray or blue tag.
fn tag(ui: &mut Ui, text: &str, fill: egui::Color32, ink: egui::Color32) {
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(12.0), ink);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 12.0, 20.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().rect_filled(r, 4, fill);
    ui.painter().galley(r.center() - g.size() / 2.0, g, ink);
}

/// How to show a row.
#[derive(Clone, Copy)]
pub(super) struct Look {
    /// Draw a rule above.
    pub rule: bool,
    /// Show the tag and the license link.
    pub tags: bool,
    /// Width of the name.
    pub name: f32,
    /// Put a check mark on the left (whether it is selected).
    pub pick: Option<bool>,
    /// Show "Get", "Stop" and "Remove".
    pub buttons: bool,
    /// Show the progress even if it has not started yet.
    pub waiting: bool,
}

impl Look {
    pub const FULL: Look = Look { rule: false, tags: true, name: 230.0, pick: None, buttons: true, waiting: false };
}

/// Fonts added from files, and fonts no longer in the list.
pub(super) struct OwnFont {
    pub path: PathBuf,
    pub name: String,
    /// The family name used for the sample.
    family: String,
    /// The source (`None` if added from a file).
    source: Option<String>,
}

pub(super) fn own_fonts(dir: &Path) -> Vec<OwnFont> {
    let book = pw_export::fonts::book();
    let family = |p: &Path| book.families().iter().find(|f| f.path.starts_with(p)).map(|f| f.names[0].clone()).unwrap_or_default();
    let left = font_store::leftovers(dir).into_iter().map(|(path, r)| OwnFont { family: family(&path), path, name: r.name, source: Some(r.source) });
    let files = from_files(dir).into_iter().map(|(path, name)| OwnFont { family: family(&path), path, name, source: None });
    left.chain(files).collect()
}

/// One row for a font the user added.
pub(super) fn own_row(ui: &mut Ui, g: &mut FontGet, f: &OwnFont, rule: bool) -> Option<Act> {
    let mut act = None;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
    if rule {
        ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, theme::RULE));
    }
    let inner = rect.shrink2(vec2(16.0, 0.0));
    let left = Rect::from_min_size(pos2(inner.left(), rect.center().y - 21.0), vec2(176.0, 44.0));
    let mut l = ui.new_child(UiBuilder::new().max_rect(left));
    l.spacing_mut().item_spacing.y = 2.0;
    l.add(egui::Label::new(theme::heading(&f.name)).truncate());
    let from = f.source.clone().unwrap_or_else(|| t!("settings-font-file"));
    l.add(egui::Label::new(theme::note(from)).truncate());
    let right = Rect::from_min_max(pos2(inner.right() - 220.0, rect.top()), pos2(inner.right(), rect.bottom()));
    let mut r = ui.new_child(UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(egui::Align::Center)));
    if widgets::button(&mut r, ButtonKind::Quiet, &t!("font-remove")).clicked() {
        act = Some(Act::Remove(f.path.clone(), f.name.clone()));
    }
    let at = Rect::from_min_max(pos2(left.right() + 16.0, rect.top()), pos2(r.min_rect().left() - 16.0, rect.bottom()));
    if let Some(tex) = drawn_sample(ui, g, &f.family, &f.path) {
        paint_sample(ui, &tex, at, rect.center().y, true);
    }
    act
}

fn paint_sample(ui: &Ui, tex: &egui::TextureHandle, at: Rect, y: f32, shrink: bool) {
    // In rows with long buttons on the right, shrink so that nothing is cut off (in the narrow column of the
    // settings, cut it short at a readable size)
    let size = tex.resolution_vec2() / 2.0;
    let size = size * (at.width() / size.x).clamp(if shrink { 0.6 } else { 0.85 }, 1.0);
    let to = Rect::from_min_size(pos2(at.left(), y - size.y / 2.0), size);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().with_clip_rect(at.intersect(ui.clip_rect())).image(tex.id(), to, uv, egui::Color32::WHITE);
}

/// One row of a font that can be downloaded.
pub(super) fn entry_row(ui: &mut Ui, g: &mut FontGet, dir: &Path, e: &'static Entry, look: Look) -> Option<Act> {
    let mut act = None;
    let error = g.failed.get(&e.id).map(reason);
    let h = if error.is_some() { 82.0 } else { 62.0 };
    let has = usable(dir, e);
    let sense = if look.pick.is_some() && !has { Sense::click() } else { Sense::hover() };
    let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), h), sense);
    if look.rule {
        ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, theme::RULE));
    }
    let mut inner = rect.shrink2(vec2(16.0, 0.0));
    if let Some(on) = look.pick {
        if !has {
            row.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, e.name()));
            widgets::paint_check(ui.painter(), Rect::from_min_max(inner.min, pos2(inner.left() + 18.0, inner.bottom())), on, true);
            if row.has_focus() {
                widgets::focus_ring(ui, rect.shrink(3.0));
            }
            if row.clicked() {
                act = Some(Act::Pick(e.id.clone()));
            }
        }
        inner.min.x += 32.0;
    }
    let y = rect.center().y;
    let name_w = look.name.min(inner.width() * 0.37);
    // Name and kind
    let text_top = if error.is_some() { rect.top() + 10.0 } else { y - 21.0 };
    let left = Rect::from_min_size(pos2(inner.left(), text_top), vec2(name_w, 44.0));
    let mut l = ui.new_child(UiBuilder::new().max_rect(left));
    l.spacing_mut().item_spacing.y = 2.0;
    l.spacing_mut().interact_size.y = 20.0;
    l.horizontal(|l| {
        l.spacing_mut().item_spacing.x = 8.0;
        let suggested = look.tags && e.is_recommended();
        let room = if suggested { l.painter().layout_no_wrap(t!("font-suggested"), FontId::proportional(12.0), theme::INK).size().x + 20.0 } else { 0.0 };
        l.scope(|l| {
            l.set_max_width((name_w - room).max(40.0));
            let r = l.add(egui::Label::new(theme::heading(e.name())).truncate());
            if let Some(m) = &e.maker {
                r.on_hover_text(t!("font-made-by", maker = m));
            }
        });
        if suggested {
            tag(l, &t!("font-suggested"), theme::AI_TINT, theme::AI_DEEP);
        }
    });
    if look.tags {
        l.horizontal(|l| {
            l.spacing_mut().item_spacing.x = 8.0;
            tag(l, &kind_name(&e.kind), theme::KINARI, theme::INK_SOFT);
            l.label(theme::note(t!("font-size", size = mb(e.bytes()))));
            // "OFL-1.1" is shown as "OFL 1.1"
            let r = widgets::link(l, &e.license.replace('-', " "));
            let r = r.on_hover_text(t!("font-first-license"));
            if r.clicked() {
                l.ctx().open_url(egui::OpenUrl::new_tab(&e.license_url));
            }
        });
    } else {
        l.label(theme::note(t!("font-kind-size", kind = kind_name(&e.kind), size = mb(e.bytes()))));
    }

    // Actions on the right
    let right = Rect::from_min_max(pos2(inner.right() - 220.0, rect.top()), pos2(inner.right(), rect.bottom()));
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let mut r = ui.new_child(UiBuilder::new().max_rect(right).layout(layout));
    r.spacing_mut().item_spacing.x = 8.0;
    let family = &e.families[0];
    let (on_pc, may_embed) = on_pc(e);
    let got = font_store::installed(dir, e);
    let getting = g.getting.get(&e.id);
    if getting.is_some() || look.waiting && error.is_none() && !got {
        if look.buttons && getting.is_some() && widgets::button(&mut r, ButtonKind::Normal, &t!("font-get-stop")).clicked() {
            act = Some(Act::Stop(e.id.clone()));
        }
        let done = getting.map_or(0, |x| x.done.load(Ordering::Relaxed)).min(e.bytes());
        let (bar, resp) = r.allocate_exact_size(vec2(96.0, 32.0), Sense::hover());
        let text = t!("font-get-progress", done = mb(done), total = mb(e.bytes()));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, &text));
        let p = r.painter();
        p.text(bar.left_top() + vec2(0.0, 2.0), Align2::LEFT_TOP, &text, FontId::proportional(13.0), theme::INK_SOFT);
        let track = Rect::from_min_size(pos2(bar.left(), bar.bottom() - 6.0), vec2(bar.width(), 4.0));
        p.rect_filled(track, 2, theme::RULE);
        let part = done as f32 / e.bytes().max(1) as f32;
        p.rect_filled(Rect::from_min_size(track.min, vec2(track.width() * part, 4.0)), 2, theme::AI_BLUE);
    } else if got {
        if look.buttons && widgets::button(&mut r, ButtonKind::Quiet, &t!("font-remove")).clicked() {
            act = Some(Act::Remove(dir.join(&e.id), e.name().to_string()));
        }
        // The list in the settings has only added fonts
        if look.tags {
            r.label(theme::note(t!("font-got")).color(theme::INSERT_GREEN));
            let (i, _) = r.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            Icon::Check.paint(r.painter(), i.min, theme::INSERT_GREEN);
        }
    } else if on_pc && may_embed {
        r.label(theme::note(t!("font-on-pc")));
    } else if look.buttons {
        let text = if error.is_some() { t!("font-get-again") } else { t!("font-get") };
        if widgets::button(&mut r, ButtonKind::Normal, &text).clicked() {
            act = Some(Act::Get(e));
        }
        // The version on this PC cannot go into documents, so let the user download one that can
        if on_pc {
            r.label(theme::note(t!("font-on-pc")));
        }
    }
    let end = r.min_rect().left() - 16.0;

    // The sample. If there is no picture, it is drawn with the font after it is downloaded
    let at = Rect::from_min_max(pos2(inner.left() + name_w + 16.0, rect.top()), pos2(end, rect.bottom()));
    let few = e.few_kanji && look.tags && error.is_none();
    let sample_y = if error.is_some() { rect.top() + 24.0 } else if few { y - 10.0 } else { y };
    let folder = dir.join(&e.id);
    if let Some(tex) = sample(ui, g, &e.id).or_else(|| drawn_sample(ui, g, family, &folder)) {
        paint_sample(ui, &tex, at, sample_y, look.tags);
    } else {
        let p = ui.painter().with_clip_rect(at.intersect(ui.clip_rect()));
        p.text(pos2(at.left(), sample_y), Align2::LEFT_CENTER, t!("font-sample-later"), FontId::proportional(13.0), theme::INK_SOFT);
    }
    if few {
        let line = Rect::from_min_max(pos2(at.left(), y + 6.0), pos2(at.right(), rect.bottom()));
        let mut c = ui.new_child(UiBuilder::new().max_rect(line));
        c.add(egui::Label::new(theme::note(t!("font-few-kanji"))).truncate());
    }
    if let Some(e) = error {
        let line = Rect::from_min_max(pos2(at.left(), rect.top() + 40.0), pos2(at.right(), rect.bottom()));
        let mut c = ui.new_child(UiBuilder::new().max_rect(line));
        widgets::icon_text(&mut c, Icon::Error, theme::DELETE_RED, theme::note(e).color(theme::DELETE_RED));
    }
    act
}

fn sample(ui: &Ui, g: &mut FontGet, id: &str) -> Option<egui::TextureHandle> {
    if let Some(t) = g.samples.get(id) {
        return Some(t.clone());
    }
    let png: &[u8] = match id {
        "shippori-mincho" => include_bytes!("../../assets/font-samples/shippori-mincho.png"),
        "zen-old-mincho" => include_bytes!("../../assets/font-samples/zen-old-mincho.png"),
        "zen-kaku-gothic-new" => include_bytes!("../../assets/font-samples/zen-kaku-gothic-new.png"),
        "zen-maru-gothic" => include_bytes!("../../assets/font-samples/zen-maru-gothic.png"),
        "biz-ud-mincho" => include_bytes!("../../assets/font-samples/biz-ud-mincho.png"),
        "biz-ud-gothic" => include_bytes!("../../assets/font-samples/biz-ud-gothic.png"),
        "m-plus-1" => include_bytes!("../../assets/font-samples/m-plus-1.png"),
        "m-plus-rounded-1c" => include_bytes!("../../assets/font-samples/m-plus-rounded-1c.png"),
        "noto-serif" => include_bytes!("../../assets/font-samples/noto-serif.png"),
        "noto-sans" => include_bytes!("../../assets/font-samples/noto-sans.png"),
        "noto-serif-sc" => include_bytes!("../../assets/font-samples/noto-serif-sc.png"),
        "noto-sans-sc" => include_bytes!("../../assets/font-samples/noto-sans-sc.png"),
        _ => return None,
    };
    let s = pw_export::fonts::Sample::from_png(png)?;
    let image = egui::ColorImage::from_rgba_premultiplied(s.size, &s.rgba);
    let t = ui.ctx().load_texture(format!("font sample {id}"), image, egui::TextureOptions::LINEAR);
    g.samples.insert(id.to_string(), t.clone());
    Some(t)
}

/// A sample drawn with an added font. `None` if it is not read yet or the font is from another location.
fn drawn_sample(ui: &Ui, g: &mut FontGet, family: &str, at: &Path) -> Option<egui::TextureHandle> {
    let key = at.to_string_lossy().to_string();
    if let Some(t) = g.samples.get(&key) {
        return Some(t.clone());
    }
    let book = pw_export::fonts::book();
    if family.is_empty() || !book.family(family).is_some_and(|f| f.path.starts_with(at)) {
        return None;
    }
    let l = book.get(family, 400)?;
    let covers = |tag: &str| l.covers(pw_export::typeset::Typeset::of(tag));
    let text = if covers("ja") { SAMPLE_JA } else if covers("zh-Hans") { SAMPLE_ZH } else { SAMPLE_EN };
    let s = l.sample(text, 36.0)?;
    let image = egui::ColorImage::from_rgba_premultiplied(s.size, &s.rgba);
    let t = ui.ctx().load_texture(format!("font sample {key}"), image, egui::TextureOptions::LINEAR);
    g.samples.insert(key, t.clone());
    Some(t)
}

/// The text of the sample.
pub const SAMPLE_JA: &str = "あのイーハトーヴォのすきとおった風 永遠";
pub const SAMPLE_ZH: &str = "海内存知己，天涯若比邻。 永远";
pub const SAMPLE_EN: &str = "The quick morning wind crossed the hall";
