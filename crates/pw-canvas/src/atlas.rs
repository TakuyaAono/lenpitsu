//! Glyph atlas: collects glyphs rasterized with swash in one texture and draws them with egui triangles.
//!
//! The standard text drawing of egui is not used (so that shaping and font fallback of the text can be left
//! to parley). Glyphs are placed on whole physical pixels (enough for Japanese body text).

use std::collections::HashMap;

use egui::{Color32, ColorImage, Mesh, Pos2, Rect, TextureHandle, TextureOptions, pos2, vec2};
use parley::FontData;
use swash::FontRef;
use swash::scale::image::Content;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Angle, Format, Transform};

const ATLAS: usize = 2048;
const PAD: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct GlyphKey {
    font: u64,
    index: u32,
    glyph: u32,
    /// Size in physical pixels (in units of 1/4 px).
    size_q: u32,
    synth: Synth,
    /// The weight and so on of a variable font (`coords` combined into one value; 0 for the default).
    coords: u64,
}

/// Request to make bold or italic by transforming glyphs when the face lacks them (made from `Synthesis` of
/// parley).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Synth {
    /// Slant angle (degrees). 0 means no slant.
    pub skew_deg: i8,
    /// Embolden.
    pub embolden: bool,
    /// Shrinks horizontally (a percentage. 0 does not shrink).
    pub squeeze: u8,
}

impl Synth {
    pub fn of(run: &parley::Run<'_, Color32>) -> Self {
        let s = run.synthesis();
        Self {
            skew_deg: s.skew().map(|d| d.round() as i8).unwrap_or(0),
            embolden: s.embolden() || thin(run),
            squeeze: 0,
        }
    }
}

/// Whether bold was requested but a face that is not bold was chosen (judged the same way as the layout).
/// parley considers a face of weight 500 (BIZ UDMincho of Windows) sufficient for bold and does not embolden
/// it.
fn thin(run: &parley::Run<'_, Color32>) -> bool {
    if run.font_attrs().weight.value() < 600.0 {
        return false;
    }
    let font = run.font();
    FontRef::from_index(font.data.data(), font.index as usize)
        .is_some_and(|f| f.variations().next().is_none() && f.attributes().weight().0 < 600)
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    /// Position in the atlas (texels).
    x: u16,
    y: u16,
    w: u16,
    h: u16,
    /// Position from the origin (physical pixels; top is positive upwards).
    left: i32,
    top: i32,
    /// Color glyph (emoji).
    color: bool,
}

/// The glyph atlas.
pub struct GlyphAtlas {
    tex: Option<TextureHandle>,
    map: HashMap<GlyphKey, Option<Entry>>,
    scale: ScaleContext,
    cur_x: usize,
    cur_y: usize,
    row_h: usize,
    full: bool,
    /// It was emptied at the start of this frame.
    cleared: bool,
}

impl Default for GlyphAtlas {
    fn default() -> Self {
        Self::new()
    }
}

impl GlyphAtlas {
    pub fn new() -> Self {
        Self {
            tex: None,
            map: HashMap::new(),
            scale: ScaleContext::new(),
            cur_x: 0,
            cur_y: 0,
            row_h: 0,
            full: false,
            cleared: false,
        }
    }

    /// Call at the start of a frame. Empties the atlas if it filled up in the previous frame.
    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        if self.tex.is_none() {
            self.tex = Some(ctx.load_texture(
                "pw-canvas-glyphs",
                ColorImage::filled([ATLAS, ATLAS], Color32::TRANSPARENT),
                TextureOptions::LINEAR,
            ));
        }
        self.cleared = self.full;
        if self.full {
            self.map.clear();
            self.cur_x = 0;
            self.cur_y = 0;
            self.row_h = 0;
            self.full = false;
        }
    }

    /// Some characters could not be drawn because they did not fit. Emptying it and drawing again makes them
    /// fit (if it was only just emptied, drawing again gives the same result).
    pub fn wants_again(&self) -> bool {
        self.full && !self.cleared
    }

    pub fn texture_id(&self) -> Option<egui::TextureId> {
        self.tex.as_ref().map(|t| t.id())
    }

    /// Adds one glyph to the mesh. `origin` is the origin of the glyph (on the baseline, logical
    /// coordinates), `ppp` the physical pixels per logical unit, `size_px` the character size in physical
    /// pixels. `coords` holds the weight and so on of a variable font (empty for ordinary fonts).
    #[allow(clippy::too_many_arguments, reason = "字形 1 つの描画に要る値をそのまま受ける")]
    pub fn add_glyph(
        &mut self,
        mesh: &mut Mesh,
        font: &FontData,
        coords: &[i16],
        glyph: u32,
        size_px: f32,
        synth: Synth,
        origin: Pos2,
        ppp: f32,
        color: Color32,
    ) {
        let key = GlyphKey {
            font: font.data.id(),
            index: font.index,
            glyph,
            size_q: (size_px * 4.0).round() as u32,
            synth,
            coords: coords.iter().fold(0, |h: u64, c| (h ^ u64::from(*c as u16)).wrapping_mul(0x0100_0000_01b3).rotate_left(17)),
        };
        let e = match self.map.get(&key) {
            Some(e) => *e,
            None => {
                let e = self.rasterize(font, coords, glyph, key.size_q as f32 / 4.0, synth);
                self.map.insert(key, e);
                e
            }
        };
        let Some(e) = e else { return };
        let ox = (origin.x * ppp).round();
        let oy = (origin.y * ppp).round();
        let min = pos2((ox + e.left as f32) / ppp, (oy - e.top as f32) / ppp);
        let rect = Rect::from_min_size(min, vec2(e.w as f32 / ppp, e.h as f32 / ppp));
        let uv = Rect::from_min_size(
            pos2(e.x as f32 / ATLAS as f32, e.y as f32 / ATLAS as f32),
            vec2(e.w as f32 / ATLAS as f32, e.h as f32 / ATLAS as f32),
        );
        let c = if e.color {
            Color32::WHITE.gamma_multiply(color.a() as f32 / 255.0)
        } else {
            color
        };
        mesh.add_rect_with_uv(rect, uv, c);
    }

    fn image(&mut self, font: &FontData, coords: &[i16], glyph: u32, size_px: f32, synth: Synth) -> Option<swash::scale::image::Image> {
        let fref = FontRef::from_index(font.data.data(), font.index as usize)?;
        let mut scaler = self.scale.builder(fref).size(size_px).hint(false).normalized_coords(coords).build();
        let sources = [
            Source::ColorOutline(0),
            Source::ColorBitmap(StrikeWith::BestFit),
            Source::Outline,
        ];
        let mut render = Render::new(&sources);
        render.format(Format::Alpha);
        if synth.skew_deg != 0 {
            render.transform(Some(Transform::skew(
                Angle::from_degrees(synth.skew_deg as f32),
                Angle::from_degrees(0.0),
            )));
        }
        if synth.squeeze != 0 {
            render.transform(Some(Transform::scale(f32::from(synth.squeeze) / 100.0, 1.0)));
        }
        if synth.embolden {
            render.embolden(size_px / 40.0);
        }
        render.render(&mut scaler, glyph as u16)
    }

    /// The total darkness of a glyph (to compare weights in tests).
    #[cfg(test)]
    pub(crate) fn ink(&mut self, font: &FontData, coords: &[i16], glyph: u32, size_px: f32, synth: Synth) -> f32 {
        self.image(font, coords, glyph, size_px, synth).unwrap().data.iter().map(|a| f32::from(*a)).sum()
    }

    fn rasterize(&mut self, font: &FontData, coords: &[i16], glyph: u32, size_px: f32, synth: Synth) -> Option<Entry> {
        let img = self.image(font, coords, glyph, size_px, synth)?;
        let (w, h) = (img.placement.width as usize, img.placement.height as usize);
        if w == 0 || h == 0 {
            return None;
        }
        // Find a place (shelf packing)
        if self.cur_x + w + PAD > ATLAS {
            self.cur_x = 0;
            self.cur_y += self.row_h + PAD;
            self.row_h = 0;
        }
        if self.cur_y + h + PAD > ATLAS || w + PAD > ATLAS {
            self.full = true;
            return None;
        }
        let (x, y) = (self.cur_x, self.cur_y);
        self.cur_x += w + PAD;
        self.row_h = self.row_h.max(h);
        let color = img.content == Content::Color;
        let pixels: Vec<Color32> = match img.content {
            Content::Mask => img
                .data
                .iter()
                .map(|&a| Color32::from_white_alpha(a))
                .collect(),
            Content::SubpixelMask => img
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| Color32::from_white_alpha(p[3]))
                .collect(),
            Content::Color => img
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
                .collect(),
        };
        if let Some(t) = &mut self.tex {
            t.set_partial([x, y], ColorImage::new([w, h], pixels), TextureOptions::LINEAR);
        }
        Some(Entry {
            x: x as u16,
            y: y as u16,
            w: w as u16,
            h: h as u16,
            left: img.placement.left,
            top: img.placement.top,
            color,
        })
    }
}
