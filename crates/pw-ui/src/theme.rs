//! Colors (our own).

use egui::Color32;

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
/// Vermilion (logo).
pub const SHU: Color32 = Color32::from_rgb(0xB3, 0x26, 0x1E);
/// Insertion (green).
pub const INSERT_GREEN: Color32 = Color32::from_rgb(0x1F, 0x6B, 0x45);
/// Deletion (red).
pub const DELETE_RED: Color32 = Color32::from_rgb(0x9B, 0x2A, 0x22);

/// Sets the look of egui for the whole application.
pub fn apply(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::light());
    let mut style = (*ctx.global_style()).clone();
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
    ctx.set_global_style(style);
}
