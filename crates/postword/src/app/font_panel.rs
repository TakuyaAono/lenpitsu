//! The "Fonts in use" list. A panel on the right rather than a window, so that fonts can be replaced while
//! looking at the text. The notice that fonts of an opened document are not on this PC is shown here too.

use egui::{Sense, Stroke, Ui, vec2};
use pw_i18n::t;
use pw_model::{Position, Selection};
use pw_ui::widgets::{self, ButtonKind, Icon};
use pw_ui::theme;

use super::App;
use super::font_list::{self, FontList, Outcome};
use super::font_use::{self, Replace, Used};

/// State of the list.
#[derive(Default)]
pub(super) struct FontPanel {
    /// The open row (font name, whether it is math).
    open: Option<(String, bool)>,
    /// The place being viewed.
    at: usize,
    /// The replacement (`None` is "Automatic" or "Match the body text").
    to: Option<String>,
    list: Option<FontList>,
}

enum Act {
    Open(usize),
    Fold,
    /// Go to the place with this number.
    Go(usize),
    Replace(usize),
    Close,
    Embed,
}

impl App {
    /// Whether the list is shown.
    pub(super) fn fonts_shown(&self) -> bool {
        self.font_panel.is_some()
    }

    pub(super) fn show_fonts(&mut self, on: bool) {
        self.canvas.set_spots(Vec::new(), None);
        if on {
            self.close_find(false);
            self.show_history(false);
            // The space on the right is shared with "AI proposals"; only one of them is shown
            self.show_proposals = false;
            self.font_notice = None;
            self.font_panel = Some(FontPanel::default());
        } else if self.font_panel.take().is_some() && self.ai.queue.wants_attention() {
            // So that proposals that arrive while it is open are not missed
            self.show_proposals = true;
        }
    }

    pub(super) fn font_panel_body(&mut self, ui: &mut Ui) {
        let Some(mut p) = self.font_panel.take() else { return };
        let book = pw_export::fonts::book();
        let used = font_use::used(self.session.doc(), &book);
        let mut act = None;
        theme::apply_dialog(ui.style_mut());
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(theme::heading(t!("font-panel-title")));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon_button(ui, Icon::Close, &t!("dialog-close")).clicked() {
                    act = Some(Act::Close);
                }
            });
        });
        ui.add_space(4.0);
        // Collapse when the open row is gone (through undo and so on)
        let open = p.open.as_ref().and_then(|(n, m)| used.iter().position(|u| u.name == *n && u.math == *m));
        if p.open.is_some() && open.is_none() {
            p.open = None;
            p.list = None;
        }
        let spots = open.map(|i| used[i].places(self.session.doc())).unwrap_or_default();
        p.at = p.at.min(spots.len().saturating_sub(1));
        // Leave room for the buttons below
        let room = ui.available_height() - theme::CONTROL_HEIGHT - 12.0;
        egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
            egui::Frame::new().fill(theme::PAPER).corner_radius(8).show(ui, |ui| {
                widgets::row_list(ui, |ui| {
                    for (i, u) in used.iter().enumerate() {
                        if i > 0 {
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                            ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, theme::RULE));
                        }
                        egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 9)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if let Some(a) = self.font_row(ui, &mut p, i, u, open == Some(i), spots.len(), &book) {
                                act = Some(a);
                            }
                        });
                    }
                });
            });
        });
        let full = ui.available_rect_before_wrap();
        let foot = egui::Rect::from_min_max(egui::pos2(full.left(), full.bottom() - theme::CONTROL_HEIGHT), full.max);
        let mut foot = ui.new_child(egui::UiBuilder::new().max_rect(foot));
        if widgets::wide_button(&mut foot, &t!("font-embed-open")).clicked() {
            act = Some(Act::Embed);
        }
        let current = (!spots.is_empty()).then_some(p.at);
        self.canvas.set_spots(spots.clone(), current);
        self.font_panel = Some(p);
        match act {
            Some(Act::Close) => {
                self.show_fonts(false);
                self.canvas.focus();
            }
            Some(Act::Open(i)) => {
                let u = &used[i];
                self.font_panel = Some(FontPanel { open: Some((u.name.clone(), u.math)), ..Default::default() });
                if let Some(first) = u.places(self.session.doc()).first() {
                    self.show_place(first);
                }
            }
            Some(Act::Fold) => {
                self.font_panel = Some(FontPanel::default());
                self.canvas.set_spots(Vec::new(), None);
            }
            Some(Act::Go(n)) => {
                if let Some(p) = &mut self.font_panel {
                    p.at = n;
                }
                if let Some(place) = spots.get(n) {
                    self.show_place(place);
                }
            }
            Some(Act::Replace(i)) => self.replace_font(&used[i]),
            Some(Act::Embed) => self.open_font_embed(),
            None => {}
        }
    }

    /// One row. If open, also shows moving between places and replacing.
    #[allow(clippy::too_many_arguments)]
    fn font_row(&self, ui: &mut Ui, p: &mut FontPanel, i: usize, u: &Used, open: bool, places: usize, book: &pw_export::fonts::FontBook) -> Option<Act> {
        let mut act = None;
        let replace = t!("font-replace");
        let button_w = if open { 0.0 } else { widgets::button_width(ui, ButtonKind::Normal, &replace) + 8.0 };
        let r = ui.horizontal(|ui| {
            let w = (ui.available_width() - button_w).max(60.0);
            let left = ui.vertical(|ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(egui::Label::new(theme::heading(&u.shown)).truncate());
                ui.add(egui::Label::new(theme::note(u.note())).wrap());
            });
            if !open && widgets::button(ui, ButtonKind::Normal, &replace).clicked() {
                act = Some(Act::Open(i));
            }
            left.response.rect
        });
        // Pressing the name also opens and closes it
        if ui.interact(r.inner, ui.scope_id().with(("font-row", i)), Sense::click()).clicked() {
            act = Some(if open { Act::Fold } else { Act::Open(i) });
        }
        if u.missing {
            let now = if u.math {
                book.math(&self.session.doc().fonts).map(|m| font_list::shown_name(&m.font.family)).unwrap_or_default()
            } else {
                self.base_font_name(u.heading && !u.body)
            };
            ui.add_space(2.0);
            widgets::icon_text(ui, Icon::Warn, theme::WARN, theme::note(t!("font-missing-here", used = now)).color(theme::WARN_INK));
        }
        if !open {
            return act;
        }
        if places > 0 {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if widgets::step_button(ui, p.at > 0, Icon::Up, &t!("font-place-prev")).clicked() {
                    act = Some(Act::Go(p.at - 1));
                }
                if widgets::step_button(ui, p.at + 1 < places, Icon::Down, &t!("font-place-next")).clicked() {
                    act = Some(Act::Go(p.at + 1));
                }
                ui.label(theme::note(t!("font-place", at = p.at + 1, count = places)));
            });
        }
        ui.add_space(12.0);
        ui.label(theme::body(t!("font-replace-with")));
        ui.add_space(6.0);
        let doc = self.session.doc();
        let (first, _) = font_use::targets(u, doc, p.to.as_deref(), book);
        let shown = match &p.to {
            Some(n) => font_list::shown_name(n),
            None => t!("font-with-name", choice = first.text, font = first.note),
        };
        let sections = || font_use::targets(u, doc, p.to.as_deref(), book).1;
        let w = ui.available_width();
        match font_list::select(ui, w, &shown, &t!("font-replace-with"), &mut p.list, sections, None) {
            Some(Outcome::Pick(v)) => p.to = v,
            Some(Outcome::Footer | Outcome::Close) | None => {}
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let n = u.headings.len() + u.runs.len() + u.maths.len();
            let go = if u.body { t!("font-replace-all") } else { t!("font-replace-count", count = n) };
            let cancel = t!("doc-settings-cancel");
            let need = widgets::button_width(ui, ButtonKind::Primary, &go) + widgets::button_width(ui, ButtonKind::Normal, &cancel) + 8.0;
            ui.add_space((ui.available_width() - need - 8.0).max(0.0));
            // If it is already "Automatic", replacing it with the same changes nothing
            let same = p.to.is_none() && u.runs.is_empty() && {
                let b = &doc.fonts;
                !(u.body && b.body.is_some() || u.heading && b.heading.is_some() || u.math && b.math.is_some())
            };
            if widgets::button_enabled(ui, !same, ButtonKind::Primary, &go).clicked() {
                act = Some(Act::Replace(i));
            }
            if widgets::button(ui, ButtonKind::Normal, &cancel).clicked() {
                act = Some(Act::Fold);
            }
        });
        act
    }

    /// Shows that place in the text (puts the cursor at its start).
    fn show_place(&mut self, p: &font_use::Place) {
        let sel = Selection::caret(Position::new(p.0.clone(), p.1.start));
        self.canvas.set_selection(self.session.doc(), sel);
    }

    fn replace_font(&mut self, u: &Used) {
        let to = self.font_panel.take().and_then(|p| p.to);
        self.font_panel = Some(FontPanel::default());
        self.canvas.set_spots(Vec::new(), None);
        let (sel, now) = (self.canvas.selection().clone(), self.now_ms());
        let one = Replace { name: u.name.clone(), math: u.math, to: to.clone() };
        match font_use::replace(&mut self.session, &sel, &[one], true, now) {
            Ok(s) => {
                self.canvas.set_selection(self.session.doc(), s);
                let name = match &to {
                    Some(n) => font_list::shown_name(n),
                    None if u.math => {
                        let m = pw_export::fonts::book().math(&self.session.doc().fonts);
                        m.map(|m| font_list::shown_name(&m.font.family)).unwrap_or_default()
                    }
                    None => self.base_font_name(u.heading && !u.body),
                };
                let n = u.headings.len() + u.runs.len() + u.maths.len();
                self.notify(match (u.body, n) {
                    (true, 0) => t!("font-replaced-body", font = name),
                    (true, n) => t!("font-replaced-body-and", count = n, font = name),
                    (false, n) => t!("font-replaced", count = n, font = name),
                });
            }
            Err(e) => self.notify(e.to_string()),
        }
        self.canvas.focus();
    }

    /// Prepares the notice about fonts of the opened document that are not on this PC.
    pub(super) fn check_missing_fonts(&mut self) {
        let used = font_use::used(self.session.doc(), &pw_export::fonts::book());
        self.font_notice = used.into_iter().find(|u| u.missing && !u.name.is_empty());
    }

    /// Whether the notice above the text says that there is no Mincho (Song) font for the language of the
    /// document.
    pub(super) fn tells_no_mincho(&self) -> bool {
        self.no_mincho && !self.no_mincho_closed
    }

    /// Notice above the text. Fonts of the document missing from this PC come first, and otherwise it tells
    /// that there is no Japanese Mincho font.
    pub(super) fn font_notice_bar(&mut self, ui: &mut Ui) {
        let (text, go) = if let Some(u) = &self.font_notice {
            let used = self.base_font_name(u.heading && !u.body);
            (t!("font-notice", font = u.shown.as_str(), used = used), t!("font-notice-open"))
        } else if self.tells_no_mincho() {
            let t = pw_export::typeset::Typeset::of_doc(self.session.doc());
            let covers = pw_export::fonts::book().body(t, &self.session.doc().fonts, 400).is_some_and(|f| f.0.covers(t));
            let text = match (covers, t.language.starts_with("zh")) {
                (true, false) => t!("font-none-mincho", used = self.base_font_name(false)),
                (false, false) => t!("font-none-japanese"),
                (true, true) => t!("font-none-song", used = self.base_font_name(false)),
                (false, true) => t!("font-none-chinese"),
            };
            // Fonts can only be downloaded from inside the app on Windows, so elsewhere add how to install
            // one on the system
            let text = if covers || cfg!(windows) { text } else { format!("{text}\n{}", t!("font-none-install")) };
            (text, t!("font-add"))
        } else {
            return;
        };
        let (open, close) = notice_strip(ui, "pw-font-notice", &text, &go);
        if open && self.font_notice.is_some() {
            self.show_fonts(true);
        } else if open {
            self.open_font_get();
        } else if close {
            self.no_mincho_closed |= self.font_notice.is_none();
            self.font_notice = None;
            self.canvas.focus();
        }
    }
}

/// A notice above the text that stays until closed. Returns whether the `go` button and "Close" were pressed.
pub(super) fn notice_strip(ui: &mut Ui, id: &'static str, text: &str, go: &str) -> (bool, bool) {
    let (mut open, mut close) = (false, false);
    egui::Panel::top(id)
        .frame(egui::Frame::new().fill(theme::WARN_TINT).inner_margin(egui::Margin::symmetric(12, 10)))
        .show(ui, |ui| {
            theme::apply_dialog(ui.style_mut());
            ui.horizontal(|ui| {
                let right = widgets::button_width(ui, ButtonKind::Normal, go) + 56.0;
                let w = (ui.available_width() - right).max(120.0);
                ui.vertical(|ui| {
                    ui.set_width(w);
                    // When it is one line, align its vertical center with the buttons on the right
                    let one = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(13.0), theme::INK).size();
                    if one.x + 24.0 < w {
                        ui.add_space((theme::CONTROL_HEIGHT - one.y) / 2.0);
                    }
                    widgets::icon_text(ui, Icon::Warn, theme::WARN, theme::note(text).color(theme::WARN_INK));
                });
                open = widgets::button(ui, ButtonKind::Normal, go).clicked();
                close = widgets::icon_button(ui, Icon::Close, &t!("dialog-close")).clicked();
            });
        });
    (open, close)
}
