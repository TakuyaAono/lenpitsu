//! Document settings window: layout (horizontal or manuscript paper), paper and margins, save format and
//! language, title and author (all per document).
//!
//! The window changes a copy, and "OK" puts it into the document. This is not text, so it is not covered by
//! undo, but a change counts as an unsaved change. The save format is the same value as "File type" in the
//! Save As dialog.

use egui::{Color32, Rect, Stroke, StrokeKind, UiBuilder, pos2, vec2};
use pw_i18n::t;
use pw_export::genko;
use pw_export::typeset::Typeset;
use pw_model::{BaseFonts, BodyText, Document, FontEmbedding, GridSetup, Look, MarkKind, Mode, PAPERS, PageSetup, Position};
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
    /// Layout.
    pub mode: Mode,
    /// Paper and margins (for the current layout). `None` is the default.
    pub page: Option<PageSetup>,
    /// Paper and margins of the other layout.
    pub other_page: Option<PageSetup>,
    /// Grid of the manuscript paper. `None` is the default.
    pub grid: Option<GridSetup>,
    /// Character size and line spacing of the body text. `None` is the default.
    pub body_text: Option<BodyText>,
    /// Title set by the author. `None` follows the file name.
    pub title: Option<String>,
    /// Author.
    pub author: String,
    /// Base fonts.
    pub fonts: BaseFonts,
    /// The look. `None` is standard.
    pub look: Option<Look>,
    /// How the fonts to put in the EPUB are decided.
    pub embedding: FontEmbedding,
    /// Fonts to put in the EPUB (when chosen by the user).
    pub embed_fonts: Vec<String>,
    /// Permissions of the AI.
    pub policy: pw_core::AiPolicy,
}

/// The list on the left of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    /// Layout.
    Layout,
    Page,
    Form,
    Meta,
    Fonts,
}

const TABS: [Tab; 5] = [Tab::Layout, Tab::Page, Tab::Form, Tab::Meta, Tab::Fonts];

/// The copy being changed in the window.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Draft {
    pub tab: Tab,
    mode: Mode,
    /// Paper and margins (horizontal, manuscript paper).
    pages: [PageSetup; 2],
    grid: GridSetup,
    /// The text size was corrected to one that fits the paper.
    shrunk: bool,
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
    embedding: FontEmbedding,
    embed_fonts: Vec<String>,
    /// Do not show font warnings for this document (remembered only on this PC).
    quiet: bool,
    /// Replacements of per-character fonts (decided in "Choose fonts to include", in the order decided).
    replace: Vec<Replace>,
}

/// Index into [`Draft::pages`].
fn slot(mode: Mode) -> usize {
    usize::from(mode == Mode::Genko)
}

/// What becomes text only on manuscript pages.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Lost {
    pub tables: usize,
    pub math: usize,
    pub pictures: usize,
    /// The first place. If it has no characters (an empty cell, a picture without a description), the next
    /// place that has some.
    pub first: Option<Position>,
}

impl Lost {
    pub(super) fn of(doc: &Document) -> Self {
        let mut out = Self::default();
        let mut table = None;
        for b in doc.blocks() {
            let cell = b.kind().cell().map(|c| c.table);
            let new_table = cell.is_some() && cell != table;
            table = cell;
            let math: Vec<usize> = b.marks().iter().filter(|m| matches!(m.kind, MarkKind::Math { .. })).map(|m| m.range.start).collect();
            let picture = b.picture();
            out.tables += usize::from(new_table);
            out.math += math.len();
            out.pictures += usize::from(picture.is_some());
            let written = picture.map_or(!b.is_empty(), |p| !p.alt.is_empty());
            if out.first.is_none() && out.count() > 0 && written {
                out.first = Some(Position::new(b.id.clone(), if cell.is_some() { 0 } else { math.into_iter().min().unwrap_or(0) }));
            }
        }
        out
    }

    pub(super) fn count(&self) -> usize {
        self.tables + self.math + self.pictures
    }

    /// The note shown above the layout settings. Lists only what the document has.
    fn note(&self) -> Option<String> {
        let mut items = Vec::new();
        for (key, n) in [("genko-lost-tables", self.tables), ("genko-lost-math", self.math), ("genko-lost-pictures", self.pictures)] {
            if n > 0 {
                items.push(pw_i18n::tr_args(key, &[("count", n.into())]));
            }
        }
        let list = match items.as_slice() {
            [] => return None,
            [a] => a.clone(),
            [a, b] => t!("genko-lost-two", a = a.as_str(), b = b.as_str()),
            [a, b, c, ..] => t!("genko-lost-three", a = a.as_str(), b = b.as_str(), c = c.as_str()),
        };
        Some(t!("genko-lost", list = list, count = self.count()))
    }
}

impl Draft {
    fn page(&self) -> PageSetup {
        self.pages[slot(self.mode)]
    }

    /// The largest text that fits the paper.
    fn max_size(&self) -> u16 {
        genko::max_size(self.pages[slot(Mode::Genko)], self.grid)
    }

    /// If the chosen size does not fit the paper, corrects it to one that does.
    fn fit_size(&mut self) {
        let max = self.max_size().max(GridSetup::MIN_SIZE);
        if self.grid.size.is_some_and(|s| s > max) {
            self.grid.size = Some(max);
            self.shrunk = true;
        }
    }

    /// A copy of the document with the contents of the window (fonts only).
    pub(super) fn preview(&self, doc: &Document) -> Document {
        let mut d = doc.clone();
        d.fonts = self.fonts.clone();
        d.embedding = self.embedding;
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
        self.embedding = FontEmbedding::Chosen;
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
            mode: doc.mode,
            page: doc.page,
            other_page: doc.other_page,
            grid: doc.grid,
            body_text: doc.body_text,
            title: (!doc.meta.title_from_file).then(|| doc.meta.title.clone()),
            author: doc.meta.author.clone(),
            fonts: doc.fonts.clone(),
            look: doc.look.clone(),
            embedding: doc.embedding,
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

    /// Changes the layout. The text stays the same, and the paper and margins become those last used with
    /// that layout.
    pub fn set_mode(&mut self, mode: Mode) {
        self.session.doc_for_ops().set_mode(mode);
    }

    /// Changes the grid of the manuscript paper. If it equals the default, goes back to "not specified".
    pub fn set_grid(&mut self, g: GridSetup) {
        let g = g.normalized();
        self.session.doc_for_ops().grid = (g != GridSetup::default()).then_some(g);
    }

    /// Switches to horizontal, and says so in the bar at the bottom.
    pub(super) fn make_horizontal(&mut self) {
        if self.session.doc().mode != Mode::Yokogaki {
            self.set_mode(Mode::Yokogaki);
            self.notify(t!("page-now-yokogaki"));
        }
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
            mode: f.mode,
            pages: [Mode::Yokogaki, Mode::Genko].map(|m| self.session.doc().page_for(m)),
            grid: self.session.doc().grid_setup(),
            shrunk: false,
            text,
            pitch_ratio: text.ratio(),
            reflow_only: f.reflow_only,
            other_language: !listed(&f.language),
            language: f.language,
            opened: (title.clone(), f.author.clone()),
            title,
            author: f.author,
            fonts: f.fonts,
            embedding: f.embedding,
            embed_fonts: f.embed_fonts,
            quiet: self.font_warnings_off(),
            replace: Vec::new(),
        }
    }

    /// Opens the document settings window.
    pub(super) fn open_doc_settings(&mut self, tab: Tab) {
        self.doc_auto_fonts = None;
        self.doc_settings = Some(self.draft(tab));
    }

    /// Opens "Layout" with manuscript paper chosen.
    pub(super) fn open_genko_settings(&mut self) {
        self.doc_auto_fonts = None;
        self.doc_settings = Some(Draft { mode: Mode::Genko, ..self.draft(Tab::Layout) });
    }

    /// Whether something was changed in the window and not confirmed yet.
    pub(super) fn doc_settings_changed(&self) -> bool {
        self.doc_settings.as_ref().is_some_and(|d| {
            let (title, author) = d.opened.clone();
            *d != Draft { title, author, opened: d.opened.clone(), ..self.draft(d.tab) }
        })
    }

    fn apply_doc_settings(&mut self, mut d: Draft) {
        let was = self.session.doc().mode;
        d.fit_size();
        // The paper of each layout is put in while that layout is on
        for mode in [Mode::Yokogaki, Mode::Genko] {
            self.session.doc_for_ops().set_mode(mode);
            self.set_page_setup(d.pages[slot(mode)]);
        }
        self.session.doc_for_ops().set_mode(was);
        self.set_grid(d.grid);
        if d.mode == Mode::Yokogaki {
            self.make_horizontal();
        } else if was != Mode::Genko {
            self.set_mode(Mode::Genko);
        }
        self.set_body_text(d.text);
        self.session.doc_for_ops().fonts = d.fonts.clone();
        self.session.doc_for_ops().embedding = d.embedding;
        self.session.doc_for_ops().embed_fonts = d.embed_fonts.clone();
        self.set_font_warnings_off(d.quiet);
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
            left_button: None,
            buttons: &[
                FooterButton { kind: ButtonKind::Primary, text: &ok, enabled: language_ok },
                FooterButton { kind: ButtonKind::Normal, text: &cancel, enabled: true },
            ],
            focus_button: Some(0),
        };
        let lost = if draft.tab == Tab::Layout && draft.mode == Mode::Genko { Lost::of(self.session.doc()).note() } else { None };
        // The name shown faintly in the box when the title is empty (the file name)
        let hint = self.title.clone();
        let mut fonts_act = None;
        let mut lists = std::mem::take(&mut self.doc_font_lists);
        let auto = if draft.tab == Tab::Form { self.auto_fonts(&draft) } else { AutoFonts::default() };
        let was = self.session.doc().embedding;
        let as_body = self.session.doc().look.as_ref().is_some_and(|l| l.body_heading);
        let out = show(ctx, &d, |ui, _| {
            let names = [t!("doc-settings-layout"), t!("doc-settings-page"), t!("doc-settings-form"), t!("doc-settings-meta"), t!("doc-settings-fonts")];
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let at = TABS.iter().position(|t| *t == draft.tab).unwrap_or(0);
            let (picked, ()) = widgets::with_nav(ui, at, &names, false, |ui| match draft.tab {
                Tab::Layout => layout_tab(ui, &mut draft, lost.as_deref()),
                Tab::Page => page_tab(ui, &mut draft),
                Tab::Form => widgets::padded(ui, "pw-doc-form", |ui| fonts_act = form_tab(ui, &mut draft, &auto, was)),
                Tab::Meta => widgets::padded(ui, "pw-doc-meta", |ui| meta_tab(ui, &mut draft, &hint)),
                Tab::Fonts => widgets::padded(ui, "pw-doc-fonts", |ui| {
                    fonts_act = fonts_tab(ui, Typeset::of(&draft.language), as_body, &mut draft.fonts, draft.embedding, &mut lists);
                }),
            });
            if let Some(i) = picked {
                lists = [None, None];
                draft.tab = TABS[i];
            }
        });
        // Also look at a language tag edited in the same frame (when confirmed with Enter)
        if out.button == Some(0) && pw_i18n::normalize_tag(&draft.language).is_some() {
            self.doc_settings = None;
            self.apply_doc_settings(draft);
        } else if out.cancelled || out.button == Some(1) {
            self.doc_settings = None;
        } else {
            self.doc_settings = Some(draft);
            self.doc_font_lists = lists;
            match fonts_act {
                Some(FontsAct::Add) => self.open_font_get(),
                Some(FontsAct::Embed) => self.open_font_embed(),
                Some(FontsAct::Form) => {
                    if let Some(d) = &mut self.doc_settings {
                        d.tab = Tab::Form;
                    }
                }
                None => {}
            }
        }
    }
}

/// The fonts that "Redistributable fonts" includes, and those it does not (family names).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct AutoFonts {
    inside: Vec<String>,
    outside: Vec<String>,
}

/// The settings when [`AutoFonts`] was computed (reused if they are the same).
#[derive(Clone)]
pub(super) struct AutoFontsKey {
    rev: u64,
    fonts: BaseFonts,
    language: String,
    replace: Vec<Replace>,
    book: std::sync::Arc<pw_export::fonts::FontBook>,
}

impl App {
    /// What the settings of the document and the pages laid out before tell.
    fn auto_fonts(&mut self, d: &Draft) -> AutoFonts {
        let key = AutoFontsKey {
            rev: self.session.doc().rev(),
            fonts: d.fonts.clone(),
            language: d.language.clone(),
            replace: d.replace.clone(),
            book: pw_export::fonts::book(),
        };
        if let Some((k, a)) = &self.doc_auto_fonts
            && (k.rev, &k.fonts, &k.language, &k.replace) == (key.rev, &key.fonts, &key.language, &key.replace)
            && std::sync::Arc::ptr_eq(&k.book, &key.book)
        {
            return a.clone();
        }
        let mut doc = d.preview(self.session.doc());
        doc.meta.language.clone_from(&d.language);
        let mut names: Vec<String> = font_use::used(&doc, &key.book).into_iter().filter(|u| !u.math && !u.missing).map(|u| u.name).collect();
        // Fonts used as substitutes for missing characters are not known until it is laid out
        if d.fonts == self.session.doc().fonts && d.replace.is_empty() && self.saved_rev == key.rev {
            names.extend(self.layout_cache.left_out().iter().cloned());
        }
        let outside: Vec<String> = self.left_fonts(&names).into_iter().map(|l| l.family).collect();
        let mut inside: Vec<String> = Vec::new();
        for n in &names {
            let Some(f) = key.book.family(n) else { continue };
            if !outside.contains(&f.names[0]) && !inside.contains(&f.names[0]) {
                inside.push(f.names[0].clone());
            }
        }
        let a = AutoFonts { inside, outside };
        self.doc_auto_fonts = Some((key, a.clone()));
        a
    }
}

/// Settings on the left, sample on the right. `width` is the width of the settings.
fn beside_preview(ui: &mut egui::Ui, id: &str, width: f32, d: &mut Draft, add: impl FnOnce(&mut egui::Ui, &mut Draft)) {
    let full = ui.available_rect_before_wrap();
    let (left, right) = full.split_left_right_at_x((full.left() + width + 48.0).min(full.right()));
    widgets::padded(&mut ui.new_child(UiBuilder::new().max_rect(left)), id, |ui| add(ui, d));
    preview(ui, right, d);
}

/// "Reset to default" without a frame. The left edge of its text is aligned with the heading.
fn reset_button(ui: &mut egui::Ui) -> bool {
    let reset = t!("page-reset");
    let size = vec2(widgets::button_width(ui, ButtonKind::Quiet, &reset), theme::CONTROL_HEIGHT);
    let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut quiet = ui.new_child(UiBuilder::new().max_rect(r.translate(vec2(-8.0, 0.0))));
    widgets::button(&mut quiet, ButtonKind::Quiet, &reset).clicked()
}

/// Makes it a number in steps of 0.1.
fn tenths(v: f32) -> u16 {
    (v * 10.0).round() as u16
}

/// "Layout". `lost` is the note about what becomes text only on manuscript paper.
fn layout_tab(ui: &mut egui::Ui, d: &mut Draft, lost: Option<&str>) {
    if let Some(text) = lost {
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::Frame::new().fill(theme::WARN_TINT).inner_margin(egui::Margin::symmetric(24, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::icon_text(ui, Icon::Warn, theme::WARN, theme::note(text).color(theme::WARN_INK));
        });
    }
    let names = [t!("layout-horizontal"), t!("layout-manuscript")];
    let names = [names[0].as_str(), names[1].as_str()];
    let text = [(t!("page-text-size"), "pt".to_string()), (t!("page-text-pitch"), "pt".to_string())];
    let grid = [(t!("grid-chars"), t!("grid-chars.unit")), (t!("grid-lines"), t!("grid-lines.unit"))];
    // Made wider in languages with long item names
    let need = text.iter().chain(&grid).map(|(l, u)| widgets::number_width(ui, l, u)).fold(124.0, f32::max);
    let inner = (need * 2.0 + 24.0).max(widgets::segmented_width(ui, &names));
    let col = (inner - 24.0) / 2.0;
    beside_preview(ui, "pw-doc-layout", inner, d, |ui, d| {
        ui.label(theme::heading(t!("layout-direction")));
        ui.add_space(10.0);
        let at = slot(d.mode);
        if let Some(i) = widgets::segmented(ui, inner, at, &names.map(|n| (None, n))) {
            d.mode = [Mode::Yokogaki, Mode::Genko][i];
        }
        ui.add_space(16.0);
        match d.mode {
            Mode::Yokogaki => text_fields(ui, d, col, &text),
            Mode::Genko => grid_fields(ui, d, inner, col, &grid),
        }
    });
}

/// Characters of horizontal body text.
fn text_fields(ui: &mut egui::Ui, d: &mut Draft, col: f32, labels: &[(String, String); 2]) {
    ui.label(theme::heading(t!("page-text")));
    ui.add_space(10.0);
    let pt = |v: u16| f32::from(v) / 10.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        let t = &mut d.text;
        let mut size = pt(t.size);
        if widgets::number(ui, col, &labels[0].0, &mut size, 5.0..=40.0, "pt") {
            // Compute from the remembered ratio, not from the current line spacing (so that the "1" while
            // typing "12" does not break the ratio)
            *t = BodyText::with_ratio(tenths(size), d.pitch_ratio);
        }
        // Read the value after the size change (the earlier value would be rounded up by the new lower limit
        // and change the line spacing too)
        let mut pitch = pt(t.pitch);
        if widgets::number(ui, col, &labels[1].0, &mut pitch, pt(t.size)..=pt(t.size) * 4.0, "pt") {
            *t = BodyText { pitch: tenths(pitch), ..*t }.normalized();
            d.pitch_ratio = t.ratio();
        }
    });
    ui.add_space(20.0);
    if reset_button(ui) {
        d.text = BodyText::default();
        d.pitch_ratio = d.text.ratio();
    }
}

/// List of grids (characters, lines).
const GRIDS: [(u16, u16); 2] = [(20, 20), (20, 10)];

/// Grid of the manuscript paper.
fn grid_fields(ui: &mut egui::Ui, d: &mut Draft, inner: f32, col: f32, labels: &[(String, String); 2]) {
    let before = d.grid;
    // The text size is not corrected while a number is being typed
    let mut typing = false;
    ui.label(theme::heading(t!("grid-title")));
    ui.add_space(10.0);
    let g = &mut d.grid;
    let items = GRIDS.map(|(c, l)| ((g.chars, g.lines) == (c, l), t!("grid-preset", count = u32::from(c) * u32::from(l), chars = c, lines = l)));
    let shown = items.iter().find(|i| i.0).map_or_else(|| t!("grid-custom"), |i| i.1.clone());
    if let Some(i) = widgets::select(ui, "pw-grid", inner, &shown, &t!("grid-title"), &items) {
        (g.chars, g.lines) = GRIDS[i];
    }
    ui.add_space(8.0);
    let counts = f32::from(*GridSetup::COUNTS.start())..=f32::from(*GridSetup::COUNTS.end());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        for (v, (name, unit)) in [&mut g.chars, &mut g.lines].into_iter().zip(labels) {
            let mut n = f32::from(*v);
            let r = widgets::number_field(ui, col, name, &mut n, counts.clone(), unit);
            typing |= r.has_focus();
            if r.changed() {
                *v = n.round() as u16;
            }
        }
    });
    ui.add_space(8.0);
    let max = d.max_size();
    let mut size = f32::from(d.grid.size.unwrap_or(max)) / 10.0;
    let free = d.grid.size.is_some();
    ui.add_enabled_ui(free, |ui| {
        // Sizes that do not fit the paper can be typed too, and are corrected on leaving the box
        let least = if free { f32::from(GridSetup::MIN_SIZE) / 10.0 } else { 0.0 };
        let r = widgets::number_field(ui, inner, &t!("grid-size"), &mut size, least..=999.0, "pt");
        typing |= r.has_focus();
        if free && r.changed() {
            d.grid.size = Some(tenths(size));
        }
    });
    if d.grid != before {
        d.shrunk = false;
    }
    let over = d.grid.size.is_some_and(|s| s > max.max(GridSetup::MIN_SIZE));
    if !typing {
        d.fit_size();
    }
    let max = d.max_size();
    let note = if max < GridSetup::MIN_SIZE {
        Some(t!("grid-too-small"))
    } else if over || d.shrunk {
        Some(t!("grid-too-large", max = f64::from(max) / 10.0))
    } else {
        None
    };
    if let Some(n) = note {
        ui.add_space(4.0);
        widgets::icon_text(ui, Icon::Warn, theme::WARN, theme::note(n).color(theme::WARN_INK));
        ui.add_space(4.0);
    }
    if widgets::checkbox(ui, !free, &t!("grid-fit")).clicked() {
        d.grid.size = if free { None } else { Some(max.max(GridSetup::MIN_SIZE)) };
        d.shrunk = false;
    }
    let g = &mut d.grid;
    if widgets::checkbox(ui, g.ruled, &t!("grid-ruled")).clicked() {
        g.ruled = !g.ruled;
    }
    ui.add_space(8.0);
    ui.label(theme::heading(t!("grid-edges")));
    ui.add_space(4.0);
    if widgets::checkbox(ui, g.hang, &t!("grid-hang")).clicked() {
        g.hang = !g.hang;
    }
    if widgets::checkbox(ui, g.strict, &t!("grid-strict")).clicked() {
        g.strict = !g.strict;
    }
    ui.add_space(2.0);
    if reset_button(ui) {
        d.grid = GridSetup::default();
        d.shrunk = false;
    }
}

/// "Paper and margins".
fn page_tab(ui: &mut egui::Ui, d: &mut Draft) {
    let labels = [t!("page-top"), t!("page-bottom"), t!("page-left"), t!("page-right")];
    // Margins in 2 columns. Widen for languages with long labels
    let col = labels.iter().map(|l| widgets::number_width(ui, l, "mm")).fold(124.0, f32::max);
    let inner = col * 2.0 + 24.0;
    beside_preview(ui, "pw-doc-page", inner, d, |ui, d| {
        let mode = d.mode;
        let p = &mut d.pages[slot(mode)];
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
        if mode == Mode::Genko {
            // The grid is placed at the center of the paper, so there is only one margin
            let name = t!("page-all-sides");
            let mut v = f32::from(genko::margin(*p)) / 10.0;
            let max = f32::from(genko::max_margin(*p)) / 10.0;
            let w = widgets::number_width(ui, &name, "mm").max(col);
            if widgets::number(ui, w, &name, &mut v, 0.0..=max, "mm") {
                let v = tenths(v);
                *p = PageSetup { top: v, bottom: v, left: v, right: v, ..*p }.normalized();
            }
            ui.add_space(8.0);
        } else {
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
                let [top, bottom, left, right] = v.map(tenths);
                *p = PageSetup { top, bottom, left, right, ..*p }.normalized();
            }
        }
        ui.add_space(12.0);
        if reset_button(ui) {
            *p = PageSetup::default_for(mode);
        }
    });
}

/// Paper preview.
fn preview(ui: &mut egui::Ui, area: Rect, d: &Draft) {
    let (p, t, g, mode) = (d.page(), d.text, d.grid, d.mode);
    if area.width() < 140.0 {
        return;
    }
    let paint = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    paint.rect_filled(area, 0, theme::KINARI);
    paint.vline(area.left(), area.y_range(), Stroke::new(1.0, theme::RULE));
    let (chars, lines) = match mode {
        Mode::Yokogaki => pw_export::layout::yokogaki_capacity(p, t),
        Mode::Genko => (g.chars.into(), g.lines.into()),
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
            // Even without lines, the grid is shown faintly so that its place can be seen
            let color = if g.ruled { Color32::from_rgb(0xD9, 0x9A, 0x8C) } else { Color32::from_rgb(0xEE, 0xE2, 0xDE) };
            let line = Stroke::new(0.7, color);
            for [x, y, w, h] in genko::columns_mm(p, g) {
                let col = Rect::from_min_size(sheet.min + vec2(x, y) * k, vec2(w, h) * k);
                paint.rect_stroke(col, 0, line, StrokeKind::Middle);
                for i in 1..g.chars {
                    paint.hline(col.x_range(), col.top() + col.height() * f32::from(i) / f32::from(g.chars), line);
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

fn form_tab(ui: &mut egui::Ui, d: &mut Draft, auto: &AutoFonts, was: FontEmbedding) -> Option<FontsAct> {
    ui.label(theme::heading(t!("doc-settings-saved-form")));
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let cards = [
            (false, Icon::FixedPages, t!("doc-settings-fixed"), t!("doc-settings-fixed.note")),
            (true, Icon::FlowingText, t!("doc-settings-reflow"), t!("doc-settings-reflow.note")),
        ];
        let width = (ui.available_width() - 12.0) / 2.0;
        let height = cards.iter().map(|(_, i, n, t)| widgets::choice_card_height(ui, width, *i, n, t)).fold(0.0, f32::max);
        let size = vec2(width, height);
        for (reflow, icon, name, text) in cards {
            if widgets::choice_card(ui, size, d.reflow_only == reflow, icon, &name, &text).clicked() {
                d.reflow_only = reflow;
            }
        }
    });
    ui.add_space(20.0);
    let act = embedding_fields(ui, d, auto, was);
    ui.add_space(20.0);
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
    act
}

/// "Included fonts". `was` is the choice in the current document.
fn embedding_fields(ui: &mut egui::Ui, d: &mut Draft, auto: &AutoFonts, was: FontEmbedding) -> Option<FontsAct> {
    use FontEmbedding::{Auto, Chosen, Never};
    let mut act = None;
    ui.label(theme::heading(t!("embed")));
    ui.add_space(10.0);
    let (names, kinds) = if d.reflow_only {
        // "Redistributable fonts" is only shown as "None", so that it comes back when the form is set to
        // fixed again
        (vec![t!("embed-none"), t!("embed-choose")], vec![if d.embedding == Auto || (d.embedding == Chosen && was == Auto) { Auto } else { Never }, Chosen])
    } else {
        (vec![t!("embed-auto"), t!("embed-choose"), t!("embed-none")], vec![Auto, Chosen, Never])
    };
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let at = kinds.iter().position(|k| *k == d.embedding).unwrap_or(0);
    if let Some(i) = widgets::segmented_fit(ui, at, &names)
        && i != at
    {
        // When choosing for the first time, what would have been included is already selected
        if kinds[i] == Chosen && d.embed_fonts.is_empty() && d.embedding == Auto && !d.reflow_only {
            d.embed_fonts.clone_from(&auto.inside);
        }
        d.embedding = kinds[i];
    }
    ui.add_space(8.0);
    let shown = |v: &[String]| v.iter().map(|n| font_list::shown_name(n)).collect::<Vec<_>>().join(&t!("list-separator"));
    let note = |ui: &mut egui::Ui, s: String| ui.add(egui::Label::new(theme::note(s)).wrap());
    ui.spacing_mut().item_spacing.y = 4.0;
    match d.embedding {
        Chosen => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let text = t!("font-embed-open");
                let w = ui.available_width() - widgets::button_width(ui, ButtonKind::Normal, &text) - 16.0;
                ui.vertical(|ui| {
                    ui.set_width(w);
                    ui.add_space(5.0);
                    let s = if d.embed_fonts.is_empty() { t!("font-embed-none") } else { shown(&d.embed_fonts) };
                    ui.add(egui::Label::new(theme::body(s)).wrap());
                });
                if widgets::button(ui, ButtonKind::Normal, &text).clicked() {
                    act = Some(FontsAct::Embed);
                }
            });
        }
        _ if d.reflow_only => drop(note(ui, t!("embed-reflow-note"))),
        Never => drop(note(ui, t!("embed-none-note"))),
        Auto => {
            if !auto.inside.is_empty() {
                widgets::icon_text(ui, Icon::Check, theme::INSERT_GREEN, theme::note(t!("embed-in", fonts = shown(&auto.inside))));
            }
            if !auto.outside.is_empty() {
                let text = theme::note(t!("embed-out", fonts = shown(&auto.outside))).color(theme::WARN_INK);
                widgets::marked_text(ui, Icon::Warn, theme::WARN, text);
            }
            note(ui, t!("embed-why"));
        }
    }
    if !d.reflow_only && d.embedding != Never {
        ui.add_space(4.0);
        super::font_warn::quiet_check(ui, &mut d.quiet, &t!("embed-quiet-note"));
    }
    act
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

/// Sample text. When the UI language uses different characters from the language of the document, it is in
/// the language of the document.
pub(super) fn sample_texts(t: &Typeset) -> [String; 3] {
    let ui = pw_i18n::language();
    let same = Typeset::of(&ui).index() == t.index();
    thread_local! {
        static OTHER: std::cell::RefCell<Option<(usize, [String; 3])>> = const { std::cell::RefCell::new(None) };
    }
    if same {
        return [t!("doc-fonts-sample-heading"), t!("doc-fonts-sample-1"), t!("doc-fonts-sample-2")];
    }
    OTHER.with_borrow_mut(|o| {
        if o.as_ref().is_none_or(|o| o.0 != t.index()) {
            let l = pw_i18n::Catalog::embedded().localizer(&t.language);
            *o = Some((t.index(), ["doc-fonts-sample-heading", "doc-fonts-sample-1", "doc-fonts-sample-2"].map(|k| l.get(k, None))));
        }
        o.as_ref().expect("入れたばかり").1.clone()
    })
}

/// The base fonts. `as_body` is whether the look makes headings set to "Automatic" follow the text. `t` is
/// the definition of the typesetting for the language of the document (`docs/screens/dialogs/Fonts.dc.html`).
/// `lists` are the open lists (text, headings).
fn fonts_tab(ui: &mut egui::Ui, t: &'static Typeset, as_body: bool, f: &mut BaseFonts, embedding: FontEmbedding, lists: &mut [Option<FontList>; 2]) -> Option<FontsAct> {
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
    let autos = [book.body(t, &auto, 400), if as_body { book.body(t, f, 400) } else { book.heading(t, &auto) }].map(|x| x.map(|x| font_list::shown_name(&x.0.font.family)).unwrap_or_default());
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
                    all.extend(font_list::sections(on, |f| f.covers(t), |_| String::new()));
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
    let heading = book.heading_for(t, f, as_body, 700).map(|x| x.0);
    let body = book.body(t, f, 400).map(|x| x.0);
    let texts = sample_texts(t);
    let lines = [
        (&heading, &texts[0], 22.0, 12.0),
        (&body, &texts[1], 16.0, 49.0),
        (&body, &texts[2], 16.0, 79.0),
    ];
    for (font, text, size, y) in lines {
        if let Some(l) = font {
            font_list::paint_sample(&p, l, text, size, rect.min + vec2(20.0, y));
        }
    }
    ui.add_space(20.0);
    ui.label(theme::heading(t!("embed")));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(theme::body(match embedding {
            FontEmbedding::Auto => t!("embed-auto"),
            FontEmbedding::Chosen => t!("embed-choose"),
            FontEmbedding::Never => t!("embed-none"),
        }));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::link(ui, &t!("embed-change")).clicked() {
                act = Some(FontsAct::Form);
            }
        });
    });
    act
}

/// What was pressed in the "Fonts" section.
enum FontsAct {
    Add,
    Embed,
    /// Moves to "Saved form and language".
    Form,
}
