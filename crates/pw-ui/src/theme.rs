//! Colors (our own).

use egui::{Color32, FontId, RichText, Stroke};

/// Ink (document text and main text).
pub const INK: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x1A);
/// Pale ink (secondary text).
pub const INK_SOFT: Color32 = Color32::from_rgb(0x5E, 0x5B, 0x53);
/// Lines.
pub const RULE: Color32 = Color32::from_rgb(0xDD, 0xDA, 0xD2);
/// Lines (darker).
pub const RULE_STRONG: Color32 = Color32::from_rgb(0xC9, 0xC5, 0xBB);
/// Paper (background of the document).
pub const PAPER: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
/// Off-white (background of the frame).
pub const KINARI: Color32 = Color32::from_rgb(0xF4, 0xF2, 0xEE);
/// Indigo (emphasis, selected).
pub const AI_BLUE: Color32 = Color32::from_rgb(0x2F, 0x43, 0xA3);
/// Dark indigo.
pub const AI_DEEP: Color32 = Color32::from_rgb(0x1F, 0x2A, 0x5C);
/// Pale indigo background.
pub const AI_TINT: Color32 = Color32::from_rgb(0xE6, 0xEB, 0xFA);
/// Frame of icons.
pub const ICON_RULE: Color32 = Color32::from_rgb(0x8A, 0x8D, 0xA6);
/// Icon and name of an unavailable command.
pub const ICON_DISABLED: Color32 = Color32::from_rgb(0x8E, 0x8A, 0x80);
/// Insertion (green).
pub const INSERT_GREEN: Color32 = Color32::from_rgb(0x1F, 0x6B, 0x45);
/// Deletion (red).
pub const DELETE_RED: Color32 = Color32::from_rgb(0x9B, 0x2A, 0x22);

/// Background of the row of buttons at the bottom of dialogs.
pub const FOOTER: Color32 = Color32::from_rgb(0xFA, 0xF9, 0xF6);
/// Background for reporting success.
pub const INSERT_TINT: Color32 = Color32::from_rgb(0xED, 0xF6, 0xF0);
/// Background for reporting loss or failure.
pub const DELETE_TINT: Color32 = Color32::from_rgb(0xFB, 0xF1, 0xF0);
/// Background of deleted characters in the side-by-side window.
pub const DELETE_MARK: Color32 = Color32::from_rgb(0xF6, 0xE1, 0xDF);
/// Background of added characters in the side-by-side window.
pub const INSERT_MARK: Color32 = Color32::from_rgb(0xDD, 0xF0, 0xE4);
/// Warning (mark).
pub const WARN: Color32 = Color32::from_rgb(0x8A, 0x5A, 0x00);
/// Warning (text).
pub const WARN_INK: Color32 = Color32::from_rgb(0x7A, 0x4F, 0x00);
/// Background for warnings.
pub const WARN_TINT: Color32 = Color32::from_rgb(0xFB, 0xF4, 0xE3);
/// Text of disabled parts.
pub const DISABLED: Color32 = Color32::from_rgb(0x6F, 0x6C, 0x64);
/// Color that dims what is behind a dialog (38% ink).
pub const BACKDROP: Color32 = Color32::from_rgba_premultiplied(11, 11, 10, 97);

/// Height of buttons and text boxes.
pub const CONTROL_HEIGHT: f32 = 32.0;
/// Corners of parts.
pub const RADIUS: u8 = 6;
/// Corners of dialogs.
pub const DIALOG_RADIUS: u8 = 10;
/// Inner margin of dialogs. Other spacing uses only 4, 8, 12, 16, 20 and 24.
pub const DIALOG_MARGIN: f32 = 24.0;

/// Bold face (drawn at regular weight if missing; [`crate::fonts`]).
pub fn bold(size: f32) -> FontId {
    FontId::new(size, crate::fonts::bold_family())
}

/// Title of a dialog.
pub fn title(s: impl Into<String>) -> RichText {
    RichText::new(s).font(bold(18.0)).color(INK)
}

/// Section heading, item name.
pub fn heading(s: impl Into<String>) -> RichText {
    RichText::new(s).font(bold(14.0)).color(INK)
}

/// Ordinary text.
pub fn body(s: impl Into<String>) -> RichText {
    RichText::new(s).size(14.0).color(INK)
}

/// Note.
pub fn note(s: impl Into<String>) -> RichText {
    RichText::new(s).size(13.0).color(INK_SOFT)
}

/// Look of the parts in dialogs (text boxes, combo boxes). Used only inside dialogs, so that the ribbon and
/// the text are not affected.
pub fn apply_dialog(style: &mut egui::Style) {
    let v = &mut style.visuals;
    let radius = egui::CornerRadius::same(RADIUS);
    let set = |w: &mut egui::style::WidgetVisuals, fill: Color32, stroke: Stroke| {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = stroke;
        w.fg_stroke = Stroke::new(1.5, INK);
        w.corner_radius = radius;
        w.expansion = 0.0;
    };
    set(&mut v.widgets.inactive, PAPER, Stroke::new(1.0, RULE_STRONG));
    set(&mut v.widgets.hovered, AI_TINT, Stroke::new(1.0, RULE_STRONG));
    set(&mut v.widgets.active, AI_TINT, Stroke::new(1.0, AI_BLUE));
    set(&mut v.widgets.open, PAPER, Stroke::new(1.0, AI_BLUE));
    style.spacing.interact_size.y = CONTROL_HEIGHT;
    style.spacing.button_padding = egui::vec2(10.0, 4.0);
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    for f in [egui::TextStyle::Body, egui::TextStyle::Button] {
        style.text_styles.insert(f, FontId::proportional(14.0));
    }
}

/// Sets the look of egui for the whole application.
///
/// egui keeps separate looks for light and dark screens, and switches when the OS setting arrives after the
/// window has opened. It is set in both, so that it looks and works the same either way.
pub fn apply(ctx: &egui::Context) {
    // egui does not count a press longer than 0.8 seconds as a click. A click is also lost when drawing is
    // slow and leaves a gap between press and release, so make it a click however long the press was, as with
    // Windows buttons
    ctx.options_mut(|o| o.input_options.max_click_duration = f64::INFINITY);
    let mut style = (*ctx.style_of(egui::Theme::Light)).clone();
    style.visuals = egui::Visuals::light();
    let v = &mut style.visuals;
    v.panel_fill = KINARI;
    v.window_fill = PAPER;
    v.extreme_bg_color = PAPER;
    v.override_text_color = Some(INK);
    v.selection.bg_fill = AI_TINT;
    v.selection.stroke = egui::Stroke::new(1.0, AI_BLUE);
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, RULE);
    v.hyperlink_color = AI_BLUE;
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    // Stop at the end without bouncing (as in other Windows applications. Even when a position is specified,
    // the bounce pulls it back based on the height of the contents in the previous frame)
    style.spacing.scroll.kinetic.rubber_band = false;
    let style = std::sync::Arc::new(style);
    ctx.set_style_of(egui::Theme::Light, style.clone());
    ctx.set_style_of(egui::Theme::Dark, style);
}
