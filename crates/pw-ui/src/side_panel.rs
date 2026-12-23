//! The panels on the left and right (outline, proposals and so on). Their width can be changed by dragging
//! the edge.
//!
//! Only a width set by the user's dragging is remembered. Without dragging, the width the caller calculated
//! from the contents is used every time. In a narrow window, the remembered width stays and only the width
//! shown is limited. Double-clicking the edge goes back to the calculated width.
//!
//! The resizing of egui `Panel` is not used, because it remembers even a width that shrank to the contents,
//! and then does not widen when the contents get longer later.

use egui::{CursorIcon, Rect, Sense, Stroke, Ui, WidgetInfo, accesskit::Action, vec2};

use crate::theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// How the panel is placed. All lengths are in logical pixels.
pub struct SidePanel<'a> {
    pub id: &'a str,
    pub side: Side,
    /// Name of the edge (for screen readers).
    pub edge_name: &'a str,
    /// Width calculated from the contents.
    pub auto: f32,
    pub min: f32,
    /// Width kept for the text and so on.
    pub reserve: f32,
}

impl SidePanel<'_> {
    /// Shows it. `dragged` is the width the user dragged to (`None` if there is none). True when dragging
    /// ended or the width went back to the calculated one (the caller stores it in the settings).
    pub fn show(&self, ui: &mut Ui, dragged: &mut Option<f32>, add: impl FnOnce(&mut Ui)) -> bool {
        let room = ui.available_rect_before_wrap();
        let max = (room.width() - self.reserve).max(self.min);
        let id = egui::Id::unique((self.id, "edge"));
        let mut done = false;
        // Handle the operation on the edge from the previous frame first, so that the drawn width does not
        // lag
        if let Some(r) = ui.ctx().read_response(id) {
            let shown = dragged.unwrap_or(self.auto).clamp(self.min, max);
            let step = |a| ui.input(|i| i.num_accesskit_action_requests(id, a)) as f32 * 16.0;
            let by_key = step(Action::Increment) - step(Action::Decrement);
            if r.double_clicked() {
                *dragged = None;
                done = true;
            } else if by_key != 0.0 {
                *dragged = Some((shown + by_key).clamp(self.min, max));
                done = true;
            } else if r.dragged()
                && let Some(p) = r.interact_pointer_pos()
            {
                let w = match self.side {
                    Side::Left => p.x - room.left(),
                    Side::Right => room.right() - p.x,
                };
                // Keep the offset between the grabbed point and the edge (so that the width does not move
                // just by grabbing)
                let grip = id.with("grip");
                if r.drag_started() {
                    let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
                    let at = if self.side == Side::Left { from.x - room.left() } else { room.right() - from.x };
                    ui.data_mut(|d| d.insert_temp(grip, shown - at));
                }
                let off: f32 = ui.data(|d| d.get_temp(grip)).unwrap_or(0.0);
                *dragged = Some((w + off).clamp(self.min, max));
            }
            done |= r.drag_stopped();
        }
        let width = dragged.unwrap_or(self.auto).clamp(self.min, max).round();
        let panel = match self.side {
            Side::Left => egui::Panel::left(self.id.to_string()),
            Side::Right => egui::Panel::right(self.id.to_string()),
        };
        panel
            .resizable(false)
            .exact_size(width)
            .frame(egui::Frame::new().fill(theme::KINARI).inner_margin(egui::Margin::same(10)))
            .show(ui, add);
        let x = match self.side {
            Side::Left => room.left() + width,
            Side::Right => room.right() - width,
        };
        // Put the area to grab on the side of the panel (the text next to it is drawn later and takes clicks
        // where they overlap)
        let inside = if self.side == Side::Left { -4.0 } else { 4.0 };
        let edge = Rect::from_center_size(egui::pos2(x + inside, room.center().y), vec2(8.0, room.height()));
        let r = ui.interact(edge, id, Sense::CLICK | Sense::DRAG);
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Splitter, true, self.edge_name));
        ui.ctx().accesskit_node_builder(id, |n| {
            n.set_numeric_value(f64::from(width));
            n.add_action(Action::Increment);
            n.add_action(Action::Decrement);
        });
        if r.hovered() || r.dragged() {
            ui.set_cursor_icon(CursorIcon::ResizeHorizontal);
            ui.painter().vline(x, room.y_range(), Stroke::new(2.0, theme::AI_BLUE));
        }
        done
    }
}
