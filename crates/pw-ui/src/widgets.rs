//! Parts used in dialogs.
//!
//! New dialogs are built only from the parts here. Nothing is told by color alone: success, warnings and
//! failures get marks.

use egui::{
    Align, Align2, Color32, CornerRadius, Id, Key, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2, WidgetInfo, pos2, vec2,
};

use crate::theme;

/// Marks and figures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// Success.
    Check,
    /// Warning.
    Warn,
    /// Loss, failure.
    Error,
    /// Close.
    Close,
    /// Folded (pressing opens it).
    Folded,
    /// Open (pressing folds it).
    Unfolded,
    /// Previous, next.
    Up,
    Down,
    Left,
    Right,
    /// Notice.
    Info,
    /// File.
    File,
    Portrait,
    Landscape,
    /// Pages with a fixed layout (2 pages).
    FixedPages,
    /// Text that flows to fit the screen (a narrow and a wide screen).
    FlowingText,
    /// The bar at the bottom: saved.
    Saved,
    /// The bar at the bottom: has changes.
    Pencil,
    /// The bar at the bottom: no file yet.
    NoFile,
    /// The bar at the bottom: connected, not connected.
    DotOn,
    DotOff,
    /// Cannot be edited.
    Lock,
}

impl Icon {
    pub fn size(self) -> Vec2 {
        match self {
            Icon::Check | Icon::Warn | Icon::Error | Icon::Info | Icon::Lock => vec2(14.0, 14.0),
            Icon::Close | Icon::Up | Icon::Down | Icon::Left | Icon::Right | Icon::Saved | Icon::Pencil | Icon::NoFile => vec2(12.0, 12.0),
            Icon::Folded | Icon::Unfolded | Icon::DotOn | Icon::DotOff => vec2(10.0, 10.0),
            Icon::Portrait | Icon::Landscape => vec2(16.0, 16.0),
            Icon::File => vec2(20.0, 24.0),
            Icon::FixedPages | Icon::FlowingText => vec2(44.0, 28.0),
        }
    }

    /// Draws it with `at` as the top left.
    pub fn paint(self, p: &egui::Painter, at: Pos2, color: Color32) {
        let pt = |x: f32, y: f32| at + vec2(x, y);
        let line = |a: (f32, f32), b: (f32, f32), w: f32| {
            p.line_segment([pt(a.0, a.1), pt(b.0, b.1)], Stroke::new(w, color));
        };
        let page = |x: f32, y: f32, w: f32, h: f32, r: u8, stroke: f32| {
            let rect = Rect::from_min_size(pt(x, y), vec2(w, h));
            p.rect_stroke(rect, CornerRadius::same(r), Stroke::new(stroke, color), StrokeKind::Middle);
        };
        match self {
            Icon::Check => {
                p.line(vec![pt(2.0, 7.5), pt(5.2, 10.5), pt(12.0, 3.5)], Stroke::new(1.8, color));
            }
            Icon::Warn => {
                p.circle_stroke(pt(7.0, 7.0), 6.0, Stroke::new(1.4, color));
                line((7.0, 3.5), (7.0, 7.5), 1.5);
                line((7.0, 9.2), (7.0, 10.7), 1.5);
            }
            Icon::Error => {
                p.circle_stroke(pt(7.0, 7.0), 6.0, Stroke::new(1.4, color));
                line((4.8, 4.8), (9.2, 9.2), 1.4);
                line((9.2, 4.8), (4.8, 9.2), 1.4);
            }
            Icon::Close => {
                line((1.0, 1.0), (11.0, 11.0), 1.5);
                line((11.0, 1.0), (1.0, 11.0), 1.5);
            }
            Icon::Lock => {
                page(3.0, 6.2, 8.0, 6.0, 0, 1.4);
                let arc = (0..=8).map(|i| {
                    let a = std::f32::consts::PI * (1.0 + i as f32 / 8.0);
                    pt(7.0 + 2.2 * a.cos(), 4.0 + 2.2 * a.sin())
                });
                p.line(std::iter::once(pt(4.8, 6.0)).chain(arc).chain([pt(9.2, 6.0)]).collect(), Stroke::new(1.4, color));
            }
            Icon::Folded => {
                p.line(vec![pt(3.0, 1.0), pt(7.0, 5.0), pt(3.0, 9.0)], Stroke::new(1.5, color));
            }
            Icon::Unfolded => {
                p.line(vec![pt(1.0, 3.0), pt(5.0, 7.0), pt(9.0, 3.0)], Stroke::new(1.5, color));
            }
            Icon::Up => {
                p.line(vec![pt(2.0, 8.0), pt(6.0, 4.0), pt(10.0, 8.0)], Stroke::new(1.5, color));
            }
            Icon::Down => {
                p.line(vec![pt(2.0, 4.0), pt(6.0, 8.0), pt(10.0, 4.0)], Stroke::new(1.5, color));
            }
            Icon::Left => {
                p.line(vec![pt(8.0, 2.0), pt(4.0, 6.0), pt(8.0, 10.0)], Stroke::new(1.5, color));
            }
            Icon::Right => {
                p.line(vec![pt(4.0, 2.0), pt(8.0, 6.0), pt(4.0, 10.0)], Stroke::new(1.5, color));
            }
            Icon::Info => {
                p.circle_stroke(pt(7.0, 7.0), 6.0, Stroke::new(1.4, color));
                line((7.0, 3.3), (7.0, 4.8), 1.5);
                line((7.0, 6.5), (7.0, 10.5), 1.5);
            }
            Icon::File => {
                let edge = vec![pt(2.0, 1.5), pt(12.0, 1.5), pt(18.0, 7.5), pt(18.0, 22.5), pt(2.0, 22.5)];
                p.add(egui::Shape::closed_line(edge, Stroke::new(1.5, color)));
                p.line(vec![pt(12.0, 1.5), pt(12.0, 7.5), pt(18.0, 7.5)], Stroke::new(1.5, color));
                for y in [13.0, 17.0] {
                    p.line_segment([pt(6.0, y), pt(14.0, y)], Stroke::new(1.6, theme::AI_BLUE));
                }
            }
            Icon::Saved => {
                p.line(vec![pt(2.0, 6.5), pt(5.0, 9.5), pt(10.0, 3.0)], Stroke::new(1.6, color));
            }
            Icon::Pencil => {
                let edge = vec![pt(1.5, 10.5), pt(2.1, 7.9), pt(8.4, 1.6), pt(10.4, 3.6), pt(4.1, 9.9)];
                p.add(egui::Shape::convex_polygon(edge, color, Stroke::new(1.0, color)));
            }
            Icon::NoFile => {
                let edge = [pt(2.5, 1.0), pt(7.5, 1.0), pt(10.0, 3.5), pt(10.0, 11.0), pt(2.5, 11.0), pt(2.5, 1.0)];
                p.extend(egui::Shape::dashed_line(&edge, Stroke::new(1.2, color), 2.0, 1.4));
            }
            Icon::DotOn => {
                p.circle_filled(pt(5.0, 5.0), 4.8, color);
            }
            Icon::DotOff => {
                p.circle_stroke(pt(5.0, 5.0), 3.6, Stroke::new(1.3, color));
            }
            Icon::Portrait => page(3.5, 1.5, 9.0, 13.0, 0, 1.3),
            Icon::Landscape => page(1.5, 3.5, 13.0, 9.0, 0, 1.3),
            Icon::FixedPages => {
                page(1.0, 1.0, 19.0, 26.0, 1, 1.3);
                page(24.0, 1.0, 19.0, 26.0, 1, 1.3);
                for i in 0..4 {
                    let y = 7.0 + 5.0 * i as f32;
                    line((5.0, y), (16.0, y), 1.3);
                }
                for i in 0..2 {
                    let y = 7.0 + 5.0 * i as f32;
                    line((28.0, y), (39.0, y), 1.3);
                }
            }
            Icon::FlowingText => {
                page(13.0, 1.0, 18.0, 26.0, 3, 1.3);
                for i in 0..4 {
                    let y = 7.0 + 5.0 * i as f32;
                    line((17.0, y), (27.0, y), 1.3);
                }
            }
        }
    }
}

/// Kind of button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// Main. At most one per dialog.
    Primary,
    Normal,
    /// The main operation in a row ("Connect" and so on). Quieter than the main button.
    Accent,
    /// An operation that cannot be undone.
    Danger,
    /// Quiet (no frame).
    Quiet,
}

fn button_font(kind: ButtonKind) -> egui::FontId {
    match kind {
        ButtonKind::Primary | ButtonKind::Accent | ButtonKind::Danger => theme::bold(14.0),
        ButtonKind::Normal | ButtonKind::Quiet => egui::FontId::proportional(14.0),
    }
}

/// Width of a button (width of the text + 16 on each side, at least 88; quiet buttons have 8 on each side and
/// no minimum).
pub fn button_width(ui: &Ui, kind: ButtonKind, text: &str) -> f32 {
    let w = ui.painter().layout_no_wrap(text.to_string(), button_font(kind), theme::INK).size().x.ceil();
    if kind == ButtonKind::Quiet { w + 16.0 } else { (w + 32.0).max(88.0) }
}

/// Button.
pub fn button(ui: &mut Ui, kind: ButtonKind, text: &str) -> Response {
    button_enabled(ui, true, kind, text)
}

/// A button for narrow places (no minimum width).
pub fn small_button(ui: &mut Ui, text: &str) -> Response {
    small_button_enabled(ui, true, text)
}

pub fn small_button_enabled(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let mut width = small_button_width(ui, text);
    if ui.layout().main_wrap() {
        // If it is too narrow even with wrapping, tightens the space on the left and right
        width = width.min(ui.available_width().max(width - 16.0));
    }
    button_of(ui, width, enabled, ButtonKind::Normal, text)
}

/// Width of [`small_button`].
pub fn small_button_width(ui: &Ui, text: &str) -> f32 {
    text_width(ui, text, 14.0) + 24.0
}

/// [`small_button`] with a mark and text. Without `text`, only the mark (`name` is the name for screen
/// readers).
pub fn small_icon_button(ui: &mut Ui, icon: Icon, text: Option<&str>, name: &str) -> Response {
    let w = text.map_or(theme::CONTROL_HEIGHT, |t| small_icon_button_width(ui, t));
    let (rect, resp) = ui.allocate_exact_size(vec2(w, theme::CONTROL_HEIGHT), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    paint_button(ui, rect, &resp, true, ButtonKind::Normal, "");
    let x = if text.is_some() { rect.left() + 12.0 } else { rect.center().x - icon.size().x / 2.0 };
    icon.paint(ui.painter(), pos2(x, rect.center().y - icon.size().y / 2.0), theme::INK);
    if let Some(t) = text {
        let at = pos2(x + icon.size().x + 6.0, rect.center().y);
        ui.painter().text(at, Align2::LEFT_CENTER, t, egui::FontId::proportional(14.0), theme::INK);
    }
    resp
}

/// Width of [`small_icon_button`] with a mark and text.
pub fn small_icon_button_width(ui: &Ui, text: &str) -> f32 {
    text_width(ui, text, 14.0) + 12.0 + 6.0 + 24.0
}

/// A check box without its name shown (the name is only for screen readers; for when the text of the name is
/// placed separately).
pub fn check_box(ui: &mut Ui, checked: bool, enabled: bool, name: &str) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(18.0, theme::CONTROL_HEIGHT), sense);
    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, checked, name));
    paint_check(ui.painter(), rect, checked, enabled);
    if resp.has_focus() {
        focus_ring(ui, rect.expand2(vec2(2.0, -5.0)));
    }
    resp
}

pub fn paint_check(p: &egui::Painter, rect: Rect, checked: bool, enabled: bool) {
    let r = Rect::from_center_size(pos2(rect.left() + 9.0, rect.center().y), Vec2::splat(18.0));
    let (fill, line) = match (checked, enabled) {
        (true, _) => (theme::AI_BLUE, theme::AI_BLUE),
        (false, true) => (theme::PAPER, theme::ICON_RULE),
        (false, false) => (theme::KINARI, theme::RULE_STRONG),
    };
    p.rect(r, CornerRadius::same(3), fill, Stroke::new(1.0, line), StrokeKind::Inside);
    if checked {
        let c = r.center();
        p.line(vec![c + vec2(-4.5, 0.0), c + vec2(-1.5, 3.5), c + vec2(4.5, -3.5)], Stroke::new(2.0, Color32::WHITE));
    }
}

/// Check box. `clicked` becomes true when pressed (the caller changes the value).
pub fn checkbox(ui: &mut Ui, checked: bool, text: &str) -> Response {
    checkbox_enabled(ui, true, checked, text)
}

/// A [`checkbox`] that can be disabled.
pub fn checkbox_enabled(ui: &mut Ui, enabled: bool, checked: bool, text: &str) -> Response {
    let w = 18.0 + 8.0 + text_width(ui, text, 14.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, theme::CONTROL_HEIGHT), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, checked, text));
    let p = ui.painter();
    paint_check(p, rect, checked, enabled);
    let ink = if enabled { theme::INK } else { theme::DISABLED };
    p.text(pos2(rect.left() + 26.0, rect.center().y), Align2::LEFT_CENTER, text, egui::FontId::proportional(14.0), ink);
    if resp.has_focus() {
        focus_ring(ui, rect.shrink2(vec2(-2.0, 4.0)));
    }
    resp
}

pub fn button_enabled(ui: &mut Ui, enabled: bool, kind: ButtonKind, text: &str) -> Response {
    let width = button_width(ui, kind, text);
    button_of(ui, width, enabled, kind, text)
}

fn button_of(ui: &mut Ui, width: f32, enabled: bool, kind: ButtonKind, text: &str) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, theme::CONTROL_HEIGHT), sense);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    paint_button(ui, rect, &resp, enabled, kind, text);
    resp
}

/// A full-width button.
pub fn wide_button(ui: &mut Ui, text: &str) -> Response {
    wide_button_enabled(ui, true, ButtonKind::Normal, text)
}

/// A button for narrow places. Text that does not fit on one line wraps at the full width.
pub fn wrapped_button(ui: &mut Ui, kind: ButtonKind, text: &str) -> Response {
    let room = ui.max_rect().width();
    if button_width(ui, kind, text) <= room {
        return button(ui, kind, text);
    }
    let galley = ui.painter().layout(text.to_string(), button_font(kind), Color32::PLACEHOLDER, room - 16.0);
    let height = (galley.size().y + 14.0).max(theme::CONTROL_HEIGHT);
    let (rect, resp) = ui.allocate_exact_size(vec2(room, height), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    paint_button(ui, rect, &resp, true, kind, "");
    let ink = if kind == ButtonKind::Primary { Color32::WHITE } else { theme::INK };
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    resp
}

/// The width of a [`link`] when it does not wrap.
pub fn link_width(ui: &Ui, text: &str) -> f32 {
    text_width(ui, text, 13.0)
}

/// A small underlined link.
pub fn link(ui: &mut Ui, text: &str) -> Response {
    let galley = ui.painter().layout(text.to_string(), egui::FontId::proportional(13.0), Color32::PLACEHOLDER, ui.available_width());
    let (rect, resp) = ui.allocate_exact_size(galley.size(), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Link, true, text));
    let ink = if resp.hovered() { theme::AI_DEEP } else { theme::AI_BLUE };
    let row_lines: Vec<Rect> = galley.rows.iter().map(|r| r.rect().translate(rect.min.to_vec2())).collect();
    for r in row_lines {
        ui.painter().hline(r.x_range(), r.bottom() - 1.0, Stroke::new(1.0, ink));
    }
    ui.painter().galley(rect.min, galley, ink);
    if resp.has_focus() {
        focus_ring(ui, rect.expand2(vec2(3.0, 1.0)));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// [`wide_button`] with a choice of kind and whether it can be pressed.
pub fn wide_button_enabled(ui: &mut Ui, enabled: bool, kind: ButtonKind, text: &str) -> Response {
    let width = ui.available_width();
    button_of(ui, width, enabled, kind, text)
}

/// Draws a button. Also used for drawing the samples (list of parts) in a given state.
fn paint_button(ui: &Ui, rect: Rect, resp: &Response, enabled: bool, kind: ButtonKind, text: &str) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let hot = enabled && resp.hovered();
    let down = enabled && resp.is_pointer_button_down_on();
    let (mut fill, mut stroke, mut ink) = match kind {
        ButtonKind::Primary => {
            (if hot || down { theme::AI_DEEP } else { theme::AI_BLUE }, theme::AI_BLUE, Color32::WHITE)
        }
        ButtonKind::Normal => (theme::PAPER, theme::RULE_STRONG, theme::INK),
        ButtonKind::Accent => (theme::PAPER, theme::RULE_STRONG, theme::AI_BLUE),
        ButtonKind::Danger => (theme::PAPER, theme::DELETE_RED, theme::DELETE_RED),
        ButtonKind::Quiet => (Color32::TRANSPARENT, Color32::TRANSPARENT, theme::AI_BLUE),
    };
    if hot && kind != ButtonKind::Primary {
        fill = if kind == ButtonKind::Danger { theme::DELETE_TINT } else { theme::AI_TINT };
    }
    if !enabled {
        (fill, stroke, ink) = (theme::KINARI, theme::RULE, theme::DISABLED);
        if kind == ButtonKind::Quiet {
            (fill, stroke) = (Color32::TRANSPARENT, Color32::TRANSPARENT);
        }
    }
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(theme::RADIUS), fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, button_font(kind), ink);
    if resp.has_focus() && (kind != ButtonKind::Primary || keyboard_used(ui.ctx())) {
        focus_ring(ui, rect);
    }
}

/// Frame of the part that has keyboard focus.
pub fn focus_ring(ui: &Ui, rect: Rect) {
    let r = CornerRadius::same(theme::RADIUS + 2);
    ui.painter().rect_stroke(rect.expand(2.0), r, Stroke::new(2.0, theme::AI_BLUE), StrokeKind::Outside);
}

fn keyboard_id() -> Id {
    Id::unique("pw-keyboard-used")
}

/// Whether Tab or the arrow keys were used to choose a part since the dialog opened. No frame on the main
/// button right after opening (its color shows it).
fn keyboard_used(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(keyboard_id()).unwrap_or(false))
}

/// Called when the dialog opened (`opened`) and every frame, to remember whether the keyboard was used.
pub(crate) fn track_keyboard(ctx: &egui::Context, opened: bool) {
    const KEYS: [Key; 5] = [Key::Tab, Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight];
    let moved = ctx.input(|i| KEYS.iter().any(|k| i.key_pressed(*k)));
    if opened || moved {
        ctx.data_mut(|d| d.insert_temp(keyboard_id(), moved && !opened));
    }
}

/// A button with only a mark ("Close" of a dialog). `name` is the name for screen readers.
pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    icon_button_enabled(ui, true, icon, name)
}

pub fn icon_button_enabled(ui: &mut Ui, enabled: bool, icon: Icon, name: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(theme::RADIUS), theme::AI_TINT);
    }
    icon.paint(ui.painter(), rect.center() - icon.size() / 2.0, if enabled { theme::INK_SOFT } else { theme::RULE_STRONG });
    if resp.has_focus() {
        focus_ring(ui, rect.shrink(2.0));
    }
    resp
}

/// A heading that opens and folds what is below when pressed. The left end of the mark, not of the text, is
/// aligned with the surroundings.
pub fn disclosure(ui: &mut Ui, open: bool, text: &str) -> Response {
    disclosure_sized(ui, open, text, 14.0, theme::CONTROL_HEIGHT)
}

/// [`disclosure`] in the size of a note (for adding inside a row).
pub fn small_disclosure(ui: &mut Ui, open: bool, text: &str) -> Response {
    disclosure_sized(ui, open, text, 13.0, 24.0)
}

fn disclosure_sized(ui: &mut Ui, open: bool, text: &str, size: f32, height: f32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(size), theme::AI_BLUE);
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0 + galley.size().x, height), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_expanded(open));
    let back = rect.expand2(vec2(8.0, 0.0));
    if resp.hovered() {
        ui.painter().rect_filled(back, CornerRadius::same(theme::RADIUS), theme::AI_TINT);
    }
    let icon = if open { Icon::Unfolded } else { Icon::Folded };
    icon.paint(ui.painter(), pos2(rect.left(), rect.center().y - icon.size().y / 2.0), theme::INK_SOFT);
    ui.painter().galley(pos2(rect.left() + 18.0, rect.center().y - galley.size().y / 2.0), galley, theme::AI_BLUE);
    if resp.has_focus() {
        focus_ring(ui, back.shrink(2.0));
    }
    resp
}

/// [`small_disclosure`] with the mark after the text (used in narrow lists).
pub fn trailing_disclosure(ui: &mut Ui, open: bool, text: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(13.0), theme::AI_BLUE);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 18.0, 24.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_expanded(open));
    let back = rect.expand2(vec2(6.0, 0.0));
    if resp.hovered() {
        ui.painter().rect_filled(back, CornerRadius::same(theme::RADIUS), theme::AI_TINT);
    }
    let icon = if open { Icon::Up } else { Icon::Down };
    icon.paint(ui.painter(), pos2(rect.right() - icon.size().x, rect.center().y - icon.size().y / 2.0), theme::AI_BLUE);
    ui.painter().galley(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, theme::AI_BLUE);
    if resp.has_focus() {
        focus_ring(ui, back.shrink(2.0));
    }
    resp
}

/// Width of [`trailing_disclosure`].
pub fn trailing_disclosure_width(ui: &Ui, text: &str) -> f32 {
    text_width(ui, text, 13.0) + 18.0
}

/// Mark and text. The mark is aligned to the height of the 1st line. Returns the response of the text.
pub fn icon_text(ui: &mut Ui, icon: Icon, color: Color32, text: egui::RichText) -> Response {
    marked_text(ui, icon, color, text.color(color))
}

/// [`icon_text`] with only the mark colored.
pub fn marked_text(ui: &mut Ui, icon: Icon, color: Color32, text: impl Into<egui::WidgetText>) -> Response {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(vec2(icon.size().x, 18.0), Sense::hover());
        icon.paint(ui.painter(), rect.center() - icon.size() / 2.0, color);
        ui.add(egui::Label::new(text).wrap())
    })
    .inner
}

/// Kind of notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Done,
    Warn,
    Error,
}

/// Notice (full width).
pub fn notice(ui: &mut Ui, kind: NoticeKind, text: &str) {
    let (fill, icon, mark, ink) = match kind {
        NoticeKind::Done => (theme::INSERT_TINT, Icon::Check, theme::INSERT_GREEN, theme::INSERT_GREEN),
        NoticeKind::Warn => (theme::WARN_TINT, Icon::Warn, theme::WARN, theme::WARN_INK),
        NoticeKind::Error => (theme::DELETE_TINT, Icon::Error, theme::DELETE_RED, theme::DELETE_RED),
    };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(theme::RADIUS))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::hover());
                icon.paint(ui.painter(), rect.center() - icon.size() / 2.0, mark);
                ui.add(egui::Label::new(theme::note(text).color(ink)).wrap());
            });
        });
}

/// Radio button for choosing one. True if chosen.
pub fn radio(ui: &mut Ui, selected: bool, text: &str) -> Response {
    radio_enabled(ui, true, selected, text)
}

/// Radio button for choosing one. Cannot be chosen if `enabled` is false.
pub fn radio_enabled(ui: &mut Ui, enabled: bool, selected: bool, text: &str) -> Response {
    let ink = if enabled { theme::INK } else { theme::ICON_DISABLED };
    let galley = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(14.0), ink);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0 + galley.size().x, theme::CONTROL_HEIGHT), sense);
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, selected, text));
    let c = pos2(rect.left() + 9.0, rect.center().y);
    let edge = match (enabled, selected || resp.hovered()) {
        (false, _) => theme::RULE_STRONG,
        (_, true) => theme::AI_BLUE,
        _ => theme::DISABLED,
    };
    ui.painter().circle(c, 8.0, theme::PAPER, Stroke::new(if selected { 2.0 } else { 1.2 }, edge));
    if selected {
        ui.painter().circle_filled(c, 5.0, theme::AI_BLUE);
    }
    ui.painter().galley(pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0), galley, ink);
    if resp.has_focus() {
        focus_ring(ui, rect.shrink2(vec2(-2.0, 4.0)));
    }
    resp
}

/// A full-width row with a radio button for choosing one (note on the right, line below). Pressing anywhere
/// in the row chooses it.
pub fn radio_row(ui: &mut Ui, selected: bool, text: &str, note: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, text));
    if !note.is_empty() {
        ui.ctx().accesskit_node_builder(resp.id, |n| n.set_description(note));
    }
    let p = ui.painter();
    let c = pos2(rect.left() + 9.0, rect.center().y);
    let edge = if selected || resp.hovered() { theme::AI_BLUE } else { theme::DISABLED };
    p.circle(c, 8.0, theme::PAPER, Stroke::new(if selected { 2.0 } else { 1.2 }, edge));
    if selected {
        p.circle_filled(c, 5.0, theme::AI_BLUE);
    }
    let y = rect.center().y;
    p.text(pos2(rect.left() + 30.0, y), Align2::LEFT_CENTER, text, egui::FontId::proportional(14.0), theme::INK);
    p.text(pos2(rect.right(), y), Align2::RIGHT_CENTER, note, egui::FontId::proportional(13.0), theme::INK_SOFT);
    p.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, theme::RULE));
    if resp.has_focus() {
        focus_ring(ui, rect.shrink2(vec2(-2.0, 5.0)));
    }
    resp
}

/// A radio button, a name in bold, and a description below it. The full width can be clicked.
pub fn radio_note(ui: &mut Ui, enabled: bool, selected: bool, text: &str, note: &str) -> Response {
    const INDENT: f32 = 30.0;
    let ink = if enabled { theme::INK } else { theme::DISABLED };
    let soft = if enabled { theme::INK_SOFT } else { theme::DISABLED };
    let width = ui.available_width();
    let name = ui.painter().layout(text.to_string(), theme::bold(14.0), ink, width - INDENT);
    let below = ui.painter().layout(note.to_string(), egui::FontId::proportional(13.0), soft, width - INDENT);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, name.size().y + 2.0 + below.size().y), sense);
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, selected, text));
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_description(note));
    let c = pos2(rect.left() + 9.0, rect.top() + name.size().y / 2.0);
    let edge = match (enabled, selected || resp.hovered()) {
        (false, _) => theme::RULE_STRONG,
        (_, true) => theme::AI_BLUE,
        _ => theme::DISABLED,
    };
    ui.painter().circle(c, 8.0, theme::PAPER, Stroke::new(if selected { 2.0 } else { 1.2 }, edge));
    if selected {
        ui.painter().circle_filled(c, 5.0, theme::AI_BLUE);
    }
    let at = rect.min + vec2(INDENT, 0.0);
    let gap = vec2(0.0, name.size().y + 2.0);
    ui.painter().galley(at, name, ink);
    ui.painter().galley(at + gap, below, soft);
    if resp.has_focus() {
        focus_ring(ui, rect.expand2(vec2(4.0, 3.0)));
    }
    resp
}

/// Number box (item name before it, unit after it). `width` is the whole width; the item name is at the left
/// end, the box and unit at the right end. True if changed.
pub fn number(
    ui: &mut Ui,
    width: f32,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    unit: &str,
) -> bool {
    number_field(ui, width, label, value, range, unit).changed()
}

/// The same as [`number`], and returns the state of the box.
pub fn number_field(
    ui: &mut Ui,
    width: f32,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    unit: &str,
) -> Response {
    let unit_w = text_width(ui, unit, 13.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, theme::CONTROL_HEIGHT), Sense::hover());
    let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(Align::Center)));
    ui.spacing_mut().item_spacing.x = 6.0;
    let l = ui.label(theme::note(label));
    ui.add_space((rect.right() - unit_w - 6.0 - NUMBER_WIDTH - ui.cursor().left()).max(0.0));
    let field = egui::DragValue::new(value)
        .range(range)
        .speed(0.5)
        .max_decimals(1)
        // 18, not 18.0
        .custom_formatter(|v, _| format!("{}", (v * 10.0).round() / 10.0));
    let r = ui.add_sized([NUMBER_WIDTH, theme::CONTROL_HEIGHT], field).labelled_by(l.id);
    if r.has_focus() {
        focus_ring(&ui, r.rect.shrink(2.0));
    }
    ui.label(theme::note(unit));
    r
}

const NUMBER_WIDTH: f32 = 60.0;

/// Width needed for [`number`].
pub fn number_width(ui: &Ui, label: &str, unit: &str) -> f32 {
    text_width(ui, label, 13.0) + NUMBER_WIDTH + text_width(ui, unit, 13.0) + 14.0
}

fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(size), theme::INK).size().x.ceil()
}

/// Height of the bar at the bottom.
pub const STATUS_HEIGHT: f32 = 22.0;
/// Space between the items of the bar at the bottom (including the thin line).
pub const STATUS_GAP: f32 = 9.0;

/// Look of an item in the bar at the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusLook {
    Plain,
    /// Blue characters (counts and so on).
    Blue,
    /// Indigo frame, light background, bold. A state other than the usual one.
    On,
    /// Light background, bold.
    Tinted,
    /// Warning.
    Warn,
}

fn status_font(look: StatusLook) -> egui::FontId {
    match look {
        StatusLook::On | StatusLook::Tinted => theme::bold(12.0),
        _ => egui::FontId::proportional(12.0),
    }
}

/// Width of [`status_item`].
pub fn status_item_width(ui: &Ui, icon: Option<Icon>, text: &str, look: StatusLook) -> f32 {
    let w = ui.painter().layout_no_wrap(text.to_string(), status_font(look), theme::INK).size().x.ceil();
    w + 12.0 + icon.map_or(0.0, |i| i.size().x + 5.0)
}

/// An item of the bar at the bottom. If `button`, it can be pressed (light background on hover).
pub fn status_item(ui: &mut Ui, icon: Option<Icon>, text: &str, look: StatusLook, button: bool) -> Response {
    let size = vec2(status_item_width(ui, icon, text, look), STATUS_HEIGHT);
    let (rect, resp) = ui.allocate_exact_size(size, if button { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::labeled(if button { Role::Button } else { Role::Label }, true, text));
    let (mark, ink) = match look {
        StatusLook::Plain => (if icon == Some(Icon::DotOn) { theme::AI_BLUE } else { theme::INK_SOFT }, theme::INK_SOFT),
        StatusLook::Blue => (theme::AI_BLUE, theme::AI_BLUE),
        StatusLook::On | StatusLook::Tinted => (theme::AI_DEEP, theme::AI_DEEP),
        StatusLook::Warn => (theme::WARN, theme::WARN_INK),
    };
    let tinted = matches!(look, StatusLook::On | StatusLook::Tinted) || button && resp.hovered();
    let line = if look == StatusLook::On { theme::AI_BLUE } else { Color32::TRANSPARENT };
    let p = ui.painter();
    if tinted {
        p.rect(rect, CornerRadius::same(4), theme::AI_TINT, Stroke::new(1.0, line), StrokeKind::Inside);
    }
    let mut x = rect.left() + 6.0;
    if let Some(i) = icon {
        i.paint(p, pos2(x, rect.center().y - i.size().y / 2.0), mark);
        x += i.size().x + 5.0;
    }
    p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, text, status_font(look), ink);
    if resp.has_focus() {
        p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(2.0, theme::AI_BLUE), StrokeKind::Inside);
    }
    resp
}

/// The line between items of the bar at the bottom.
pub fn status_rule(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(STATUS_GAP, STATUS_HEIGHT), Sense::hover());
    ui.painter().vline(r.center().x, r.center().y - 6.0..=r.center().y + 6.0, Stroke::new(1.0, theme::RULE_STRONG));
}

/// One-line text box. `hint` is the text shown pale when empty, `name` the name for screen readers, and `bad`
/// gives a frame in the error color.
pub fn text_field(ui: &mut Ui, width: f32, text: &mut String, hint: &str, name: &str, bad: bool) -> Response {
    field(ui, width, text, hint, name, bad, egui::Align2::LEFT_CENTER)
}

/// A text box with centered text.
pub fn center_field(ui: &mut Ui, width: f32, text: &mut String, name: &str) -> Response {
    field(ui, width, text, "", name, false, egui::Align2::CENTER_CENTER)
}

fn field(ui: &mut Ui, width: f32, text: &mut String, hint: &str, name: &str, bad: bool, align: egui::Align2) -> Response {
    ui.scope(|ui| {
        if bad {
            let v = &mut ui.visuals_mut().widgets;
            for w in [&mut v.inactive, &mut v.hovered, &mut v.active] {
                w.bg_stroke = Stroke::new(1.0, theme::DELETE_RED);
            }
        }
        // Do not double the frame while the box has focus
        ui.visuals_mut().selection.stroke = Stroke::new(2.0, if bad { theme::DELETE_RED } else { theme::AI_BLUE });
        let r = ui.add(
            egui::TextEdit::singleline(text)
                .desired_width(width)
                .min_size(vec2(width, theme::CONTROL_HEIGHT))
                .margin(egui::Margin::symmetric(10, 4))
                .align(align)
                .background_color(theme::PAPER)
                .hint_text(egui::RichText::new(hint).color(theme::DISABLED)),
        );
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
        r
    })
    .inner
}

/// A text box for several lines (`rows` lines high). Does not take Enter (the caller uses it to confirm). The
/// background is gray while disabled.
pub fn text_area(ui: &mut Ui, enabled: bool, width: f32, rows: usize, text: &mut String, name: &str) -> Response {
    ui.scope(|ui| {
        ui.visuals_mut().selection.stroke = Stroke::new(2.0, theme::AI_BLUE);
        let r = ui.add_enabled(
            enabled,
            egui::TextEdit::multiline(text)
                .return_key(None)
                .desired_width(width)
                .desired_rows(rows)
                .margin(egui::Margin::symmetric(10, 8))
                .background_color(if enabled { theme::PAPER } else { theme::KINARI }),
        );
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
        show_focused(ui, &r);
        r
    })
    .inner
}

/// Shows the first line of an input field reached with Tab within the scrolling frame (when reached by
/// clicking, it is already visible).
fn show_focused(ui: &Ui, r: &Response) {
    if r.gained_focus() && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
        ui.scroll_to_rect(r.rect.with_max_y(r.rect.bottom().min(r.rect.top() + 48.0)), None);
    }
}

/// An input field with one item per line (`rows` lines high, growing when longer). Enter is a line break.
pub fn lines_area(ui: &mut Ui, width: f32, rows: usize, text: &mut String, name: &str) -> Response {
    ui.scope(|ui| {
        ui.visuals_mut().selection.stroke = Stroke::new(2.0, theme::AI_BLUE);
        let edit = egui::TextEdit::multiline(text).desired_width(width).desired_rows(rows).margin(egui::Margin::symmetric(10, 8)).background_color(theme::PAPER);
        let r = ui.add(edit);
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
        show_focused(ui, &r);
        r
    })
    .inner
}

/// An input field that grows with its text from the first to the last number of lines in `rows`, and then
/// scrolls inside its frame. Enter is not accepted. `hint` is the guidance shown when empty.
pub fn growing_text_area(ui: &mut Ui, width: f32, rows: (usize, usize), text: &mut String, name: &str, hint: &str) -> Response {
    let mut frame = egui::Frame::new().fill(theme::PAPER).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(10, 8)).begin(ui);
    let r = {
        let ui = &mut frame.content_ui;
        let inner = width - 20.0;
        ui.set_width(inner);
        let tall = ui.text_style_height(&egui::TextStyle::Body) * rows.1 as f32;
        let edit = egui::TextEdit::multiline(text)
            .return_key(None)
            .desired_width(inner)
            .desired_rows(rows.0)
            .margin(egui::Margin::ZERO)
            .frame(egui::Frame::NONE)
            .hint_text(egui::RichText::new(hint).color(theme::DISABLED));
        egui::ScrollArea::vertical().id_salt(name).max_height(tall).min_scrolled_height(tall).show(ui, |ui| ui.add(edit)).inner
    };
    frame.frame.stroke = if r.has_focus() { Stroke::new(2.0, theme::AI_BLUE) } else { Stroke::new(1.0, theme::RULE_STRONG) };
    // The place inside does not move when the line thickness changes
    let line = frame.frame.stroke.width as i8;
    frame.frame.inner_margin = egui::Margin::symmetric(10 - line, 8 - line);
    frame.end(ui);
    ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
    r
}

/// A small framed button with only a picture (previous, next).
pub fn step_button(ui: &mut Ui, enabled: bool, icon: Icon, name: &str) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(theme::CONTROL_HEIGHT), sense);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    let fill = if r.hovered() && enabled { theme::KINARI } else { theme::PAPER };
    ui.painter().rect(rect, CornerRadius::same(theme::RADIUS), fill, Stroke::new(1.0, theme::RULE_STRONG), StrokeKind::Inside);
    icon.paint(ui.painter(), rect.center() - icon.size() / 2.0, if enabled { theme::INK } else { theme::DISABLED });
    if r.has_focus() {
        focus_ring(ui, rect);
    }
    r.on_hover_text(name)
}

/// Only the look of a combo box (the caller shows the list).
pub fn select_face(ui: &mut Ui, width: f32, shown: &str, name: &str, open: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(width, theme::CONTROL_HEIGHT), Sense::click());
    r.widget_info(|| {
        let mut w = WidgetInfo::labeled(Role::ComboBox, true, name);
        w.current_text_value = Some(shown.to_string());
        w
    });
    let edge = if open { Stroke::new(2.0, theme::AI_BLUE) } else { Stroke::new(1.0, theme::RULE_STRONG) };
    let fill = if r.hovered() { theme::KINARI } else { theme::PAPER };
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(theme::RADIUS), fill, edge, StrokeKind::Inside);
    let mut job = egui::text::LayoutJob::simple_singleline(shown.to_string(), egui::FontId::proportional(14.0), theme::INK);
    job.wrap = egui::text::TextWrapping::truncate_at_width((width - 34.0).max(20.0));
    let g = p.layout_job(job);
    p.galley(pos2(rect.left() + 10.0, rect.center().y - g.size().y / 2.0), g, theme::INK);
    Icon::Unfolded.paint(p, pos2(rect.right() - 20.0, rect.center().y - 5.0), theme::INK_SOFT);
    if r.has_focus() {
        focus_ring(ui, rect);
    }
    r
}

/// Keeps the list `list` right above the window its field is in (`parent`). Called every time the list is
/// drawn. Both the window and the list move to the top of their layer when clicked. With a quick click both
/// move at once, the order from the last time they were open (the reopened window on top) remains, and the
/// list is hidden behind.
pub fn keep_above(ctx: &egui::Context, parent: egui::LayerId, list: egui::LayerId) {
    if parent.order == list.order && parent != list {
        ctx.set_sublayer(parent, list);
    }
}

/// Combo box (pressing it opens a list). Returns the chosen number.
pub fn select(ui: &mut Ui, id: &str, width: f32, shown: &str, name: &str, items: &[(bool, String)]) -> Option<usize> {
    select_grouped(ui, id, width, shown, name, items, items.len())
}

/// A [`select`] with a line before the item number `split`.
pub fn select_grouped(ui: &mut Ui, id: &str, width: f32, shown: &str, name: &str, items: &[(bool, String)], split: usize) -> Option<usize> {
    let mut picked = None;
    let window = ui.layer_id();
    let r = egui::ComboBox::from_id_salt(id).width(width).selected_text(shown).show_ui(ui, |ui| {
        keep_above(ui.ctx(), window, ui.layer_id());
        for (i, (on, text)) in items.iter().enumerate() {
            if i == split && i > 0 {
                menu_rule(ui);
            }
            if ui.selectable_label(*on, text).clicked() {
                picked = Some(i);
            }
        }
    });
    r.response.widget_info(|| {
        let mut w = WidgetInfo::labeled(Role::ComboBox, true, name);
        w.current_text_value = Some(shown.to_string());
        w
    });
    if r.response.has_focus() {
        focus_ring(ui, r.response.rect);
    }
    picked
}

/// Body of a dialog with a list on the left. Returns the number chosen in the left list, and draws the rest
/// on the right with `add`. `last` is true when there is no strip of buttons below (to fit the background of
/// the list to the rounded corner of the dialog).
pub fn with_nav<R>(
    ui: &mut Ui,
    selected: usize,
    items: &[&str],
    last: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> (Option<usize>, R) {
    let full = ui.max_rect();
    let (left, right) = full.split_left_right_at_x(full.left() + NAV_WIDTH);
    let corner = CornerRadius { sw: if last { theme::DIALOG_RADIUS - 1 } else { 0 }, ..CornerRadius::ZERO };
    ui.painter().rect_filled(left, corner, theme::KINARI);
    ui.painter().vline(left.right(), left.y_range(), Stroke::new(1.0, theme::RULE));
    let mut picked = None;
    let mut nav = ui.new_child(UiBuilder::new().max_rect(left.shrink2(vec2(8.0, 12.0))));
    nav.spacing_mut().item_spacing.y = 2.0;
    for (i, text) in items.iter().enumerate() {
        if nav_item(&mut nav, i == selected, text).clicked() {
            picked = Some(i);
        }
    }
    let mut body = ui.new_child(UiBuilder::new().max_rect(right));
    body.set_clip_rect(right.intersect(ui.clip_rect()));
    let r = add(&mut body);
    (picked, r)
}

/// Margin of the right side of the list (scrolls vertically on a low screen or with long contents).
pub fn padded(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    let area = ui.max_rect().shrink2(vec2(24.0, 0.0));
    let width = area.width();
    // Show the scroll bar in the right margin, not over the contents
    let area = area.with_max_x(area.right() + 18.0);
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area));
    egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).show(&mut ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.set_max_width(width);
        // Keep the frame of the selected widget from being cut off at the sides
        ui.set_clip_rect(ui.clip_rect().expand2(vec2(8.0, 0.0)));
        ui.add_space(20.0);
        add(ui);
        ui.add_space(20.0);
    });
}

/// The body of a window whose height follows its contents ([`crate::dialog::Dialog::body`] is `None`). What
/// does not fit on the screen scrolls vertically.
pub fn fitted(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    fitted_seen(ui, id, add);
}

/// The same as [`fitted`], but returns the lower edge in view and the height of the contents (for knowing
/// whether it was seen to the end).
pub fn fitted_seen(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) -> (f32, f32) {
    // The height without the title (56), the margins of the body (40), the buttons at the bottom (61) and the
    // margins outside the window (32)
    let room = (ui.ctx().content_rect().height() - 189.0).max(80.0);
    let width = ui.available_width();
    let out = egui::ScrollArea::vertical().id_salt(id).max_height(room).auto_shrink([false, true]).show(ui, |ui| {
        ui.set_max_width(width);
        // Keep the frame of the selected widget from being cut off at the sides
        ui.set_clip_rect(ui.clip_rect().expand2(vec2(8.0, 0.0)));
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
    (out.state.clamped_offset().y + out.inner_rect.height(), out.content_size.y)
}

/// Width of the list on the left.
pub const NAV_WIDTH: f32 = 196.0;

/// A row of buttons for choosing a group of the list (no frame). Returns the number pressed.
pub fn pills(ui: &mut Ui, selected: usize, items: &[&str]) -> Option<usize> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (i, text) in items.iter().enumerate() {
            let on = i == selected;
            let (font, ink) = if on { (theme::bold(14.0), theme::AI_DEEP) } else { (egui::FontId::proportional(14.0), theme::INK) };
            let galley = ui.painter().layout_no_wrap(text.to_string(), font, ink);
            let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x.ceil() + 24.0, theme::CONTROL_HEIGHT), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *text));
            if on || resp.hovered() {
                ui.painter().rect_filled(rect, CornerRadius::same(theme::RADIUS), theme::AI_TINT);
            }
            ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
            if resp.has_focus() {
                focus_ring(ui, rect.shrink(2.0));
            }
            if resp.clicked() {
                picked = Some(i);
            }
        }
    });
    picked
}

/// A button with only a frame, for holding a picture (the caller draws it in the place returned). `name` is
/// the name for screen readers.
pub fn tile(ui: &mut Ui, size: Vec2, name: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let fill = if resp.hovered() { theme::AI_TINT } else { theme::PAPER };
    let edge = Stroke::new(1.0, theme::RULE);
    ui.painter().rect(rect, CornerRadius::same(theme::RADIUS), fill, edge, StrokeKind::Inside);
    if resp.has_focus() {
        focus_ring(ui, rect);
    }
    resp
}

/// A switch for choosing one of several side by side (portrait/landscape and so on). Returns the number
/// pressed.
pub fn segmented(ui: &mut Ui, width: f32, selected: usize, items: &[(Option<Icon>, &str)]) -> Option<usize> {
    segmented_enabled(ui, width, selected, items, |_| true)
}

/// Width needed for a switch with text only.
pub fn segmented_width(ui: &Ui, items: &[&str]) -> f32 {
    let w = |t: &&str| ui.painter().layout_no_wrap(t.to_string(), theme::bold(14.0), theme::INK).size().x.ceil();
    (items.iter().map(w).fold(0.0, f32::max) + 28.0) * items.len() as f32
}

/// The same as [`segmented`], with numbers that cannot be pressed.
pub fn segmented_enabled(
    ui: &mut Ui,
    width: f32,
    selected: usize,
    items: &[(Option<Icon>, &str)],
    enabled: impl Fn(usize) -> bool,
) -> Option<usize> {
    segmented_widths(ui, &vec![width / items.len() as f32; items.len()], selected, items, enabled)
}

/// Width of [`segmented_fit`].
pub fn segmented_fit_width(ui: &Ui, items: &[&str]) -> f32 {
    segment_widths(ui, items).iter().sum()
}

fn segment_widths(ui: &Ui, items: &[&str]) -> Vec<f32> {
    items.iter().map(|t| ui.painter().layout_no_wrap(t.to_string(), theme::bold(14.0), theme::INK).size().x.ceil() + 20.0).collect()
}

/// [`segmented`] with widths following the length of the text. If `selected` is out of range, it looks as if
/// nothing is chosen.
pub fn segmented_fit(ui: &mut Ui, selected: usize, items: &[&str]) -> Option<usize> {
    let widths = segment_widths(ui, items);
    let items: Vec<_> = items.iter().map(|t| (None, *t)).collect();
    segmented_widths(ui, &widths, selected, &items, |_| true)
}

fn segmented_widths(ui: &mut Ui, widths: &[f32], selected: usize, items: &[(Option<Icon>, &str)], enabled: impl Fn(usize) -> bool) -> Option<usize> {
    let width = widths.iter().sum::<f32>();
    let (rect, _) = ui.allocate_exact_size(vec2(width, theme::CONTROL_HEIGHT), Sense::hover());
    let left = |i: usize| rect.left() + widths[..i].iter().sum::<f32>();
    let mut picked = None;
    let base = ui.next_auto_id();
    for (i, (icon, text)) in items.iter().enumerate() {
        let r = Rect::from_min_size(pos2(left(i), rect.top()), vec2(widths[i], rect.height()));
        let usable = enabled(i);
        let resp = ui.interact(r, base.with(("segment", i)), if usable { Sense::click() } else { Sense::hover() });
        let on = i == selected;
        resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, usable, on, *text));
        let last = i + 1 == items.len();
        let radius = CornerRadius {
            nw: if i == 0 { theme::RADIUS } else { 0 },
            sw: if i == 0 { theme::RADIUS } else { 0 },
            ne: if last { theme::RADIUS } else { 0 },
            se: if last { theme::RADIUS } else { 0 },
        };
        let fill = match (usable, on || resp.hovered()) {
            (false, _) => theme::KINARI,
            (true, true) => theme::AI_TINT,
            (true, false) => theme::PAPER,
        };
        ui.painter().rect_filled(r, radius, fill);
        let (font, ink) = if !usable {
            (egui::FontId::proportional(14.0), theme::DISABLED)
        } else if on {
            (theme::bold(14.0), theme::AI_DEEP)
        } else {
            (egui::FontId::proportional(14.0), theme::INK)
        };
        let galley = ui.painter().layout_no_wrap(text.to_string(), font, ink);
        let icon_w = icon.map_or(0.0, |i| i.size().x + 8.0);
        let mut at = r.center() - vec2(icon_w + galley.size().x, 0.0) / 2.0;
        if let Some(i) = icon {
            i.paint(ui.painter(), at - vec2(0.0, i.size().y / 2.0), ink);
            at.x += icon_w;
        }
        ui.painter().galley(at - vec2(0.0, galley.size().y / 2.0), galley, ink);
        if resp.clicked() {
            picked = Some(i);
        }
        if resp.has_focus() {
            focus_ring(ui, r.shrink(2.0));
        }
    }
    let edge = Stroke::new(1.0, theme::RULE_STRONG);
    ui.painter().rect_stroke(rect, CornerRadius::same(theme::RADIUS), edge, StrokeKind::Inside);
    for i in 1..items.len() {
        ui.painter().vline(left(i), rect.y_range(), edge);
    }
    picked
}

/// The height of a [`choice_card`]. It matches the tallest of the cards in a row.
pub fn choice_card_height(ui: &Ui, width: f32, icon: Icon, name: &str, text: &str) -> f32 {
    let (name, text) = choice_card_text(ui, width, icon, name, text);
    (name.size().y + 2.0 + text.size().y).max(icon.size().y) + 28.0
}

type Galley = std::sync::Arc<egui::Galley>;

fn choice_card_text(ui: &Ui, width: f32, icon: Icon, name: &str, text: &str) -> (Galley, Galley) {
    let w = width - icon.size().x - 48.0;
    let p = ui.painter();
    (p.layout(name.to_string(), theme::bold(14.0), theme::INK, w), p.layout(text.to_string(), egui::FontId::proportional(13.0), theme::INK_SOFT, w))
}

/// A choice with a picture (one card, with the picture on the left).
pub fn choice_card(ui: &mut Ui, size: Vec2, selected: bool, icon: Icon, name: &str, text: &str) -> Response {
    let (title, body) = choice_card_text(ui, size.x, icon, name, text);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, format!("{name} {text}")));
    let (fill, stroke) = if selected {
        (theme::AI_TINT.gamma_multiply(0.45), Stroke::new(2.0, theme::AI_BLUE))
    } else if resp.hovered() {
        (theme::AI_TINT.gamma_multiply(0.45), Stroke::new(1.0, theme::RULE_STRONG))
    } else {
        (theme::PAPER, Stroke::new(1.0, theme::RULE_STRONG))
    };
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(8), fill, stroke, StrokeKind::Inside);
    icon.paint(p, pos2(rect.left() + 16.0, rect.center().y - icon.size().y / 2.0), theme::INK_SOFT);
    let at = rect.min + vec2(icon.size().x + 32.0, 14.0);
    let below = title.size().y + 2.0;
    p.galley(at, title, theme::INK);
    p.galley(at + vec2(0.0, below), body, theme::INK_SOFT);
    if resp.has_focus() {
        focus_ring(ui, rect);
    }
    resp
}

/// One item of the list on the left of a dialog.
pub fn nav_item(ui: &mut Ui, selected: bool, text: &str) -> Response {
    nav_item_with(ui, selected, text, "")
}

/// A [`nav_item`] with a short sign at its right end. A long name is cut with "…", and shown in full on
/// hover.
pub fn nav_item_with(ui: &mut Ui, selected: bool, text: &str, tail: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, text));
    if !tail.is_empty() {
        ui.ctx().accesskit_node_builder(resp.id, |n| n.set_description(tail));
    }
    if selected || resp.hovered() {
        let fill = if selected { theme::AI_TINT } else { theme::RULE.gamma_multiply(0.5) };
        ui.painter().rect_filled(rect, CornerRadius::same(theme::RADIUS), fill);
    }
    let (font, ink) = if selected {
        (theme::bold(14.0), theme::AI_DEEP)
    } else {
        (egui::FontId::proportional(14.0), theme::INK)
    };
    let mut room = rect.width() - 24.0;
    if !tail.is_empty() {
        let at = ui.painter().text(rect.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, tail, egui::FontId::proportional(13.0), theme::INK_SOFT);
        room -= at.width() + 8.0;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let g = ui.painter().layout_job(job);
    let cut = g.elided;
    ui.painter().galley(pos2(rect.left() + 12.0, rect.center().y - g.size().y / 2.0), g, ink);
    if resp.has_focus() {
        focus_ring(ui, rect.shrink(2.0));
    }
    if cut { resp.on_hover_text(text) } else { resp }
}

/// A button that opens a menu (with a downward sign after it).
pub fn menu_button(ui: &mut Ui, text: &str) -> Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(14.0), theme::INK);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x.ceil() + 48.0, theme::CONTROL_HEIGHT), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_expanded(open));
    paint_button(ui, rect, &resp, true, ButtonKind::Normal, "");
    ui.painter().galley(pos2(rect.left() + 16.0, rect.center().y - g.size().y / 2.0), g, theme::INK);
    Icon::Unfolded.paint(ui.painter(), pos2(rect.right() - 24.0, rect.center().y - 5.0), theme::INK_SOFT);
    resp
}

/// A large choice that starts as soon as it is pressed.
pub struct Choice<'a> {
    pub enabled: bool,
    pub title: &'a str,
    /// The name of the thing to choose, shown under the title (not shown if empty). If it does not fit on one
    /// line, its end becomes "…".
    pub name: &'a str,
    /// A short text shown at the top right.
    pub tail: &'a str,
    pub note: &'a str,
}

impl Choice<'_> {
    /// `framed` is the look of the one that starts with Enter.
    pub fn show(&self, ui: &mut Ui, framed: bool) -> Response {
        let framed = framed && self.enabled;
        let (ink, soft) = if self.enabled { (theme::INK, theme::INK_SOFT) } else { (theme::DISABLED, theme::DISABLED) };
        let body = || egui::FontId::proportional(14.0);
        // Puts the sign for going on at the right end
        let room = ui.available_width() - 32.0 - 28.0;
        let p = ui.painter().clone();
        let tail = p.layout_no_wrap(self.tail.into(), body(), ink);
        let title = p.layout(self.title.into(), theme::bold(14.0), ink, room - tail.size().x - 12.0);
        let name = (!self.name.is_empty()).then(|| {
            let mut job = egui::text::LayoutJob::simple_singleline(self.name.into(), body(), ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            p.layout_job(job)
        });
        let note = p.layout(self.note.into(), egui::FontId::proportional(13.0), soft, room);
        let lines: Vec<_> = [Some(title), name, Some(note)].into_iter().flatten().collect();
        let height = 24.0 + lines.iter().map(|g| g.size().y).sum::<f32>() + 4.0 * (lines.len() - 1) as f32;
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
        let label = [self.title, self.name, self.tail].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(pw_i18n::t!("list-separator").as_str());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, self.enabled, label.as_str()));
        ui.ctx().accesskit_node_builder(resp.id, |n| n.set_description(self.note));
        let edge = if framed { Stroke::new(2.0, theme::AI_BLUE) } else { Stroke::new(1.0, if self.enabled { theme::RULE_STRONG } else { theme::RULE }) };
        let fill = if framed || (self.enabled && resp.hovered()) { theme::AI_TINT } else { theme::PAPER };
        p.rect(rect, CornerRadius::same(8), fill, edge, StrokeKind::Inside);
        let at = rect.min + vec2(16.0, 12.0);
        p.galley(pos2(rect.right() - 44.0 - tail.size().x, at.y), tail, ink);
        let mut y = at.y;
        for (i, g) in lines.iter().enumerate() {
            p.galley(pos2(at.x, y), g.clone(), if i + 1 == lines.len() { soft } else { ink });
            y += g.size().y + 4.0;
        }
        let c = pos2(rect.right() - 22.0, rect.center().y);
        p.line(vec![c + vec2(-3.0, -5.0), c + vec2(2.0, 0.0), c + vec2(-3.0, 5.0)], Stroke::new(1.6, soft));
        if self.enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
    }
}

/// One item of a menu. `hint` is the pale text on the right. `danger` is an action that deletes.
pub fn menu_item(ui: &mut Ui, enabled: bool, danger: bool, text: &str, hint: &str) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), theme::CONTROL_HEIGHT), sense);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    let p = ui.painter();
    if enabled && (resp.hovered() || resp.has_focus()) {
        p.rect_filled(rect, CornerRadius::same(theme::RADIUS), theme::AI_TINT);
    }
    let ink = match (enabled, danger) {
        (false, _) => theme::DISABLED,
        (true, true) => theme::DELETE_RED,
        (true, false) => theme::INK,
    };
    p.text(rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, text, egui::FontId::proportional(14.0), ink);
    p.text(rect.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, hint, egui::FontId::proportional(13.0), theme::INK_SOFT);
    resp.clicked()
}

/// The dividing line of a menu.
pub fn menu_rule(ui: &mut Ui) {
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, theme::RULE);
    ui.add_space(4.0);
}

/// A framed sequence of rows. Call [`row`] repeatedly inside.
pub fn row_list<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let r = egui::Frame::new().corner_radius(CornerRadius::same(8)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui)
    });
    let edge = Stroke::new(1.0, theme::RULE);
    ui.painter().rect_stroke(r.response.rect, CornerRadius::same(8), edge, StrokeKind::Inside);
    r.inner
}

/// Row. The contents go on the left and the operations on the right, centered vertically. Unless it is
/// `first`, a line is drawn above it.
pub fn row<R>(
    ui: &mut Ui,
    id: Id,
    first: bool,
    fill: Color32,
    left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui) -> R,
) -> R {
    row_with(ui, id, first, fill, left, right, None::<fn(&mut Ui)>)
}

/// [`row`] with contents (`below`) that can be added below, using the full width of the row.
pub fn row_with<R>(
    ui: &mut Ui,
    id: Id,
    first: bool,
    fill: Color32,
    left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui) -> R,
    below: Option<impl FnOnce(&mut Ui)>,
) -> R {
    // The width of the operations on the right is the value from the last drawing (the first time, measure it
    // and draw this frame again)
    let known: Option<f32> = ui.data(|d| d.get_temp(id));
    let right_w = known.unwrap_or(0.0);
    let shape = ui.painter().add(egui::Shape::Noop);
    let full = ui.available_rect_before_wrap();
    let inner = Rect::from_min_max(full.min + vec2(16.0, 12.0), pos2(full.right() - 16.0, full.bottom()));
    let left_rect = Rect::from_min_max(inner.min, pos2((inner.right() - right_w - 16.0).max(inner.left()), inner.bottom()));
    let l = ui.scope_builder(UiBuilder::new().max_rect(left_rect), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        left(ui);
    });
    let h = l.response.rect.height().max(theme::CONTROL_HEIGHT);
    let right_rect = Rect::from_min_size(
        pos2(inner.right() - right_w, inner.top() + (h - theme::CONTROL_HEIGHT) / 2.0),
        vec2(right_w, theme::CONTROL_HEIGHT),
    );
    let layout = egui::Layout::left_to_right(Align::Center);
    let r = ui.scope_builder(UiBuilder::new().max_rect(right_rect).layout(layout), right);
    let used = r.response.rect.width();
    if known.is_none_or(|k| (k - used).abs() > 0.5) {
        ui.data_mut(|d| d.insert_temp(id, used));
        ui.ctx().request_discard("row width");
    }
    let mut bottom = inner.top() + h;
    if let Some(below) = below {
        let area = Rect::from_min_max(pos2(inner.left(), bottom + 12.0), inner.max);
        bottom = ui.scope_builder(UiBuilder::new().max_rect(area), below).response.rect.bottom();
    }
    let rect = Rect::from_min_max(full.min, pos2(full.right(), bottom + 12.0));
    ui.painter().set(shape, egui::Shape::rect_filled(rect.shrink(1.0), CornerRadius::same(7), fill));
    if !first {
        ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, theme::RULE));
    }
    ui.advance_cursor_after_rect(rect);
    r.inner
}

/// Contents of a table cell.
pub enum Cell<'a> {
    Soft(&'a str),
    Plain(&'a str),
    Bold(&'a str),
    /// Mark and text (color of the mark, color of the text, text, text shown when the pointer is over it).
    Mark(Icon, Color32, Color32, &'a str, Option<&'a str>),
}

/// Table. `columns` are the headings and proportions of the widths. Rows are (background color, cells).
pub fn table(ui: &mut Ui, columns: &[(&str, f32)], rows: &[(Color32, Vec<Cell<'_>>)]) {
    let total: f32 = columns.iter().map(|c| c.1).sum();
    let width = ui.available_width();
    let line = Stroke::new(1.0, theme::RULE);
    row_list(ui, |ui| {
        let draw = |ui: &mut Ui, fill: Color32, head: bool, cells: &[Cell<'_>]| {
            let at = ui.cursor().min;
            let shape = ui.painter().add(egui::Shape::Noop);
            let mut x = at.x;
            let mut h: f32 = 0.0;
            for (cell, (_, share)) in cells.iter().zip(columns) {
                let w = width * share / total;
                let r = Rect::from_min_size(pos2(x + 12.0, at.y + 9.0), vec2(w - 24.0, f32::INFINITY));
                let out = ui.scope_builder(UiBuilder::new().max_rect(r), |ui| match cell {
                    Cell::Soft(s) => {
                        ui.add(egui::Label::new(theme::note(*s)).wrap());
                    }
                    Cell::Plain(s) => {
                        ui.add(egui::Label::new(theme::note(*s).color(theme::INK)).wrap());
                    }
                    Cell::Bold(s) => {
                        ui.add(egui::Label::new(theme::note(*s).font(theme::bold(13.0)).color(theme::INK)).wrap());
                    }
                    Cell::Mark(icon, mark, ink, s, tip) => {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (r, _) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::hover());
                            icon.paint(ui.painter(), r.center() - icon.size() / 2.0, *mark);
                            let r = ui.add(egui::Label::new(theme::note(*s).color(*ink)).wrap());
                            if let Some(tip) = tip {
                                r.on_hover_text(*tip);
                            }
                        });
                    }
                });
                h = h.max(out.response.rect.height());
                x += w;
            }
            let rect = Rect::from_min_size(at, vec2(width, h + 18.0));
            ui.painter().set(shape, egui::Shape::rect_filled(rect.shrink(1.0), CornerRadius::same(7), fill));
            if !head {
                ui.painter().hline(rect.x_range(), rect.top(), line);
            }
            ui.advance_cursor_after_rect(rect);
        };
        let heads: Vec<Cell<'_>> = columns.iter().map(|c| Cell::Soft(c.0)).collect();
        draw(ui, theme::KINARI, true, &heads);
        for (fill, cells) in rows {
            draw(ui, *fill, false, cells);
        }
    });
}
