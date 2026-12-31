//! Pictures on the canvas: decoding (on another thread), display, the selection frame with its four corners,
//! and the insertion line.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{Color32, ColorImage, Context, CursorIcon, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use pw_model::{Block, BlockId, Document, ImageData, Picture, Session};

use super::{Canvas, SELECTION};
use crate::picture;

pub(super) const INDIGO: Color32 = Color32::from_rgb(0x2F, 0x43, 0xA3);
const FRAME: Color32 = Color32::from_rgb(0xA8, 0xA3, 0x98);
const NOTE: Color32 = Color32::from_rgb(0x5C, 0x58, 0x50);
/// Color in place of a picture not decoded yet.
const WAITING: Color32 = Color32::from_rgb(0xEE, 0xEC, 0xE7);
/// The corner squares, and the area where they can be pressed.
const HANDLE: f32 = 12.0;
const GRAB: f32 = 24.0;
/// Size kept after decoding (pixels of the long side).
const MAX_SIDE: u32 = 2048;
/// Total size of the textures kept (bytes). Beyond it, those not visible are dropped first.
const BUDGET: usize = 256 << 20;
/// Widths it snaps to, and the range (in units of 0.1 %).
const SNAPS: [i32; 4] = [250, 500, 750, 1000];
const SNAP: i32 = 15;
/// Lower limit on the frame height of a picture that cannot be shown.
const MIN_FRAME: f32 = 84.0;

enum Load {
    Waiting,
    /// The image, and the frame in which it was last drawn.
    Ready(TextureHandle, u64),
    Failed,
}

struct Entry {
    /// Kept so that the number ([`ImageData::key`]) is not reused for other data.
    image: ImageData,
    load: Load,
}

/// Decoded pictures.
pub(super) struct Pictures {
    entries: HashMap<usize, Entry>,
    tx: Sender<(usize, Option<ColorImage>)>,
    rx: Receiver<(usize, Option<ColorImage>)>,
    frame: u64,
    /// Number being decoded (do not run too many at once).
    running: usize,
}

/// Number decoded at the same time.
const WORKERS: usize = 2;

impl Pictures {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self { entries: HashMap::new(), tx, rx, frame: 0, running: 0 }
    }

    /// Receives finished images and drops unused ones.
    fn begin_frame(&mut self, ctx: &Context) {
        self.frame += 1;
        while let Ok((key, made)) = self.rx.try_recv() {
            self.running -= 1;
            if let Some(e) = self.entries.get_mut(&key) {
                e.load = match made {
                    Some(c) => Load::Ready(ctx.load_texture(format!("picture-{key}"), c, egui::TextureOptions::LINEAR), self.frame),
                    None => Load::Failed,
                };
            }
        }
        let mut kept: Vec<(u64, usize, usize)> = self
            .entries
            .iter()
            .filter_map(|(k, e)| match &e.load {
                Load::Ready(t, used) => Some((*used, *k, t.byte_size())),
                _ => None,
            })
            .collect();
        let mut total: usize = kept.iter().map(|k| k.2).sum();
        kept.sort_unstable();
        for (used, key, size) in kept {
            if total <= BUDGET || used + 1 >= self.frame {
                break;
            }
            self.entries.remove(&key);
            total -= size;
        }
    }

    /// The image. If not there yet, requests decoding. `Err(true)` is a picture that cannot be shown,
    /// `Err(false)` one being decoded.
    fn get(&mut self, ctx: &Context, image: &ImageData) -> Result<egui::TextureId, bool> {
        let key = image.key();
        if image.size().is_none() {
            return Err(true);
        }
        if let Some(e) = self.entries.get_mut(&key) {
            return match &mut e.load {
                Load::Ready(t, used) => {
                    *used = self.frame;
                    Ok(t.id())
                }
                Load::Waiting => Err(false),
                Load::Failed => Err(true),
            };
        }
        if self.running >= WORKERS {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
            return Err(false);
        }
        self.running += 1;
        self.entries.insert(key, Entry { image: image.clone(), load: Load::Waiting });
        let (tx, ctx, image) = (self.tx.clone(), ctx.clone(), image.clone());
        std::thread::spawn(move || {
            // Even if decoding panics, report it as "cannot be shown"
            let made = std::panic::catch_unwind(|| pw_image::decode(image.bytes(), Some(MAX_SIDE))).ok().flatten();
            let made = made.map(|p| ColorImage::from_rgba_unmultiplied([p.width as usize, p.height as usize], &p.rgba));
            let _ = tx.send((key, made));
            ctx.request_repaint();
        });
        Err(false)
    }

    /// Whether the picture is known to be undecodable.
    fn is_unshown(&self, image: &ImageData) -> bool {
        image.size().is_none() || self.entries.get(&image.key()).is_some_and(|e| e.image.same(image) && matches!(e.load, Load::Failed))
    }
}

/// State while a corner is being dragged.
#[derive(Clone, Debug)]
pub(super) struct Resize {
    id: BlockId,
    /// Difference in horizontal distance from the center of the picture between it and where the drag began.
    offset: f32,
    center: f32,
    width: u16,
    /// Cancelled with Esc (does nothing else until the button is released).
    cancelled: bool,
}

/// A laid-out picture (text coordinates).
#[derive(Clone, Debug)]
pub(super) struct PictureGeom {
    pub id: BlockId,
    pub rect: Rect,
}

impl Canvas {
    pub(super) fn begin_pictures(&mut self, ctx: &Context) {
        self.pictures.begin_frame(ctx);
    }

    /// How to draw the "!" mark (the caller owns the drawing).
    pub fn set_warn_mark(&mut self, f: fn(&Ui, Rect)) {
        self.warn_mark = Some(f);
    }

    /// The picture currently selected.
    pub fn selected_picture<'a>(&self, doc: &'a Document) -> Option<&'a Block> {
        picture::picture_at(doc, &self.sel)
    }

    /// Rectangle of a picture (screen coordinates).
    pub fn picture_rect(&self, id: &BlockId) -> Option<Rect> {
        self.picture_geoms.iter().find(|g| g.id == *id).map(|g| g.rect.translate(self.origin.to_vec2()))
    }

    /// Whether the picture cannot be shown (including those found out by decoding).
    pub fn is_unshown(&self, p: &Picture) -> bool {
        self.pictures.is_unshown(&p.image)
    }

    /// Previews a width before it is decided (while the number in the bar is being dragged).
    pub fn set_width_preview(&mut self, w: Option<(BlockId, u16)>) {
        self.width_preview = w;
    }

    /// Width while a corner is being dragged (in units of 0.1 %).
    pub fn resizing(&self) -> Option<u16> {
        self.resize.as_ref().filter(|r| !r.cancelled).map(|r| r.width)
    }

    /// The rectangle for the picture (text coordinates).
    pub(super) fn picture_box(&self, id: &BlockId, p: &Picture, left: f32, top: f32, text_w: f32) -> Rect {
        let width = self.resize.as_ref().filter(|r| !r.cancelled && r.id == *id).map(|r| r.width);
        let width = width.or(self.width_preview.as_ref().filter(|w| w.0 == *id).map(|w| w.1)).unwrap_or(p.width);
        let w = text_w * f32::from(width) / 1000.0;
        let mut h = w * p.image.ratio();
        if self.is_unshown(p) {
            h = h.max(MIN_FRAME * self.zoom);
        }
        Rect::from_min_size(pos2(left + (text_w - w) / 2.0, top), vec2(w, h))
    }

    /// The picture at point `p` (text coordinates).
    pub(super) fn picture_hit(&self, p: Pos2) -> Option<&BlockId> {
        self.picture_geoms.iter().find(|g| g.rect.contains(p)).map(|g| &g.id)
    }

    /// If on one of the corners, the picture and whether the corner lies on the rising diagonal.
    fn handle_at(&self, doc: &Document, p: Pos2) -> Option<(BlockId, Rect, bool)> {
        let id = &self.selected_picture(doc)?.id;
        let r = self.picture_geoms.iter().find(|g| g.id == *id)?.rect;
        let on = |c: Pos2| Rect::from_center_size(c, vec2(GRAB, GRAB)).contains(p);
        if on(r.left_top()) || on(r.right_bottom()) {
            Some((id.clone(), r, false))
        } else if on(r.right_top()) || on(r.left_bottom()) {
            Some((id.clone(), r, true))
        } else {
            None
        }
    }

    /// Handles dragging a corner. True if this took the operation. Sets `changed` to true if the document
    /// changed.
    pub(super) fn handle_resize(&mut self, ui: &Ui, resp: &egui::Response, session: &mut Session, text_w: f32, now_ms: u64, changed: &mut bool) -> bool {
        let content = |p: Pos2| p - self.origin.to_vec2();
        if self.resize.is_none() {
            let (origin, now) = ui.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos()));
            let hover = resp.hovered().then_some(now).flatten().and_then(|p| self.handle_at(session.doc(), content(p)));
            if let Some((_, _, up)) = hover {
                ui.ctx().set_cursor_icon(if up { CursorIcon::ResizeNeSw } else { CursorIcon::ResizeNwSe });
            }
            if resp.drag_started()
                && let Some((id, r, up)) = origin.and_then(|p| self.handle_at(session.doc(), content(p)))
            {
                let x = content(origin.expect("上で使った")).x;
                let width = session.doc().block(&id).and_then(|b| b.picture()).map_or(1000, |p| p.width);
                self.resize = Some(Resize { id, offset: r.width() / 2.0 - (x - r.center().x).abs(), center: r.center().x, width, cancelled: false });
                ui.ctx().set_cursor_icon(if up { CursorIcon::ResizeNeSw } else { CursorIcon::ResizeNwSe });
            } else {
                // If a corner was merely pressed, keep the selection
                return hover.is_some() && resp.is_pointer_button_down_on();
            }
        }
        let latest = ui.input(|i| i.pointer.latest_pos()).map(content);
        let escaped = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let Some(r) = &mut self.resize else { return false };
        r.cancelled |= escaped;
        if let Some(p) = latest.filter(|_| !r.cancelled) {
            let half = (p.x - r.center).abs() + r.offset;
            let w = (half * 2.0 / text_w * 100.0).round() as i32 * 10;
            let raw = half * 2.0 / text_w * 1000.0;
            let near = SNAPS.into_iter().find(|s| (raw - *s as f32).abs() <= SNAP as f32);
            r.width = Picture::clamp_width(near.unwrap_or(w).clamp(0, 1000) as u16);
        }
        if resp.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
            let r = self.resize.take().expect("上で確かめた");
            let p = session.doc().block(&r.id).and_then(|b| b.picture()).cloned();
            if let Some(p) = p.filter(|p| !r.cancelled && p.width != r.width)
                && let Ok(s) = picture::set(session, &self.sel, &r.id, Picture { width: r.width, ..p }, now_ms)
            {
                self.sel = s;
                *changed = true;
            }
        }
        ui.ctx().request_repaint();
        true
    }

    /// Draws the visible pictures. `selected` tells whether the picture is in the selected range.
    pub(super) fn paint_pictures(&mut self, ui: &Ui, doc: &Document, vp: Rect, selected: impl Fn(&BlockId) -> bool) {
        let o = self.origin.to_vec2();
        let painter = ui.painter_at(ui.clip_rect());
        for g in self.picture_geoms.clone() {
            // Decode a little ahead
            if g.rect.bottom() < vp.top() - vp.height() || g.rect.top() > vp.bottom() + vp.height() {
                continue;
            }
            let Some(p) = doc.block(&g.id).and_then(|b| b.picture()) else { continue };
            let r = g.rect.translate(o);
            match self.pictures.get(ui.ctx(), &p.image) {
                Ok(t) => {
                    painter.image(t, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                Err(false) => {
                    painter.rect_filled(r, 0.0, WAITING);
                }
                Err(true) => self.paint_unshown(ui, &painter, r, p.image.name()),
            }
            if selected(&g.id) {
                painter.rect_filled(r, 0.0, SELECTION.gamma_multiply(0.5));
            }
        }
        // Frame and corners of the selected picture
        let Some(r) = self.selected_picture(doc).and_then(|b| self.picture_rect(&b.id)) else { return };
        if self.composition.block.is_some() {
            return;
        }
        painter.rect_stroke(r, 0.0, Stroke::new(2.0, INDIGO), StrokeKind::Middle);
        for c in [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()] {
            let h = Rect::from_center_size(c, vec2(HANDLE, HANDLE));
            painter.rect_filled(h, 2.0, Color32::WHITE);
            painter.rect_stroke(h, 2.0, Stroke::new(2.0, INDIGO), StrokeKind::Inside);
        }
        if let Some(w) = self.resizing() {
            let t = pw_i18n::t!("picture-size", percent = u32::from(w).div_ceil(10));
            pill(&painter, ui.clip_rect(), ui.input(|i| i.pointer.latest_pos()).unwrap_or(r.right_bottom()) + vec2(14.0, 14.0), &t);
        }
    }

    fn paint_unshown(&self, ui: &Ui, painter: &Painter, r: Rect, name: &str) {
        let z = self.zoom;
        painter.rect_filled(r, 0.0, Color32::from_rgb(0xF4, 0xF2, 0xEE));
        let c = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        painter.extend(egui::Shape::dashed_line(&c, Stroke::new(1.0, FRAME), 4.0, 3.0));
        let painter = painter.with_clip_rect(r.shrink(2.0).intersect(ui.clip_rect()));
        let line = |t: String, size: f32, color| {
            let mut job = egui::text::LayoutJob::simple(t, FontId::proportional(size * z), color, (r.width() - 24.0 * z).max(20.0));
            job.halign = egui::Align::Center;
            painter.layout_job(job)
        };
        let lines = [
            line(pw_i18n::tr("picture-unshown"), 14.0, super::INK),
            line(name.to_string(), 12.0, NOTE),
            line(pw_i18n::tr("picture-unshown-kept"), 12.0, NOTE),
        ];
        let mark = 20.0 * z;
        let gap = 4.0 * z;
        let shown_mark = self.warn_mark.filter(|_| r.height() > lines.iter().map(|l| l.size().y + gap).sum::<f32>() + mark);
        let h = lines.iter().map(|l| l.size().y + gap).sum::<f32>() + if shown_mark.is_some() { mark } else { 0.0 };
        let mut y = r.center().y - h / 2.0;
        if let Some(f) = shown_mark {
            f(ui, Rect::from_center_size(pos2(r.center().x, y + mark / 2.0 - gap / 2.0), vec2(16.0, 16.0) * z));
            y += mark;
        }
        for l in lines {
            let step = l.size().y + gap;
            painter.galley(pos2(r.center().x, y), l, NOTE);
            y += step;
        }
    }

    /// The gap between paragraphs closest to point `p` (screen coordinates): the preceding paragraph (`None`
    /// for the start of the document) and the height of the line (text coordinates).
    fn gap_at(&self, doc: &Document, p: Pos2) -> Option<(Option<BlockId>, f32)> {
        let y = p.y - self.origin.y;
        // List paragraphs and tables from top to bottom
        let mut units: Vec<(f32, f32, BlockId)> = Vec::new();
        for t in &self.tables {
            let last = t.cells.iter().map(|c| c.2.end).max()?;
            units.push((t.rect.top(), t.rect.bottom(), doc.blocks().get(last - 1)?.id.clone()));
        }
        for (i, g) in self.geom.iter().enumerate() {
            if doc.blocks().get(i).is_some_and(|b| b.kind().cell().is_none()) {
                units.push((g.top, g.top + g.height, g.id.clone()));
            }
        }
        units.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut gaps = vec![(None, units.first()?.0 - 6.0)];
        for (i, u) in units.iter().enumerate() {
            let next = units.get(i + 1).map_or(u.1 + 12.0, |n| n.0);
            gaps.push((Some(u.2.clone()), (u.1 + next) / 2.0));
        }
        gaps.into_iter().min_by(|a, b| (a.1 - y).abs().total_cmp(&(b.1 - y).abs()))
    }

    /// Where something goes when dropped at screen point `p`. `None` if outside the canvas.
    pub fn drop_place(&self, doc: &Document, p: Pos2) -> Option<picture::Place> {
        self.view.contains(p).then(|| self.gap_at(doc, p)).flatten().map(|g| picture::Place::After(g.0))
    }

    /// Shows a line at the insertion point while something is being dragged (pass it every frame).
    pub fn set_drop(&mut self, at: Option<Pos2>) {
        self.dropping = at;
    }

    pub(super) fn paint_drop(&self, ui: &Ui, doc: &Document, left: f32, width: f32) {
        let Some(p) = self.dropping.filter(|p| self.view.contains(*p)) else { return };
        let Some((_, y)) = self.gap_at(doc, p) else { return };
        let painter = ui.painter_at(ui.clip_rect());
        let a = self.origin + vec2(left, y);
        painter.rect_filled(Rect::from_min_size(a - vec2(0.0, 1.5), vec2(width, 3.0)), 1.5, INDIGO);
        pill(&painter, ui.clip_rect(), p + vec2(18.0, 18.0), &pw_i18n::tr("picture-drop-here"));
    }
}

/// Short text shown near the pointer.
fn pill(painter: &Painter, clip: Rect, at: Pos2, t: &str) {
    let g = painter.layout_no_wrap(t.to_string(), FontId::proportional(13.0), super::INK);
    let size = g.size() + vec2(16.0, 8.0);
    let max = clip.right_bottom() - size;
    let r = Rect::from_min_size(pos2(at.x.min(max.x), at.y.min(max.y)), size);
    painter.add(egui::Shadow { offset: [0, 3], blur: 10, spread: 0, color: super::INK.gamma_multiply(0.2) }.as_shape(r, 5.0));
    painter.rect(r, 5.0, Color32::WHITE, Stroke::new(1.0, Color32::from_rgb(0xC9, 0xC5, 0xBB)), StrokeKind::Inside);
    painter.galley(r.min + vec2(8.0, 4.0), g, super::INK);
}
