//! The "Choose fonts to include" window. Font categories are shown only here.
//!
//! When opened from "Fonts in use", "OK" puts the choices into the document. When opened from the document
//! settings, they go into the copy of the settings window and reach the document with "OK" there (nothing
//! changes if the settings window is cancelled).

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::{Rect, Sense, Stroke, Ui, vec2};
use pw_export::embed;
use pw_export::fonts::{Family, FontBook};
use pw_i18n::t;
use pw_model::{Document, FontEmbedding};
use pw_ui::dialog::{Dialog, FooterButton, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;
use super::font_list::{self, FontList, Outcome};
use super::font_use::{self, Replace, Used};
use super::font_warn::AfterChoice;
use crate::settings::FontClass;

/// Categories shown on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Class {
    Free,
    System,
    Commercial,
    Unknown,
}

/// Whether it can be embedded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Embed only the characters in use.
    Part,
    /// Embed the whole font (size).
    Whole(usize),
    /// Can be embedded once a category is chosen.
    Check,
    NotEditable,
    Restricted,
    /// Not on this PC.
    Missing,
    /// Not on this PC, but included in the opened file.
    Carried,
}

impl State {
    fn ok(self) -> bool {
        matches!(self, State::Part | State::Whole(_) | State::Carried)
    }

    /// Cannot be embedded whatever category is chosen (replacing it is the only way).
    fn blocked(self) -> bool {
        matches!(self, State::NotEditable | State::Restricted | State::Missing)
    }
}

/// One row.
struct Line {
    used: Used,
    /// Replacement (`Some(None)` is "Automatic" or "Match the body text").
    to: Option<Option<String>>,
    /// The font to embed (the replacement, if it is replaced).
    family: String,
    class: Class,
    /// The user can choose the category (it is not decided automatically).
    asked: bool,
    state: State,
    license: String,
    /// The font for Latin letters and digits paired by "Automatic". It is included together.
    with: Option<String>,
    on: bool,
    /// It was selected when the window opened.
    was: bool,
    /// The version on this PC cannot be embedded, but the Google Fonts version can.
    can_get: bool,
}

pub(super) struct FontEmbed {
    /// The font list used when the result was computed (replaced when a font is downloaded).
    book: Arc<FontBook>,
    lines: Vec<Line>,
    /// The document when choosing began (when opened from the document settings, with the copy of the
    /// settings applied).
    doc: Document,
    /// Opened from the document settings window.
    from_settings: bool,
    /// The row whose "License" is open.
    open: Option<usize>,
    /// The row whose replacement is being chosen.
    list: Option<(usize, FontList)>,
    /// The chosen categories ("OK" keeps them in the settings of the PC).
    classes: BTreeMap<String, FontClass>,
    /// Fonts that were in the opened file.
    carried: Vec<String>,
    /// Height of the body (measured in the previous frame).
    height: f32,
    /// Opened from the warning when saving. What was going on continues after it closes.
    after: Option<AfterChoice>,
}

/// Whether the font comes with Windows (judged by its location and the names in Microsoft's list).
fn is_system(f: &Family) -> bool {
    let Some(win) = std::env::var_os("WINDIR") else { return false };
    let dir = std::path::Path::new(&win).join("Fonts").to_string_lossy().to_lowercase();
    if !f.path.to_string_lossy().to_lowercase().starts_with(&dir) {
        return false;
    }
    let list = include_str!("../../assets/windows-fonts.txt");
    // Some fonts are listed only with their weight, such as "BIZ UDMincho Medium"
    let hit = |n: &String| list.lines().any(|l| l.get(..n.len()).is_some_and(|h| h.eq_ignore_ascii_case(n)) && matches!(l.as_bytes().get(n.len()), None | Some(b' ')));
    f.names.iter().filter(|n| !n.is_empty()).any(hit)
}

/// The category, whether the user can choose it, and the license text.
pub(super) fn classify(f: &Family, book: &FontBook, chosen: &BTreeMap<String, FontClass>) -> (Class, bool, String) {
    let Some(l) = book.get(&f.names[0], 400) else { return (Class::Unknown, false, String::new()) };
    let license = embed::license_info(&l);
    let text = license.text();
    if license.is_ofl() || crate::font_store::is_from_catalog(&f.path) {
        return (Class::Free, false, text);
    }
    if is_system(f) {
        return (Class::System, false, text);
    }
    let class = match chosen.get(&f.names[0]) {
        Some(FontClass::Free) => Class::Free,
        Some(FontClass::Commercial) => Class::Commercial,
        None => Class::Unknown,
    };
    (class, true, text)
}

impl FontEmbed {
    fn new(doc: Document, from_settings: bool, classes: BTreeMap<String, FontClass>, carried: Vec<String>) -> Self {
        let book = pw_export::fonts::book();
        let chosen = |name: &str| doc.embed_fonts.iter().any(|n| n.eq_ignore_ascii_case(name) || book.family(name).is_some_and(|f| f.is(n)));
        let lines = font_use::used(&doc, &book)
            .into_iter()
            .filter(|u| !u.name.is_empty())
            .map(|used| Line {
                on: chosen(&used.name),
                used,
                to: None,
                family: String::new(),
                class: Class::Unknown,
                asked: false,
                state: State::Missing,
                license: String::new(),
                with: None,
                can_get: false,
                was: false,
            })
            .collect();
        let mut e = Self { book: book.clone(), lines, doc, from_settings, open: None, list: None, classes, carried, height: 200.0, after: None };
        for i in 0..e.lines.len() {
            e.refresh(i, &book);
            let l = &mut e.lines[i];
            // With "Redistributable fonts", what it includes is already selected
            l.on = l.state.ok()
                && match e.doc.embedding {
                    FontEmbedding::Auto => l.class == Class::Free && !l.used.math || l.state == State::Carried,
                    FontEmbedding::Chosen => l.on,
                    FontEmbedding::Never => false,
                };
            l.was = l.on;
        }
        e
    }

    /// Recomputes the category and the result for one row.
    fn refresh(&mut self, i: usize, book: &FontBook) {
        self.refresh_state(i, book);
        let l = &mut self.lines[i];
        let epub = |n: &String| book.get(n, 400).is_some_and(|f| embed::may_embed(&f).epub);
        l.with = font_use::latin_with(&l.used, &l.family, l.to.as_ref(), &self.doc, book).filter(|n| epub(n) != l.state.blocked());
    }

    fn refresh_state(&mut self, i: usize, book: &FontBook) {
        let l = &mut self.lines[i];
        l.can_get = false;
        let name = match &l.to {
            None => Some(l.used.name.clone()),
            Some(Some(n)) => Some(n.clone()),
            Some(None) => font_use::auto_name(&l.used, &self.doc, book),
        }
        .unwrap_or_default();
        let Some(f) = book.family(&name) else {
            let kept = self.carried.contains(&name);
            (l.class, l.asked, l.license) = (Class::Unknown, false, String::new());
            l.state = if kept { State::Carried } else { State::Missing };
            l.family = name;
            return;
        };
        l.family = f.names[0].clone();
        (l.class, l.asked, l.license) = classify(f, book, &self.classes);
        l.state = match book.get(&f.names[0], 400) {
            None => State::Missing,
            Some(x) => {
                let may = embed::may_embed(&x);
                if may.restricted {
                    State::Restricted
                } else if !may.epub {
                    State::NotEditable
                } else if l.class == Class::Unknown {
                    State::Check
                } else if l.used.math || embed::goes_whole(&x) {
                    State::Whole(embed::whole_size(&x))
                } else {
                    State::Part
                }
            }
        };
        l.can_get = matches!(l.state, State::NotEditable | State::Restricted) && f.names.iter().any(|n| crate::font_catalog::catalog().entry_for(n).is_some());
    }

    /// If the available fonts have changed, for example after a download, computes again. Fonts that can now
    /// be embedded are selected.
    fn follow_fonts(&mut self) {
        let book = pw_export::fonts::book();
        if Arc::ptr_eq(&book, &self.book) {
            return;
        }
        for i in 0..self.lines.len() {
            let could_get = self.lines[i].can_get;
            self.refresh(i, &book);
            let l = &mut self.lines[i];
            l.on = l.state.ok() && (l.on || could_get);
        }
        self.book = book;
    }

    /// Different from when it was opened.
    pub(super) fn changed(&self) -> bool {
        self.lines.iter().any(|l| l.to.is_some() || (l.state.ok() && l.on != l.was))
    }

    fn set_on(&mut self, family: &str, on: bool) {
        self.lines.iter_mut().filter(|l| l.family == family && l.state.ok()).for_each(|l| l.on = on);
    }

    fn count(&self) -> usize {
        let mut v: Vec<&str> = self.lines.iter().filter(|l| l.on).map(|l| l.family.as_str()).collect();
        v.sort_unstable();
        v.dedup();
        v.len()
    }
}

enum Act {
    Toggle(usize),
    All,
    License(usize),
    Class(usize, Option<FontClass>),
    /// Starts choosing a replacement.
    Pick(usize),
    /// Opens "Add fonts".
    Get,
    Undo(usize),
}

impl App {
    pub(super) fn open_font_embed(&mut self) {
        let from_settings = self.doc_settings.is_some();
        let doc = match &self.doc_settings {
            Some(d) => d.preview(self.session.doc()),
            None => self.session.doc().clone(),
        };
        self.font_embed = Some(FontEmbed::new(doc, from_settings, self.font_classes.clone(), self.layout_cache.carried_fonts()));
    }

    /// Opens from the warning when saving. After it closes, `after` continues.
    pub(super) fn open_font_embed_after(&mut self, after: AfterChoice) {
        self.open_font_embed();
        if let Some(e) = &mut self.font_embed {
            e.after = Some(after);
        }
    }

    pub(super) fn font_embed_window(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() || self.font_get.open {
            return;
        }
        let Some(mut e) = self.font_embed.take() else { return };
        e.follow_fonts();
        let count = e.count();
        let (title, close, ok, cancel) = (t!("font-embed-title"), t!("dialog-close"), t!("doc-settings-apply"), t!("doc-settings-cancel"));
        let note = if count == 0 { t!("font-embed-none") } else { t!("font-embed-count", count = count) };
        let d = Dialog {
            id: egui::Id::unique("pw-font-embed"),
            title: &title,
            header: Header::Closable(&close),
            width: 720.0,
            body: Some(e.height),
            note: &note,
            left_button: None,
            buttons: &[
                FooterButton { kind: ButtonKind::Primary, text: &ok, enabled: true },
                FooterButton { kind: ButtonKind::Normal, text: &cancel, enabled: true },
            ],
            focus_button: Some(0),
        };
        let mut act = None;
        let mut picked = None;
        let out = show(ctx, &d, |ui, _| {
            let r = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 16, bottom: 20 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let all = t!("font-embed-all");
                        let w = ui.available_width() - widgets::button_width(ui, ButtonKind::Quiet, &all) - 8.0;
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            ui.add_space(5.0);
                            ui.add(egui::Label::new(theme::body(t!("font-embed-intro"))).wrap());
                        });
                        let any = e.lines.iter().any(|l| l.state.ok() && !l.on);
                        if widgets::button_enabled(ui, any, ButtonKind::Quiet, &all).clicked() {
                            act = Some(Act::All);
                        }
                    });
                    ui.add_space(12.0);
                    widgets::row_list(ui, |ui| {
                        for i in 0..e.lines.len() {
                            let (a, button) = line(ui, &e.lines[i], i, e.open == Some(i));
                            act = a.or(act.take());
                            if let (Some((at, list)), Some(button)) = (&mut e.list, button)
                                && *at == i
                            {
                                let u = &e.lines[i].used;
                                let s = font_use::targets(u, &e.doc, Some(""), &pw_export::fonts::book()).1;
                                picked = list.popup(ui.ctx(), "pw-font-embed-list", ui.layer_id(), button, &s, None).map(|o| (i, o));
                            }
                        }
                    });
                })
            });
            r.content_size.y
        });
        // Follow the height of the contents (if it does not fit the screen, the window shrinks)
        if (out.inner - e.height).abs() > 0.5 {
            e.height = out.inner;
            ctx.request_discard("font embed height");
        }
        let book = pw_export::fonts::book();
        match act {
            // Rows with the same font (made equal by replacement, or math) are embedded or left out together
            Some(Act::Toggle(i)) => {
                let (name, on) = (e.lines[i].family.clone(), !e.lines[i].on);
                e.set_on(&name, on);
            }
            Some(Act::All) => e.lines.iter_mut().filter(|l| l.state.ok()).for_each(|l| l.on = true),
            Some(Act::License(i)) => e.open = if e.open == Some(i) { None } else { Some(i) },
            Some(Act::Class(i, c)) => {
                let name = e.lines[i].family.clone();
                match c {
                    Some(c) => e.classes.insert(name.clone(), c),
                    None => e.classes.remove(&name),
                };
                for k in 0..e.lines.len() {
                    if e.lines[k].family == name {
                        e.refresh(k, &book);
                        e.lines[k].on &= e.lines[k].state.ok();
                    }
                }
            }
            Some(Act::Get) => self.open_font_get(),
            Some(Act::Pick(i)) => e.list = Some((i, FontList::default())),
            Some(Act::Undo(i)) => {
                e.lines[i].to = None;
                e.lines[i].on = false;
                e.refresh(i, &book);
            }
            None => {}
        }
        if let Some((i, o)) = picked {
            e.list = None;
            if let Outcome::Pick(v) = o {
                e.lines[i].to = Some(v);
                e.refresh(i, &book);
                if e.lines[i].state.ok() {
                    let name = e.lines[i].family.clone();
                    e.set_on(&name, true);
                }
                e.open = None;
            }
        }
        let after = e.after.clone();
        if out.button == Some(0) {
            self.decide_fonts(e);
            if let Some(a) = after {
                self.after_choice(a, true);
            }
        } else if !(out.cancelled || out.button == Some(1)) {
            self.font_embed = Some(e);
            return;
        } else if let Some(a) = after {
            self.after_choice(a, false);
        }
        if !self.dialog_open() {
            self.canvas.focus();
        }
    }

    fn decide_fonts(&mut self, e: FontEmbed) {
        if e.classes != self.font_classes {
            self.font_classes = e.classes.clone();
            self.save_font_classes();
        }
        let mut fonts: Vec<String> = e.lines.iter().filter(|l| l.on).map(|l| l.family.clone()).collect();
        fonts.sort();
        fonts.dedup();
        let count = fonts.len();
        let replace: Vec<Replace> = e
            .lines
            .into_iter()
            .filter_map(|l| Some(Replace { name: l.used.name, math: l.used.math, to: l.to? }))
            .collect();
        if e.from_settings {
            if let Some(d) = &mut self.doc_settings {
                d.choose_fonts(self.session.doc(), fonts, replace);
            }
            return;
        }
        self.session.doc_for_ops().embed_fonts = fonts;
        self.session.doc_for_ops().embedding = FontEmbedding::Chosen;
        if !replace.is_empty() {
            self.replace_fonts(&replace, true);
        }
        self.notify(if count == 0 { t!("font-embed-done-none") } else { t!("font-embed-done", count = count) });
    }

    /// Puts replacements of several fonts into the document together (undone in one step).
    pub(super) fn replace_fonts(&mut self, replace: &[Replace], base: bool) {
        let (sel, now) = (self.canvas.selection().clone(), self.now_ms());
        match font_use::replace(&mut self.session, &sel, replace, base, now) {
            Ok(s) => self.canvas.set_selection(self.session.doc(), s),
            Err(e) => self.notify(e.to_string()),
        }
    }
}

fn tag(ui: &mut Ui, class: Class) {
    let (text, ink, fill) = match class {
        Class::Free => (t!("font-class-free"), theme::INSERT_GREEN, theme::INSERT_TINT),
        Class::System => (t!("font-class-system"), theme::AI_DEEP, theme::AI_TINT),
        Class::Commercial => (t!("font-class-commercial"), theme::INK, theme::KINARI),
        Class::Unknown => (t!("font-class-unknown"), theme::WARN_INK, theme::WARN_TINT),
    };
    chip(ui, &text, ink, fill);
}

/// A colored tag.
pub(super) fn chip(ui: &mut Ui, text: &str, ink: egui::Color32, fill: egui::Color32) {
    let g = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(13.0), ink);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 22.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().rect_filled(r, 4, fill);
    ui.painter().galley(r.center() - g.size() / 2.0, g, ink);
}

/// One row. Returns what was pressed and the location of "Replace…".
fn line(ui: &mut Ui, l: &Line, i: usize, open: bool) -> (Option<Act>, Option<Rect>) {
    let mut act = None;
    let mut toggled = false;
    let mut button = None;
    let shown = match &l.to {
        None => l.used.shown.clone(),
        Some(_) => t!("font-embed-replaced", from = l.used.shown.as_str(), to = font_list::shown_name(&l.family)),
    };
    let id = ui.scope_id().with(("font-embed", i));
    widgets::row(
        ui,
        id,
        i == 0,
        theme::PAPER,
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                toggled = widgets::check_box(ui, l.on, l.state.ok(), &shown).clicked();
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
                        ui.add(egui::Label::new(theme::heading(&shown)).truncate());
                        if l.state != State::Missing && l.state != State::Carried {
                            tag(ui, l.class);
                        }
                        ui.add(egui::Label::new(theme::note(l.used.note())).truncate());
                    });
                    let mb = |n: usize| format!("{:.1}", (n as f64 / 1e6).max(0.1));
                    let text = match (l.state, l.to.is_some()) {
                        (State::Part, false) => t!("font-embed-part"),
                        (State::Part, true) => t!("font-embed-part-replace"),
                        (State::Whole(n), false) => t!("font-embed-whole", size = mb(n)),
                        (State::Whole(n), true) => t!("font-embed-whole-replace", size = mb(n)),
                        (State::Check, _) => t!("font-embed-check"),
                        (State::NotEditable | State::Restricted, _) if l.can_get => t!("font-embed-get-hint"),
                        (State::NotEditable, _) => t!("font-embed-not-editable"),
                        (State::Restricted, _) => t!("font-embed-restricted"),
                        (State::Missing, _) => t!("font-embed-missing"),
                        (State::Carried, _) => t!("font-embed-carried"),
                    };
                    let (icon, color, ink) = match l.state {
                        s if s.ok() => (Icon::Check, theme::INSERT_GREEN, theme::INSERT_GREEN),
                        State::Check => (Icon::Warn, theme::WARN, theme::WARN_INK),
                        _ => (Icon::Error, theme::DELETE_RED, theme::DELETE_RED),
                    };
                    widgets::icon_text(ui, icon, color, theme::note(text).color(ink));
                    if let Some(f) = l.with.as_deref().map(font_list::shown_name) {
                        let text = if l.state.ok() { t!("font-embed-with", font = f) } else { t!("font-embed-with-same", font = f) };
                        ui.add(egui::Label::new(theme::note(text)).wrap());
                    }
                });
            });
        },
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if l.to.is_some() && widgets::button(ui, ButtonKind::Quiet, &t!("font-embed-undo")).clicked() {
                act = Some(Act::Undo(i));
            }
            if l.can_get && l.to.is_none() && widgets::button(ui, ButtonKind::Normal, &t!("font-embed-get")).clicked() {
                act = Some(Act::Get);
            }
            if l.state.blocked() && l.to.is_none() {
                let r = widgets::button(ui, ButtonKind::Normal, &t!("font-replace"));
                button = Some(r.rect);
                if r.clicked() {
                    act = Some(Act::Pick(i));
                }
            }
            // For a replacement, show the license too only when a category must be chosen to embed it
            let license = !l.state.blocked() && l.state != State::Carried && (l.to.is_none() || l.asked);
            if license && widgets::disclosure(ui, open, &t!("font-license")).clicked() {
                act = Some(Act::License(i));
            }
        },
    );
    if toggled {
        act = Some(Act::Toggle(i));
    }
    if open && !l.state.blocked() {
        egui::Frame::new().inner_margin(egui::Margin { left: 46, right: 16, top: 0, bottom: 16 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Frame::new().fill(theme::KINARI).stroke(Stroke::new(1.0, theme::RULE_STRONG)).corner_radius(6).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().id_salt(("font-license", i)).max_height(68.0).min_scrolled_height(68.0).auto_shrink([false, false]).show(ui, |ui| {
                    let text = if l.license.is_empty() { t!("font-license-none") } else { l.license.clone() };
                    ui.add(egui::Label::new(theme::note(text).color(theme::INK)).wrap().selectable(true));
                });
            });
            if l.asked {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.label(theme::body(t!("font-class")));
                    let names = [t!("font-class-unknown"), t!("font-class-free"), t!("font-class-commercial")];
                    let names = names.each_ref().map(String::as_str);
                    let at = match l.class {
                        Class::Free => 1,
                        Class::Commercial => 2,
                        _ => 0,
                    };
                    let w = widgets::segmented_width(ui, &names);
                    if let Some(k) = widgets::segmented(ui, w, at, &names.map(|n| (None, n))) {
                        act = Some(Act::Class(i, [None, Some(FontClass::Free), Some(FontClass::Commercial)][k]));
                    }
                    ui.add(egui::Label::new(theme::note(t!("font-class-hint"))).wrap());
                });
            }
        });
    }
    (act, button)
}
