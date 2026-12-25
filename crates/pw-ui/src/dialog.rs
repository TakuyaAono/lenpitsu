//! Frame of a dialog. Shown at the center of the screen with everything behind it dimmed and out of reach
//! while it is open.
//!
//! - Esc is the same as "Cancel"
//! - Enter is the main button (or another button, if `focus_button` made it the initial choice)
//! - Pressing outside does not close it (so that a slip does not count as an answer)

use egui::{Context, CornerRadius, Id, Key, Margin, Modifiers, Role, Stroke, Ui, vec2};

use crate::theme;
use crate::widgets::{self, ButtonKind, Icon, button_enabled, button_width};

/// How the title is placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Header<'a> {
    /// Placed directly with the text (short confirmations).
    Plain,
    /// Separated by a line.
    Bar,
    /// Separated by a line, with "Close" on the right (the value is its name for screen readers).
    Closable(&'a str),
}

/// A button at the bottom.
#[derive(Clone, Copy, Debug)]
pub struct FooterButton<'a> {
    pub kind: ButtonKind,
    pub text: &'a str,
    /// Whether it can be pressed.
    pub enabled: bool,
}

/// Structure of a dialog.
#[derive(Clone, Copy, Debug)]
pub struct Dialog<'a> {
    pub id: Id,
    pub title: &'a str,
    pub header: Header<'a>,
    /// Width. Widened if the bottom buttons do not fit, and narrowed if wider than the screen.
    pub width: f32,
    /// Height of the body (for dialogs of fixed size). No margin is added, and `add` uses the whole area.
    /// With `None`, a margin is added and the height follows the contents. Reduced if it does not fit on the
    /// screen.
    pub body: Option<f32>,
    /// A note placed at the bottom left.
    pub note: &'a str,
    /// A button at the bottom left, before the supplement (one to be kept away from the main action).
    pub left_button: Option<FooterButton<'a>>,
    /// Bottom buttons, in the order main, others, cancel.
    pub buttons: &'a [FooterButton<'a>],
    /// Number of the button chosen initially. `None` when something in the body is chosen instead.
    pub focus_button: Option<usize>,
}

/// Result of a dialog.
pub struct DialogOutput<R> {
    pub inner: R,
    /// Number of the bottom button that was pressed.
    pub button: Option<usize>,
    /// The button at the left end was pressed.
    pub left: bool,
    /// An attempt to close it with Esc or "Close".
    pub cancelled: bool,
}

/// Shows a dialog. The boolean passed to `add` tells whether it was just opened (used to focus a part of the
/// body initially).
pub fn show<R>(ctx: &Context, d: &Dialog<'_>, add: impl FnOnce(&mut Ui, bool) -> R) -> DialogOutput<R> {
    // If it was not shown in the previous frame, it was just opened
    let frame = ctx.cumulative_frame_nr();
    let last: Option<(u64, u64)> = ctx.data(|m| m.get_temp(d.id));
    let opened_at = match last {
        Some((seen, at)) if seen + 1 >= frame => at,
        _ => frame,
    };
    ctx.data_mut(|m| m.insert_temp(d.id, (frame, opened_at)));
    let opened = opened_at == frame;
    widgets::track_keyboard(ctx, opened);

    // To the very top once more in the frame after opening. If the window below is clicked in the same frame,
    // the order from the last time it was open remains
    if frame <= opened_at + 1 {
        ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, d.id));
        ctx.request_repaint();
    }

    let mut button_hit = None;
    let mut left_hit = false;
    let mut closed = false;
    let screen = ctx.content_rect();
    let shell = egui::Frame::new()
        .fill(theme::PAPER)
        .stroke(Stroke::new(1.0, theme::RULE_STRONG))
        .corner_radius(CornerRadius::same(theme::DIALOG_RADIUS))
        .shadow(egui::Shadow { offset: [0, 16], blur: 48, spread: 0, color: egui::Color32::from_black_alpha(82) });
    let modal = egui::Modal::new(d.id).backdrop_color(theme::BACKDROP).frame(shell).show(ctx, |ui| {
        theme::apply_dialog(ui.style_mut());
        let buttons: f32 = d.buttons.iter().map(|b| button_width(ui, b.kind, b.text) + 8.0).sum::<f32>() - 8.0;
        let m = theme::DIALOG_MARGIN;
        let left_w = d.left_button.map_or(0.0, |b| button_width(ui, b.kind, b.text) + 8.0);
        let width = d.width.max(buttons + left_w + m * 2.0).min(screen.width() - 32.0);
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 0.0;
        if let Header::Bar | Header::Closable(_) = d.header {
            let (rect, _) = ui.allocate_exact_size(vec2(width, 56.0), egui::Sense::hover());
            let at = rect.shrink2(vec2(12.0, 0.0));
            let mut h = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)));
            h.add_space(m - 12.0);
            h.label(theme::title(d.title));
            if let Header::Closable(name) = d.header {
                h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    closed = widgets::icon_button(ui, Icon::Close, name).clicked();
                });
            }
            ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, theme::RULE));
        }
        let top = if d.header == Header::Plain { 24 } else { 20 };
        let margin = if d.body.is_some() { Margin::ZERO } else { Margin { left: 24, right: 24, top, bottom: 20 } };
        let inner = egui::Frame::new()
            .inner_margin(margin)
            .show(ui, |ui| {
                ui.set_width(width - margin.sum().x);
                if let Some(h) = d.body {
                    let footer = if d.buttons.is_empty() { 0.0 } else { 60.0 };
                    let h = h.min(screen.height() - 32.0 - 56.0 - footer);
                    let (rect, _) = ui.allocate_exact_size(vec2(width, h), egui::Sense::hover());
                    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                    return add(&mut ui, opened);
                }
                ui.spacing_mut().item_spacing.y = 8.0;
                if d.header == Header::Plain {
                    ui.add(egui::Label::new(theme::title(d.title)).wrap());
                }
                add(ui, opened)
            })
            .inner;
        if !d.buttons.is_empty() {
            let line = ui.cursor().min.y;
            let r = CornerRadius { nw: 0, ne: 0, sw: theme::DIALOG_RADIUS - 1, se: theme::DIALOG_RADIUS - 1 };
            let f = egui::Frame::new().fill(theme::FOOTER).corner_radius(r).inner_margin(Margin::symmetric(24, 14));
            let out = f.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    // The note on the left, the buttons on the right. The Tab order starts from the left
                    if let Some(b) = d.left_button {
                        left_hit = button_enabled(ui, b.enabled, b.kind, b.text).clicked();
                    }
                    let note_w = (width - m * 2.0 - buttons - left_w - 8.0).max(0.0);
                    ui.allocate_ui_with_layout(vec2(note_w, 32.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_size(vec2(note_w, 32.0));
                        if !d.note.is_empty() {
                            ui.add(egui::Label::new(theme::note(d.note)).wrap());
                        }
                    });
                    for (i, b) in d.buttons.iter().enumerate() {
                        let r = button_enabled(ui, b.enabled, b.kind, b.text);
                        if opened && d.focus_button == Some(i) {
                            r.request_focus();
                        }
                        if r.clicked() {
                            button_hit = Some(i);
                        }
                    }
                });
            });
            ui.painter().hline(out.response.rect.x_range(), line, Stroke::new(1.0, theme::RULE));
        }
        inner
    });
    ctx.accesskit_node_builder(modal.response.id, |n| {
        n.set_role(if d.header == Header::Plain { Role::AlertDialog } else { Role::Dialog });
        n.set_label(d.title);
        n.set_modal();
    });
    let top = modal.is_top_modal && !modal.any_popup_open && !opened;
    if top && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        closed = true;
    }
    // Enter while nothing has focus (such as after pressing the text) is also the same as the initial choice
    if top
        && button_hit.is_none()
        && ctx.memory(|m| m.focused().is_none())
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
    {
        button_hit = d.focus_button.filter(|i| d.buttons.get(*i).is_some_and(|b| b.enabled));
    }
    DialogOutput { inner: modal.inner, button: button_hit, left: left_hit, cancelled: closed }
}
