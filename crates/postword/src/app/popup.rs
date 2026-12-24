//! Shared parts of the small windows and bars that float above the text.

use egui::{CornerRadius, Rect, Stroke, pos2, vec2};
use pw_i18n::t;
use pw_ui::theme;
use pw_ui::widgets::{self, Icon};

/// Frame of parts that float above the text.
pub(super) fn frame(margin: f32, radius: u8) -> egui::Frame {
    egui::Frame::new()
        .fill(theme::PAPER)
        .stroke(Stroke::new(1.0, theme::RULE_STRONG))
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(margin)
        .shadow(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: theme::INK.gamma_multiply(0.22) })
}

/// Where to put a popup in vertical writing. Just to the left of the line of the selected characters, or if
/// it does not fit, to the right (leaving room for furigana), or if that does not fit either, below.
pub(super) fn place_beside(base: Rect, view: Rect, size: egui::Vec2) -> egui::Pos2 {
    let ruby = base.width().min(40.0) * 0.5;
    let y = base.top().min(view.bottom() - 4.0 - size.y).max(view.top() + 4.0);
    if base.left() - 8.0 - size.x >= 0.0 {
        pos2(base.left() - 8.0 - size.x, y)
    } else if base.right() + ruby + 8.0 + size.x <= view.right() {
        pos2(base.right() + ruby + 8.0, y)
    } else {
        pos2(base.left().min(view.right() - 4.0 - size.x).max(view.left() + 4.0), base.bottom() + 8.0)
    }
}

/// Where to put the small window: right below the selected text, above it if that does not fit (leaving room
/// for the furigana), or else beside it. If the window is too small for any of these, below (it may cover the
/// text).
pub(super) fn place_near(base: Option<Rect>, view: Rect, size: egui::Vec2) -> egui::Pos2 {
    let base = base.unwrap_or(Rect::from_min_size(view.min + vec2(40.0, 40.0), vec2(1.0, 20.0)));
    let (width, height) = (size.x, size.y);
    let x = (base.left() - 64.0).clamp(view.left() + 4.0, (view.right() - width - 4.0).max(view.left() + 4.0));
    let below = base.bottom() + 8.0;
    let above = base.top() - 16.0 - height;
    if below + height <= view.bottom() {
        pos2(x, below)
    } else if above >= 0.0 {
        pos2(x, above)
    } else if base.right() + 12.0 + width <= view.right() {
        pos2(base.right() + 12.0, below)
    } else if base.left() - 12.0 - width >= 0.0 {
        pos2(base.left() - 12.0 - width, below)
    } else {
        pos2(x, below)
    }
}

/// Top row of a small window (title and close button). True if the close button was pressed.
pub(super) fn title_row(ui: &mut egui::Ui, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.set_height(28.0);
        ui.label(theme::heading(title));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = widgets::icon_button(ui, Icon::Close, &t!("dialog-close")).clicked();
        });
    });
    close
}

/// Gives a finished small window its accessibility role and name, and remembers its height (if it changed,
/// repaints to decide the position again).
pub(super) fn finish(ctx: &egui::Context, area: &egui::Response, title: &str, height: &mut f32) {
    ctx.accesskit_node_builder(area.id, |n| {
        n.set_role(egui::accesskit::Role::Dialog);
        n.set_label(title);
    });
    if (area.rect.height() - *height).abs() > 0.5 {
        *height = area.rect.height();
        ctx.request_repaint();
    }
}
