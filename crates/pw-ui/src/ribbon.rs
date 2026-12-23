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
}

impl Default for CmdState {
    fn default() -> Self {
        Self {
            enabled: true,
            checked: false,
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
                g("group-design-look", vec![l(ids::COLORS), l(ids::FONTS)]),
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
                g("group-review-writing", vec![l(ids::PROOFREAD), l(ids::WORD_COUNT)]),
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
}

impl Default for Ribbon {
    fn default() -> Self {
        Self::new()
    }
}

const LARGE_H: f32 = 74.0;
const SMALL_H: f32 = 22.0;
const GROUP_LABEL_H: f32 = 16.0;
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
        }
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn active_tab(&self) -> &str {
        self.tabs[self.active].id
    }

    pub fn set_active_tab(&mut self, id: &str) {
        if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
            self.active = i;
        }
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

    /// The strip at the top: logo, document name, command search, and the status at the right end.
    pub fn show_title_bar(
        &mut self,
        ui: &mut Ui,
        doc_title: &str,
        status: &str,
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
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(status).color(theme::INK_SOFT).size(12.0));
            });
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
            if self.compact {
                ui.horizontal(|ui| {
                    ui.set_height(SMALL_H + 2.0);
                    // What does not fit goes into the "…" list at the right end
                    let mut overflow: Vec<CommandId> = Vec::new();
                    for (gi, grp) in tab.groups.iter().enumerate() {
                        if gi > 0 && overflow.is_empty() {
                            vsep(ui, SMALL_H);
                        }
                        for it in &grp.items {
                            let need = small_button_width(ui, it.cmd) + 48.0;
                            if !overflow.is_empty() || ui.available_width() < need {
                                overflow.push(it.cmd);
                                continue;
                            }
                            if let Some(c) = small_button(ui, it.cmd, state(it.cmd)) {
                                out = Some(c);
                            }
                        }
                    }
                    if !overflow.is_empty() {
                        ui.menu_button("…", |ui| {
                            for c in &overflow {
                                if let Some(c) = small_button(ui, *c, state(*c)) {
                                    out = Some(c);
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .on_hover_text(t!("ribbon-more"));
                    }
                });
            } else {
                ui.horizontal_top(|ui| {
                    ui.set_height(LARGE_H + GROUP_LABEL_H);
                    for (gi, grp) in tab.groups.iter().enumerate() {
                        if gi > 0 {
                            vsep(ui, LARGE_H + GROUP_LABEL_H);
                        }
                        if let Some(c) = group(ui, grp, state) {
                            out = Some(c);
                        }
                    }
                });
            }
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

/// Logo (our own): 「連」 in white on a vermilion rounded square.
fn logo(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 5.0, theme::SHU);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "連",
        FontId::proportional(14.0),
        Color32::WHITE,
    );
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

fn vsep(ui: &mut Ui, h: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, h), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range().shrink(4.0),
        Stroke::new(1.0, theme::RULE),
    );
}

/// A group in the normal view: a large button takes one column, small buttons are stacked three high. The
/// name of the group is at the bottom.
fn group(ui: &mut Ui, grp: &Group, state: &dyn Fn(CommandId) -> CmdState) -> Option<CommandId> {
    let mut out = None;
    let r = ui.vertical(|ui| {
        ui.horizontal_top(|ui| {
            ui.set_height(LARGE_H);
            let mut i = 0;
            while i < grp.items.len() {
                let it = grp.items[i];
                match it.size {
                    Size::Large => {
                        if let Some(c) = large_button(ui, it.cmd, state(it.cmd)) {
                            out = Some(c);
                        }
                        i += 1;
                    }
                    Size::Small => {
                        let end = (i..grp.items.len())
                            .take_while(|&j| grp.items[j].size == Size::Small)
                            .take(3)
                            .last()
                            .unwrap_or(i)
                            + 1;
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for it in &grp.items[i..end] {
                                if let Some(c) = small_button(ui, it.cmd, state(it.cmd)) {
                                    out = Some(c);
                                }
                            }
                        });
                        i = end;
                    }
                }
            }
        });
    });
    let rect = r.response.rect;
    ui.painter().text(
        pos2(rect.center().x, rect.top() + LARGE_H + GROUP_LABEL_H / 2.0),
        Align2::CENTER_CENTER,
        grp.label(),
        FontId::proportional(11.0),
        theme::INK_SOFT,
    );
    out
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

fn tooltip(info: &command::CommandInfo, st: CmdState) -> String {
    // Those with a reason for being unavailable
    if !st.enabled && info.id == command::ids::INSERT_TABLE {
        return t!("table-not-in-genko");
    }
    if !st.enabled && info.id == command::ids::INSERT_MATH {
        return t!("math-not-in-genko");
    }
    let name = match info.shortcut {
        Some(sc) => t!("command-with-shortcut", label = info.label(), shortcut = sc.to_string()),
        None => info.label(),
    };
    format!("{name}\n{}", info.tip())
}

fn large_button(ui: &mut Ui, cmd: CommandId, st: CmdState) -> Option<CommandId> {
    let info = command::info(cmd)?;
    let font = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout(info.label(), font.clone(), Color32::PLACEHOLDER, 96.0);
    let w = (galley.size().x + 10.0).max(56.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, LARGE_H), Sense::click());
    command_info(&resp, info, st);
    let resp = resp.on_hover_text(tooltip(info, st));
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

fn small_button_width(ui: &Ui, cmd: CommandId) -> f32 {
    let Some(info) = command::info(cmd) else {
        return 0.0;
    };
    let g = ui
        .painter()
        .layout_no_wrap(info.label(), FontId::proportional(12.0), theme::INK);
    g.size().x + SMALL_H + 12.0 + ui.spacing().item_spacing.x
}

fn small_button(ui: &mut Ui, cmd: CommandId, st: CmdState) -> Option<CommandId> {
    let info = command::info(cmd)?;
    let font = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(info.label(), font, Color32::PLACEHOLDER);
    let w = galley.size().x + SMALL_H + 12.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, SMALL_H), Sense::click());
    command_info(&resp, info, st);
    let resp = resp.on_hover_text(tooltip(info, st));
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
    fn every_group_has_text_in_both_languages() {
        let cat = pw_i18n::Catalog::embedded();
        for tag in ["ja", "en"] {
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
