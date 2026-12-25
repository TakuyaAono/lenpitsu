//! Command icons. The drawings are in `docs/screens/icons/icons.json`.
//!
//! The 24×24 line drawings are rendered once for the pixel size of the screen and reused. For commands
//! without a drawing, an empty rounded frame is shown.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use egui::{Color32, Id, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, pos2, vec2};
use pw_core::command::CommandId;
use serde::Deserialize;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Transform};

use crate::theme;

/// Size of the coordinates of the drawings.
const GRID: f32 = 24.0;

#[derive(Deserialize)]
struct Icon {
    parts: Vec<Part>,
}

#[derive(Deserialize)]
struct Part {
    color: Ink,
    kind: Kind,
    /// Factor for the thickness of lines.
    #[serde(default = "one")]
    weight: f32,
    d: String,
}

fn one() -> f32 {
    1.0
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Ink {
    Main,
    Accent,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Stroke,
    Fill,
}

static ICONS: LazyLock<HashMap<String, Icon>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../docs/screens/icons/icons.json")).expect("icons.json の形")
});

/// Whether there is a drawing.
pub fn has_icon(cmd: CommandId) -> bool {
    ICONS.contains_key(cmd.0)
}

/// Reads `d` (only M, L, C, Q and Z in absolute coordinates).
fn parse(d: &str) -> Option<Path> {
    let mut b = PathBuilder::new();
    let mut rest = d.trim_start();
    while let Some(op) = rest.chars().next() {
        rest = &rest[op.len_utf8()..];
        let end = rest.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(rest.len());
        let v: Vec<f32> = rest[..end]
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        rest = &rest[end..];
        let step = match op {
            'M' | 'L' => 2,
            'Q' => 4,
            'C' => 6,
            'Z' if v.is_empty() => {
                b.close();
                continue;
            }
            _ => return None,
        };
        if v.is_empty() || !v.len().is_multiple_of(step) {
            return None;
        }
        for (i, p) in v.chunks(step).enumerate() {
            match op {
                'M' if i == 0 => b.move_to(p[0], p[1]),
                'M' | 'L' => b.line_to(p[0], p[1]),
                'Q' => b.quad_to(p[0], p[1], p[2], p[3]),
                _ => b.cubic_to(p[0], p[1], p[2], p[3], p[4], p[5]),
            }
        }
    }
    b.finish()
}

/// Renders an image with a side of `px` pixels. `points` is the size on screen (decides the thickness of
/// lines).
fn render(icon: &Icon, px: u32, points: f32, enabled: bool) -> Option<Pixmap> {
    let mut map = Pixmap::new(px, px)?;
    let k = px as f32 / GRID;
    // Small drawings get slightly thicker lines (1.8 at 18, 1.55 at 28)
    let line = if points < 23.0 { 1.8 } else { 1.55 };
    for part in &icon.parts {
        let c = match (enabled, part.color) {
            (false, _) => theme::ICON_DISABLED,
            (_, Ink::Main) => theme::INK,
            (_, Ink::Accent) => theme::AI_BLUE,
        };
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.set_color_rgba8(c.r(), c.g(), c.b(), 255);
        let path = parse(&part.d)?;
        let at = Transform::from_scale(k, k);
        match part.kind {
            Kind::Fill => map.fill_path(&path, &paint, FillRule::Winding, at, None),
            Kind::Stroke => {
                let stroke = tiny_skia::Stroke {
                    width: line * part.weight,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..tiny_skia::Stroke::default()
                };
                map.stroke_path(&path, &paint, &stroke, at, None);
            }
        }
    }
    Some(map)
}

type Cache = Arc<egui::mutex::Mutex<HashMap<(&'static str, u32, bool), TextureHandle>>>;

/// Draws an icon. In a single color when unavailable.
pub fn paint(p: &egui::Painter, rect: Rect, cmd: CommandId, enabled: bool) {
    if !p.clip_rect().intersects(rect) {
        return;
    }
    let ctx = p.ctx();
    let Some(icon) = ICONS.get(cmd.0) else {
        // Commands waiting for a drawing (placeholder)
        let color = if enabled { theme::ICON_RULE } else { theme::RULE_STRONG };
        p.rect_stroke(rect.shrink(2.0), 4.0, Stroke::new(1.2, color), StrokeKind::Inside);
        return;
    };
    let ppp = ctx.pixels_per_point();
    let px = (rect.width() * ppp).round().max(1.0) as u32;
    let cache: Cache = ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(Id::unique("pw-command-icons")).clone());
    let key = (cmd.0, px, enabled);
    let known = cache.lock().get(&key).map(TextureHandle::id);
    let tex = known.or_else(|| {
        let map = render(icon, px, rect.width(), enabled)?;
        let size = [px as usize; 2];
        let image = egui::ColorImage::from_rgba_premultiplied(size, map.data());
        let t = ctx.load_texture(format!("icon {} {px}", cmd.0), image, TextureOptions::NEAREST);
        let id = t.id();
        cache.lock().insert(key, t);
        Some(id)
    });
    if let Some(tex) = tex {
        // Align to pixel boundaries (otherwise the lines blur)
        let snap = |v: f32| (v * ppp).round() / ppp;
        let at = Rect::from_min_size(pos2(snap(rect.left()), snap(rect.top())), vec2(px as f32, px as f32) / ppp);
        p.image(tex, at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_core::command::COMMANDS;

    /// Commands waiting for a drawing.
    const WAITING: &[&str] = &["file.keep_version"];

    #[test]
    fn every_command_has_an_icon() {
        let missing: Vec<&str> = COMMANDS.iter().filter(|c| !has_icon(c.id)).map(|c| c.id.0).collect();
        assert_eq!(missing, WAITING, "絵のないコマンド（左）と、待っているもの（右）が違う");
        let ids: Vec<&str> = COMMANDS.iter().map(|c| c.id.0).collect();
        let unknown: Vec<&String> = ICONS.keys().filter(|k| !ids.contains(&k.as_str())).collect();
        assert!(unknown.is_empty(), "コマンドのない絵: {unknown:?}");
    }

    /// Every drawing can be read, is not empty, and stays within 24×24.
    #[test]
    fn every_icon_draws_inside_the_box() {
        for (id, icon) in ICONS.iter() {
            for (points, scale) in [(18.0, 1.0), (18.0, 1.5), (28.0, 1.0), (28.0, 1.5)] {
                let map = render(icon, (points * scale) as u32, points, true).unwrap_or_else(|| panic!("{id} を描けない"));
                assert!(map.pixels().iter().any(|p| p.alpha() > 120), "{id} が空");
            }
            for part in &icon.parts {
                let b = parse(&part.d).unwrap().bounds();
                assert!(b.left() >= 0.0 && b.top() >= 0.0 && b.right() <= GRID && b.bottom() <= GRID, "{id}: {b:?}");
            }
        }
    }

    #[test]
    fn only_the_agreed_path_commands_are_read() {
        assert!(parse("M1 2L3 4Q5 6 7 8C1 2 3 4 5 6Z").is_some());
        for bad in ["m1 2l3 4", "M1 2A3 4 5", "M1", "M1 x"] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }
}
