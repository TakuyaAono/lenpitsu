//! The ribbon.
//!
//! - Tab names and layout follow Word; icons, colors, logo and command names are our own
//! - Can switch between the normal view and the one-line view (the contents of a tab in one row of small
//!   buttons)
//! - Command search: besides our own display names, commands can be found by the names used in Word (aliases)
//! - The following two are not made, because of patents in force: switching the scroll position of the text
//!   with each tab, and placing a document preview and an update button in the ribbon. The ribbon only
//!   returns commands and never touches how the text is shown (scroll position and so on)
//!
//! A pressed command is returned as [`CommandId`]. The caller runs it.

use egui::{Align2, Color32, FontId, Key, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use pw_core::command::{self, CommandId, ids};
use pw_i18n::t;

use crate::{icons, theme};

/// Size of a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// Name below the icon (for frequently used ones).
    Large,
    /// Name to the right of the icon (stacked up to three high).
    Small,
    /// The font name box (placed at the top of the group, with the other buttons in 2 rows below).
    Field,
}

/// What the font box shows (passed by the caller every frame).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontField {
    pub text: String,
    /// Text shown pale on the right ("Body" and so on).
    pub note: String,
    /// A font not on this PC.
    pub missing: bool,
    pub enabled: bool,
    pub tip: String,
    /// The list is open.
    pub open: bool,
}

/// The range asked about now, shown below "Proofreading options" (passed by the caller every frame).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProofRange {
    pub text: String,
    /// Characters are selected.
    pub strong: bool,
    /// The description of "Ask AI to proofread". The usual one if empty.
    pub tip: String,
    /// The longest text that may appear (its width is reserved).
    pub widest: [String; 2],
}

/// One button of the ribbon.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub cmd: CommandId,
    pub size: Size,
}

/// Group of buttons.
#[derive(Clone, Debug)]
pub struct Group {
    /// Key in the language files of the name of the group (our own).
    pub key: &'static str,
    pub items: Vec<Item>,
}

/// Tab.
#[derive(Clone, Debug)]
pub struct Tab {
    pub id: &'static str,
    /// Key in the language files of the tab name (follows Word).
    pub key: &'static str,
    pub groups: Vec<Group>,
    /// Our own tab (AI) stands out in indigo.
    pub accent: bool,
}

/// Current state of a command (answered by the caller).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CmdState {
    pub enabled: bool,
    /// Pressed state (such as when the caret is in bold text).
    pub checked: bool,
    /// Key of the text for the reason it is unavailable (shown in the tooltip).
    pub why: Option<&'static str>,
}

impl Default for CmdState {
    fn default() -> Self {
        Self {
            enabled: true,
            checked: false,
            why: None,
        }
    }
}

fn l(cmd: CommandId) -> Item {
    Item {
        cmd,
        size: Size::Large,
    }
}

fn s(cmd: CommandId) -> Item {
    Item {
        cmd,
        size: Size::Small,
    }
}

fn g(key: &'static str, items: Vec<Item>) -> Group {
    Group { key, items }
}

impl Tab {
    /// Tab name (in the current language).
    pub fn label(&self) -> String {
        pw_i18n::tr(self.key)
    }
}

impl Group {
    /// Name of the group (in the current language).
    pub fn label(&self) -> String {
        pw_i18n::tr(self.key)
    }
}

/// The default tabs (the 8 tabs of the specification, in the same order as Word).
pub fn default_tabs() -> Vec<Tab> {
    let tab = |id, key, groups| Tab {
        id,
        key,
        groups,
        accent: false,
    };
    vec![
        tab(
            "file",
            "tab-file",
            vec![
                g(
                    "group-file-document",
                    vec![l(ids::NEW), l(ids::OPEN), l(ids::SAVE), s(ids::SAVE_AS)],
                ),
                g("group-file-history", vec![l(ids::HISTORY)]),
                g(
                    "group-file-export",
                    vec![
                        l(ids::EXPORT_PDF),
                        s(ids::EXPORT_DOCX),
                        s(ids::EXPORT_MD),
                        s(ids::EXPORT_EPUB_FIXED),
                        s(ids::EXPORT_EPUB_REFLOW),
                    ],
                ),
                g("group-file-print", vec![l(ids::PRINT)]),
                g("group-file-about", vec![l(ids::ABOUT)]),
            ],
        ),
        tab(
            "home",
            "tab-home",
            vec![
                g("group-home-undo", vec![s(ids::UNDO), s(ids::REDO)]),
                g(
                    "group-home-clipboard",
                    vec![l(ids::PASTE), s(ids::CUT), s(ids::COPY)],
                ),
                g(
                    "group-home-font",
                    vec![
                        Item { cmd: ids::HOME_FONT, size: Size::Field },
                        s(ids::BOLD),
                        s(ids::ITALIC),
                        s(ids::UNDERLINE),
                        s(ids::STRIKE),
                        s(ids::SUPERSCRIPT),
                        s(ids::SUBSCRIPT),
                    ],
                ),
                g(
                    "group-home-paragraph",
                    vec![
                        s(ids::BULLETS),
                        s(ids::NUMBERING),
                        s(ids::INDENT_LESS),
                        s(ids::INDENT_MORE),
                    ],
                ),
                g(
                    "group-home-styles",
                    vec![
                        l(ids::STYLE_BODY),
                        l(ids::HEADING1),
                        l(ids::HEADING2),
                        l(ids::HEADING3),
                    ],
                ),
                g(
                    "group-home-find",
                    vec![s(ids::FIND), s(ids::REPLACE), s(ids::SELECT_ALL)],
                ),
            ],
        ),
        tab(
            "insert",
            "tab-insert",
            vec![
                g("group-insert-table", vec![l(ids::INSERT_TABLE)]),
                g("group-insert-image", vec![l(ids::INSERT_IMAGE)]),
                g("group-insert-math", vec![l(ids::INSERT_MATH)]),
                g(
                    "group-insert-notes",
                    vec![l(ids::INSERT_FOOTNOTE), l(ids::INSERT_TOC)],
                ),
                g(
                    "group-insert-japanese",
                    vec![l(ids::INSERT_RUBY), l(ids::INSERT_TCY)],
                ),
                g("group-insert-page", vec![l(ids::PAGE_BREAK)]),
            ],
        ),
        tab(
            "design",
            "tab-design",
            vec![
                g("group-design-theme", vec![l(ids::THEME)]),
                g("group-design-look", vec![l(ids::COLORS), l(ids::FONTS), l(ids::USED_FONTS)]),
                g("group-design-styles", vec![l(ids::EDIT_STYLES)]),
            ],
        ),
        tab(
            "layout",
            "tab-layout",
            vec![
                g(
                    "group-layout-page",
                    vec![l(ids::PAPER), l(ids::MARGINS), l(ids::ORIENTATION)],
                ),
                g(
                    "group-layout-direction",
                    vec![l(ids::YOKOGAKI), l(ids::GENKO), s(ids::GRID)],
                ),
                g("group-layout-columns", vec![l(ids::COLUMNS)]),
                g("group-layout-document", vec![l(ids::DOCUMENT_FORMAT)]),
            ],
        ),
        tab(
            "review",
            "tab-review",
            vec![
                g(
                    "group-review-proposals",
                    vec![
                        l(ids::ACCEPT),
                        l(ids::REJECT),
                        s(ids::PREV_PROPOSAL),
                        s(ids::NEXT_PROPOSAL),
                        s(ids::ACCEPT_ALL_BUT_DELETE),
                    ],
                ),
                g("group-review-writing", vec![l(ids::PROOFREAD), s(ids::PROOFREAD_OPTIONS), l(ids::WORD_COUNT)]),
            ],
        ),
        Tab {
            id: "ai",
            key: "tab-ai",
            groups: vec![
                g("group-ai-connect", vec![l(ids::AI_CONNECT)]),
                g(
                    "group-ai-permission",
                    vec![
                        l(ids::AI_READ_ONLY),
                        l(ids::AI_APPROVAL),
                        l(ids::AI_AUTO),
                        l(ids::AI_PROTECT),
                    ],
                ),
                g("group-ai-record", vec![l(ids::AI_LOG), l(ids::AI_REVERT)]),
            ],
            accent: true,
        },
        tab(
            "view",
            "tab-view",
            vec![
                g(
                    "group-view-views",
                    vec![l(ids::VIEW_EDIT), l(ids::VIEW_PAGE)],
                ),
                g(
                    "group-view-show",
                    vec![l(ids::VIEW_OUTLINE), l(ids::VIEW_PROPOSALS)],
                ),
                g(
                    "group-view-zoom",
                    vec![s(ids::ZOOM_IN), s(ids::ZOOM_OUT), s(ids::ZOOM_100)],
                ),
                g("group-view-ribbon", vec![l(ids::RIBBON_COMPACT)]),
                g("group-view-language", vec![l(ids::LANGUAGE)]),
            ],
        ),
    ]
}

/// State of the ribbon.
pub struct Ribbon {
    tabs: Vec<Tab>,
    active: usize,
    compact: bool,
    search: String,
    search_sel: usize,
    search_focus_request: bool,
    search_has_focus: bool,
    popup_rect: Option<Rect>,
    font: FontField,
    range: ProofRange,
    field_rect: Option<Rect>,
}

impl Default for Ribbon {
    fn default() -> Self {
        Self::new()
    }
}

const LARGE_H: f32 = 74.0;
const SMALL_H: f32 = 22.0;
const GROUP_LABEL_H: f32 = 16.0;
/// The space to the left of the range line (aligned with the name of the button above).
const RANGE_LEFT: f32 = SMALL_H + 5.0;
const SEARCH_MAX_HITS: usize = 8;

impl Ribbon {
    pub fn new() -> Self {
        Self {
            tabs: default_tabs(),
            active: 1, // Home
            compact: false,
            search: String::new(),
            search_sel: 0,
            search_focus_request: false,
            search_has_focus: false,
            popup_rect: None,
            font: FontField::default(),
            range: ProofRange::default(),
            field_rect: None,
        }
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn set_active_tab(&mut self, id: &str) {
        if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
            self.active = i;
        }
    }

    /// Passes what the font box shows.
    pub fn set_font_field(&mut self, f: FontField) {
        self.font = f;
    }

    /// Passes the range that "Ask AI to proofread" asks about now.
    pub fn set_proof_range(&mut self, r: ProofRange) {
        self.range = r;
    }

    /// Place of the font box when it was last drawn (`None` if not shown).
    pub fn font_field_rect(&self) -> Option<Rect> {
        self.field_rect
    }

    pub fn is_compact(&self) -> bool {
        self.compact
    }

    pub fn set_compact(&mut self, on: bool) {
        self.compact = on;
    }

    /// Moves focus to the search box (Alt+Q).
    /// String in the command search box.
    pub fn search_text(&self) -> &str {
        &self.search
    }

    pub fn focus_search(&mut self) {
        self.search_focus_request = true;
    }

    /// If it is a command the ribbon handles itself (switching to the one-line view, command search),
    /// processes it and returns true.
    pub fn handle_builtin(&mut self, cmd: CommandId) -> bool {
        match cmd {
            ids::RIBBON_COMPACT => {
                self.compact = !self.compact;
                true
            }
            ids::COMMAND_SEARCH => {
                self.focus_search();
                true
            }
            _ => false,
        }
    }

    /// The bar at the top: logo, document name, command search.
    pub fn show_title_bar(
        &mut self,
        ui: &mut Ui,
        doc_title: &str,
        state: &dyn Fn(CommandId) -> CmdState,
    ) -> Option<CommandId> {
        let mut out = None;
        ui.horizontal(|ui| {
            ui.set_height(32.0);
            logo(ui);
            ui.label(egui::RichText::new(t!("brand-short")).strong().size(15.0));
            ui.label(egui::RichText::new(doc_title).color(theme::INK_SOFT));
            let w = ui.available_width();
            ui.add_space(((w - 360.0) / 2.0 - 120.0).max(8.0));
            out = self.search_box(ui, state);
        });
        out
    }

    /// The row of tabs and the body of the ribbon.
    pub fn show(&mut self, ui: &mut Ui, state: &dyn Fn(CommandId) -> CmdState) -> Option<CommandId> {
        let mut out = None;
        // The row of tabs
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (i, t) in self.tabs.iter().enumerate() {
                if tab_button(ui, t, i == self.active).clicked() {
                    // Only switches the tab. Never touches how the text is shown
                    self.active = i;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (text, tip) = if self.compact {
                    (t!("ribbon-expand"), t!("ribbon-expand.tip"))
                } else {
                    (t!("ribbon-collapse"), t!("ribbon-collapse.tip"))
                };
                if ui
                    .add(egui::Button::new(egui::RichText::new(text).size(12.0)).frame(false))
                    .on_hover_text(tip)
                    .clicked()
                {
                    self.compact = !self.compact;
                }
            });
        });
        // Body
        let frame = egui::Frame::new()
            .fill(theme::PAPER)
            .stroke(Stroke::new(1.0, theme::RULE))
            .inner_margin(egui::Margin::symmetric(6, 4));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            let tab = &self.tabs[self.active];
            let mut paint = Painter { state, font: &self.font, range: &self.range, out: None, field: None };
            if self.compact {
                paint.one_line(ui, tab);
            } else {
                paint.groups(ui, tab);
            }
            out = paint.out;
            self.field_rect = paint.field;
        });
        if let Some(c) = out
            && self.handle_builtin(c)
        {
            return None;
        }
        out
    }

    fn search_box(
        &mut self,
        ui: &mut Ui,
        state: &dyn Fn(CommandId) -> CmdState,
    ) -> Option<CommandId> {
        take_clicked_rect(ui.ctx());
        let id = ui.scope_id().with("pw-command-search");
        // Take Up and Down for the candidates before the text box does
        let hits = command::search(&self.search);
        let n = hits.len().min(SEARCH_MAX_HITS);
        if self.search_has_focus && n > 0 {
            ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
                    self.search_sel = (self.search_sel + 1) % n;
                }
                if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
                    self.search_sel = (self.search_sel + n - 1) % n;
                }
            });
        }
        let before = self.search.clone();
        let resp = ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .id(id)
                .hint_text(t!("command-search.hint"))
                .desired_width(320.0),
        );
        // Tell screen readers the name of the text box (the pale hint text does not serve as a name)
        ui.ctx().accesskit_node_builder(resp.id, |n| n.set_label(t!("command-search")));
        if self.search != before {
            self.search_sel = 0;
        }
        if self.search_focus_request {
            resp.request_focus();
            self.search_focus_request = false;
        }
        let mut out = None;
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        if enter && n > 0 {
            let h = &hits[self.search_sel.min(n - 1)];
            if state(h.id).enabled {
                out = Some(h.id);
            }
            self.search.clear();
        }
        if escape && (resp.has_focus() || resp.lost_focus()) {
            self.search.clear();
        }
        let pointer_on_popup = self
            .popup_rect
            .zip(ui.input(|i| i.pointer.hover_pos()))
            .is_some_and(|(r, p)| r.contains(p));
        self.search_has_focus = resp.has_focus();
        let open = !self.search.is_empty() && (resp.has_focus() || pointer_on_popup);
        self.popup_rect = None;
        if open {
            let area = egui::Area::new(id.with("popup"))
                .order(egui::Order::Foreground)
                .fixed_pos(resp.rect.left_bottom() + vec2(0.0, 2.0));
            let r = area.show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(resp.rect.width().max(320.0));
                    if hits.is_empty() {
                        ui.label(
                            egui::RichText::new(t!("command-search.none")).color(theme::INK_SOFT),
                        );
                    }
                    for (i, h) in hits.iter().take(SEARCH_MAX_HITS).enumerate() {
                        if let Some(c) = search_row(ui, h.clone(), i == self.search_sel, state(h.id)) {
                            out = Some(c);
                            self.search.clear();
                        }
                    }
                });
            });
            self.popup_rect = Some(r.response.rect);
        }
        if let Some(c) = out
            && self.handle_builtin(c)
        {
            return None;
        }
        out
    }
}

/// Logo: the same drawing as the application icon (the shape of `docs/screens/app-icon/lenpitsu-32.svg`, with
/// the same coordinates).
fn logo(ui: &mut Ui) {
    const EDGE: Color32 = Color32::from_rgb(0xB9, 0xB2, 0xA2);
    const PAPER: Color32 = Color32::from_rgb(0xFB, 0xF8, 0xF1);
    const LINE: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x1A);
    const BODY: Color32 = Color32::from_rgb(0xC8, 0x37, 0x2D);
    const TAIL: Color32 = Color32::from_rgb(0xF0, 0xA0, 0x9A);
    const WOOD: Color32 = Color32::from_rgb(0xEB, 0xC4, 0x8E);
    let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
    let p = ui.painter();
    let k = rect.width() / 256.0;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * k;
    p.rect_filled(rect, 56.0 * k, EDGE);
    p.rect_filled(rect.shrink(8.0 * k), 48.0 * k, PAPER);
    // The line continuing from the tip of the pencil
    let curve = [at(80.0, 178.0), at(66.0, 208.0), at(100.0, 210.0), at(212.0, 206.0)];
    p.add(egui::epaint::CubicBezierShape::from_points_stroke(curve, false, Color32::TRANSPARENT, egui::Stroke::new(19.0 * k, LINE)));
    for end in [curve[0], curve[3]] {
        p.circle_filled(end, 9.5 * k, LINE);
    }
    // The pencil (its tip at the origin, rotated 40 degrees)
    let turn = egui::emath::Rot2::from_angle(40f32.to_radians());
    let shape = |points: &[(f32, f32)], fill| {
        let points = points.iter().map(|&(x, y)| at(86.0, 176.0) + turn * vec2(x, y) * k).collect();
        p.add(egui::Shape::convex_polygon(points, fill, egui::Stroke::NONE));
    };
    shape(&[(-24.0, -50.0), (-24.0, -156.0), (24.0, -156.0), (24.0, -50.0)], BODY);
    shape(&[(-24.0, -142.0), (-24.0, -166.0), (-18.0, -172.0), (18.0, -172.0), (24.0, -166.0), (24.0, -142.0)], TAIL);
    shape(&[(-24.0, -50.0), (24.0, -50.0), (0.0, 0.0)], WOOD);
    shape(&[(-9.6, -20.0), (9.6, -20.0), (0.0, 0.0)], LINE);
}

fn tab_button(ui: &mut Ui, t: &Tab, active: bool) -> egui::Response {
    let font = FontId::proportional(13.0);
    let label = t.label();
    let galley = ui
        .painter()
        .layout_no_wrap(label.clone(), font.clone(), theme::INK);
    let size = vec2(galley.size().x + 28.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    // Tell screen readers (UI Automation) the name and selected state, as a tab
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, &label));
    let p = ui.painter();
    let color = if t.accent { theme::AI_BLUE } else { theme::INK };
    if active {
        p.rect(
            rect,
            egui::CornerRadius {
                nw: 6,
                ne: 6,
                sw: 0,
                se: 0,
            },
            theme::PAPER,
            Stroke::new(1.0, theme::RULE),
            StrokeKind::Inside,
        );
        let bar = Rect::from_min_max(pos2(rect.left() + 1.0, rect.bottom() - 3.0), rect.right_bottom() - vec2(1.0, 0.0));
        p.rect_filled(bar, 0.0, if t.accent { theme::AI_BLUE } else { theme::AI_DEEP });
    } else if resp.hovered() {
        p.rect_filled(rect, 6.0, theme::RULE.gamma_multiply(0.5));
    }
    let f = if active || t.accent {
        FontId::proportional(13.5)
    } else {
        font
    };
    p.text(rect.center() - vec2(0.0, 1.0), Align2::CENTER_CENTER, &label, f, color);
    resp
}

/// Line and margin between groups.
const SEP: f32 = 13.0;

fn vsep(ui: &mut Ui, h: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(SEP, h), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range().shrink(4.0),
        Stroke::new(1.0, theme::RULE),
    );
}

const GAP: f32 = 6.0;
const FIELD_H: f32 = 24.0;
/// Width of the box in the one-line view (initially, and when narrowed).
const FIELD_W: (f32, f32) = (168.0, 104.0);
/// Width kept for the "…" button.
const MORE_W: f32 = 44.0;

/// One column in a group.
enum Column<'a> {
    Large(&'a Item),
    Small(&'a [Item]),
}

/// A large button takes one column, small buttons are stacked three high. With `small`, all buttons are
/// small.
fn columns(items: &[Item], small: bool) -> Vec<Column<'_>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < items.len() {
        let is_small = |x: &Item| small || x.size != Size::Large;
        if !is_small(&items[i]) {
            out.push(Column::Large(&items[i]));
            i += 1;
            continue;
        }
        let n = items[i..].iter().take(3).take_while(|x| is_small(x)).count();
        out.push(Column::Small(&items[i..i + n]));
        i += n;
    }
    out
}

/// Draws the body of the ribbon.
struct Painter<'a> {
    state: &'a dyn Fn(CommandId) -> CmdState,
    font: &'a FontField,
    range: &'a ProofRange,
    out: Option<CommandId>,
    field: Option<Rect>,
}

impl Painter<'_> {
    /// Widths of the 3 columns of buttons below, in a group with a box.
    fn field_columns(ui: &Ui, items: &[Item]) -> [f32; 3] {
        std::array::from_fn(|c| items.iter().skip(c).step_by(3).map(|i| small_width(ui, i.cmd)).fold(0.0, f32::max))
    }

    /// The width of a column of small buttons. In the column with the range line below, that width is
    /// included too.
    fn small_column(&self, ui: &Ui, items: &[Item]) -> f32 {
        let w = items.iter().map(|i| small_width(ui, i.cmd)).fold(0.0, f32::max);
        if !Self::has_range(items) {
            return w;
        }
        let one = |t: &String| ui.painter().layout_no_wrap(t.clone(), theme::bold(12.0), theme::INK).size().x.ceil();
        self.range.widest.iter().map(one).fold(0.0, f32::max).max(w - RANGE_LEFT) + RANGE_LEFT
    }

    /// Whether this is the column with free space below "Proofreading options".
    fn has_range(items: &[Item]) -> bool {
        items.len() < 3 && items.last().is_some_and(|i| i.cmd == ids::PROOFREAD_OPTIONS)
    }

    fn width(&self, ui: &Ui, g: &Group, small: bool) -> f32 {
        let label = ui.painter().layout_no_wrap(g.label(), FontId::proportional(11.0), theme::INK).size().x.ceil();
        let w = match &g.items[..] {
            [f, rest @ ..] if f.size == Size::Field => Self::field_columns(ui, rest).iter().sum::<f32>() + GAP * 2.0,
            items => {
                let cols = columns(items, small);
                let one = |c: &Column<'_>| match c {
                    Column::Large(i) => large_width(ui, i.cmd),
                    Column::Small(l) => self.small_column(ui, l),
                };
                cols.iter().map(one).sum::<f32>() + GAP * (cols.len() as f32 - 1.0)
            }
        };
        w.max(label)
    }

    /// Normal view. If it does not fit, large buttons are made small group by group; if it still does not
    /// fit, groups move into "…" from the right.
    fn groups(&mut self, ui: &mut Ui, tab: &Tab) {
        let n = tab.groups.len();
        let wide: Vec<f32> = tab.groups.iter().map(|g| self.width(ui, g, false)).collect();
        let narrow: Vec<f32> = tab.groups.iter().map(|g| self.width(ui, g, true)).collect();
        let avail = ui.available_width();
        let mut small = vec![false; n];
        let total = |small: &[bool], n: usize| {
            (0..n).map(|i| if small[i] { narrow[i] } else { wide[i] }).sum::<f32>() + SEP * n.saturating_sub(1) as f32
        };
        // "Home" goes in the order cut and paste, then headings and body. Other tabs go from the right
        let mut order: Vec<usize> = (0..n).rev().collect();
        if tab.id == "home" {
            let at = |k: &str| tab.groups.iter().position(|g| g.key == k);
            order = ["group-home-clipboard", "group-home-styles"].into_iter().filter_map(at).collect();
        }
        for i in order {
            if total(&small, n) <= avail {
                break;
            }
            small[i] = true;
        }
        let mut shown = n;
        while shown > 0 && total(&small, shown) + if shown < n { MORE_W } else { 0.0 } > avail {
            shown -= 1;
        }
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal_top(|ui| {
            ui.set_height(LARGE_H + GROUP_LABEL_H);
            for i in 0..shown {
                if i > 0 {
                    vsep(ui, LARGE_H + GROUP_LABEL_H);
                }
                let size = vec2(if small[i] { narrow[i] } else { wide[i] }, LARGE_H + GROUP_LABEL_H);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                self.group(ui, rect, &tab.groups[i], small[i]);
            }
            if shown < n {
                let rest: Vec<Vec<CommandId>> =
                    tab.groups[shown..].iter().map(|g| g.items.iter().map(|i| i.cmd).collect()).collect();
                ui.add_space(8.0);
                self.more(ui, &rest);
            }
        });
    }

    /// One group. The name is at the bottom.
    fn group(&mut self, ui: &mut Ui, rect: Rect, g: &Group, small: bool) {
        let column = |ui: &mut Ui, x: f32, w: f32, top: f32| {
            let at = Rect::from_min_size(pos2(x, rect.top() + top), vec2(w, LARGE_H - top));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::top_down(egui::Align::Min)));
            c.spacing_mut().item_spacing.y = 0.0;
            c
        };
        if let [f, rest @ ..] = &g.items[..]
            && f.size == Size::Field
        {
            let widths = Self::field_columns(ui, rest);
            let r = Rect::from_min_size(rect.min + vec2(0.0, 1.0), vec2(rect.width(), FIELD_H));
            self.field(ui, f.cmd, r);
            let mut x = rect.left();
            for (c, w) in widths.into_iter().enumerate() {
                let mut ui = column(ui, x, w, FIELD_H + 4.0);
                for it in rest.iter().skip(c).step_by(3) {
                    self.small(&mut ui, it.cmd);
                }
                x += w + GAP;
            }
        } else {
            let mut x = rect.left();
            for c in columns(&g.items, small) {
                let w = match c {
                    Column::Large(it) => {
                        let w = large_width(ui, it.cmd);
                        let hit = large_button(&mut column(ui, x, w, 0.0), it.cmd, (self.state)(it.cmd), self.tip(it.cmd));
                        self.out = hit.or(self.out);
                        w
                    }
                    Column::Small(l) => {
                        let w = self.small_column(ui, l);
                        let mut ui = column(ui, x, w, 0.0);
                        for it in l {
                            self.small(&mut ui, it.cmd);
                        }
                        if Self::has_range(l) && !self.range.text.is_empty() {
                            let r = self.range;
                            let (font, color) = if r.strong { (theme::bold(12.0), theme::AI_BLUE) } else { (FontId::proportional(12.0), theme::INK_SOFT) };
                            ui.horizontal(|ui| {
                                ui.set_height(SMALL_H);
                                ui.add_space(RANGE_LEFT);
                                ui.add(egui::Label::new(egui::RichText::new(&r.text).font(font).color(color)).extend().selectable(false));
                            });
                        }
                        w
                    }
                };
                x += w + GAP;
            }
        }
        let at = pos2(rect.center().x, rect.top() + LARGE_H + GROUP_LABEL_H / 2.0);
        ui.painter().text(at, Align2::CENTER_CENTER, g.label(), FontId::proportional(11.0), theme::INK_SOFT);
    }

    /// One-line view. If it does not fit, the box is narrowed first, and then what is on the right moves into
    /// "…".
    fn one_line(&mut self, ui: &mut Ui, tab: &Tab) {
        let gap = ui.spacing().item_spacing.x;
        let width = |ui: &Ui, it: &Item, field: f32| if it.size == Size::Field { field } else { small_width(ui, it.cmd) } + gap;
        let seps = tab.groups.len().saturating_sub(1) as f32 * (SEP + gap);
        let all: f32 = tab.groups.iter().flat_map(|g| &g.items).map(|i| width(ui, i, FIELD_W.0)).sum::<f32>() + seps;
        let over = all - ui.available_width();
        // Only a tab with a box can be narrowed
        let has_field = tab.groups.iter().flat_map(|g| &g.items).any(|i| i.size == Size::Field);
        let spare = if has_field { FIELD_W.0 - FIELD_W.1 } else { 0.0 };
        let fits = over <= spare;
        // Narrow it from the start only if everything then fits
        let field = if fits { FIELD_W.0 - over.max(0.0) } else { FIELD_W.0 };
        ui.horizontal(|ui| {
            ui.set_height(SMALL_H + 2.0);
            let mut rest: Vec<Vec<CommandId>> = Vec::new();
            for (gi, grp) in tab.groups.iter().enumerate() {
                let mut more = Vec::new();
                for (i, it) in grp.items.iter().enumerate() {
                    let sep = if i == 0 && gi > 0 { SEP + gap } else { 0.0 };
                    let room = ui.available_width() - if fits { 0.0 } else { MORE_W };
                    let field = field.min((room - sep - gap).max(FIELD_W.1));
                    if !rest.is_empty() || !more.is_empty() || (!fits && room < sep + width(ui, it, field)) {
                        more.push(it.cmd);
                        continue;
                    }
                    if sep > 0.0 {
                        vsep(ui, SMALL_H);
                    }
                    if it.size == Size::Field {
                        let (r, _) = ui.allocate_exact_size(vec2(field, SMALL_H), Sense::hover());
                        self.field(ui, it.cmd, r);
                    } else {
                        self.small(ui, it.cmd);
                    }
                }
                if !more.is_empty() {
                    rest.push(more);
                }
            }
            if !rest.is_empty() {
                self.more(ui, &rest);
            }
        });
    }

    /// The description shown instead of the usual one.
    fn tip(&self, cmd: CommandId) -> Option<&str> {
        Some(self.range.tip.as_str()).filter(|t| cmd == ids::PROOFREAD && !t.is_empty())
    }

    fn small(&mut self, ui: &mut Ui, cmd: CommandId) {
        let hit = small_button(ui, cmd, (self.state)(cmd), self.tip(cmd));
        self.out = hit.or(self.out);
    }

    /// The list of what does not fit.
    fn more(&mut self, ui: &mut Ui, rest: &[Vec<CommandId>]) {
        let r = ui.menu_button("…", |ui| {
            let height = ui.ctx().content_rect().bottom() - ui.cursor().top() - 16.0;
            egui::ScrollArea::vertical().max_height(height.max(80.0)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, g) in rest.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    for c in g {
                        let before = self.out;
                        self.small(ui, *c);
                        if self.out != before {
                            ui.close();
                        }
                    }
                }
            });
        });
        r.response.on_hover_text(t!("ribbon-more"));
    }

    /// The font name box.
    fn field(&mut self, ui: &mut Ui, cmd: CommandId, rect: Rect) {
        let f = self.font;
        let enabled = f.enabled && (self.state)(cmd).enabled;
        let resp = ui.interact(rect, ui.scope_id().with(("ribbon-field", cmd.0)), Sense::click());
        resp.widget_info(|| {
            let name = command::info(cmd).map(|i| i.label()).unwrap_or_default();
            let mut w = egui::WidgetInfo::labeled(egui::Role::ComboBox, enabled, name);
            w.current_text_value = Some(f.text.clone());
            w
        });
        let ink = if enabled { theme::INK } else { theme::ICON_DISABLED };
        let edge = if f.open { Stroke::new(2.0, theme::AI_BLUE) } else { Stroke::new(1.0, theme::RULE_STRONG) };
        let fill = if enabled { theme::PAPER } else { theme::KINARI };
        let p = ui.painter().clone();
        p.rect(rect, 4.0, fill, edge, StrokeKind::Inside);
        let y = rect.center().y;
        let mut right = rect.right() - 8.0;
        let v = pos2(right - 5.0, y);
        p.line(vec![v + vec2(-4.0, -2.0), v + vec2(0.0, 2.0), v + vec2(4.0, -2.0)], Stroke::new(1.5, theme::INK_SOFT));
        right -= 16.0;
        if !f.note.is_empty() {
            let g = p.layout_no_wrap(f.note.clone(), FontId::proportional(11.0), theme::INK_SOFT);
            right -= g.size().x;
            p.galley(pos2(right, y - g.size().y / 2.0), g, theme::INK_SOFT);
            right -= 6.0;
        }
        let mut left = rect.left() + 8.0;
        if f.missing {
            let i = crate::widgets::Icon::Warn;
            i.paint(&p, pos2(left, y - i.size().y / 2.0), theme::WARN);
            left += i.size().x + 6.0;
        }
        let mut job = egui::text::LayoutJob::simple_singleline(f.text.clone(), FontId::proportional(12.0), ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(8.0));
        let g = p.layout_job(job);
        let cut = g.elided;
        p.galley(pos2(left, y - g.size().y / 2.0), g, ink);
        let tip = match (f.tip.is_empty(), cut) {
            (false, _) => f.tip.clone(),
            (true, true) => f.text.clone(),
            (true, false) => command::info(cmd).map(|i| i.tip()).unwrap_or_default(),
        };
        let resp = resp.on_hover_text(tip);
        remember_click(ui, &resp);
        self.field = Some(rect);
        if resp.clicked() && enabled {
            self.out = Some(cmd);
        }
    }
}

/// Colors of the background and text of a button. A button that is on has a pale indigo background and a
/// frame; for an unavailable button, both icon and name are in a single color.
fn button_back(p: &egui::Painter, rect: Rect, radius: u8, hovered: bool, st: CmdState) -> Color32 {
    if st.checked {
        p.rect(rect, radius, theme::AI_TINT, Stroke::new(1.0, theme::AI_BLUE), StrokeKind::Inside);
    } else if hovered && st.enabled {
        p.rect_filled(rect, radius, theme::KINARI);
    }
    if st.enabled { theme::INK } else { theme::ICON_DISABLED }
}

/// Takes the place of the ribbon button pressed last (used by commands that show a small window below it;
/// `None` when chosen from the search).
pub fn take_clicked_rect(ctx: &egui::Context) -> Option<Rect> {
    ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Option<Rect>>(clicked_rect_id())))
}

fn clicked_rect_id() -> egui::Id {
    egui::Id::unique("pw-clicked-command")
}

fn remember_click(ui: &Ui, resp: &egui::Response) {
    if resp.clicked() {
        ui.data_mut(|d| d.insert_temp(clicked_rect_id(), Some(resp.rect)));
    }
}

fn tooltip(info: &command::CommandInfo, st: CmdState, tip: Option<&str>) -> String {
    // Those with a reason for being unavailable
    if let Some(why) = st.why.filter(|_| !st.enabled) {
        return pw_i18n::tr(why);
    }
    let name = match info.shortcut {
        Some(sc) => t!("command-with-shortcut", label = info.label(), shortcut = sc.to_string()),
        None => info.label(),
    };
    format!("{name}\n{}", tip.map_or_else(|| info.tip(), str::to_string))
}

fn large_button(ui: &mut Ui, cmd: CommandId, st: CmdState, tip: Option<&str>) -> Option<CommandId> {
    let info = command::info(cmd)?;
    let font = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout(info.label(), font.clone(), Color32::PLACEHOLDER, 96.0);
    let w = large_width(ui, cmd);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, LARGE_H), Sense::click());
    command_info(&resp, info, st);
    let resp = resp.on_hover_text(tooltip(info, st, tip));
    let p = ui.painter();
    let color = button_back(p, rect, 6, resp.hovered(), st);
    let ir = Rect::from_center_size(pos2(rect.center().x, rect.top() + 20.0), Vec2::splat(28.0));
    icons::paint(p, ir, cmd, st.enabled);
    let pos = pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 38.0);
    p.galley(pos, galley, color);
    remember_click(ui, &resp);
    (resp.clicked() && st.enabled).then_some(cmd)
}

/// Tells screen readers (UI Automation) about a command as a button. The name is the display name of the
/// command, and the description is the tooltip (shortcut and description). A command that can be on or off is
/// reported as pressed when on.
fn command_info(resp: &egui::Response, info: &command::CommandInfo, st: CmdState) {
    resp.widget_info(|| {
        if st.checked {
            egui::WidgetInfo::selected(egui::Role::Button, st.enabled, true, info.label())
        } else {
            egui::WidgetInfo::labeled(egui::Role::Button, st.enabled, info.label())
        }
    });
}

fn small_width(ui: &Ui, cmd: CommandId) -> f32 {
    let Some(info) = command::info(cmd) else { return 0.0 };
    ui.painter().layout_no_wrap(info.label(), FontId::proportional(12.0), theme::INK).size().x + SMALL_H + 12.0
}

fn large_width(ui: &Ui, cmd: CommandId) -> f32 {
    let Some(info) = command::info(cmd) else { return 0.0 };
    (ui.painter().layout(info.label(), FontId::proportional(12.0), theme::INK, 96.0).size().x + 10.0).max(56.0)
}

fn small_button(ui: &mut Ui, cmd: CommandId, st: CmdState, tip: Option<&str>) -> Option<CommandId> {
    let info = command::info(cmd)?;
    let font = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(info.label(), font, Color32::PLACEHOLDER);
    let w = small_width(ui, cmd);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, SMALL_H), Sense::click());
    command_info(&resp, info, st);
    let resp = resp.on_hover_text(tooltip(info, st, tip));
    let p = ui.painter();
    let color = button_back(p, rect, 4, resp.hovered(), st);
    let ir = Rect::from_min_size(rect.min + vec2(2.0, 2.0), Vec2::splat(SMALL_H - 4.0));
    icons::paint(p, ir, cmd, st.enabled);
    p.galley(
        pos2(ir.right() + 5.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    remember_click(ui, &resp);
    (resp.clicked() && st.enabled).then_some(cmd)
}

fn search_row(
    ui: &mut Ui,
    h: command::SearchHit,
    selected: bool,
    st: CmdState,
) -> Option<CommandId> {
    let info = command::info(h.id)?;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, st.enabled, info.label()));
    let resp = if st.enabled { resp } else { resp.on_hover_text(tooltip(info, st, None)) };
    let p = ui.painter();
    if selected || resp.hovered() {
        p.rect_filled(rect, 4.0, theme::AI_TINT);
    }
    let ir = Rect::from_min_size(rect.min + vec2(4.0, 4.0), Vec2::splat(18.0));
    icons::paint(p, ir, h.id, st.enabled);
    let color = if st.enabled { theme::INK } else { theme::ICON_DISABLED };
    let x = p
        .text(
            pos2(ir.right() + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            info.label(),
            FontId::proportional(13.0),
            color,
        )
        .right();
    if let Some(a) = h.via_alias {
        p.text(
            pos2(x + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            t!("command-search.via-alias", alias = a),
            FontId::proportional(11.5),
            theme::INK_SOFT,
        );
    }
    if let Some(sc) = info.shortcut {
        p.text(
            pos2(rect.right() - 6.0, rect.center().y),
            Align2::RIGHT_CENTER,
            sc.to_string(),
            FontId::proportional(11.5),
            theme::INK_SOFT,
        );
    }
    (resp.clicked() && st.enabled).then_some(h.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ribbon_command_exists() {
        for t in default_tabs() {
            for grp in &t.groups {
                for it in &grp.items {
                    assert!(command::info(it.cmd).is_some(), "{} がない", it.cmd);
                }
            }
        }
    }

    #[test]
    fn tab_names_follow_word_order() {
        let cat = pw_i18n::Catalog::embedded();
        let _ja = pw_i18n::override_for_thread(cat.localizer("ja"));
        let names: Vec<_> = default_tabs().iter().map(|t| t.label()).collect();
        assert_eq!(
            names,
            ["ファイル", "ホーム", "挿入", "デザイン", "レイアウト", "校閲", "AI", "表示"]
        );
        let _en = pw_i18n::override_for_thread(cat.localizer("en"));
        let names: Vec<_> = default_tabs().iter().map(|t| t.label()).collect();
        assert_eq!(names, ["File", "Home", "Insert", "Design", "Layout", "Review", "AI", "View"]);
    }

    #[test]
    fn every_group_has_text_in_every_language() {
        let cat = pw_i18n::Catalog::embedded();
        for (tag, _) in pw_i18n::EMBEDDED {
            let keys = cat.keys(tag);
            for t in default_tabs() {
                assert!(keys.contains(&t.key.to_string()), "{tag}: {}", t.key);
                for g in &t.groups {
                    assert!(keys.contains(&g.key.to_string()), "{tag}: {}", g.key);
                }
            }
        }
    }
}
