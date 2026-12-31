//! The font list (search box, names in sections, keyboard selection) and the small window that shows it.
//! Shared by the box on the "Home" tab, the base fonts and the replacements.

use egui::{CornerRadius, Id, Key, Modifiers, Rect, Sense, Stroke, Ui, pos2, vec2};
use pw_export::fonts::Family;
use pw_export::typeset::Typeset;
use pw_i18n::t;
use pw_ui::{theme, widgets};

/// Width of the small window, and the upper limit on its height.
const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 420.0;
const ROW_H: f32 = 30.0;

/// One row of the list.
pub(super) struct Row {
    pub text: String,
    /// Faint text on the right.
    pub note: String,
    /// The current choice.
    pub on: bool,
    /// The font to choose (`None` is "Same as…" or "Automatic").
    pub value: Option<String>,
    /// Names looked at when searching (empty for rows that are always shown).
    pub keys: Vec<String>,
}

impl Row {
    pub fn font(f: &Family, note: String, on: bool) -> Self {
        Self { text: shown(f), note, on, value: Some(f.names[0].clone()), keys: f.names.clone() }
    }
}

/// What is shown on the right for a font without characters for the language of the document.
pub(super) fn note(f: &Family, t: &Typeset) -> String {
    match f.covers(t) {
        true => String::new(),
        false if t.fonts.coverage.is_ascii() => String::new(),
        false if t.language.starts_with("zh") => t!("font-no-chinese"),
        false => t!("font-latin-only"),
    }
}

/// A group with a heading.
pub(super) struct Section {
    pub title: String,
    pub rows: Vec<Row>,
}

/// Name of a font shown on screen (Japanese names on the Japanese screen, and on the Chinese screen, Chinese
/// names for Chinese fonts only).
pub(super) fn shown(f: &Family) -> String {
    let l = pw_i18n::language();
    let own = l.starts_with("ja") || l.starts_with("zh") && f.covers(Typeset::of("zh-Hans"));
    if own { f.name.clone() } else { f.names[0].clone() }
}

/// Turns a name written in the document into the name shown on screen (unchanged if the font is not on this
/// PC).
pub(super) fn shown_name(name: &str) -> String {
    pw_export::fonts::book().family(name).map_or_else(|| name.to_string(), shown)
}

/// "Added fonts" and "Fonts on this PC". `keep` selects what to show, `note` gives the text on the right.
pub(super) fn sections(on: Option<&str>, keep: impl Fn(&Family) -> bool, note: impl Fn(&Family) -> String) -> Vec<Section> {
    let book = pw_export::fonts::book();
    let list = |added: bool| {
        let f = book.families().iter().filter(|f| f.added == added && keep(f));
        let mut rows: Vec<Row> = f.map(|f| Row::font(f, note(f), on.is_some_and(|n| f.is(n)))).collect();
        // In the order of the names shown (English names in the English UI)
        rows.sort_by_cached_key(|r| r.text.to_lowercase());
        rows
    };
    [(t!("font-section-added"), list(true)), (t!("font-section-pc"), list(false))]
        .into_iter()
        .map(|(title, rows)| Section { title, rows })
        .collect()
}

/// State of the list.
#[derive(Default)]
pub(super) struct FontList {
    query: String,
    /// The selected row (its number after filtering).
    sel: Option<usize>,
    drawn: bool,
}

/// What happened in the small window.
pub(super) enum Outcome {
    Pick(Option<String>),
    /// "Add fonts…" at the bottom.
    Footer,
    Close,
}

impl FontList {
    /// Search box and list. Returns the value of the row when one is chosen.
    fn show(&mut self, ui: &mut Ui, height: f32, sections: &[Section]) -> Option<Option<String>> {
        let q = self.query.trim().to_lowercase();
        let hit = |r: &&Row| q.is_empty() || r.keys.is_empty() || r.keys.iter().any(|k| k.to_lowercase().contains(&q));
        let found: Vec<(&str, Vec<&Row>)> =
            sections.iter().map(|s| (s.title.as_str(), s.rows.iter().filter(hit).collect())).filter(|s: &(&str, Vec<&Row>)| !s.1.is_empty()).collect();
        let flat: Vec<&Row> = found.iter().flat_map(|s| s.1.iter().copied()).collect();
        let first_font = flat.iter().position(|r| !r.keys.is_empty());
        let mut moved = !self.drawn;
        let mut sel = self.sel.filter(|s| *s < flat.len()).unwrap_or_else(|| {
            moved = true;
            // Starts at the current choice. After filtering, the first match
            let on = flat.iter().position(|r| r.on).filter(|_| q.is_empty());
            on.or(first_font.filter(|_| !q.is_empty())).unwrap_or(0)
        });
        let (up, down, enter) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        if up {
            sel = sel.saturating_sub(1);
            moved = true;
        }
        if down && sel + 1 < flat.len() {
            sel += 1;
            moved = true;
        }
        self.sel = Some(sel);
        let mut picked = enter.then(|| flat.get(sel).map(|r| r.value.clone())).flatten();

        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            let r = widgets::text_field(ui, ui.available_width(), &mut self.query, &t!("font-search"), &t!("font-search"), false);
            if !self.drawn || !r.has_focus() {
                r.request_focus();
            }
            if r.changed() {
                self.sel = None;
            }
        });
        self.drawn = true;
        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            let mut i = 0;
            for (k, (title, rows)) in found.iter().enumerate() {
                if !title.is_empty() {
                    if k > 0 {
                        ui.add_space(4.0);
                        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                        ui.painter().rect_filled(line, 0.0, theme::RULE);
                    }
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 27.0), Sense::hover());
                    let font = egui::FontId::proportional(13.0);
                    ui.painter().text(pos2(r.left() + 12.0, r.center().y + 3.0), egui::Align2::LEFT_CENTER, title, font, theme::INK_SOFT);
                }
                for row in rows {
                    if line(ui, row, i == sel, moved && i == sel) {
                        picked = Some(row.value.clone());
                    }
                    i += 1;
                }
            }
            if flat.is_empty() || (first_font.is_none() && !q.is_empty()) {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(theme::note(t!("font-none-found")));
                });
            }
            ui.add_space(6.0);
        });
        picked
    }

    /// Shows the small window below `anchor` and above `parent` (the window the field is in). If there is a
    /// `footer`, it goes at the very bottom.
    pub fn popup(&mut self, ctx: &egui::Context, id: &str, parent: egui::LayerId, anchor: Rect, sections: &[Section], footer: Option<&str>) -> Option<Outcome> {
        let first = !self.drawn;
        let screen = ctx.content_rect();
        let at = pos2(anchor.left().min(screen.right() - WIDTH - 8.0).max(4.0), anchor.bottom() + 3.0);
        let room = (screen.bottom() - at.y - 8.0).clamp(160.0, HEIGHT);
        let mut out = None;
        let area = egui::Area::new(Id::unique(id)).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
            theme::apply_dialog(ui.style_mut());
            super::popup::frame(0.0, 8).show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let list_h = room - 48.0 - if footer.is_some() { 41.0 } else { 0.0 };
                if let Some(v) = self.show(ui, list_h, sections) {
                    out = Some(Outcome::Pick(v));
                }
                if let Some(f) = footer {
                    let (line, _) = ui.allocate_exact_size(vec2(WIDTH, 1.0), Sense::hover());
                    ui.painter().rect_filled(line, 0.0, theme::RULE);
                    egui::Frame::new().inner_margin(4.0).show(ui, |ui| {
                        if widgets::button(ui, widgets::ButtonKind::Quiet, f).clicked() {
                            out = Some(Outcome::Footer);
                        }
                    });
                }
            });
        });
        ctx.move_to_top(area.response.layer_id);
        widgets::keep_above(ctx, parent, area.response.layer_id);
        let esc = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let outside = !first
            && ctx.input(|i| {
                let p = i.pointer.interact_pos();
                i.pointer.any_pressed() && p.is_some_and(|q| !area.response.rect.contains(q) && !anchor.contains(q))
            });
        out.or((esc || outside).then_some(Outcome::Close))
    }
}

/// A box that opens the font list when pressed. `list` is its state while open.
pub(super) fn select(
    ui: &mut Ui,
    width: f32,
    shown: &str,
    name: &str,
    list: &mut Option<FontList>,
    sections: impl FnOnce() -> Vec<Section>,
    footer: Option<&str>,
) -> Option<Outcome> {
    let r = widgets::select_face(ui, width, shown, name, list.is_some());
    if r.clicked() {
        *list = if list.is_some() { None } else { Some(FontList::default()) };
    }
    let out = list.as_mut()?.popup(ui.ctx(), "pw-font-select", ui.layer_id(), r.rect, &sections(), footer);
    if out.is_some() {
        *list = None;
        r.request_focus();
    }
    out
}

fn line(ui: &mut Ui, row: &Row, selected: bool, scroll: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    if scroll {
        ui.scroll_to_rect(rect, None);
    }
    if !ui.is_rect_visible(rect) {
        return false;
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, row.on, &row.text));
    let p = ui.painter();
    if row.on {
        p.rect_filled(rect, 0.0, theme::AI_TINT);
    } else if selected || resp.hovered() {
        p.rect_filled(rect, 0.0, theme::KINARI);
    }
    if selected {
        p.rect_stroke(rect.shrink(1.0), CornerRadius::same(4), Stroke::new(1.0, theme::AI_BLUE), egui::StrokeKind::Inside);
    }
    let y = rect.center().y;
    let note = p.layout_no_wrap(row.note.clone(), egui::FontId::proportional(13.0), theme::INK_SOFT);
    let (font, ink) = if row.on { (theme::bold(14.0), theme::AI_DEEP) } else { (egui::FontId::proportional(14.0), theme::INK) };
    let mut job = egui::text::LayoutJob::simple_singleline(row.text.clone(), font, ink);
    let room = rect.width() - 24.0 - note.size().x - if row.note.is_empty() { 0.0 } else { 12.0 };
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(40.0));
    let g = p.layout_job(job);
    p.galley(pos2(rect.left() + 12.0, y - g.size().y / 2.0), g, ink);
    p.galley(pos2(rect.right() - 12.0 - note.size().x, y - note.size().y / 2.0), note, theme::INK_SOFT);
    resp.clicked()
}

type Samples = std::sync::Arc<egui::mutex::Mutex<std::collections::VecDeque<(SampleKey, egui::TextureHandle)>>>;
type SampleKey = (String, u16, String, u32, egui::Color32);

/// Draws `text` in that font (as an image, without adding the font to the UI fonts).
pub(super) fn paint_sample(p: &egui::Painter, font: &pw_export::fonts::Loaded, text: &str, size: f32, at: egui::Pos2) {
    paint_sample_in(p, font, text, size, at, theme::INK, false);
}

/// [`paint_sample`] with a color that can be chosen. With `center`, `at` is the middle of the upper edge.
pub(super) fn paint_sample_in(p: &egui::Painter, font: &pw_export::fonts::Loaded, text: &str, size: f32, at: egui::Pos2, color: egui::Color32, center: bool) {
    let ctx = p.ctx();
    let ppp = ctx.pixels_per_point();
    let px = (size * ppp).round() as u32;
    let key: SampleKey = (font.font.family.clone(), font.font.weight, text.to_string(), px, color);
    let cache: Samples = ctx.data_mut(|d| d.get_temp_mut_or_default::<Samples>(Id::unique("pw-font-samples")).clone());
    let known = cache.lock().iter().find(|x| x.0 == key).map(|x| x.1.clone());
    let Some(tex) = known.or_else(|| {
        let mut s = font.sample(text, px as f32)?;
        for c in s.rgba.as_chunks_mut::<4>().0 {
            *c = color.gamma_multiply_u8(c[3]).to_array();
        }
        let image = egui::ColorImage::from_rgba_premultiplied(s.size, &s.rgba);
        let tex = ctx.load_texture("font sample", image, egui::TextureOptions::NEAREST);
        let mut c = cache.lock();
        // Keep only a few of the fonts viewed earlier
        c.truncate(63);
        c.push_front((key, tex.clone()));
        Some(tex)
    }) else {
        return;
    };
    let snap = |v: f32| (v * ppp).round() / ppp;
    let size = tex.resolution_vec2() / ppp;
    let r = Rect::from_min_size(pos2(snap(at.x - if center { size.x / 2.0 } else { 0.0 }), snap(at.y)), size);
    p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
}
