//! Picture UI: inserting (open dialog, drag, paste), the bar above a selected picture, and the small
//! description window.

use std::path::{Path, PathBuf};

use egui::{Id, Key, Modifiers, Pos2, Rect, pos2, vec2};
use pw_canvas::picture::{self, Place};
use pw_i18n::t;
use pw_image::Problem;
use pw_model::{BlockId, Mode, Picture, Position, Selection};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;
use super::ruby::place_near;
use super::table::{BAR_H, bar_button, bar_button_with, frame, separator};

/// Extensions shown in the open dialog.
const EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp"];
/// Size buttons of the bar (key of the text, width in %).
const SIZES: [(&str, u16); 4] = [("picture-small", 400), ("picture-medium", 600), ("picture-large", 800), ("picture-full", 1000)];
const NOTE_WIDTH: f32 = 380.0;

/// Files about to be inserted (name and contents; `None` if unreadable).
type File = (String, Option<Vec<u8>>);

/// The small "Picture description" window.
pub(super) struct PictureNote {
    id: BlockId,
    /// The description and the decorative mark when opened.
    start: (String, bool),
    text: String,
    decorative: bool,
    opened: bool,
    focus: bool,
    height: f32,
}

impl PictureNote {
    /// Whether it is partly typed.
    pub(super) fn typed(&self) -> bool {
        (Picture::clean_alt(&self.text), self.decorative) != self.start
    }
}

impl App {
    /// Key of the reason a picture cannot be inserted.
    pub(super) fn picture_refused(&self) -> Option<&'static str> {
        let doc = self.session.doc();
        if doc.mode != Mode::Yokogaki {
            Some("picture-not-in-genko")
        } else if pw_canvas::table::cell_at(doc, self.canvas.selection()).is_some() {
            Some("picture-not-in-table")
        } else {
            None
        }
    }

    /// "Insert picture".
    pub(super) fn insert_picture_dialog(&mut self) {
        let Some(paths) = self.file_dialog_for(t!("picture-files"), EXTENSIONS).pick_files() else { return };
        self.insert_picture_files(&paths, Place::Caret);
    }

    /// Inserts from files. In order of name; if some cannot be read, the rest are still inserted.
    pub fn insert_picture_files(&mut self, paths: &[PathBuf], place: Place) {
        let files = paths.iter().map(|p| (file_name(p), read(p))).collect();
        self.insert_pictures(files, place);
    }

    fn insert_pictures(&mut self, mut files: Vec<File>, place: Place) {
        if files.is_empty() {
            return;
        }
        let refused = if self.session.doc().mode != Mode::Yokogaki { Some("picture-not-in-genko") } else { self.picture_refused().filter(|_| place == Place::Caret) };
        if let Some(key) = refused {
            return self.warn(pw_i18n::tr(key));
        }
        files.sort_by_cached_key(|f| natural_key(&f.0));
        let total = files.len();
        let area = pw_export::layout::text_area(self.session.doc().page_setup(), self.session.doc().body_text.unwrap_or_default());
        let (mut good, mut bad) = (Vec::new(), Vec::new());
        for (name, r) in import_all(files) {
            match r {
                Ok(i) => {
                    let image = pw_export::images::image_data(&name, None, i.bytes);
                    let width = Picture::initial_width(&image, area);
                    good.push(Picture::new(image, width));
                }
                Err(p) => bad.push((name, p)),
            }
        }
        let now = self.now_ms();
        let sel = self.canvas.selection().clone();
        if !good.is_empty()
            && let Ok(s) = picture::insert(&mut self.session, &sel, &place, good, now)
        {
            self.canvas.set_selection(self.session.doc(), s);
        }
        self.warn_failed(total, &bad);
        self.canvas.focus();
    }

    fn warn_failed(&mut self, total: usize, bad: &[(String, Problem)]) {
        let msg = match bad {
            [] => return,
            [(file, p)] if total == 1 => {
                let file = file.as_str();
                match p {
                    Problem::Unsupported => t!("picture-unsupported", file = file),
                    Problem::Broken => t!("picture-broken", file = file),
                    Problem::TooBig => t!("picture-too-big", file = file),
                }
            }
            _ => {
                let names: Vec<&str> = bad.iter().map(|b| b.0.as_str()).collect();
                t!("picture-some-failed", total = total, failed = bad.len(), files = names.join(&t!("list-separator")))
            }
        };
        self.warn(msg);
    }

    /// Inserts a copied image (not a file) as PNG.
    pub(super) fn paste_picture(&mut self, image: &egui::ColorImage) {
        let rgba: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
        let pixels = pw_image::Pixels { width: image.width() as u32, height: image.height() as u32, rgba };
        self.insert_pictures(vec![("image.png".into(), pixels.to_png())], Place::Caret);
    }

    /// Inserts copied files. Does nothing if no picture file was copied.
    fn paste_files(&mut self) {
        let Some(files) = copied_files() else { return };
        self.insert_picture_files(&files, Place::Caret);
    }

    /// The "Paste" button. If files were copied, inserts them and returns true (the canvas takes everything
    /// else).
    pub(super) fn paste_files_command(&mut self) -> bool {
        let files = copied_files();
        let on = files.is_some();
        if let Some(f) = files {
            self.insert_picture_files(&f, Place::Caret);
        }
        on
    }

    /// Ctrl+V of copied files.
    pub(super) fn watch_paste_key(&mut self, ctx: &egui::Context) {
        let paste = ctx.input(|i| self.paste_key.watch(&i.events, i.modifiers, i.time));
        if paste && self.canvas.is_focused() && !self.dialog_open() && !self.popup_open() {
            self.paste_files();
        }
    }

    /// Files being dragged in. Shows a line at the insertion point while dragging, and inserts on release.
    pub(super) fn picture_drop(&mut self, ctx: &egui::Context) {
        let (hovered, dropped) = ctx.input(|i| (i.raw.hovered_files.clone(), i.raw.dropped_files.clone()));
        if let Some(v) = self.page_view.as_mut().filter(|_| !dropped.is_empty()) {
            v.refuse();
            return;
        }
        let blocked = self.dialog_open() || self.popup_open() || self.page_view.is_some();
        let could = |p: &Path| p.extension().is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)));
        let show = !hovered.is_empty() && !blocked && self.session.doc().mode == Mode::Yokogaki && hovered.iter().any(|f| f.path.as_deref().is_none_or(could));
        let at = (show || !dropped.is_empty()).then(|| self.drag_point(ctx)).flatten();
        self.canvas.set_drop(at.filter(|_| show));
        if show {
            // No mouse events arrive while dragging, so keep repainting to follow the position
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        if dropped.is_empty() || blocked {
            return;
        }
        let files: Vec<File> = dropped.iter().map(|f| (file_name(f.path()), f.bytes().ok())).collect();
        let place = at.and_then(|p| self.canvas.drop_place(self.session.doc(), p)).unwrap_or(Place::Caret);
        self.insert_pictures(files, place);
    }

    /// Pointer position while something is being dragged.
    fn drag_point(&self, ctx: &egui::Context) -> Option<Pos2> {
        #[cfg(windows)]
        if let Some(h) = self.hwnd {
            use windows::Win32::Foundation::{HWND, POINT};
            use windows::Win32::Graphics::Gdi::ScreenToClient;
            use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
            let mut p = POINT::default();
            // SAFETY: `p` is a local variable of this function and `h` a window of this application. An
            // invalid window only returns failure
            let ok = unsafe { GetCursorPos(&mut p).is_ok() && ScreenToClient(HWND(h as *mut _), &mut p).as_bool() };
            let ppp = ctx.pixels_per_point();
            return ok.then(|| pos2(p.x as f32 / ppp, p.y as f32 / ppp));
        }
        ctx.input(|i| i.pointer.latest_pos())
    }

    /// The bar above a selected picture. `view` is the visible range of the text.
    pub(super) fn picture_bar(&mut self, ctx: &egui::Context, view: Rect) {
        let picked = self.canvas.selected_picture(self.session.doc()).and_then(|b| Some((b.id.clone(), b.picture()?.clone())));
        if self.picture_width.as_ref().is_some_and(|w| picked.as_ref().is_none_or(|p| p.0 != w.0)) {
            // Something else was clicked while typing. Keep the typed width
            self.commit_picture_width();
        }
        let Some((id, p)) = picked else { return };
        if self.dialog_open() || self.popup_open() || self.canvas.composition().block.is_some() {
            return;
        }
        let Some(rect) = self.canvas.picture_rect(&id) else { return };
        if rect.bottom() < view.top() + BAR_H || rect.top() > view.bottom() {
            return;
        }
        let shown = self.canvas.resizing().or(self.picture_width.as_ref().map(|w| (w.1 * 10.0).round() as u16)).unwrap_or(p.width);
        let doc = self.session.doc();
        let measure = pw_export::layout::text_area(doc.page_setup(), doc.body_text.unwrap_or_default()).0;
        let coarse = Picture { width: shown, ..p.clone() }.is_coarse(measure);
        let mut percent = f32::from(shown) / 10.0;
        let mut set = None;
        let mut changed = false;
        let mut action = None;
        let height = self.picture_bar_size.y;
        let width = self.picture_bar_size.x;
        let x = (rect.center().x - width / 2.0).min(view.right() - width - 4.0).max(view.left() + 4.0);
        let at = pos2(x, (rect.top() - height - 8.0).max(view.top() + 4.0));
        let area = egui::Area::new(Id::unique("pw-picture-bar")).order(egui::Order::Middle).fixed_pos(at).constrain_to(view).show(ctx, |ui| {
            theme::apply_dialog(ui.style_mut());
            frame(6.0, 8).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                let names = SIZES.map(|s| pw_i18n::tr(s.0));
                let label = t!("picture-width");
                let mut sized = |ui: &mut egui::Ui| {
                    ui.set_height(theme::CONTROL_HEIGHT);
                    ui.add_space(4.0);
                    let w = widgets::number_width(ui, &label, "%");
                    changed = widgets::number(ui, w, &label, &mut percent, 5.0..=100.0, "%");
                    let on = SIZES.iter().position(|s| s.1 == shown).unwrap_or(usize::MAX);
                    if let Some(i) = widgets::segmented_fit(ui, on, &[&names[0], &names[1], &names[2], &names[3]]) {
                        set = Some(SIZES[i].1);
                    }
                };
                let mut buttons = |ui: &mut egui::Ui| {
                    let bare = p.alt.is_empty() && !p.decorative;
                    let text = if p.alt.is_empty() { t!("picture-describe") } else { t!("picture-edit-description") };
                    if bar_button_with(ui, bare.then_some((Icon::Warn, theme::WARN)), &text, false).clicked() {
                        action = Some(Action::Describe);
                    }
                    if bar_button(ui, &t!("picture-replace"), false).clicked() {
                        action = Some(Action::Replace);
                    }
                    separator(ui);
                    if bar_button(ui, &t!("picture-delete"), false).clicked() {
                        action = Some(Action::Delete);
                    }
                };
                // Use 2 rows if the window is narrow
                if self.picture_bar_wide < view.width() - 8.0 {
                    let r = ui.horizontal(|ui| {
                        sized(ui);
                        separator(ui);
                        buttons(ui);
                    });
                    self.picture_bar_wide = r.response.rect.width() + 14.0;
                } else {
                    ui.horizontal(&mut sized);
                    ui.horizontal(|ui| {
                        ui.set_height(theme::CONTROL_HEIGHT);
                        buttons(ui);
                    });
                }
                if coarse {
                    ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        widgets::icon_text(ui, Icon::Warn, theme::WARN, theme::note(t!("picture-coarse")).color(theme::WARN_INK));
                    });
                }
            });
        });
        let size = area.response.rect.size();
        if (size - self.picture_bar_size).length() > 0.5 {
            self.picture_bar_size = size;
            ctx.request_repaint();
        }
        if changed {
            self.picture_width = Some((id.clone(), percent));
        }
        // Only preview while the box is being dragged. Make it one change when typing ends or the drag is
        // released
        let dragging = ctx.input(|i| i.pointer.primary_down());
        self.canvas.set_width_preview(self.picture_width.as_ref().filter(|_| dragging).map(|w| (w.0.clone(), (w.1 * 10.0).round() as u16)));
        if !dragging && !ctx.text_edit_focused() {
            self.commit_picture_width();
        }
        if let Some(w) = set {
            self.picture_width = None;
            self.set_picture(&id, Picture { width: w, ..p.clone() });
            self.canvas.focus();
        }
        match action {
            Some(Action::Describe) => self.open_picture_note(id),
            Some(Action::Replace) => self.replace_picture_dialog(&id),
            Some(Action::Delete) => {
                let (now, sel) = (self.now_ms(), self.canvas.selection().clone());
                if let Ok(s) = picture::delete(&mut self.session, &sel, &id, now) {
                    self.canvas.set_selection(self.session.doc(), s);
                }
                self.canvas.focus();
            }
            None => {}
        }
    }

    fn commit_picture_width(&mut self) {
        self.canvas.set_width_preview(None);
        let Some((id, w)) = self.picture_width.take() else { return };
        if let Some(p) = self.session.doc().block(&id).and_then(|b| b.picture()).cloned() {
            self.set_picture(&id, Picture { width: Picture::clamp_width((w * 10.0).round() as u16), ..p });
        }
    }

    fn set_picture(&mut self, id: &BlockId, p: Picture) {
        let (now, sel) = (self.now_ms(), self.canvas.selection().clone());
        if let Ok(s) = picture::set(&mut self.session, &sel, id, p, now) {
            self.canvas.set_selection(self.session.doc(), s);
        }
    }

    fn replace_picture_dialog(&mut self, id: &BlockId) {
        if let Some(path) = self.file_dialog_for(t!("picture-files"), EXTENSIONS).pick_file() {
            self.replace_picture(id, &path);
        }
        self.canvas.focus();
    }

    /// Replaces the picture. Keeps the width and the description.
    pub fn replace_picture(&mut self, id: &BlockId, path: &Path) {
        let Some(old) = self.session.doc().block(id).and_then(|b| b.picture()).cloned() else { return };
        let name = file_name(path);
        match read(path).ok_or(Problem::Broken).and_then(|b| pw_image::import(&b)) {
            Ok(i) => self.set_picture(id, Picture { image: pw_export::images::image_data(&name, None, i.bytes), ..old }),
            Err(p) => self.warn_failed(1, &[(name, p)]),
        }
    }

    /// Opens "Picture description".
    pub(super) fn open_picture_note(&mut self, id: BlockId) {
        let Some(p) = self.session.doc().block(&id).and_then(|b| b.picture()) else { return };
        self.picture_note = Some(PictureNote {
            id: id.clone(),
            start: (p.alt.clone(), p.decorative),
            text: p.alt.clone(),
            decorative: p.decorative,
            opened: true,
            focus: true,
            height: 252.0,
        });
        self.canvas.set_selection(self.session.doc(), Selection::caret(Position::new(id, 0)));
    }

    pub(super) fn picture_note_window(&mut self, ctx: &egui::Context, view: Rect) {
        let Some(mut w) = self.picture_note.take() else { return };
        let Some(p) = self.session.doc().block(&w.id).and_then(|b| b.picture()).cloned() else {
            self.canvas.focus();
            return;
        };
        let opened = std::mem::take(&mut w.opened);
        let base = self.canvas.picture_rect(&w.id).map(|r| r.intersect(view)).filter(|r| r.is_positive());
        let at = place_near(base.unwrap_or(Rect::from_min_size(view.min + vec2(40.0, 40.0), vec2(1.0, 20.0))), view, vec2(NOTE_WIDTH, w.height));
        let title = t!("picture-title");
        let mut done = None;
        let area = egui::Area::new(Id::unique("pw-picture-note")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
            theme::apply_dialog(ui.style_mut());
            frame(16.0, theme::DIALOG_RADIUS).show(ui, |ui| {
                ui.set_width(NOTE_WIDTH - 32.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
                ui.horizontal(|ui| {
                    ui.set_height(28.0);
                    ui.label(theme::heading(&title));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::icon_button(ui, Icon::Close, &t!("dialog-close")).clicked() {
                            done = Some(false);
                        }
                    });
                });
                ui.add(egui::Label::new(theme::note(t!("picture-note"))).wrap());
                // While the mark is on, hide the typed text but keep it
                let mut hidden = String::new();
                let text = if w.decorative { &mut hidden } else { &mut w.text };
                let r = widgets::text_area(ui, !w.decorative, ui.available_width(), 3, text, &title);
                if w.focus && !w.decorative {
                    if r.has_focus() {
                        w.focus = false;
                    } else {
                        r.request_focus();
                        ui.ctx().request_repaint();
                    }
                }
                if r.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                    done = Some(true);
                }
                if widgets::checkbox(ui, w.decorative, &t!("picture-decorative")).clicked() {
                    w.decorative = !w.decorative;
                    w.focus = !w.decorative;
                }
                ui.horizontal(|ui| {
                    let (ok, cancel) = (t!("picture-ok"), t!("picture-cancel"));
                    let need = widgets::button_width(ui, ButtonKind::Primary, &ok) + widgets::button_width(ui, ButtonKind::Normal, &cancel) + 8.0;
                    ui.add_space((ui.available_width() - need).max(0.0));
                    if widgets::button(ui, ButtonKind::Primary, &ok).clicked() {
                        done = Some(true);
                    }
                    if widgets::button(ui, ButtonKind::Normal, &cancel).clicked() {
                        done = Some(false);
                    }
                });
            });
        });
        let rect = area.response.rect;
        ctx.accesskit_node_builder(area.response.id, |n| {
            n.set_role(egui::accesskit::Role::Dialog);
            n.set_label(title.as_str());
        });
        if (rect.height() - w.height).abs() > 0.5 {
            w.height = rect.height();
            ctx.request_repaint();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            done = Some(false);
        }
        let outside = !opened && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q)));
        // If something is partly typed, clicking outside does not close it
        if outside && !w.typed() && done.is_none() {
            done = Some(false);
        }
        match done {
            None => {
                self.picture_note = Some(w);
                return;
            }
            Some(true) => {
                // Keep the description that was there even when it is marked as decorative
                let alt = Picture::clean_alt(&w.text);
                self.set_picture(&w.id, Picture { alt, decorative: w.decorative, ..p });
            }
            Some(false) => {}
        }
        self.canvas.focus();
        ctx.request_repaint();
    }
}

enum Action {
    Describe,
    Replace,
    Delete,
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// Reads a file, up to a size (1 GB) unlikely to exceed 100 million pixels.
fn read(p: &Path) -> Option<Vec<u8>> {
    let len = std::fs::metadata(p).ok().filter(|m| m.is_file())?.len();
    (len <= 1 << 30).then(|| std::fs::read(p).ok()).flatten()
}

/// Checks the files and brings them into a form that can be inserted (several in parallel, keeping the
/// order).
fn import_all(files: Vec<File>) -> Vec<(String, Result<pw_image::Imported, Problem>)> {
    const AT_ONCE: usize = 4;
    let mut out = Vec::with_capacity(files.len());
    for part in files.chunks(AT_ONCE) {
        std::thread::scope(|s| {
            let jobs: Vec<_> = part.iter().map(|(_, b)| s.spawn(move || b.as_ref().ok_or(Problem::Broken).and_then(|b| pw_image::import(b)))).collect();
            // A panic inside decoding counts as "broken"
            out.extend(part.iter().zip(jobs).map(|(f, j)| (f.0.clone(), j.join().unwrap_or(Err(Problem::Broken)))));
        });
    }
    out
}

/// Order of names (digits compare as numbers: `2.png` comes before `10.png`).
fn natural_key(name: &str) -> Vec<(u8, u64, String)> {
    let mut out: Vec<(u8, u64, String)> = Vec::new();
    for c in name.to_lowercase().chars() {
        match (c.to_digit(10), out.last_mut()) {
            (Some(d), Some((0, n, _))) => *n = n.saturating_mul(10).saturating_add(d.into()),
            (Some(d), _) => out.push((0, d.into(), String::new())),
            (None, Some((1, _, s))) => s.push(c),
            (None, _) => out.push((1, 0, c.to_string())),
        }
    }
    out
}

/// Detects the paste key when there is neither text nor an image. egui does not report it; only the key
/// release arrives.
#[derive(Default)]
pub(super) struct PasteKey {
    /// A key press or a paste event arrived (the next release belongs to it).
    seen: bool,
    /// When Ctrl and Shift were last held (they may be released before the key).
    ctrl: Option<f64>,
    shift: Option<f64>,
}

impl PasteKey {
    fn watch(&mut self, events: &[egui::Event], now: egui::Modifiers, time: f64) -> bool {
        /// Time allowed between releasing the modifier and releasing the key.
        const LATE: f64 = 0.5;
        let mut paste = false;
        for e in events {
            match e {
                egui::Event::Paste(_) | egui::Event::PasteImage(_) => self.seen = true,
                egui::Event::Key { key: Key::V | Key::Insert, pressed: true, .. } => self.seen = true,
                egui::Event::Key { key: key @ (Key::V | Key::Insert), pressed: false, modifiers, .. } => {
                    // While Japanese input is composing, a release can arrive without its press, so look at
                    // the modifiers too
                    let (down, last) = if *key == Key::V { (modifiers.command, self.ctrl) } else { (modifiers.shift, self.shift) };
                    let held = down || last.is_some_and(|t| time - t <= LATE);
                    paste |= !std::mem::take(&mut self.seen) && held;
                }
                _ => {}
            }
        }
        if now.command {
            self.ctrl = Some(time);
        }
        if now.shift {
            self.shift = Some(time);
        }
        paste
    }
}

/// Files on the clipboard. `None` if text was copied too (the text is pasted).
fn copied_files() -> Option<Vec<PathBuf>> {
    let mut c = arboard::Clipboard::new().ok()?;
    if c.get_text().is_ok_and(|t| !t.is_empty()) {
        return None;
    }
    c.get().file_list().ok().filter(|f| !f.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{PasteKey, natural_key};
    use egui::{Event, Key, Modifiers};

    fn key(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }
    }

    /// A plain "v" does not paste; Ctrl+V and Shift+Insert with only the release do.
    #[test]
    fn only_the_paste_keys_paste_files() {
        let (none, ctrl, shift) = (Modifiers::NONE, Modifiers::COMMAND, Modifiers::SHIFT);
        let mut k = PasteKey::default();
        assert!(!k.watch(&[key(Key::V, true, none)], none, 1.0));
        assert!(!k.watch(&[key(Key::V, false, none)], none, 1.1), "字の v");
        assert!(!k.watch(&[key(Key::V, true, none), key(Key::V, false, none)], none, 1.2), "同じフレームの v");
        assert!(!k.watch(&[key(Key::V, false, none)], none, 1.3), "変換中の v（押した知らせがない）");
        assert!(!k.watch(&[key(Key::Insert, false, none)], none, 1.4));
        // Ctrl+V: the press does not arrive
        assert!(!k.watch(&[], ctrl, 2.0));
        assert!(k.watch(&[key(Key::V, false, ctrl)], ctrl, 2.1));
        // Ctrl was released first
        assert!(!k.watch(&[], ctrl, 3.0));
        assert!(!k.watch(&[], none, 3.1));
        assert!(k.watch(&[key(Key::V, false, none)], none, 3.2));
        // A Ctrl from long ago does not matter
        assert!(!k.watch(&[key(Key::V, false, none)], none, 5.0));
        assert!(k.watch(&[key(Key::Insert, false, shift)], shift, 6.0));
        // When text or an image was pasted, the canvas has taken it
        assert!(!k.watch(&[Event::Paste("字".into())], ctrl, 7.0));
        assert!(!k.watch(&[key(Key::V, false, ctrl)], ctrl, 7.1));
        assert!(k.watch(&[key(Key::V, false, ctrl)], ctrl, 7.2), "次の Ctrl+V");
    }

    #[test]
    fn names_sort_by_number() {
        let mut v = ["写真10.png", "写真2.png", "a.png", "写真1.png"];
        v.sort_by_cached_key(|n| natural_key(n));
        assert_eq!(v, ["a.png", "写真1.png", "写真2.png", "写真10.png"]);
    }
}
