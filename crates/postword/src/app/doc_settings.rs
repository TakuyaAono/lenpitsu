//! Document settings window: paper, margins and body text, save format and language, title and author (all
//! per document).
//!
//! The window changes a copy, and "OK" puts it into the document. This is not text, so it is not covered by
//! undo, but a change counts as an unsaved change. The save format is the same value as "File type" in the
//! Save As dialog.

use egui::{Color32, Rect, Stroke, StrokeKind, UiBuilder, pos2, vec2};
use pw_i18n::t;
use pw_model::{BaseFonts, BodyText, Document, Mode, PAPERS, PageSetup};
use pw_ui::dialog::{Dialog, FooterButton, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;
use super::font_list::{self, FontList, Outcome, Row, Section};
use super::font_use::{self, Replace};

/// Settings saved per document besides the text (used to detect unsaved changes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocFormat {
    /// Save the reflowable version only (if false, both versions).
    pub reflow_only: bool,
    /// Document language (`dc:language` of EPUB).
    pub language: String,
    /// Paper and margins. `None` is the default.
    pub page: Option<PageSetup>,
    /// Character size and line spacing of the body text. `None` is the default.
    pub body_text: Option<BodyText>,
    /// Title set by the author. `None` follows the file name.
    pub title: Option<String>,
    /// Author.
    pub author: String,
    /// Base fonts.
    pub fonts: BaseFonts,
    /// A font to put in the EPUB.
    pub embed_fonts: Vec<String>,
    /// Permissions of the AI.
    pub policy: pw_core::AiPolicy,
}

/// The list on the left of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    Page,
    Form,
    Meta,
    Fonts,
}

const TABS: [Tab; 4] = [Tab::Page, Tab::Form, Tab::Meta, Tab::Fonts];

/// The copy being changed in the window.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Draft {
    pub tab: Tab,
    page: PageSetup,
    text: BodyText,
    /// Ratio of line spacing to character size. Kept when only the size changes (it changes only when the
    /// line spacing is changed).
    pitch_ratio: f32,
    reflow_only: bool,
    language: String,
    /// A language not in the list is specified by its language tag.
    other_language: bool,
    title: String,
    author: String,
    /// Title and author when the window opened (so that something the AI changed meanwhile is not reverted
    /// when the user did not touch it).
    opened: (String, String),
    fonts: BaseFonts,
    embed_fonts: Vec<String>,
    /// Replacements of per-character fonts (decided in "Choose fonts to include", in the order decided).
    replace: Vec<Replace>,
}

impl Draft {
    /// A copy of the document with the contents of the window (fonts only).
    pub(super) fn preview(&self, doc: &Document) -> Document {
        let mut d = doc.clone();
        d.fonts = self.fonts.clone();
        d.embed_fonts = self.embed_fonts.clone();
        for r in &self.replace {
            let _ = font_use::replace_ops(&mut d, std::slice::from_ref(r), false);
        }
        d
    }

    /// Puts what was decided in "Choose fonts to include" into the copy.
    pub(super) fn choose_fonts(&mut self, doc: &Document, fonts: Vec<String>, replace: Vec<Replace>) {
        let mut d = self.preview(doc);
        if font_use::replace_ops(&mut d, &replace, true).is_ok() {
            self.fonts = d.fonts;
            self.replace.extend(replace);
        }
        self.embed_fonts = fonts;
    }
}

fn listed(tag: &str) -> bool {
    crate::lang::DOCUMENT_LANGUAGES.iter().any(|(t, _)| *t == tag)
}

impl App {
    /// The current settings.
    pub fn format(&self) -> DocFormat {
        let doc = self.session.doc();
        DocFormat {
            reflow_only: self.reflow_only,
            language: doc.meta.language.clone(),
            page: doc.page,
            body_text: doc.body_text,
            title: (!doc.meta.title_from_file).then(|| doc.meta.title.clone()),
            author: doc.meta.author.clone(),
            fonts: doc.fonts.clone(),
            embed_fonts: doc.embed_fonts.clone(),
            policy: self.ai.policy,
        }
    }

    /// Whether to save the reflowable version only.
    pub fn reflow_only(&self) -> bool {
        self.reflow_only
    }

    /// Changes whether to save the reflowable version only.
    pub fn set_reflow_only(&mut self, on: bool) {
        self.reflow_only = on;
    }

    /// Changes the document language. If it cannot be read as a language tag, changes nothing and returns
    /// false.
    pub fn set_document_language(&mut self, tag: &str) -> bool {
        let Some(tag) = pw_i18n::normalize_tag(tag) else { return false };
        self.session.doc_for_ops().meta.language = tag;
        true
    }

    /// Changes the paper and margins. Values that cannot be laid out are brought into the possible range, and
    /// values equal to the default go back to "not specified".
    pub fn set_page_setup(&mut self, p: PageSetup) {
        let doc = self.session.doc_for_ops();
        let p = p.normalized();
        doc.page = (p != PageSetup::default_for(doc.mode)).then_some(p);
    }

    /// Changes the character size and line spacing of the body text. If equal to the default, goes back to
    /// "not specified".
    pub fn set_body_text(&mut self, t: BodyText) {
        let t = t.normalized();
        self.session.doc_for_ops().body_text = (t != BodyText::default()).then_some(t);
    }

    /// Changes the title set by the author. A title that was set does not change when saving under another
    /// name. Making it empty goes back to following the file name.
    pub fn set_document_title(&mut self, title: &str) {
        let title = title.trim();
        let file = self.path.as_deref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string());
        self.session.doc_for_ops().meta.title_from_file = title.is_empty();
        self.session.doc_for_ops().meta.title =
            if title.is_empty() { file.clone().unwrap_or_default() } else { title.to_string() };
        // For a document without a file yet, show the title in the window too (it is also the initial name in
        // the save dialog). A recovered document has its original file name, so leave it
        if file.is_none() && self.save_hint.is_none() {
            self.title = if title.is_empty() { pw_export::UNTITLED.into() } else { title.to_string() };
        }
    }

    /// Changes the author.
    pub fn set_document_author(&mut self, author: &str) {
        self.session.doc_for_ops().meta.author = author.trim().to_string();
    }

    /// Switches between portrait and landscape. The writing view does not show it, so report it in the bottom
    /// bar.
    pub(super) fn rotate_page(&mut self) {
        self.set_page_setup(self.session.doc().page_setup().rotated());
        let p = self.session.doc().page_setup();
        let msg = if p.is_landscape() { t!("page-now-landscape") } else { t!("page-now-portrait") };
        self.notify(msg);
    }

    fn draft(&self, tab: Tab) -> Draft {
        let f = self.format();
        let text = f.body_text.unwrap_or_default();
        let title = f.title.unwrap_or_default();
        Draft {
            tab,
            page: self.session.doc().page_setup(),
            text,
            pitch_ratio: text.ratio(),
            reflow_only: f.reflow_only,
            other_language: !listed(&f.language),
            language: f.language,
            opened: (title.clone(), f.author.clone()),
            title,
            author: f.author,
            fonts: f.fonts,
            embed_fonts: f.embed_fonts,
            replace: Vec::new(),
        }
    }

    /// Opens the document settings window.
    pub(super) fn open_doc_settings(&mut self, tab: Tab) {
        self.doc_settings = Some(self.draft(tab));
    }

    /// Whether something was changed in the window and not confirmed yet.
    pub(super) fn doc_settings_changed(&self) -> bool {
        self.doc_settings.as_ref().is_some_and(|d| {
            let (title, author) = d.opened.clone();
            *d != Draft { title, author, opened: d.opened.clone(), ..self.draft(d.tab) }
        })
    }

    fn apply_doc_settings(&mut self, d: &Draft) {
        self.set_page_setup(d.page);
        self.set_body_text(d.text);
        self.session.doc_for_ops().fonts = d.fonts.clone();
        self.session.doc_for_ops().embed_fonts = d.embed_fonts.clone();
        for r in &d.replace {
            self.replace_fonts(std::slice::from_ref(r), false);
        }
        self.reflow_only = d.reflow_only;
        self.set_document_language(&d.language);
        // Leave an untouched title as it is, including spaces around it
        if d.title != d.opened.0 {
            self.set_document_title(&d.title);
        }
        if d.author != d.opened.1 {
            self.set_document_author(&d.author);
        }
    }

    /// The document settings window.
    pub(super) fn doc_settings_window(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        let Some(mut draft) = self.doc_settings.clone() else { return };
        let language_ok = pw_i18n::normalize_tag(&draft.language).is_some();
        let (title, close, ok, cancel, note) = (
            t!("doc-settings-title"),
            t!("dialog-close"),
            t!("doc-settings-apply"),
            t!("doc-settings-cancel"),
            t!("doc-settings-note"),
        );
        let d = Dialog {
            id: egui::Id::unique("pw-doc-settings"),
            title: &title,
            header: Header::Closable(&close),
            width: 816.0,
            body: Some(443.0),
            note: &note,
            buttons: &[
                FooterButton { kind: ButtonKind::Primary, text: &ok, enabled: language_ok },
                FooterButton { kind: ButtonKind::Normal, text: &cancel, enabled: true },
            ],
            focus_button: Some(0),
        };
        let mode = self.session.doc().mode;
        // The name shown faintly in the box when the title is empty (the file name)
        let hint = self.title.clone();
        let mut fonts_act = None;
        let mut lists = std::mem::take(&mut self.doc_font_lists);
        let out = show(ctx, &d, |ui, _| {
            let names = [t!("doc-settings-page"), t!("doc-settings-form"), t!("doc-settings-meta"), t!("doc-settings-fonts")];
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let at = TABS.iter().position(|t| *t == draft.tab).unwrap_or(0);
            let (picked, ()) = widgets::with_nav(ui, at, &names, false, |ui| match draft.tab {
                Tab::Page => page_tab(ui, &mut draft, mode),
                Tab::Form => widgets::padded(ui, "pw-doc-form", |ui| form_tab(ui, &mut draft)),
                Tab::Meta => widgets::padded(ui, "pw-doc-meta", |ui| meta_tab(ui, &mut draft, &hint)),
                Tab::Fonts => widgets::padded(ui, "pw-doc-fonts", |ui| {
                    fonts_act = fonts_tab(ui, &mut draft.fonts, &draft.embed_fonts, &mut lists);
                }),
            });
            if let Some(i) = picked {
                lists = [None, None];
                draft.tab = TABS[i];
            }
        });
        // Also look at a language tag edited in the same frame (when confirmed with Enter)
        if out.button == Some(0) && pw_i18n::normalize_tag(&draft.language).is_some() {
            self.apply_doc_settings(&draft);
            self.doc_settings = None;
        } else if out.cancelled || out.button == Some(1) {
            self.doc_settings = None;
        } else {
            self.doc_settings = Some(draft);
            self.doc_font_lists = lists;
            match fonts_act {
                Some(FontsAct::Add) => self.open_font_get(),
                Some(FontsAct::Embed) => self.open_font_embed(),
                None => {}
            }
        }
    }
}

fn page_tab(ui: &mut egui::Ui, d: &mut Draft, mode: Mode) {
    let labels = [t!("page-top"), t!("page-bottom"), t!("page-left"), t!("page-right")];
    let text_labels = [t!("page-text-size"), t!("page-text-pitch")];
    // Margins in 2 columns. Widen for languages with long labels
    let need = labels.iter().chain(&text_labels).map(|l| widgets::number_width(ui, l, "mm")).fold(0.0, f32::max);
    let col = need.max(124.0);
    let inner = col * 2.0 + 24.0;
    let full = ui.max_rect();
    let (left, right) = full.split_left_right_at_x((full.left() + inner + 48.0).min(full.right()));
    widgets::padded(&mut ui.new_child(UiBuilder::new().max_rect(left)), "pw-doc-page", |ui| {
        let p = &mut d.page;
        ui.label(theme::heading(t!("page-paper")));
        ui.add_space(10.0);
        let item = |name: &str, w: u16, h: u16| {
            t!("page-paper-item", name = name, width = f64::from(w) / 10.0, height = f64::from(h) / 10.0)
        };
        let now = p.paper_name();
        let items: Vec<(bool, String)> = PAPERS.iter().map(|&(n, w, h)| (now == Some(n), item(n, w, h))).collect();
        let shown = items.iter().find(|i| i.0).map_or_else(|| t!("page-paper-custom"), |i| i.1.clone());
        if let Some(i) = widgets::select(ui, "pw-page-paper", inner, &shown, &t!("page-paper-size"), &items) {
            *p = p.with_paper(PAPERS[i].0);
        }
        ui.add_space(10.0);
        let (tall, wide) = (t!("page-portrait"), t!("page-landscape"));
        let at = usize::from(p.is_landscape());
        let sides = [(Some(Icon::Portrait), tall.as_str()), (Some(Icon::Landscape), wide.as_str())];
        if widgets::segmented(ui, inner, at, &sides).is_some_and(|i| i != at) {
            *p = p.rotated();
        }
        ui.add_space(20.0);
        ui.label(theme::heading(t!("page-margins")));
        ui.add_space(10.0);
        let mut v = [p.top, p.bottom, p.left, p.right].map(|v| f32::from(v) / 10.0);
        let mut changed = false;
        for pair in [0, 2] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                for i in [pair, pair + 1] {
                    changed |= widgets::number(ui, col, &labels[i], &mut v[i], 0.0..=600.0, "mm");
                }
            });
            ui.add_space(8.0);
        }
        if changed {
            let [top, bottom, left, right] = v.map(|v| (v * 10.0).round() as u16);
            *p = PageSetup { top, bottom, left, right, ..*p }.normalized();
        }
        // On manuscript paper the grid decides the character size
        if mode == Mode::Yokogaki {
            ui.add_space(12.0);
            ui.label(theme::heading(t!("page-text")));
            ui.add_space(10.0);
            let pt = |v: u16| f32::from(v) / 10.0;
            let units = |v: f32| (v * 10.0).round() as u16;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                let t = &mut d.text;
                let mut size = pt(t.size);
                if widgets::number(ui, col, &text_labels[0], &mut size, 5.0..=40.0, "pt") {
                    // Compute from the remembered ratio, not from the current line spacing (so that the "1"
                    // while typing "12" does not break the ratio)
                    *t = BodyText::with_ratio(units(size), d.pitch_ratio);
                }
                // Read the value after the size change (the earlier value would be rounded up by the new
                // lower limit and change the line spacing too)
                let mut pitch = pt(t.pitch);
                if widgets::number(ui, col, &text_labels[1], &mut pitch, pt(t.size)..=pt(t.size) * 4.0, "pt") {
                    *t = BodyText { pitch: units(pitch), ..*t }.normalized();
                    d.pitch_ratio = t.ratio();
                }
            });
            ui.add_space(8.0);
        }
        ui.add_space(12.0);
        // This button has no frame, so align the left edge of its text with the heading
        let reset = t!("page-reset");
        let size = vec2(widgets::button_width(ui, ButtonKind::Quiet, &reset), theme::CONTROL_HEIGHT);
        let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let mut quiet = ui.new_child(UiBuilder::new().max_rect(r.translate(vec2(-8.0, 0.0))));
        let fresh = PageSetup::default_for(mode);
        if widgets::button(&mut quiet, ButtonKind::Quiet, &reset).clicked() {
            *p = fresh;
            d.text = BodyText::default();
            d.pitch_ratio = d.text.ratio();
        }
    });
    preview(ui, right, d.page, d.text, mode);
}

/// Paper preview.
fn preview(ui: &mut egui::Ui, area: Rect, p: PageSetup, t: BodyText, mode: Mode) {
    if area.width() < 140.0 {
        return;
    }
    let paint = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    paint.rect_filled(area, 0, theme::KINARI);
    paint.vline(area.left(), area.y_range(), Stroke::new(1.0, theme::RULE));
    let (chars, lines) = match mode {
        Mode::Yokogaki => pw_export::layout::yokogaki_capacity(p, t),
        Mode::Genko => (20, 20),
    };
    let mm = |v: u16| f32::from(v) / 10.0;
    let text = t!("page-capacity", chars = chars, lines = lines);
    let side = if p.is_landscape() { t!("page-landscape") } else { t!("page-portrait") };
    let name = p.paper_name().map_or_else(|| t!("page-paper-custom"), str::to_string);
    let size = t!("page-size", name = name, side = side, width = f64::from(p.width) / 10.0, height = f64::from(p.height) / 10.0);
    // Center the picture and the text together vertically
    let text_h = 42.0;
    let room = vec2(area.width() - 40.0, area.height() - 40.0 - 16.0 - text_h).min(vec2(250.0, 290.0));
    let k = (room.x / mm(p.width)).min(room.y / mm(p.height));
    let sheet_size = vec2(mm(p.width), mm(p.height)) * k;
    let top = area.center().y - (room.y + 16.0 + text_h) / 2.0;
    let sheet = Rect::from_center_size(pos2(area.center().x, top + room.y / 2.0), sheet_size);
    let shadow = |y, blur, a| egui::Shadow { offset: [0, y], blur, spread: 0, color: Color32::from_black_alpha(a) };
    paint.add(shadow(4, 14, 36).as_shape(sheet, 0));
    paint.add(shadow(1, 2, 50).as_shape(sheet, 0));
    paint.rect_filled(sheet, 0, theme::PAPER);
    match mode {
        Mode::Yokogaki => {
            let pitch = pw_export::layout::yokogaki_pitch_mm(t) * k;
            let x = sheet.x_range().shrink(0.0);
            let x = egui::Rangef::new(x.min + mm(p.left) * k, x.max - mm(p.right) * k);
            for i in 0..lines {
                let y = sheet.top() + mm(p.top) * k + pitch * i as f32;
                let bar = Rect::from_x_y_ranges(x, egui::Rangef::new(y, y + pitch * 0.735 * f32::from(t.size) / f32::from(t.pitch)));
                paint.rect_filled(bar, 0, Color32::from_rgb(0xB9, 0xB5, 0xAA));
            }
        }
        Mode::Genko => {
            let line = Stroke::new(0.7, Color32::from_rgb(0xD9, 0x9A, 0x8C));
            for [x, y, w, h] in pw_export::layout::genko_columns_mm(p) {
                let col = Rect::from_min_size(sheet.min + vec2(x, y) * k, vec2(w, h) * k);
                paint.rect_stroke(col, 0, line, StrokeKind::Middle);
                for i in 1..20 {
                    paint.hline(col.x_range(), col.top() + col.height() * i as f32 / 20.0, line);
                }
            }
        }
    }
    let y = top + room.y + 16.0;
    let mut below = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_max(pos2(area.left() + 8.0, y), pos2(area.right() - 8.0, area.bottom())))
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    below.spacing_mut().item_spacing.y = 2.0;
    below.label(theme::heading(text));
    below.label(theme::note(size));
}

fn form_tab(ui: &mut egui::Ui, d: &mut Draft) {
    ui.label(theme::heading(t!("doc-settings-saved-form")));
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let size = vec2((ui.available_width() - 12.0) / 2.0, 170.0);
        let cards = [
            (false, Icon::FixedPages, t!("doc-settings-fixed"), t!("doc-settings-fixed.note")),
            (true, Icon::FlowingText, t!("doc-settings-reflow"), t!("doc-settings-reflow.note")),
        ];
        for (reflow, icon, name, text) in cards {
            if widgets::choice_card(ui, size, d.reflow_only == reflow, icon, &name, &text).clicked() {
                d.reflow_only = reflow;
            }
        }
    });
    ui.add_space(24.0);
    ui.label(theme::heading(t!("doc-settings-language")));
    ui.add_space(10.0);
    let known = crate::lang::DOCUMENT_LANGUAGES;
    let other = t!("doc-settings-other-language");
    let mut items: Vec<(bool, String)> =
        known.iter().map(|(t, n)| (!d.other_language && *t == d.language, n.to_string())).collect();
    items.push((d.other_language, other.clone()));
    let shown = items.iter().find(|i| i.0).map_or_else(|| other.clone(), |i| i.1.clone());
    let mut bad = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let name = t!("doc-settings-language");
        if let Some(i) = widgets::select(ui, "pw-document-language", 260.0, &shown, &name, &items) {
            match known.get(i) {
                Some((tag, _)) => {
                    d.language = tag.to_string();
                    d.other_language = false;
                }
                None if !d.other_language => {
                    d.language.clear();
                    d.other_language = true;
                }
                None => {}
            }
        }
        if d.other_language {
            let name = t!("doc-settings-language-tag");
            ui.label(theme::note(&name));
            bad = !d.language.trim().is_empty() && pw_i18n::normalize_tag(&d.language).is_none();
            widgets::text_field(ui, 100.0, &mut d.language, "pt-BR", &name, bad);
        }
    });
    ui.add_space(8.0);
    if bad {
        widgets::icon_text(ui, Icon::Error, theme::DELETE_RED, theme::note(t!("doc-settings-bad-tag")));
        ui.add_space(8.0);
    }
    ui.add(egui::Label::new(theme::note(t!("doc-settings-language-note"))).wrap());
}

fn meta_tab(ui: &mut egui::Ui, d: &mut Draft, file_name: &str) {
    let fields = [
        (t!("doc-settings-doc-title"), &mut d.title, file_name, t!("doc-settings-doc-title.note")),
        (t!("doc-settings-author"), &mut d.author, "", t!("doc-settings-author.note")),
    ];
    for (name, value, hint, note) in fields {
        ui.label(theme::heading(&name));
        ui.add_space(8.0);
        widgets::text_field(ui, ui.available_width(), value, hint, &name, false);
        ui.add_space(8.0);
        ui.add(egui::Label::new(theme::note(note)).wrap());
        ui.add_space(24.0);
    }
}

/// Base fonts. `lists` are the open lists (body, headings).
fn fonts_tab(ui: &mut egui::Ui, f: &mut BaseFonts, embedded: &[String], lists: &mut [Option<FontList>; 2]) -> Option<FontsAct> {
    let book = pw_export::fonts::book();
    let mut act = None;
    ui.horizontal(|ui| {
        let text = t!("font-add");
        let w = ui.available_width() - widgets::button_width(ui, ButtonKind::Normal, &text) - 12.0;
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.add_space(6.0);
            ui.add(egui::Label::new(theme::body(t!("doc-fonts-intro"))).wrap());
        });
        if widgets::button(ui, ButtonKind::Normal, &text).clicked() {
            act = Some(FontsAct::Add);
        }
    });
    ui.add_space(12.0);
    let col = (ui.available_width() - 12.0) / 2.0;
    let auto = BaseFonts::default();
    let autos = [book.body(&auto, 400), book.heading(&auto)].map(|x| x.map(|x| font_list::shown_name(&x.0.font.family)).unwrap_or_default());
    let names = [t!("doc-fonts-body"), t!("doc-fonts-heading")];
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        for (i, value) in [&mut f.body, &mut f.heading].into_iter().enumerate() {
            ui.vertical(|ui| {
                ui.set_width(col);
                ui.label(theme::heading(&names[i]));
                ui.add_space(8.0);
                let shown = match value.as_deref() {
                    Some(n) => font_list::shown_name(n),
                    None => t!("font-with-name", choice = t!("font-auto"), font = autos[i].as_str()),
                };
                let sections = || {
                    let on = value.as_deref();
                    let first = Row { text: t!("font-auto"), note: autos[i].clone(), on: on.is_none(), value: None, keys: Vec::new() };
                    let mut all = vec![Section { title: String::new(), rows: vec![first] }];
                    all.extend(font_list::sections(on, |f| f.japanese, |_| String::new()));
                    all
                };
                if let Some(Outcome::Pick(v)) = font_list::select(ui, col, &shown, &names[i], &mut lists[i], sections, None) {
                    *value = v;
                }
                if value.as_deref().is_some_and(|n| book.get(n, 400).is_none()) {
                    ui.add_space(6.0);
                    let text = theme::note(t!("font-missing-here", used = autos[i].as_str())).color(theme::WARN_INK);
                    widgets::icon_text(ui, Icon::Warn, theme::WARN, text);
                }
            });
        }
    });
    ui.add_space(12.0);
    // Preview
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 128.0), egui::Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, t!("doc-fonts-sample")));
    ui.painter().rect_filled(rect, 8, theme::KINARI);
    let p = ui.painter().with_clip_rect(rect);
    let heading = book.heading(f).map(|x| x.0);
    let body = book.body(f, 400).map(|x| x.0);
    let lines = [
        (&heading, t!("doc-fonts-sample-heading"), 22.0, 12.0),
        (&body, t!("doc-fonts-sample-1"), 16.0, 49.0),
        (&body, t!("doc-fonts-sample-2"), 16.0, 79.0),
    ];
    for (font, text, size, y) in lines {
        if let Some(l) = font {
            font_list::paint_sample(&p, l, &text, size, rect.min + vec2(20.0, y));
        }
    }
    ui.add_space(20.0);
    ui.label(theme::heading(t!("font-embed-section")));
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let text = t!("font-embed-open");
        let w = ui.available_width() - widgets::button_width(ui, ButtonKind::Normal, &text) - 16.0;
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 2.0;
            let names: Vec<String> = embedded.iter().map(|n| font_list::shown_name(n)).collect();
            let now = if names.is_empty() { t!("font-embed-off") } else { t!("font-embed-on", fonts = names.join(&t!("list-separator"))) };
            ui.add(egui::Label::new(theme::body(now)).truncate());
            ui.add(egui::Label::new(theme::note(t!("font-embed-why"))).wrap());
        });
        if widgets::button(ui, ButtonKind::Normal, &text).clicked() {
            act = Some(FontsAct::Embed);
        }
    });
    act
}

/// What was pressed in the "Fonts" section.
enum FontsAct {
    Add,
    Embed,
}
