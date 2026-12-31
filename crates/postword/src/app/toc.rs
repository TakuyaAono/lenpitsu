//! Table of contents: inserting it, and the bar above the selected one (which headings to list, the title,
//! deleting).

use egui::{Id, Rect, pos2, vec2};
use pw_canvas::{picture, toc};
use pw_i18n::t;
use pw_model::{BlockId, Selection, Toc};
use pw_ui::{theme, widgets};

use super::App;
use super::popup::frame;
use super::table::{BAR_H, bar_button, separator};

/// The size of the bar (from the frame before), and its width when everything is on one row.
pub(super) struct TocBar {
    size: egui::Vec2,
    wide: f32,
}

impl Default for TocBar {
    fn default() -> Self {
        Self { size: vec2(480.0, BAR_H), wide: 0.0 }
    }
}

enum Action {
    Set(Toc),
    Remove,
}

impl App {
    /// Inserts a table of contents and selects it. If there is one already, moves there.
    pub(super) fn insert_toc(&mut self, sel: &Selection, now: u64) -> Result<Selection, pw_model::ModelError> {
        let (s, had) = toc::insert(&mut self.session, sel, now)?;
        if had {
            self.notify(t!("toc-exists"));
        }
        Ok(s)
    }

    /// The bar above the selected table of contents. `view` is the visible range of the text.
    pub(super) fn toc_bar(&mut self, ctx: &egui::Context, view: Rect) {
        let Some((id, now)) = self.canvas.selected_toc(self.session.doc()) else { return };
        if self.dialog_open() || self.popup_open() || self.canvas.composition().block.is_some() {
            return;
        }
        let Some(rect) = self.canvas.toc_rect(&id) else { return };
        if rect.bottom() < view.top() || rect.top() > view.bottom() {
            return;
        }
        let size = self.toc_bar.size;
        let x = (rect.center().x - size.x / 2.0).min(view.right() - size.x - 4.0).max(view.left() + 4.0);
        let above = rect.top() - size.y - 8.0;
        // If its top would be cut off, below it. If that does not fit either, at the upper edge of the
        // visible range
        let y = if above >= view.top() + 4.0 {
            above
        } else if rect.bottom() + 8.0 + size.y <= view.bottom() - 4.0 {
            rect.bottom() + 8.0
        } else {
            view.top() + 4.0
        };
        let mut action = None;
        let area = egui::Area::new(Id::unique("pw-toc-bar")).order(egui::Order::Middle).fixed_pos(pos2(x, y)).constrain_to(view).show(ctx, |ui| {
            theme::apply_dialog(ui.style_mut());
            frame(6.0, 8).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                let names = [t!("toc-level-1"), t!("toc-level-2"), t!("toc-level-3")];
                let levels = |ui: &mut egui::Ui, action: &mut Option<Action>| {
                    ui.set_height(theme::CONTROL_HEIGHT);
                    ui.add_space(4.0);
                    if let Some(i) = widgets::segmented_fit(ui, usize::from(now.depth) - 1, &[&names[0], &names[1], &names[2]]) {
                        *action = Some(Action::Set(Toc { depth: i as u8 + 1, ..now }));
                    }
                };
                let mut wide = 0.0;
                let one_row = self.toc_bar.wide < view.width() - 8.0;
                if one_row {
                    ui.horizontal(|ui| {
                        levels(ui, &mut action);
                        separator(ui);
                        rest(ui, now, &mut action);
                        wide = ui.min_rect().width() + 14.0;
                    });
                    self.toc_bar.wide = wide;
                } else {
                    ui.horizontal(|ui| levels(ui, &mut action));
                    ui.horizontal(|ui| {
                        ui.set_height(theme::CONTROL_HEIGHT);
                        ui.add_space(4.0);
                        rest(ui, now, &mut action);
                    });
                }
            });
        });
        let size = area.response.rect.size();
        if (size - self.toc_bar.size).length() > 0.5 {
            self.toc_bar.size = size;
            ctx.request_repaint();
        }
        if let Some(a) = action {
            self.toc_action(&id, a);
        }
    }

    fn toc_action(&mut self, id: &BlockId, a: Action) {
        let (now, sel) = (self.now_ms(), self.canvas.selection().clone());
        let r = match a {
            Action::Set(t) => toc::set(&mut self.session, &sel, id, t, now),
            Action::Remove => picture::delete(&mut self.session, &sel, id, now),
        };
        if let Ok(s) = r {
            self.canvas.set_selection(self.session.doc(), s);
        }
        self.canvas.focus();
    }

    /// Whether the docx will contain a table of contents whose numbers have to be updated in Word.
    pub(super) fn has_shown_toc(&self) -> bool {
        let doc = self.session.doc();
        doc.toc().is_some_and(|(i, t)| !doc.is_hidden(i) && !doc.toc_lines(t.depth).is_empty())
    }

    /// Why a table of contents cannot be inserted.
    pub(super) fn toc_refused(&self) -> Option<&'static str> {
        (self.session.doc().mode == pw_model::Mode::Genko).then_some("toc-horizontal-only")
    }
}

fn rest(ui: &mut egui::Ui, now: Toc, action: &mut Option<Action>) {
    if widgets::checkbox(ui, now.title, &t!("toc-title")).clicked() {
        *action = Some(Action::Set(Toc { title: !now.title, ..now }));
    }
    separator(ui);
    if bar_button(ui, &t!("toc-remove"), false).clicked() {
        *action = Some(Action::Remove);
    }
}
