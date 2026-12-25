//! The "Add fonts" window. Downloads run on a background thread and continue when the window is closed.

use std::collections::HashMap;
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
use crate::font_store::{self, CATALOG, Entry, StoreError};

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
    /// Error when adding from a file or removing.
    file_error: Option<String>,
    /// While fonts are being reloaded in the background, the channel that receives the end.
    reloading: Option<Receiver<()>>,
    /// Sample images.
    samples: HashMap<String, egui::TextureHandle>,
}

enum Act {
    Get(&'static Entry),
    Stop(String),
    Remove(PathBuf, String),
    AddFiles,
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
        _ => t!("font-kind-ud-gothic"),
    }
}

fn mb(bytes: u64) -> String {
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
            let Some(e) = CATALOG.iter().find(|e| e.id == id) else { continue };
            match r {
                Ok(()) => self.notify(t!("font-get-done", font = e.name())),
                // If the user stopped it, show nothing and go back to the initial look
                Err(StoreError::Fetch(FetchError::Stopped)) => {}
                Err(x) => {
                    if !self.font_get.open {
                        self.notify(t!("font-get-failed", font = e.name(), reason = reason(&x)));
                    }
                    self.font_get.failed.insert(id, x);
                }
            }
        }
    }

    fn start_get(&mut self, e: &'static Entry, ctx: &egui::Context) {
        let Some(dir) = self.font_dir.clone() else { return };
        self.font_get.failed.remove(&e.id);
        let (done, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let (tx, result) = channel();
        let (d, s, ctx) = (done.clone(), stop.clone(), ctx.clone());
        std::thread::spawn(move || {
            let progress = |n: u64| {
                d.store(n, Ordering::Relaxed);
                !s.load(Ordering::Relaxed)
            };
            let r = font_store::install(&dir, e, &crate::fetch::get, &progress);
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
        let own = from_files(&dir);
        // Grouped by source, with those that suit the language of the document first
        let t = pw_export::typeset::Typeset::of_doc(self.session.doc());
        let (noto, google): (Vec<_>, Vec<_>) = CATALOG.iter().partition(|e| e.license_url.contains("/notofonts/"));
        let mut groups: Vec<(String, Vec<&'static Entry>)> = vec![(t!("font-get-google"), google), (t!("font-get-noto"), noto)];
        groups.sort_by_key(|g| !g.1.iter().any(|e| e.languages.contains(&t.language)));
        let height = 48.0 * groups.len() as f32 + 62.0 * CATALOG.len() as f32 + 16.0 + 76.0;
        let d = Dialog {
            id: egui::Id::unique("pw-font-get"),
            title: &title,
            header: Header::Closable(&close),
            width: 816.0,
            body: Some(height + self.font_get.failed.len() as f32 * 20.0 + own.len() as f32 * 40.0 + if self.font_get.file_error.is_some() { 50.0 } else { 0.0 }),
            note: &note,
            left_button: None,
            buttons: &[FooterButton { kind: ButtonKind::Normal, text: &close, enabled: true }],
            focus_button: Some(0),
        };
        let mut act = None;
        let g = &mut self.font_get;
        let out = show(ctx, &d, |ui, _| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (source, list) in &groups {
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.label(theme::heading(source));
                    ui.label(theme::note(t!("font-get-free")));
                });
                ui.add_space(12.0);
                egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 0)).show(ui, |ui| {
                    widgets::row_list(ui, |ui| {
                        for (i, e) in list.iter().copied().enumerate() {
                            if let Some(a) = entry_row(ui, g, &dir, e, i > 0) {
                                act = Some(a);
                            }
                        }
                    });
                });
                }
                ui.add_space(16.0);
                let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(line, 0, theme::RULE);
                egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 12)).show(ui, |ui| {
                    let text = t!("font-add-file");
                    let w = ui.available_width() - widgets::button_width(ui, ButtonKind::Normal, &text) - 16.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            ui.label(theme::heading(t!("font-own")));
                            ui.add_space(2.0);
                            ui.add(egui::Label::new(theme::note(t!("font-own.note"))).wrap());
                        });
                        if widgets::button(ui, ButtonKind::Normal, &text).clicked() {
                            act = Some(Act::AddFiles);
                        }
                    });
                    for (path, name) in &own {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let remove = t!("font-remove");
                            let w = ui.available_width() - widgets::button_width(ui, ButtonKind::Quiet, &remove) - 16.0;
                            ui.vertical(|ui| {
                                ui.set_width(w);
                                ui.add_space(6.0);
                                ui.add(egui::Label::new(theme::body(name)).truncate());
                            });
                            if widgets::button(ui, ButtonKind::Quiet, &remove).clicked() {
                                act = Some(Act::Remove(path.clone(), name.clone()));
                            }
                        });
                    }
                    if let Some(e) = &g.file_error {
                        ui.add_space(8.0);
                        widgets::notice(ui, widgets::NoticeKind::Error, e);
                    }
                });
            });
        });
        match act {
            Some(Act::Get(e)) => self.start_get(e, ctx),
            Some(Act::Stop(id)) => {
                if let Some(x) = self.font_get.getting.get(&id) {
                    x.stop.store(true, Ordering::Relaxed);
                }
            }
            Some(Act::Remove(path, name)) => match font_store::remove_path(&dir, &path) {
                Ok(()) => {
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
            None => {}
        }
        if out.cancelled || out.button == Some(0) {
            self.font_get.open = false;
            if !self.dialog_open() {
                self.canvas.focus();
            }
        }
    }
}

/// One row of a font that can be downloaded.
fn entry_row(ui: &mut Ui, g: &mut FontGet, dir: &Path, e: &'static Entry, rule: bool) -> Option<Act> {
    let mut act = None;
    let error = g.failed.get(&e.id).map(reason);
    let h = if error.is_some() { 82.0 } else { 62.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    if rule {
        ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, theme::RULE));
    }
    let inner = rect.shrink2(vec2(16.0, 0.0));
    let y = rect.center().y;
    // Name and kind
    let text_top = if error.is_some() { rect.top() + 9.0 } else { y - 21.0 };
    let left = Rect::from_min_size(pos2(inner.left(), text_top), vec2(176.0, 44.0));
    let mut l = ui.new_child(UiBuilder::new().max_rect(left));
    l.spacing_mut().item_spacing.y = 2.0;
    l.add(egui::Label::new(theme::heading(e.name())).truncate());
    l.label(theme::note(t!("font-kind-size", kind = kind_name(&e.kind), size = mb(e.bytes()))));

    // Actions on the right
    let right = Rect::from_min_max(pos2(inner.right() - 220.0, rect.top()), pos2(inner.right(), rect.bottom()));
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let mut r = ui.new_child(UiBuilder::new().max_rect(right).layout(layout));
    r.spacing_mut().item_spacing.x = 8.0;
    let book = pw_export::fonts::book();
    let on_pc = book.family(&e.name_en).is_some_and(|f| !f.added);
    let may_embed = book.get(&e.name_en, 400).is_some_and(|l| pw_export::embed::may_embed(&l).epub);
    if let Some(x) = g.getting.get(&e.id) {
        if widgets::button(&mut r, ButtonKind::Normal, &t!("font-get-stop")).clicked() {
            act = Some(Act::Stop(e.id.clone()));
        }
        let done = x.done.load(Ordering::Relaxed).min(e.bytes());
        let (bar, resp) = r.allocate_exact_size(vec2(96.0, 32.0), Sense::hover());
        let text = t!("font-get-progress", done = mb(done), total = mb(e.bytes()));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, &text));
        let p = r.painter();
        p.text(bar.left_top() + vec2(0.0, 2.0), Align2::LEFT_TOP, &text, FontId::proportional(13.0), theme::INK_SOFT);
        let track = Rect::from_min_size(pos2(bar.left(), bar.bottom() - 6.0), vec2(bar.width(), 4.0));
        p.rect_filled(track, 2, theme::RULE);
        let part = done as f32 / e.bytes().max(1) as f32;
        p.rect_filled(Rect::from_min_size(track.min, vec2(track.width() * part, 4.0)), 2, theme::AI_BLUE);
    } else if font_store::installed(dir, e) {
        if widgets::button(&mut r, ButtonKind::Quiet, &t!("font-remove")).clicked() {
            act = Some(Act::Remove(dir.join(&e.id), e.name().to_string()));
        }
        r.label(theme::note(t!("font-got")).color(theme::INSERT_GREEN));
        let (i, _) = r.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
        Icon::Check.paint(r.painter(), i.min, theme::INSERT_GREEN);
    } else if on_pc && may_embed {
        r.label(theme::note(t!("font-on-pc")));
    } else {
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

    // Preview
    let at = Rect::from_min_max(pos2(inner.left() + 192.0, rect.top()), pos2(end, rect.bottom()));
    if let Some(tex) = sample(ui, g, &e.id) {
        // On rows with long actions on the right, shrink it so that it is not cut off
        let size = tex.resolution_vec2() / 2.0;
        let size = size * (at.width() / size.x).clamp(0.6, 1.0);
        let sample_y = if error.is_some() { rect.top() + 26.0 } else { y };
        let to = Rect::from_min_size(pos2(at.left(), sample_y - size.y / 2.0), size);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().with_clip_rect(at.intersect(ui.clip_rect())).image(tex.id(), to, uv, egui::Color32::WHITE);
    }
    if let Some(e) = error {
        let line = Rect::from_min_max(pos2(inner.left(), rect.bottom() - 30.0), pos2(end, rect.bottom()));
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
