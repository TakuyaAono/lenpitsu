//! The small window of "Add a footnote".

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{Id, Key, Modifiers, Rect, vec2};
use pw_canvas::edit;
use pw_i18n::t;
use pw_model::{Position, Selection, text};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind};

use super::App;
use super::popup::{finish, frame, place_beside, place_near, title_row};

const WIDTH: f32 = 400.0;
/// Number of lines of the field. Long text grows the field up to this, then scrolls inside it.
const ROWS: (usize, usize) = (3, 6);

/// The open window.
pub(super) struct FootnoteWindow {
    /// Where to add, or the place of the number to edit.
    at: Position,
    /// The selection before opening (restored on cancel).
    before: Selection,
    text: String,
    /// When editing, the original text.
    old: Option<String>,
    /// The characters of the paragraph when opened (closes if they change).
    block: String,
    opened: bool,
    focus: bool,
    height: f32,
    button: Option<Rect>,
}

impl FootnoteWindow {
    /// Whether there is unfinished text.
    pub(super) fn typed(&self) -> bool {
        self.text != self.old.as_deref().unwrap_or_default()
    }
}

enum Done {
    Set,
    Remove,
    Cancel,
}

impl App {
    pub fn footnote_open(&self) -> bool {
        self.footnote.is_some()
    }

    /// "Add a footnote". Pressing it again closes the window.
    pub(super) fn toggle_footnote(&mut self, ctx: &egui::Context) {
        let button = pw_ui::ribbon::take_clicked_rect(ctx);
        if let Some(w) = &self.footnote {
            let before = w.before.clone();
            self.close_footnote();
            self.canvas.set_selection(self.session.doc(), before);
            return;
        }
        if let Some((at, had)) = edit::footnote_place(self.session.doc(), self.canvas.selection()) {
            self.open_footnote(at, had);
        }
        if let Some(w) = &mut self.footnote {
            w.button = button;
        }
    }

    /// With `had`, edits the footnote at `at`.
    pub(super) fn open_footnote(&mut self, at: Position, had: bool) {
        if self.popup_open() {
            return;
        }
        let Some(b) = self.session.doc().block(&at.block) else { return };
        let old = b.footnote_at(at.offset).filter(|_| had).map(String::from);
        if had && old.is_none() {
            return;
        }
        self.footnote = Some(FootnoteWindow {
            before: self.canvas.selection().clone(),
            text: old.clone().unwrap_or_default(),
            old,
            block: b.text().to_string(),
            opened: true,
            focus: true,
            height: 200.0,
            button: None,
            at: at.clone(),
        });
        // When editing, the number is shown in the selection color; when adding, the caret is shown where the
        // footnote goes
        let end = Position::new(at.block.clone(), at.offset + usize::from(had));
        self.canvas.set_selection(self.session.doc(), Selection { anchor: at, focus: end });
        self.canvas.hold_caret(!had);
    }

    pub(super) fn close_footnote(&mut self) {
        self.footnote = None;
        self.canvas.hold_caret(false);
    }

    pub(super) fn footnote_window(&mut self, ctx: &egui::Context, view: Rect) {
        let Some(mut w) = self.footnote.take() else { return };
        // Closes if the paragraph changes while it is open, for example by an AI change. If there is
        // unfinished text, corrects the place and stays open
        let same = self.session.doc().block(&w.at.block).is_some_and(|b| b.text() == w.block && b.footnote_at(w.at.offset).filter(|_| w.old.is_some()) == w.old.as_deref());
        if !same && w.typed() {
            self.move_footnote(&mut w);
        } else if !same {
            self.close_footnote();
            self.canvas.focus();
            return;
        }
        let opened = std::mem::take(&mut w.opened);
        let caret = self.canvas.caret_rect();
        let mark = w.old.as_ref().and_then(|_| self.canvas.range_rect(self.session.doc(), &w.at.block, w.at.offset..w.at.offset + 1));
        let size = vec2(WIDTH, w.height);
        let at = if self.canvas.is_vertical() {
            // The caret of vertical writing is a horizontal line, so treat it as one cell high
            let base = caret.map(|c| Rect::from_center_size(c.center(), vec2(c.width(), c.width())));
            place_beside(base.unwrap_or(Rect::from_min_size(view.center(), vec2(1.0, 1.0))), view, size)
        } else {
            place_near(mark.or(caret), view, size)
        };
        let n = self.session.doc().index_of(&w.at.block).map_or(1, |i| {
            let doc = self.session.doc();
            doc.footnotes_before(i) + doc.blocks()[i].footnotes().iter().filter(|f| f.0 < w.at.offset).count() + 1
        });
        let title = if w.old.is_some() { t!("footnote-edit-title", n = n) } else { t!("footnote-title") };
        let mut done = None;
        let area = egui::Area::new(Id::unique("pw-footnote")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
            theme::apply_dialog(ui.style_mut());
            frame(16.0, theme::DIALOG_RADIUS).show(ui, |ui| {
                ui.set_width(WIDTH - 32.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
                if title_row(ui, &title) {
                    done = Some(Done::Cancel);
                }
                let r = widgets::growing_text_area(ui, ui.available_width(), ROWS, &mut w.text, &t!("footnote-field"), &t!("footnote-placeholder"));
                if opened {
                    // Continue from the end of the existing text
                    let mut st = TextEditState::default();
                    st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(w.text.chars().count()))));
                    st.store(ui.ctx(), r.id);
                }
                // Line breaks in pasted text become one space
                if w.text.contains(['\n', '\r']) {
                    w.text = w.text.split(['\n', '\r']).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
                }
                if w.focus {
                    if r.has_focus() {
                        w.focus = false;
                    } else {
                        r.request_focus();
                        ui.ctx().request_repaint();
                    }
                }
                let ready = !w.text.trim().is_empty();
                // The Enter that opened it does not confirm it
                if !opened && r.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) && ready {
                    done = Some(Done::Set);
                }
                ui.horizontal(|ui| {
                    let (ok, cancel) = (t!("footnote-ok"), t!("confirm-cancel"));
                    if w.old.is_some() && widgets::button(ui, ButtonKind::Danger, &t!("footnote-remove")).clicked() {
                        done = Some(Done::Remove);
                    }
                    let need = widgets::button_width(ui, ButtonKind::Primary, &ok) + widgets::button_width(ui, ButtonKind::Normal, &cancel) + 8.0;
                    ui.add_space((ui.available_width() - need).max(0.0));
                    if widgets::button_enabled(ui, ready, ButtonKind::Primary, &ok).clicked() {
                        done = Some(Done::Set);
                    }
                    if widgets::button(ui, ButtonKind::Normal, &cancel).clicked() {
                        done = Some(Done::Cancel);
                    }
                });
            });
        });
        let rect = area.response.rect;
        finish(ctx, &area.response, &title, &mut w.height);
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            done = Some(Done::Cancel);
        }
        let outside = !opened && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q)));
        // If there is unfinished text, pressing outside does not close it
        let mut stay = false;
        if outside && !w.typed() && done.is_none() {
            let on_button = w.button.is_some_and(|r| ctx.input(|i| i.pointer.interact_pos().is_some_and(|q| r.contains(q))));
            if !on_button {
                done = Some(Done::Cancel);
                stay = true;
            }
        }
        let done = match done {
            // If a footnote cannot go there, stays open so that the text written is not lost
            Some(Done::Set) if self.session.doc().block(&w.at.block).is_none() => None,
            d => d,
        };
        let Some(done) = done else {
            self.footnote = Some(w);
            return;
        };
        self.close_footnote();
        let now = self.now_ms();
        let result = match done {
            // When outside was pressed, the caret has moved to where it was pressed
            Done::Cancel if stay && *self.canvas.selection() != self.shown_footnote(&w) => None,
            Done::Cancel => Some(Ok(w.before.clone())),
            Done::Set if w.old.is_some() => Some(edit::set_footnote(&mut self.session, &w.before, &w.at, Some(&w.text), now)),
            Done::Set => Some(edit::insert_footnote(&mut self.session, &w.before, &w.at, &w.text, now)),
            Done::Remove => {
                let r = edit::set_footnote(&mut self.session, &w.before, &w.at, None, now);
                self.notify(t!("footnote-removed"));
                Some(r)
            }
        };
        if let Some(Ok(s)) = result {
            self.canvas.set_selection(self.session.doc(), s);
        }
        self.canvas.focus();
        ctx.request_repaint();
    }

    /// Looks for where to add, or the place of the number to edit, after the paragraph changed. If the number
    /// to edit is gone, it becomes a window for adding a new one.
    fn move_footnote(&mut self, w: &mut FootnoteWindow) {
        let doc = self.session.doc();
        let (at, sure) = match doc.block(&w.at.block).filter(|b| b.picture().is_none() && b.display_math().is_none()) {
            Some(b) => {
                let (old, new) = (text::graphemes(&w.block), text::graphemes(b.text()));
                let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
                let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
                let at = w.at.offset;
                let (at, sure) = if at < head || at == head && w.old.is_none() {
                    (at, true)
                } else if at >= old.len() - tail {
                    (at + new.len() - old.len(), true)
                } else {
                    (new.len() - tail, false)
                };
                (Position::new(b.id.clone(), at), sure)
            }
            None => (self.canvas.selection().focus.clone(), false),
        };
        let note = doc.block(&at.block).and_then(|b| b.footnote_at(at.offset)).filter(|_| w.old.is_some()).map(String::from);
        let place = match &note {
            Some(_) => Some(at),
            // Not added in the middle of furigana or tate-chu-yoko
            None => edit::footnote_place(doc, &Selection::caret(at)).map(|(p, had)| Position::new(p.block, p.offset + usize::from(had))),
        };
        let Some(at) = place else { return };
        let Some(b) = doc.block(&at.block) else { return };
        let tell = !sure || note != w.old;
        w.block = b.text().to_string();
        w.old = note;
        w.before = Selection::caret(at.clone());
        w.at = at;
        let shown = self.shown_footnote(w);
        self.canvas.set_selection(self.session.doc(), shown);
        self.canvas.hold_caret(w.old.is_none());
        if tell {
            self.warn(t!("footnote-place-changed"));
        }
    }

    /// The selection while the window is open.
    fn shown_footnote(&self, w: &FootnoteWindow) -> Selection {
        let end = Position::new(w.at.block.clone(), w.at.offset + usize::from(w.old.is_some()));
        Selection { anchor: w.at.clone(), focus: end }
    }
}
