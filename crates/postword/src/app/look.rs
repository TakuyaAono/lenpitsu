//! The list of themes and the list of color sets (under the ribbon), and "Styles" on the right
//! (`docs/screens/dialogs/{Look,LookStyles,LookThemes,LookStates}.dc.html`).
//!
//! Pressing any of them shows it in the text at once. What is tried in a row is gathered into one undo, by
//! taking back the change before and then changing it.

use egui::{Color32, CornerRadius, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use pw_canvas::edit;
use pw_export::typeset::Typeset;
use pw_i18n::t;
use pw_model::{BaseFonts, BlockKind, BodyText, Colors, Look, Mode, Op, Tone};
use pw_ui::widgets::{self, ButtonKind, Icon};
use pw_ui::theme;

use super::App;
use super::font_list::{self, FontList, Outcome, Row, Section};
use super::popup::frame;

/// The names of the kinds of styles (text, large, medium and small headings). The numbers are the same as in
/// [`Look::restyled`].
pub(super) const KINDS: [&str; 4] = ["cmd-home-style_body", "cmd-home-heading1", "cmd-home-heading2", "cmd-home-heading3"];
/// The size of the sample of a theme, its spacing, and the size of its body text.
const TILE: egui::Vec2 = vec2(168.0, 150.0);
const TILE_GAP: egui::Vec2 = vec2(28.0, 16.0);
const SAMPLE: f32 = 11.0;
/// The width of the item names in "Styles".
const NAME_W: f32 = 84.0;
/// The narrowest width of the "Adjust styles" panel.
pub(super) const PANEL_MIN: f32 = 320.0;

/// What decides the look.
#[derive(Clone, PartialEq)]
struct Shape {
    look: Option<Look>,
    text: Option<BodyText>,
    fonts: BaseFonts,
}

/// A change being tried in a row.
struct Trial {
    /// Before trying.
    base: Shape,
    /// The change that was put in (the number of the transaction, and the version and the form of the
    /// document then). The form is looked at too because the document settings do not advance the version.
    done: Option<((u64, u64), Shape)>,
}

/// The list under the ribbon.
pub(super) struct LookList {
    themes: bool,
    button: Option<Rect>,
    opened: bool,
    trial: Trial,
}

/// "Styles" on the right.
pub(super) struct StylePanel {
    /// The number in [`KINDS`].
    kind: usize,
    list: Option<FontList>,
    /// The field being changed in a row.
    trial: Option<(Field, Trial)>,
    /// The ratio of the line spacing to the size of the text. Kept when only the size is changed.
    ratio: Option<f32>,
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Font,
    Size(usize),
    Pitch,
    Gap,
    Bold(usize),
    Color(usize),
    Before(usize),
    After(usize),
    Center(usize),
    Reset,
}

/// The text size of "Large print" has no effect on manuscript paper, but it is kept for going back to
/// horizontal writing.
const LARGE: BodyText = BodyText { size: 140, pitch: 245 };

fn color32([r, g, b]: [u8; 3]) -> Color32 {
    // Black in the writing view is the color of the text
    if [r, g, b] == [0; 3] { theme::INK } else { Color32::from_rgb(r, g, b) }
}

/// The name of a theme. One added in a later version is shown by its recorded name.
pub(super) fn theme_name(l: &Look) -> String {
    if Look::THEMES.contains(&l.theme.as_str()) { pw_i18n::tr(&format!("look-theme-{}", l.theme)) } else { l.theme.clone() }
}

fn color_key(name: &str) -> String {
    if name == "black" { "look-black-only".into() } else { format!("look-{name}") }
}

pub(super) fn color_name(l: &Look) -> String {
    let n = l.colors.name.as_str();
    if Colors::NAMES.contains(&n) { pw_i18n::tr(&color_key(n)) } else { n.to_string() }
}

fn tone_name(t: Tone) -> String {
    match t {
        Tone::Black => t!("look-color-none"),
        Tone::Dark => t!("look-color-dark"),
        Tone::Light => t!("look-color-light"),
    }
}

/// The numbers of a scale (%) and of characters (in steps of 0.1).
fn times(v: u16) -> String {
    let s = format!("{:.2}", f32::from(v) / 100.0);
    s.strip_suffix('0').map_or(s.clone(), str::to_string)
}

fn chars(v: u16) -> String {
    format!("{:.1}", f32::from(v) / 10.0)
}

/// The form in one line (shown among the different settings in the version history).
pub(super) fn shape_text(l: &Look, which: usize) -> String {
    let space = |name: String, v: u16| format!("{name} {} {}", chars(v), t!("look-chars"));
    let Some(i) = which.checked_sub(1) else { return space(t!("look-paragraph-gap"), l.gap) };
    let h = l.heads[i];
    let mut v = vec![format!("{} {}", times(h.size), t!("look-times")), if h.bold { t!("look-bold") } else { t!("look-regular") }];
    if !l.colors.is_black() {
        v.push(tone_name(h.color));
    }
    v.push(space(t!("look-before"), h.before));
    v.push(space(t!("look-after"), h.after));
    if h.center {
        v.push(t!("look-center"));
    }
    v.join(&t!("list-separator"))
}

impl App {
    fn shape(&self) -> Shape {
        let d = self.session.doc();
        Shape { look: d.look.clone(), text: d.body_text, fonts: d.fonts.clone() }
    }

    fn trial(&self) -> Trial {
        Trial { base: self.shape(), done: None }
    }

    fn stamp(&self) -> Option<(u64, u64)> {
        Some((self.session.last_seq()?, self.session.doc().rev()))
    }

    /// If another change went in while trying (such as automatic approval of AI, or Ctrl+Z), starts again
    /// from the current form.
    fn refresh_trial(&self, t: &mut Trial) {
        let ours = match &t.done {
            Some((at, shape)) => self.stamp() == Some(*at) && *shape == self.shape(),
            None => t.base == self.shape(),
        };
        if !ours {
            *t = self.trial();
        }
    }

    /// Changes the look to `to`. Call [`App::refresh_trial`] first.
    fn try_shape(&mut self, t: &mut Trial, to: Shape) {
        if self.shape() == to {
            return;
        }
        if t.done.take().is_some() {
            self.session.take_back();
        }
        let now = self.shape();
        let mut ops = Vec::new();
        if now.look != to.look {
            ops.push(Op::SetLook { before: now.look, after: to.look });
        }
        if now.text != to.text {
            ops.push(Op::SetBodyText { before: now.text, after: to.text });
        }
        if now.fonts != to.fonts {
            ops.push(Op::SetFonts { before: now.fonts, after: to.fonts });
        }
        if ops.is_empty() {
            return;
        }
        let (sel, at) = (self.canvas.selection().clone(), self.now_ms());
        match edit::apply_ops(&mut self.session, &sel, ops, at) {
            Ok(_) => t.done = self.stamp().map(|at| (at, self.shape())),
            Err(e) => self.notify(e.to_string()),
        }
    }

    pub(super) fn look_list_shown(&self, themes: bool) -> bool {
        self.look_list.as_ref().is_some_and(|l| l.themes == themes)
    }

    /// "Choose a theme" and "Color set". Pressing again closes it.
    pub(super) fn toggle_look_list(&mut self, themes: bool, ctx: &egui::Context) {
        let button = pw_ui::ribbon::take_clicked_rect(ctx);
        let same = self.look_list_shown(themes);
        self.close_look_list();
        if !same {
            self.look_list = Some(LookList { themes, button, opened: true, trial: self.trial() });
        }
    }

    /// Closes the list. If styles changed by hand became the form of the theme, tells how to get them back.
    pub(super) fn close_look_list(&mut self) {
        let Some(l) = self.look_list.take() else { return };
        let was = l.trial.base.look.as_ref().is_some_and(|b| (0..KINDS.len()).any(|i| b.restyled(i)));
        if l.themes && was && l.trial.done.as_ref().is_some_and(|d| Some(d.0) == self.stamp()) {
            let name = theme_name(&self.session.doc().look.clone().unwrap_or_default());
            self.notify(t!("look-theme-replaced", name = name));
        }
    }

    pub(super) fn look_list_window(&mut self, ctx: &egui::Context) {
        let Some(mut l) = self.look_list.take() else { return };
        let opened = std::mem::take(&mut l.opened);
        let at = l.button.map_or(pos2(10.0, 150.0), |r| pos2((r.left() - 6.0).max(4.0), r.bottom() + 5.0));
        let name = if l.themes { t!("look-theme") } else { t!("look-colors") };
        let now = self.session.doc().look.clone().unwrap_or_default();
        let screen = ctx.content_rect();
        let room = (screen.bottom() - at.y - 8.0).max(160.0);
        let mut picked = None;
        let area = egui::Area::new(Id::unique("pw-look-list")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).default_height(room).show(ctx, |ui| {
            theme::apply_dialog(ui.style_mut());
            // Puts part of the margin of the frame on the side of the scrolled contents, so that the frame of
            // the selected sample is not cut
            let (margin, inner) = if l.themes { (8.0, 8) } else { (4.0, 4) };
            frame(margin, theme::DIALOG_RADIUS).show(ui, |ui| {
                // Scrolls vertically in a low window. The bar is always shown, so that it is clear that there
                // is more
                ui.spacing_mut().scroll.dormant_handle_opacity = 0.6;
                egui::ScrollArea::vertical().max_height(room - margin * 2.0 - 2.0).show(ui, |ui| {
                    egui::Frame::new().inner_margin(inner).show(ui, |ui| {
                        picked = if l.themes { self.theme_tiles(ui, &now, opened, screen.width()) } else { color_rows(ui, &now, opened) };
                    });
                });
            });
        });
        ctx.accesskit_node_builder(area.response.id, |n| {
            n.set_role(egui::accesskit::Role::Dialog);
            n.set_label(name.clone());
        });
        if let Some(i) = picked {
            self.refresh_trial(&mut l.trial);
            let to = if l.themes { with_theme(&l.trial.base, Look::THEMES[i]) } else { with_colors(&l.trial.base, Colors::NAMES[i]) };
            self.try_shape(&mut l.trial, to);
            ctx.request_repaint();
        }
        let esc = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let outside = !opened && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !area.response.rect.contains(q)));
        // When the button is pressed again, the button side closes it
        let on_button = l.button.is_some_and(|r| ctx.input(|i| i.pointer.interact_pos().is_some_and(|q| r.contains(q))));
        self.look_list = Some(l);
        if esc || (outside && !on_button) {
            self.close_look_list();
            self.canvas.focus();
            ctx.request_repaint();
        }
    }

    /// The five themes. Returns the number that was pressed.
    fn theme_tiles(&self, ui: &mut Ui, now: &Look, opened: bool, screen: f32) -> Option<usize> {
        let mut picked = None;
        // If the window is narrow, uses 2 columns
        let cols = if screen < 620.0 { 2 } else { 3 };
        ui.set_width(TILE.x * cols as f32 + TILE_GAP.x * (cols - 1) as f32);
        ui.spacing_mut().item_spacing = TILE_GAP;
        let texts = sample(Typeset::of_doc(self.session.doc()));
        for (r, row) in Look::THEMES.chunks(cols).enumerate() {
            ui.horizontal_top(|ui| {
                for (c, theme) in row.iter().enumerate() {
                    let i = r * cols + c;
                    let on = now.theme == *theme;
                    let resp = self.theme_tile(ui, theme, on, &texts);
                    if opened && (on || i == 0 && !Look::THEMES.contains(&now.theme.as_str())) {
                        resp.request_focus();
                    }
                    if resp.clicked() {
                        picked = Some(i);
                    }
                }
            });
        }
        let note = if self.session.doc().mode == Mode::Genko { t!("look-genko-note") } else { t!("look-theme-note") };
        ui.add(egui::Label::new(theme::note(note)).wrap());
        picked
    }

    fn theme_tile(&self, ui: &mut Ui, name: &str, on: bool, texts: &[String; 4]) -> egui::Response {
        let title = pw_i18n::tr(&format!("look-theme-{name}"));
        let note = pw_i18n::tr(&format!("look-theme-{name}.note"));
        let note = ui.painter().layout(note, egui::FontId::proportional(13.0), theme::INK_SOFT, TILE.x);
        let label = ui.painter().layout_no_wrap(title.clone(), theme::bold(14.0), if on { theme::AI_DEEP } else { theme::INK });
        let size = vec2(TILE.x, TILE.y + 6.0 + label.size().y + 2.0 + note.size().y);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        resp.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, on, &title));
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let tile = Rect::from_min_size(rect.min, TILE);
        let edge = if on { Stroke::new(2.0, theme::AI_BLUE) } else { Stroke::new(1.0, if resp.hovered() { theme::AI_BLUE } else { theme::RULE_STRONG }) };
        ui.painter().rect(tile, CornerRadius::same(theme::RADIUS), theme::PAPER, edge, StrokeKind::Inside);
        let look = Look::themed(name).unwrap_or_default();
        self.paint_theme(&ui.painter().with_clip_rect(tile.shrink(2.0).intersect(ui.clip_rect())), tile.shrink2(vec2(14.0, 14.0)), &look, name == "large", texts);
        let at = tile.left_bottom() + vec2(0.0, 6.0);
        let below = at + vec2(0.0, label.size().y + 2.0);
        ui.painter().galley(at, label, theme::INK);
        ui.painter().galley(below, note, theme::INK_SOFT);
        if resp.has_focus() {
            widgets::focus_ring(ui, tile);
        }
        resp
    }

    /// Draws the sample with the values of that theme and the fonts of the document.
    fn paint_theme(&self, p: &egui::Painter, area: Rect, look: &Look, large: bool, texts: &[String; 4]) {
        let doc = self.session.doc();
        let (book, t) = (pw_export::fonts::book(), Typeset::of_doc(doc));
        let em = if large { SAMPLE * 1.4 } else { SAMPLE };
        let Some((body, _)) = book.body(t, &doc.fonts, 400) else { return };
        let mut y = area.top();
        for (i, text) in texts.iter().enumerate() {
            let space = |v: u16| f32::from(v) / 10.0 * em;
            let head = (i % 2 == 0).then(|| (look.head(i as u8 / 2 + 1), look.color(i as u8 / 2 + 1)));
            let Some((h, color)) = head else {
                for line in wrapped(p, text, em, area.width()) {
                    font_list::paint_sample_in(p, &body, &line, em, pos2(area.left(), y + em * (1.75 - 1.4) / 2.0), theme::INK, false);
                    y += em * 1.75;
                }
                y += space(look.gap);
                continue;
            };
            if i > 0 {
                y += space(h.before);
            }
            let size = em * f32::from(h.size) / 100.0;
            if let Some((font, _)) = book.heading_for(t, &doc.fonts, look.body_heading, if h.bold { 700 } else { 400 }) {
                let x = if h.center { area.center().x } else { area.left() };
                font_list::paint_sample_in(p, &font, text, size, pos2(x, y + size * 0.05), color32(color), h.center);
            }
            y += size * 1.5 + space(h.after);
        }
    }

    pub(super) fn styles_shown(&self) -> bool {
        self.style_panel.is_some()
    }

    /// Shows or hides "Styles" on the right.
    pub(super) fn show_styles(&mut self, on: bool) {
        self.show_fonts(false);
        if !on {
            return;
        }
        self.close_find(false);
        self.show_history(false);
        self.show_proposals = false;
        // Starts from the kind of the paragraph with the cursor
        let kind = match self.session.doc().block(&self.canvas.selection().focus.block).map(|b| b.kind()) {
            Some(BlockKind::Heading(l)) => usize::from(l.clamp(1, 3)),
            _ => 0,
        };
        self.style_panel = Some(StylePanel { kind, list: None, trial: None, ratio: None });
    }

    pub(super) fn style_panel_body(&mut self, ui: &mut Ui) {
        let Some(mut p) = self.style_panel.take() else { return };
        theme::apply_dialog(ui.style_mut());
        let mut close = false;
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(theme::heading(t!("look-styles")));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = widgets::icon_button(ui, Icon::Close, &t!("dialog-close")).clicked();
            });
        });
        ui.add_space(4.0);
        let now = self.shape();
        let mut to = now.clone();
        let mut field = None;
        let genko = self.session.doc().mode == Mode::Genko;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            if let Some(k) = kind_tabs(ui, p.kind) {
                p.kind = k;
                p.list = None;
            }
            let mut look = now.look.clone().unwrap_or_default();
            egui::Frame::new().fill(theme::PAPER).stroke(Stroke::new(1.0, theme::RULE)).corner_radius(8).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.0;
                // When the kind is changed, keeps what was half typed in a field of the kind before from
                // moving over
                ui.push_id(("pw-style", p.kind), |ui| {
                    field = if p.kind == 0 { self.body_fields(ui, &mut p, &mut look, &mut to, genko) } else { self.heading_fields(ui, &mut p, &mut look, &mut to, genko) };
                });
            });
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.add(egui::Label::new(theme::note(if genko { t!("look-genko-note") } else { t!("look-size-note") })).wrap());
            });
            let fixed = |i: usize| look.restyled(i);
            let (one, all) = (fixed(p.kind), (0..KINDS.len()).any(fixed));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                let std = look.as_themed();
                if widgets::button_enabled(ui, one, ButtonKind::Normal, &t!("look-reset")).clicked() {
                    match p.kind {
                        0 => look.gap = std.gap,
                        k => look.heads[k - 1] = std.heads[k - 1],
                    }
                    field = Some(Field::Reset);
                }
                if widgets::button_enabled(ui, all, ButtonKind::Normal, &t!("look-reset-all")).clicked() {
                    look = std;
                    field = Some(Field::Reset);
                }
            });
            to.look = look.normalized();
        });
        if let Some(f) = field {
            // Changes to the same field in a row are gathered into one undo. Switching the kind divides them
            // too
            let mut trial = match p.trial.take() {
                Some((last, t)) if last == f && !matches!(f, Field::Reset | Field::Font) => t,
                _ => self.trial(),
            };
            self.refresh_trial(&mut trial);
            self.try_shape(&mut trial, to);
            p.trial = Some((f, trial));
        }
        self.style_panel = Some(p);
        if close {
            self.show_styles(false);
            self.canvas.focus();
        }
    }

    fn body_fields(&self, ui: &mut Ui, p: &mut StylePanel, look: &mut Look, to: &mut Shape, genko: bool) -> Option<Field> {
        let mut out = None;
        if let Some(v) = self.font_field_row(ui, p, false, to) {
            to.fonts.body = v;
            out = Some(Field::Font);
        }
        let mut text = to.text.unwrap_or_default();
        let pt = |v: u16| f32::from(v) / 10.0;
        let tenths = |v: f32| (v * 10.0).round() as u16;
        let (name, mut v) = (t!("page-text-size"), pt(text.size));
        let changed = field_row(ui, &name, |ui| number(ui, !genko, &name, &mut v, 5.0..=40.0, 0.5, 1, "pt"));
        if changed {
            text = BodyText::with_ratio(tenths(v), *p.ratio.get_or_insert(text.ratio()));
            out = Some(Field::Size(0));
        }
        let (name, mut v) = (t!("page-text-pitch"), pt(text.pitch));
        let changed = field_row(ui, &name, |ui| number(ui, !genko, &name, &mut v, pt(text.size)..=pt(text.size) * 4.0, 0.5, 1, "pt"));
        if changed {
            text = BodyText { pitch: tenths(v), ..text }.normalized();
            out = Some(Field::Pitch);
        }
        if !matches!(out, Some(Field::Size(_))) && p.trial.as_ref().is_none_or(|t| t.0 != Field::Size(0)) || out == Some(Field::Pitch) {
            p.ratio = None;
        }
        to.text = (text != BodyText::default()).then_some(text);
        if space_row(ui, &t!("look-paragraph-gap"), &mut look.gap, Look::GAPS, !genko) {
            out = Some(Field::Gap);
        }
        out
    }

    fn heading_fields(&self, ui: &mut Ui, p: &mut StylePanel, look: &mut Look, to: &mut Shape, genko: bool) -> Option<Field> {
        let (k, mut out) = (p.kind, None);
        if let Some(v) = self.font_field_row(ui, p, true, to) {
            to.fonts.heading = v;
            out = Some(Field::Font);
        }
        ui.horizontal(|ui| {
            ui.add_space(NAME_W + 10.0);
            ui.label(theme::note(t!("look-font-shared")));
        });
        let body = to.text.unwrap_or_default().size;
        let black = look.colors.is_black();
        let colors = look.colors.clone();
        let h = &mut look.heads[k - 1];
        let (name, mut v) = (t!("look-size"), f32::from(h.size) / 100.0);
        let changed = field_row(ui, &name, |ui| {
            let c = number(ui, !genko, &name, &mut v, 0.8..=3.0, 0.05, 2, &t!("look-times"));
            let pt = f32::from(body) * f32::from(h.size) / 1000.0;
            ui.label(theme::note(format!("{} pt", (pt * 10.0).round() / 10.0)));
            c
        });
        if changed {
            h.size = (v * 20.0).round() as u16 * 5;
            out = Some(Field::Size(k));
        }
        let (regular, bold) = (t!("look-regular"), t!("look-bold"));
        let picked = field_row(ui, &t!("look-weight"), |ui| {
            let items = [(None, regular.as_str()), (None, bold.as_str())];
            let w = widgets::segmented_width(ui, &[&regular, &bold]).min(ui.available_width());
            widgets::segmented_enabled(ui, w, usize::from(h.bold), &items, |_| !genko)
        });
        if let Some(i) = picked.filter(|i| (*i == 1) != h.bold) {
            h.bold = i == 1;
            out = Some(Field::Bold(k));
        }
        ui.label(theme::body(t!("look-color")));
        let picked = ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let mut picked = None;
            for (tone, c) in [(Tone::Black, [0; 3]), (Tone::Dark, colors.dark), (Tone::Light, colors.light)] {
                if swatch(ui, !black, h.color == tone, color32(c), &tone_name(tone)).clicked() && h.color != tone {
                    picked = Some(tone);
                }
            }
            picked
        });
        if let Some(tone) = picked.inner {
            h.color = tone;
            out = Some(Field::Color(k));
        }
        if black {
            ui.add(egui::Label::new(theme::note(t!("look-color-black"))).wrap());
        }
        if space_row(ui, &t!("look-before"), &mut h.before, Look::SPACES, !genko) {
            out = Some(Field::Before(k));
        }
        if space_row(ui, &t!("look-after"), &mut h.after, Look::SPACES, !genko) {
            out = Some(Field::After(k));
        }
        if widgets::checkbox_enabled(ui, !genko, h.center, &t!("look-center")).clicked() {
            h.center = !h.center;
            out = Some(Field::Center(k));
        }
        out
    }

    /// The field for the font. The value if one was chosen (`None` is "Automatic").
    fn font_field_row(&self, ui: &mut Ui, p: &mut StylePanel, heading: bool, now: &Shape) -> Option<Option<String>> {
        let (book, t) = (pw_export::fonts::book(), Typeset::of_doc(self.session.doc()));
        let as_body = now.look.as_ref().is_some_and(|l| l.body_heading);
        let value = if heading { &now.fonts.heading } else { &now.fonts.body };
        let auto = if heading { book.heading_for(t, &BaseFonts { heading: None, ..now.fonts.clone() }, as_body, 700) } else { book.body(t, &BaseFonts::default(), 400) };
        let auto = auto.map(|f| font_list::shown_name(&f.0.font.family)).unwrap_or_default();
        let shown = value.as_deref().map_or_else(|| t!("font-with-name", choice = t!("font-auto"), font = auto.as_str()), font_list::shown_name);
        let name = t!("look-font");
        let sections = || {
            let on = value.as_deref();
            let first = Row { text: t!("font-auto"), note: auto.clone(), on: on.is_none(), value: None, keys: Vec::new() };
            let mut all = vec![Section { title: String::new(), rows: vec![first] }];
            all.extend(font_list::sections(on, |f| f.covers(t), |_| String::new()));
            all
        };
        let out = field_row(ui, &name, |ui| font_list::select(ui, ui.available_width(), &shown, &name, &mut p.list, sections, None));
        match out {
            Some(Outcome::Pick(v)) if v != *value => Some(v),
            _ => None,
        }
    }
}

/// The form with the theme chosen. Only the colors, the form of the headings, the space between paragraphs,
/// and the text size of "Large print" change.
fn with_theme(base: &Shape, theme: &str) -> Shape {
    let was_large = base.look.as_ref().is_some_and(|l| l.theme == "large");
    let text = match theme {
        "large" => Some(LARGE),
        _ if was_large && base.text == Some(LARGE) => None,
        _ => base.text,
    };
    Shape { look: Look::themed(theme).and_then(Look::normalized), text, fonts: base.fonts.clone() }
}

fn with_colors(base: &Shape, name: &str) -> Shape {
    let look = base.look.clone().unwrap_or_default();
    let look = Colors::named(name).and_then(|c| look.with_colors(c).normalized());
    Shape { look, ..base.clone() }
}

/// The text of the sample (in the language of the document).
fn sample(t: &'static Typeset) -> [String; 4] {
    let keys = ["look-sample-1", "look-sample-2", "look-sample-3", "look-sample-4"];
    thread_local! {
        static LAST: std::cell::RefCell<Option<(usize, [String; 4])>> = const { std::cell::RefCell::new(None) };
    }
    LAST.with_borrow_mut(|o| {
        if o.as_ref().is_none_or(|o| o.0 != t.index()) {
            let l = pw_i18n::Catalog::embedded().localizer(&t.language);
            *o = Some((t.index(), keys.map(|k| l.get(k, None))));
        }
        o.as_ref().expect("入れたばかり").1.clone()
    })
}

/// Divides the text of the sample to fit the width.
fn wrapped(p: &egui::Painter, text: &str, size: f32, width: f32) -> Vec<String> {
    if text.is_ascii() {
        let g = p.layout(text.to_string(), egui::FontId::proportional(size), theme::INK, width);
        return g.rows.iter().map(|r| r.text().trim_end().to_string()).collect();
    }
    let n = (width / size).floor().max(1.0) as usize;
    let chars: Vec<char> = text.chars().collect();
    chars.chunks(n).map(|c| c.iter().collect()).collect()
}

/// The 6 rows of color sets. Returns the number that was pressed.
fn color_rows(ui: &mut Ui, now: &Look, opened: bool) -> Option<usize> {
    let mut picked = None;
    ui.set_width(272.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    for (i, name) in Colors::NAMES.iter().enumerate() {
        let on = now.colors.name == *name;
        let text = pw_i18n::tr(&color_key(name));
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, on, &text));
        let p = ui.painter();
        if on || resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(theme::RADIUS), if on { theme::AI_TINT } else { theme::KINARI });
        }
        let c = Colors::named(name).expect("決まった色");
        let all = Rect::from_min_size(pos2(rect.left() + 12.0, rect.center().y - 12.0), vec2(90.0, 24.0));
        for (k, c) in [c.dark, c.light, c.line, c.ground].into_iter().enumerate() {
            let r = Rect::from_min_size(all.min + vec2(1.0 + 22.0 * k as f32, 1.0), vec2(22.0, 22.0));
            let round = CornerRadius { nw: if k == 0 { 3 } else { 0 }, sw: if k == 0 { 3 } else { 0 }, ne: if k == 3 { 3 } else { 0 }, se: if k == 3 { 3 } else { 0 } };
            p.rect_filled(r, round, color32(c));
        }
        p.rect_stroke(all, CornerRadius::same(4), Stroke::new(1.0, theme::RULE_STRONG), StrokeKind::Inside);
        let (font, ink) = if on { (theme::bold(14.0), theme::AI_DEEP) } else { (egui::FontId::proportional(14.0), theme::INK) };
        p.text(pos2(all.right() + 14.0, rect.center().y), egui::Align2::LEFT_CENTER, &text, font, ink);
        if resp.has_focus() {
            widgets::focus_ring(ui, rect.shrink(3.0));
        }
        if opened && (on || i == 0 && !Colors::NAMES.contains(&now.colors.name.as_str())) {
            resp.request_focus();
        }
        if resp.clicked() {
            picked = Some(i);
        }
    }
    ui.add_space(6.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, theme::RULE);
    egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 6 }).show(ui, |ui| {
        ui.add(egui::Label::new(theme::note(t!("look-colors-note"))).wrap());
    });
    picked
}

/// The 4 labels of the kinds. Uses 2 rows if the width is not enough.
fn kind_tabs(ui: &mut Ui, now: usize) -> Option<usize> {
    let names = KINDS.map(pw_i18n::tr);
    let font = |on: bool| if on { theme::bold(13.0) } else { egui::FontId::proportional(13.0) };
    let widest = names.iter().map(|n| ui.painter().layout_no_wrap(n.clone(), font(true), theme::INK).size().x).fold(0.0, f32::max);
    let full = ui.available_width();
    let cols = if (full - 12.0) / 4.0 >= widest + 8.0 { 4 } else { 2 };
    let w = (full - 4.0 * (cols - 1) as f32) / cols as f32;
    let mut picked = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (r, row) in names.chunks(cols).enumerate() {
            ui.horizontal(|ui| {
                for (c, name) in row.iter().enumerate() {
                    let i = r * cols + c;
                    let on = i == now;
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
                    resp.widget_info(|| WidgetInfo::selected(egui::Role::Tab, true, on, name));
                    let (fill, edge) = if on { (theme::AI_TINT, theme::AI_BLUE) } else { (if resp.hovered() { theme::KINARI } else { theme::PAPER }, theme::RULE) };
                    ui.painter().rect(rect, CornerRadius::same(theme::RADIUS), fill, Stroke::new(1.0, edge), StrokeKind::Inside);
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, name, font(on), if on { theme::AI_DEEP } else { theme::INK });
                    if resp.has_focus() {
                        widgets::focus_ring(ui, rect.shrink(2.0));
                    }
                    if resp.clicked() {
                        picked = Some(i);
                    }
                }
            });
        }
    });
    picked
}

/// One row with the item name and the field.
fn field_row<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(vec2(NAME_W + 2.0, 34.0), Sense::hover());
        let mut job = egui::text::LayoutJob::simple(name.to_string(), egui::FontId::proportional(14.0), theme::INK, rect.width());
        job.wrap.max_rows = 2;
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, theme::INK);
        add(ui)
    })
    .inner
}

/// One row for a space (in steps of 0.1 of a character). True if changed.
fn space_row(ui: &mut Ui, name: &str, v: &mut u16, range: std::ops::RangeInclusive<u16>, enabled: bool) -> bool {
    let mut f = f32::from(*v) / 10.0;
    let range = f32::from(*range.start()) / 10.0..=f32::from(*range.end()) / 10.0;
    let changed = field_row(ui, name, |ui| number(ui, enabled, name, &mut f, range, 0.1, 1, &t!("look-chars")));
    if changed {
        *v = (f * 10.0).round() as u16;
    }
    changed
}

/// A field for a number, and its unit. Does not change while typing, but when it is decided (Enter, or moving
/// elsewhere).
#[allow(clippy::too_many_arguments)]
fn number(ui: &mut Ui, enabled: bool, name: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, step: f32, decimals: usize, unit: &str) -> bool {
    let was = *v;
    let points = unit == "pt";
    let field = egui::DragValue::new(v)
        .range(range)
        .speed(step)
        .fixed_decimals(1.min(decimals))
        .max_decimals(decimals)
        .update_while_editing(false)
        .custom_formatter(move |v, _| {
            let s = format!("{v:.decimals$}");
            if points { s.trim_end_matches(".0").to_string() } else if decimals > 1 { s.strip_suffix('0').map_or(s.clone(), str::to_string) } else { s }
        });
    let r = ui.add_enabled_ui(enabled, |ui| ui.add_sized([NAME_W, theme::CONTROL_HEIGHT], field)).inner;
    r.widget_info(|| {
        let mut w = WidgetInfo::drag_value(enabled, f64::from(was));
        w.label = Some(name.to_string());
        w
    });
    if r.has_focus() {
        widgets::focus_ring(ui, r.rect.shrink(2.0));
    }
    ui.label(theme::body(unit));
    // Fits it to the steps, and counts the same value as unchanged
    *v = (*v / step).round() * step;
    if !r.changed() || (*v - was).abs() < step / 2.0 {
        *v = was;
        return false;
    }
    true
}

/// The button for choosing a color (a square of the color and its name).
fn swatch(ui: &mut Ui, enabled: bool, on: bool, color: Color32, name: &str) -> egui::Response {
    let ink = if enabled { theme::INK } else { theme::DISABLED };
    let g = ui.painter().layout_no_wrap(name.to_string(), egui::FontId::proportional(13.0), ink);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 38.0, theme::CONTROL_HEIGHT), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, enabled, on, name));
    let (fill, edge) = match (enabled, on) {
        (false, _) => (theme::KINARI, theme::RULE),
        (true, true) => (theme::AI_TINT, theme::AI_BLUE),
        (true, false) => (if resp.hovered() { theme::KINARI } else { theme::PAPER }, theme::RULE_STRONG),
    };
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(theme::RADIUS), fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    let c = Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(14.0, 14.0));
    p.rect_filled(c, CornerRadius::same(3), color);
    p.galley(pos2(c.right() + 6.0, rect.center().y - g.size().y / 2.0), g, ink);
    if resp.has_focus() {
        widgets::focus_ring(ui, rect.shrink(2.0));
    }
    resp
}
