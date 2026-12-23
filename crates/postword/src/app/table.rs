//! Table UI: the small window for choosing a size and inserting, and the bar above the table that has the
//! cursor.

use egui::{Align2, CornerRadius, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use pw_canvas::table::{self, MAX_COLS, MAX_ROWS, TableOp};
use pw_canvas::{Pasted, edit};
use pw_i18n::t;
use pw_ui::{theme, widgets};

use super::App;

/// Columns and rows of the grid. Larger tables are set with the number boxes.
const GRID: (usize, usize) = (10, 8);
const CELL: f32 = 22.0;
const GAP: f32 = 3.0;
pub(super) const BAR_H: f32 = 44.0;

/// The small table size picker.
pub(super) struct TablePicker {
    cols: usize,
    rows: usize,
    /// Place of the "Add a table" button (`None` when opened from elsewhere than the ribbon).
    button: Option<Rect>,
    opened: bool,
}

/// The table just pasted (used for "Paste as text").
pub(super) struct PastedTable {
    text: String,
    /// Document revision right after pasting. The next edit changes it.
    rev: u64,
}

impl App {
    /// "Add a table". Pressing again closes it.
    pub(super) fn toggle_table_picker(&mut self, ctx: &egui::Context) {
        let button = pw_ui::ribbon::take_clicked_rect(ctx);
        self.table_picker = match self.table_picker {
            Some(_) => None,
            None => Some(TablePicker { cols: 3, rows: 3, button, opened: true }),
        };
    }

    pub(super) fn table_picker_window(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.table_picker.take() else { return };
        let opened = std::mem::take(&mut p.opened);
        let at = p.button.map_or(pos2(10.0, 150.0), |r| pos2((r.left() - 6.0).max(4.0), r.bottom() + 5.0));
        let mut insert = false;
        let grid_id = Id::unique("pw-table-grid");
        let area = egui::Area::new(Id::unique("pw-table-picker"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .constrain(true)
            .show(ctx, |ui| {
                theme::apply_dialog(ui.style_mut());
                frame(16.0, theme::DIALOG_RADIUS).show(ui, |ui| {
                    let (cols, rows, label) = (t!("table-cols"), t!("table-rows"), t!("table-insert"));
                    let (wc, wr) = (widgets::number_width(ui, &cols, ""), widgets::number_width(ui, &rows, ""));
                    let wb = widgets::small_button_width(ui, &label);
                    ui.set_width((wc + wr + wb + 16.0).max(250.0));
                    ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
                    let size = t!("table-size", cols = p.cols, rows = p.rows);
                    ui.label(theme::heading(&size));
                    insert |= grid(ui, grid_id, &mut p, &size);
                    if opened {
                        ui.memory_mut(|m| m.request_focus(grid_id));
                    }
                    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().rect_filled(line, 0.0, theme::RULE);
                    ui.horizontal(|ui| {
                        let mut v = p.cols as f32;
                        if widgets::number(ui, wc, &cols, &mut v, 1.0..=MAX_COLS as f32, "") {
                            p.cols = v.round() as usize;
                        }
                        let mut v = p.rows as f32;
                        if widgets::number(ui, wr, &rows, &mut v, 1.0..=MAX_ROWS as f32, "") {
                            p.rows = v.round() as usize;
                        }
                        insert |= widgets::small_button(ui, &label).clicked();
                    });
                    ui.add(egui::Label::new(theme::note(t!("table-paste-hint"))).wrap());
                });
            });
        // Enter and Esc in a number box only end editing the box
        let editing = ctx.text_edit_focused();
        let esc = !editing && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let outside = !opened
            && ctx.input(|i| {
                i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !area.response.rect.contains(q))
            });
        // When the button is pressed again, the button side closes it
        let on_button = p.button.is_some_and(|r| ctx.input(|i| i.pointer.interact_pos().is_some_and(|q| r.contains(q))));
        if insert {
            let now = self.now_ms();
            let rows = vec![vec![String::new(); p.cols]; p.rows];
            let sel = self.canvas.selection().clone();
            if let Ok(s) = table::insert_table(&mut self.session, &sel, &rows, true, now) {
                self.canvas.set_selection(self.session.doc(), s);
            }
        }
        if insert || esc || (outside && !on_button) {
            self.canvas.focus();
            ctx.request_repaint();
        } else {
            self.table_picker = Some(p);
        }
    }

    /// Tell the user when a copy became text only.
    pub(super) fn tell_copied_as_text(&mut self) {
        if self.canvas.take_copied_as_text() {
            self.notify(t!("copy-text-only"));
        }
    }

    /// Receives how the canvas treated the pasted text.
    pub(super) fn table_pasted(&mut self, p: Pasted) {
        match p {
            Pasted::Table(text) => self.pasted_table = Some(PastedTable { text, rev: self.session.doc().rev() }),
            Pasted::TooBig => self.notify(t!("table-paste-too-big")),
            Pasted::Broken => self.notify(t!("table-paste-broken")),
        }
    }

    /// The bar above the table that has the cursor. `view` is the visible range of the text.
    pub(super) fn table_bar(&mut self, ctx: &egui::Context, view: Rect) {
        let rev = self.session.doc().rev();
        self.pasted_table.take_if(|p| p.rev != rev);
        if self.dialog_open() || self.canvas.composition().block.is_some() {
            return;
        }
        let Some(rect) = self.canvas.table_rect(self.session.doc()) else { return };
        if rect.bottom() < view.top() + BAR_H || rect.top() > view.bottom() {
            return;
        }
        let sel = self.canvas.selection().clone();
        let header = table::header_at(self.session.doc(), &sel).unwrap_or(false);
        // If the top of the table is hidden above, show it at the top edge of the visible range
        let at = pos2(rect.left().max(view.left() + 4.0), (rect.top() - BAR_H - 8.0).max(view.top() + 4.0));
        let mut op = None;
        let mut as_text = false;
        egui::Area::new(Id::unique("pw-table-bar"))
            .order(egui::Order::Middle)
            .fixed_pos(at)
            .constrain_to(view)
            .show(ctx, |ui| {
                theme::apply_dialog(ui.style_mut());
                frame(6.0, 8).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_height(theme::CONTROL_HEIGHT);
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.add_space(4.0);
                        if widgets::checkbox(ui, header, &t!("table-header-row")).clicked() {
                            op = Some(TableOp::ToggleHeader);
                        }
                        separator(ui);
                        let menu = bar_button(ui, &t!("table-rows-cols"), true);
                        egui::Popup::menu(&menu).frame(frame(6.0, 8)).show(|ui| {
                            theme::apply_dialog(ui.style_mut());
                            ui.set_width(218.0);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for (o, key) in MENU {
                                let Some(o) = o else {
                                    ui.add_space(4.0);
                                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                                    ui.painter().rect_filled(r, 0.0, theme::RULE);
                                    ui.add_space(4.0);
                                    continue;
                                };
                                let hint = if *o == TableOp::RowBelow { "Tab" } else { "" };
                                if menu_item(ui, &pw_i18n::tr(key), hint) {
                                    op = Some(*o);
                                    ui.close();
                                }
                            }
                        });
                        if self.pasted_table.is_some() {
                            separator(ui);
                            as_text = bar_button(ui, &t!("table-paste-as-text"), false).clicked();
                        }
                    });
                });
            });
        let now = self.now_ms();
        if let Some(op) = op
            && let Ok(s) = table::apply(&mut self.session, &sel, op, now)
        {
            self.canvas.set_selection(self.session.doc(), s);
            self.canvas.focus();
        }
        if as_text && let Some(p) = self.pasted_table.take() {
            // Undo the table insertion and insert as text in the same place
            if let Some(s) = self.session.undo().and_then(|r| r.selection) {
                self.canvas.set_selection(self.session.doc(), s);
            }
            let sel = self.canvas.selection().clone();
            if let Ok(s) = edit::insert_text(&mut self.session, &sel, &p.text, &[], now) {
                self.canvas.set_selection(self.session.doc(), s);
            }
            self.canvas.focus();
        }
    }
}

/// The "Rows and columns" menu (`None` is a separator).
const MENU: &[(Option<TableOp>, &str)] = &[
    (Some(TableOp::RowAbove), "table-row-above"),
    (Some(TableOp::RowBelow), "table-row-below"),
    (Some(TableOp::ColLeft), "table-col-left"),
    (Some(TableOp::ColRight), "table-col-right"),
    (None, ""),
    (Some(TableOp::DeleteRow), "table-delete-row"),
    (Some(TableOp::DeleteCol), "table-delete-col"),
    (None, ""),
    (Some(TableOp::DeleteTable), "table-delete"),
];

/// Frame of parts that float above the text.
pub(super) fn frame(margin: f32, radius: u8) -> egui::Frame {
    egui::Frame::new()
        .fill(theme::PAPER)
        .stroke(Stroke::new(1.0, theme::RULE_STRONG))
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(margin)
        .shadow(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: theme::INK.gamma_multiply(0.22) })
}

pub(super) fn separator(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(1.0, 20.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, theme::RULE);
}

/// Grid for choosing a size. True when decided by click or Enter.
fn grid(ui: &mut egui::Ui, id: Id, p: &mut TablePicker, name: &str) -> bool {
    let step = CELL + GAP;
    let size = vec2(GRID.0 as f32 * step - GAP, GRID.1 as f32 * step - GAP);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let resp = ui.interact(rect, id, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed());
    if let Some(q) = resp.hover_pos().filter(|_| moved) {
        let at = (q - rect.min) / step;
        p.cols = (at.x as usize + 1).min(GRID.0);
        p.rows = (at.y as usize + 1).min(GRID.1);
    }
    let mut enter = false;
    if resp.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() },
            )
        });
        ui.input_mut(|i| {
            let mut key = |k| i.count_and_consume_key(Modifiers::NONE, k);
            p.cols = (p.cols + key(Key::ArrowRight)).saturating_sub(key(Key::ArrowLeft)).clamp(1, GRID.0.max(p.cols));
            p.rows = (p.rows + key(Key::ArrowDown)).saturating_sub(key(Key::ArrowUp)).clamp(1, GRID.1.max(p.rows));
            enter = key(Key::Enter) > 0;
        });
    }
    for r in 0..GRID.1 {
        for c in 0..GRID.0 {
            let cell = Rect::from_min_size(rect.min + vec2(c as f32, r as f32) * step, Vec2::splat(CELL));
            let on = c < p.cols && r < p.rows;
            let (fill, line) = if on {
                (egui::Color32::from_rgb(0xC9, 0xD2, 0xF2), theme::AI_BLUE)
            } else {
                (theme::PAPER, theme::RULE_STRONG)
            };
            ui.painter().rect(cell, CornerRadius::same(3), fill, Stroke::new(1.0, line), StrokeKind::Inside);
        }
    }
    resp.clicked() || enter
}

/// A button in the bar. With `menu`, a down arrow is added on the right.
pub(super) fn bar_button(ui: &mut egui::Ui, text: &str, menu: bool) -> egui::Response {
    bar_button_with(ui, None, text, menu)
}

/// [`bar_button`] with an optional picture in front.
pub(super) fn bar_button_with(ui: &mut egui::Ui, icon: Option<(widgets::Icon, egui::Color32)>, text: &str, menu: bool) -> egui::Response {
    let lead = icon.map_or(0.0, |i| i.0.size().x + 6.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(14.0), theme::INK);
    let mark = if menu { 18.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(lead + galley.size().x + 20.0 + mark, theme::CONTROL_HEIGHT), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let open = menu && egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    if resp.hovered() || open {
        ui.painter().rect_filled(rect, CornerRadius::same(theme::RADIUS), theme::AI_TINT);
    }
    if let Some((i, color)) = icon {
        i.paint(ui.painter(), pos2(rect.left() + 10.0, rect.center().y - i.size().y / 2.0), color);
    }
    ui.painter().galley(pos2(rect.left() + 10.0 + lead, rect.center().y - galley.size().y / 2.0), galley, theme::INK);
    if menu {
        let c = pos2(rect.right() - 14.0, rect.center().y);
        let points = vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)];
        ui.painter().line(points, Stroke::new(1.5, theme::INK_SOFT));
    }
    if resp.has_focus() {
        widgets::focus_ring(ui, rect.shrink(2.0));
    }
    resp
}

/// One menu item. `hint` is faint text on the right.
fn menu_item(ui: &mut egui::Ui, text: &str, hint: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), theme::CONTROL_HEIGHT), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let p = ui.painter();
    if resp.hovered() || resp.has_focus() {
        p.rect_filled(rect, CornerRadius::same(theme::RADIUS), theme::AI_TINT);
    }
    let font = egui::FontId::proportional;
    p.text(rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, text, font(14.0), theme::INK);
    p.text(rect.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, hint, font(13.0), theme::INK_SOFT);
    resp.clicked()
}
