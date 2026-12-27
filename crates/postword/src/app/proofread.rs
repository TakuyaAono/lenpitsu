//! "Ask AI to proofread": the window for choosing which AI to ask, the small window "Proofreading options",
//! the card in the right panel, and "AI for proofreading" in the settings.
//!
//! For now only Claude can be asked, by opening Claude Desktop with the request filled in. The user presses
//! Send, and the corrections arrive as proposals through the existing connection.

use egui::{Id, Key, Modifiers, Rect, Stroke, Ui, vec2};
use pw_core::AiPolicy;
use pw_core::proofread::{Chapter, LARGE_CHARS, Part, Scope};
use pw_i18n::t;
use pw_mcp::ListenState;
use pw_model::text;
use pw_ui::dialog::{Dialog, FooterButton, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;
use super::popup::{finish, frame, title_row};
use super::training::Guide;
use crate::claude_link::{Opener, new_chat};
use crate::clients::def::Training;
use crate::clients::{Panel, Status};
use crate::proof_kinds::Kind;
use crate::settings::{Helper, ProofreadPrefs};

/// Upper limit on the characters of the title put in the request (the length of a link is limited).
const TITLE_CHARS: usize = 20;
/// Upper limit on the characters of the message to the AI.
const REQUEST_CHARS: usize = 500;
/// Width of "Proofreading options".
const OPTIONS_WIDTH: f32 = 480.0;
/// Name of the definition file of Claude Desktop.
const CLAUDE: &str = "claude-desktop";

/// The range to ask about.
#[derive(Clone, Debug)]
pub(super) struct Order {
    /// The range when only the selected part is asked about. `None` is the whole document.
    part: Option<Part>,
    /// Number of selected characters (shown on the card).
    chars: usize,
    /// The name of the chapter when only the chapter is asked for (shown on the card).
    chapter: Option<String>,
    /// The name of the instructions when others than the standard ones are used (shown on the card).
    steps: Option<String>,
}

/// The card at the top of the right panel.
enum Card {
    /// The setting is read only, so corrections cannot be received.
    ReadOnly(Order),
    /// Opened Claude Desktop. Waiting for it to be sent (the link opened).
    Sent(String, Order),
    /// Could not open Claude Desktop (the link it tried to open).
    NotOpened(String, Order),
    /// Connections from AI apps cannot be accepted.
    NotListening,
}

/// What was pressed on the card.
enum CardAct {
    Allow,
    Open,
    /// Drops the selected part and asks about the whole document.
    All,
    /// Updates an extension of an earlier version.
    Update,
    Close,
}

/// "Which AI should proofread?".
struct Pick {
    order: Order,
    chosen: Option<Helper>,
}

/// "What do you want to proofread?".
struct Choose {
    chapter: Chapter,
    chapter_chars: usize,
    all_chars: usize,
    /// The one with the frame (0 for the chapter, 1 for the whole document).
    at: usize,
    opened: bool,
}

/// How the range is chosen (as listed in the small window).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Range {
    Selection,
    Section,
    All,
}

const RANGES: [Range; 3] = [Range::Selection, Range::Section, Range::All];

/// The small window "Proofreading options".
pub(super) struct Options {
    /// The place of the button pressed (`None` when opened from the command search).
    button: Option<Rect>,
    range: Range,
    pub(super) kind: Kind,
    readability: bool,
    request: String,
    ai: Option<Helper>,
    opened: bool,
    height: f32,
}

/// State of "Ask AI to proofread".
pub(super) struct Proofread {
    open: Opener,
    pub(super) prefs: ProofreadPrefs,
    card: Option<Card>,
    pick: Option<Pick>,
    choose: Option<Choose>,
    pub(super) options: Option<Options>,
    /// The "Proofreading instructions" window.
    pub(super) steps: Option<super::proof_steps::Window>,
    /// Show the notices about the connection (until they are closed): Lenpitsu in another place, an older
    /// version of the extension.
    tell_elsewhere: bool,
    tell_extension: bool,
    /// The range asked about if pressed now (remembered per revision number and selection).
    now: std::cell::RefCell<Option<(u64, pw_model::Selection, Now)>>,
}

/// The number of characters in the range if "Ask AI to proofread" were pressed now.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Now {
    All(usize),
    /// It is large, so ask whether only the chapter or the whole document.
    Choose,
    Selected(usize),
    /// There is no text to proofread in the selected part.
    Nothing,
}

impl Default for Proofread {
    /// Does not open links (the app replaces this with the real one at startup).
    fn default() -> Self {
        let open = Box::new(|_: &str| Err(std::io::ErrorKind::Unsupported.into()));
        Self { open, prefs: ProofreadPrefs::default(), card: None, pick: None, choose: None, options: None, steps: None, tell_elsewhere: false, tell_extension: false, now: Default::default() }
    }
}

impl Proofread {
    pub(super) fn dialog_open(&self) -> bool {
        self.pick.is_some() || self.choose.is_some() || self.steps.is_some()
    }

    pub(super) fn popup_open(&self) -> bool {
        self.options.is_some()
    }

    /// The document was switched.
    pub(super) fn next_document(&mut self) {
        (self.card, self.pick, self.choose, self.options, self.steps) = (None, None, None, None, None);
        self.now.take();
    }

    /// A proposal from an AI app arrived. If it is from Claude, the card waiting for sending is not needed.
    /// True if it is the answer that was asked for.
    pub(super) fn arrived(&mut self, client: &str) -> bool {
        // The name given may be "local-agent-mode-…", so look at the name in the list too
        let claude = [client, &crate::ai::app_name(client)].iter().any(|n| n.to_lowercase().contains("claude"));
        let answered = claude && matches!(self.card, Some(Card::Sent(..)));
        if answered {
            self.card = None;
        }
        answered
    }
}

/// State of the Claude row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Link {
    Linked,
    /// There is Claude Desktop, but it is not connected (also when the extension is turned off).
    Unlinked,
    Missing,
}

fn claude_link(clients: &mut Panel) -> Link {
    match clients.get(CLAUDE).map(|(_, s)| s) {
        Some(Status::Registered | Status::Elsewhere(_) | Status::Extension | Status::ExtensionOld | Status::Doubled) => Link::Linked,
        None | Some(Status::NotInstalled) => Link::Missing,
        Some(_) => Link::Unlinked,
    }
}

/// What was pressed in the Claude row.
#[derive(Default)]
struct RowHit {
    pick: bool,
    connect: bool,
    training: bool,
}

/// The Claude row. With `facts`, for the window for choosing (shows what is sent and where); otherwise for
/// the settings (shows whether it is connected).
fn claude_row(ui: &mut Ui, clients: &mut Panel, selected: bool, facts: bool) -> RowHit {
    let link = claude_link(clients);
    let (changing, result) = clients.change(CLAUDE);
    let failed = result.and_then(|r| r.as_ref().err().cloned());
    let connected_now = matches!(result, Some(Ok(()))) && link == Link::Linked;
    let restart = clients.get(CLAUDE).filter(|_| connected_now).and_then(|(d, _)| d.note(&pw_i18n::language()).map(str::to_string));
    let mut hit = RowHit::default();
    let left = |ui: &mut Ui| {
        let note = match link {
            _ if changing => t!("client-changing"),
            Link::Missing => t!("proof-claude-missing"),
            Link::Unlinked if facts => t!("proof-claude-unlinked"),
            _ => t!("proof-claude-desktop"),
        };
        // In the settings, it can be chosen even before connecting
        let on = if facts { link == Link::Linked } else { link != Link::Missing };
        hit.pick = widgets::radio_note(ui, on, selected, Helper::Claude.name(), &note).clicked();
    };
    let right = |ui: &mut Ui| {
        let show = link == Link::Unlinked && clients.get(CLAUDE).is_some_and(|(_, s)| *s == Status::NotRegistered);
        show && widgets::button_enabled(ui, !changing, ButtonKind::Accent, &t!("client-connect")).clicked()
    };
    let mut training = false;
    let below = |ui: &mut Ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 8.0);
            ui.add_space(30.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                if facts && link == Link::Linked {
                    fact_box(ui, &[(t!("proof-sent"), t!("proof-sent-claude")), (t!("proof-sent-to"), t!("proof-to-anthropic"))]);
                } else if link == Link::Linked {
                    widgets::icon_text(ui, Icon::Check, theme::INSERT_GREEN, theme::note(t!("proof-claude-linked")));
                } else if !facts && link == Link::Unlinked {
                    ui.add(egui::Label::new(theme::note(t!("proof-claude-unlinked"))).wrap());
                }
                if let Some(text) = &restart {
                    widgets::marked_text(ui, Icon::Warn, theme::WARN, theme::note(text));
                }
                if let Some(e) = &failed {
                    let text = t!("client-change-failed", error = e.as_str());
                    widgets::icon_text(ui, Icon::Error, theme::DELETE_RED, theme::note(text));
                }
                training = widgets::link(ui, &t!("training-title")).clicked();
            });
        });
    };
    let fill = if selected { theme::AI_TINT } else { theme::PAPER };
    let open = selected || !facts || failed.is_some();
    let connect = widgets::row_with(ui, Id::unique(("pw-proof-claude", facts)), true, fill, left, right, open.then_some(below));
    (hit.connect, hit.training) = (connect, training);
    hit
}

/// A box with item names and their contents.
fn fact_box(ui: &mut Ui, facts: &[(String, String)]) {
    let names = facts.iter().map(|(n, _)| ui.painter().layout_no_wrap(n.clone(), egui::FontId::proportional(13.0), theme::INK).size().x.ceil());
    let width = names.fold(0.0, f32::max);
    let edge = Stroke::new(1.0, theme::RULE);
    egui::Frame::new().fill(theme::PAPER).stroke(edge).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(12.0, 4.0);
        for (name, text) in facts {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(width, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(width);
                    ui.label(theme::note(name));
                });
                ui.add(egui::Label::new(theme::body(text)).wrap());
            });
        }
    });
}

/// Shows the number of characters, rounded.
fn about(chars: usize) -> String {
    let unit = match chars {
        0..100 => return t!("proof-choose-chars", chars = chars),
        100..10_000 => 100,
        _ => 1000,
    };
    let n = (chars + unit / 2) / unit * unit;
    let n = if n < 1000 { n.to_string() } else { format!("{},{:03}", n / 1000, n % 1000) };
    t!("proof-choose-about", chars = n)
}

impl Order {
    /// The name of the range shown on the card.
    fn label(&self) -> String {
        match (&self.part, &self.chapter) {
            (_, Some(name)) => t!("proof-range-chapter", name = name.as_str()),
            (Some(_), None) => t!("proof-range-chars", chars = self.chars),
            (None, None) => t!("proof-range-all"),
        }
    }

    fn steps_note(&self) -> String {
        self.steps.as_ref().map_or(String::new(), |n| t!("proof-card-kind", name = n.as_str()))
    }
}

impl Card {
    /// `old` says whether the Claude Desktop extension is an earlier version.
    fn ui(&self, ui: &mut Ui, old: bool) -> Option<CardAct> {
        type Buttons = Vec<(ButtonKind, String, CardAct)>;
        let close = || t!("dialog-close");
        let (mark, title, note, buttons): (_, _, _, Buttons) = match self {
            Self::ReadOnly(_) => (
                Some((Icon::Warn, theme::WARN)),
                t!("proof-read-only"),
                t!("proof-read-only-note"),
                vec![(ButtonKind::Primary, t!("proof-read-only-start"), CardAct::Allow), (ButtonKind::Normal, t!("confirm-cancel"), CardAct::Close)],
            ),
            Self::Sent(..) => (
                None,
                t!("proof-claude-send"),
                t!("proof-claude-send-note"),
                vec![(ButtonKind::Normal, t!("proof-open-again"), CardAct::Open), (ButtonKind::Normal, close(), CardAct::Close)],
            ),
            Self::NotOpened(..) => (
                Some((Icon::Error, theme::DELETE_RED)),
                t!("proof-claude-open-failed"),
                String::new(),
                vec![(ButtonKind::Primary, t!("proof-retry"), CardAct::Open), (ButtonKind::Normal, close(), CardAct::Close)],
            ),
            Self::NotListening => (
                Some((Icon::Error, theme::DELETE_RED)),
                t!("proof-err-listen"),
                t!("proof-err-listen-note"),
                vec![(ButtonKind::Normal, close(), CardAct::Close)],
            ),
        };
        let order = match self {
            Self::Sent(_, o) | Self::NotOpened(_, o) | Self::ReadOnly(o) => Some(o),
            Self::NotListening => None,
        };
        let note = order.map_or(String::new(), |o| t!("proof-card-range", range = o.label()) + &o.steps_note()) + &note;
        let mut act = None;
        ui.scope(|ui| {
            theme::apply_dialog(ui.style_mut());
            let edge = Stroke::new(1.0, theme::RULE_STRONG);
            egui::Frame::new().fill(theme::PAPER).stroke(edge).corner_radius(8).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                let title = egui::RichText::new(title).font(theme::bold(14.0));
                let r = match mark {
                    Some((icon, color)) => widgets::icon_text(ui, icon, color, title),
                    None => ui.add(egui::Label::new(title.color(theme::INK)).wrap()),
                };
                // When the card changes, tell screen readers too
                ui.ctx().accesskit_node_builder(r.id, |n| n.set_live(egui::accesskit::Live::Polite));
                if !note.is_empty() {
                    ui.add(egui::Label::new(theme::note(note)).wrap());
                }
                ui.horizontal_wrapped(|ui| {
                    for (kind, text, a) in buttons {
                        if widgets::wrapped_button(ui, kind, &text).clicked() {
                            act = Some(a);
                        }
                    }
                });
                if order.is_some_and(|o| o.part.is_some()) && widgets::link(ui, &t!("proof-ask-all")).clicked() {
                    act = Some(CardAct::All);
                }
                if old && matches!(self, Self::Sent(..)) {
                    ui.add(egui::Label::new(theme::note(t!("proof-old-extension"))).wrap());
                    if widgets::link(ui, &t!("client-extension-update")).clicked() {
                        act = Some(CardAct::Update);
                    }
                }
            });
        });
        ui.add_space(8.0);
        act
    }
}

impl App {
    /// Sets the function that opens `claude://` links (the app passes the real one at startup).
    pub fn set_link_opener(&mut self, open: Opener) {
        self.proof.open = open;
    }

    /// Gives a notice if something about the connections needs fixing (at startup): the Claude Desktop
    /// extension is an earlier version, or an app is connected to Lenpitsu in another place.
    pub fn tell_connections(&mut self) {
        (self.proof.tell_elsewhere, self.proof.tell_extension) = (true, true);
    }

    pub(super) fn told_elsewhere(&mut self) -> bool {
        self.proof.tell_elsewhere && self.clients.elsewhere().is_some()
    }

    pub(super) fn told_old_extension(&mut self) -> bool {
        self.proof.tell_extension && self.clients.get(CLAUDE).is_some_and(|(_, s)| *s == Status::ExtensionOld)
    }

    /// The notice about the connection above the text (`old` is an older version of the extension; false is
    /// Lenpitsu in another place). It stays until it is fixed or closed.
    pub(super) fn connection_strip(&mut self, ui: &mut Ui, old: bool) {
        let (id, text, go) = if old {
            ("pw-extension-notice", t!("client-extension-old-notice"), t!("client-extension-how-to-update"))
        } else if let Some(name) = self.clients.elsewhere() {
            ("pw-connection-notice", t!("client-elsewhere-notice", client = name), t!("connect-title"))
        } else {
            return;
        };
        self.clients.watch_focus(ui.ctx(), true);
        let (open, close) = super::strip::Strip { id, urgent: !old, bold: "", text: &text, go: &go }.show(ui);
        if open {
            self.open_settings(super::SettingsTab::Connect);
            if old {
                self.clients.open_guide(CLAUDE);
            }
        } else if close {
            *(if old { &mut self.proof.tell_extension } else { &mut self.proof.tell_elsewhere }) = false;
            self.canvas.focus();
        }
    }

    /// Whether the document has text to proofread.
    pub(super) fn can_proofread(&self) -> bool {
        Scope::any(self.session.doc())
    }

    /// The selected part. `None` if no characters are selected, or there is no text to proofread.
    fn selected_part(&self) -> Option<Part> {
        let (doc, sel) = (self.session.doc(), self.canvas.selection());
        if sel.is_caret() {
            return None;
        }
        let (a, z) = pw_canvas::edit::ordered(doc, sel);
        Part::new(doc, &a, &z)
    }

    fn section_part(&self) -> Option<Part> {
        let doc = self.session.doc();
        Part::of(doc, &Scope::section(doc, &self.canvas.selection().focus.block)?)
    }

    /// The name of the instructions when others than the standard ones are used.
    fn steps_name(&self) -> Option<String> {
        let kind = self.proof_kind();
        (kind != Kind::default()).then(|| self.proof.prefs.kinds.name(kind))
    }

    /// The range to ask about. `None` if it has no text to proofread (it is not switched to the whole
    /// document).
    fn order(&self, range: Range) -> Option<Order> {
        let steps = self.steps_name();
        let part = match range {
            Range::Selection => self.selected_part()?,
            Range::Section => self.section_part()?,
            Range::All => return self.can_proofread().then_some(Order { part: None, chars: 0, chapter: None, steps }),
        };
        Some(Order { chars: part.chars(self.session.doc()), part: Some(part), chapter: None, steps })
    }

    fn proof_now(&self) -> Now {
        let (doc, sel) = (self.session.doc(), self.canvas.selection());
        let mut memo = self.proof.now.borrow_mut();
        if let Some((rev, at, now)) = &*memo
            && *rev == doc.rev()
            && at == sel
        {
            return *now;
        }
        let now = if sel.is_caret() {
            let whole = Scope::whole(doc);
            let chars = whole.chars(doc);
            // Does not ask if the chapter is the same as the whole document
            let split = chars >= LARGE_CHARS && Chapter::at(doc, &sel.focus.block, LARGE_CHARS).is_some_and(|c| c.scope != whole);
            if split { Now::Choose } else { Now::All(chars) }
        } else {
            self.selected_part().map_or(Now::Nothing, |p| Now::Selected(p.chars(doc)))
        };
        *memo = Some((doc.rev(), sel.clone(), now));
        now
    }

    /// Whether the selected part has no text to proofread.
    pub(super) fn nothing_selected_to_proofread(&self) -> bool {
        self.proof_now() == Now::Nothing
    }

    /// The range asked about now, shown on the ribbon.
    pub(super) fn proof_range(&self) -> pw_ui::ribbon::ProofRange {
        let show = |range: String| t!("proof-range-now", range = range);
        let (text, strong, tip) = match self.proof_now() {
            Now::All(n) => (show(t!("proof-range-all")), false, format!("{}\n{}", t!("proof-tip-all", chars = n), t!("proof-tip-all-note"))),
            Now::Choose => (show(t!("proof-range-choose")), false, format!("{}\n{}", t!("proof-tip-choose"), t!("proof-tip-all-note"))),
            Now::Selected(n) => (show(t!("proof-range-chars", chars = n)), true, format!("{}\n{}", t!("proof-tip-selected", chars = n), t!("proof-tip-selected-note"))),
            Now::Nothing => (show(t!("proof-range-chars", chars = 0)), true, String::new()),
        };
        // Reserves the width of a long text so that other buttons do not move when the selection changes
        let widest = [show(t!("proof-range-all")), show(t!("proof-range-choose")), show(t!("proof-range-chars", chars = 99_999))];
        pw_ui::ribbon::ProofRange { text, strong, tip, widest }
    }

    /// "Ask AI to proofread". If text is selected, only that; otherwise the whole document (if it is large,
    /// asks whether only the chapter).
    pub(super) fn ask_to_proofread(&mut self) {
        self.proof.options = None;
        // So that characters being composed are also in the text when the AI reads it
        self.commit_ime();
        if self.proof_now() == Now::Choose {
            let doc = self.session.doc();
            let chapter = Chapter::at(doc, &self.canvas.selection().focus.block, LARGE_CHARS);
            self.proof.choose = chapter.map(|chapter| Choose {
                chapter_chars: chapter.scope.chars(doc),
                all_chars: Scope::whole(doc).chars(doc),
                at: usize::from(chapter.scope.is_empty()),
                opened: true,
                chapter,
            });
            return;
        }
        let range = if self.canvas.selection().is_caret() { Range::All } else { Range::Selection };
        self.start_proofreading(range);
    }

    fn start_proofreading(&mut self, range: Range) {
        self.commit_ime();
        self.proof.card = None;
        self.ai.free_part();
        match self.order(range) {
            Some(order) => self.start_order(order),
            None if range == Range::Selection => self.warn(t!("proof-selection-nothing")),
            None => self.warn(t!("proof-nothing")),
        }
    }

    /// "What do you want to proofread?". The one that is pressed is asked for at once.
    pub(super) fn proofread_choose_window(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        let Some(mut c) = self.proof.choose.take() else { return };
        let (title, close, cancel, hint) = (t!("proof-choose"), t!("dialog-close"), t!("confirm-cancel"), t!("proof-choose-hint"));
        let d = Dialog {
            id: Id::unique("pw-proof-choose"),
            title: &title,
            header: Header::Closable(&close),
            width: 520.0,
            body: None,
            note: &hint,
            left_button: None,
            buttons: &[FooterButton { kind: ButtonKind::Normal, text: &cancel, enabled: true }],
            focus_button: None,
        };
        let name = match &c.chapter.name {
            None => t!("proof-choose-before"),
            Some(n) if n.is_empty() => t!("proof-choose-untitled"),
            Some(n) => n.clone(),
        };
        let empty = c.chapter.scope.is_empty();
        let mut hit = None;
        let out = show(ctx, &d, |ui, _| {
            widgets::fitted(ui, "pw-proof-choose", |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                let note = if empty { t!("proof-choose-chapter-empty") } else { t!("proof-choose-chapter-note") };
                let rows = [
                    widgets::Choice { enabled: !empty, title: &t!("proof-choose-chapter"), name: &name, tail: &about(c.chapter_chars), note: &note },
                    widgets::Choice { enabled: true, title: &t!("proof-range-all"), name: "", tail: &about(c.all_chars), note: &t!("proof-choose-all-note") },
                ];
                for (i, row) in rows.iter().enumerate() {
                    let r = row.show(ui, c.at == i);
                    if c.opened && c.at == i {
                        r.request_focus();
                    } else if r.has_focus() {
                        c.at = i;
                    }
                    if r.clicked() {
                        hit = Some(i);
                    }
                }
            });
        });
        c.opened = false;
        match hit {
            Some(0) => {
                self.proof.card = None;
                self.ai.free_part();
                let doc = self.session.doc();
                match Part::of(doc, &c.chapter.scope) {
                    Some(part) => {
                        let steps = self.steps_name();
                        self.start_order(Order { chars: c.chapter_chars, part: Some(part), chapter: Some(name), steps });
                    }
                    None => self.warn(t!("proof-choose-chapter-empty")),
                }
            }
            Some(_) => self.start_proofreading(Range::All),
            None if out.button.is_none() && !out.cancelled => self.proof.choose = Some(c),
            None => self.canvas.focus(),
        }
    }

    fn start_order(&mut self, order: Order) {
        if self.ai.policy == AiPolicy::ReadOnly {
            return self.show_card(Card::ReadOnly(order));
        }
        let prefs = &self.proof.prefs;
        let decided = prefs.ai.filter(|ai| prefs.agreed.contains(ai));
        self.clients.reload();
        let linked = claude_link(&mut self.clients) == Link::Linked;
        match decided {
            Some(Helper::Claude) if linked => self.ask_claude(order),
            _ => {
                let chosen = linked.then_some(Helper::Claude);
                self.proof.pick = Some(Pick { order, chosen });
            }
        }
    }

    fn ask_claude(&mut self, order: Order) {
        // If another Lenpitsu has the connection, Claude would read the document there
        if let Some(ListenState::Failed(_)) = self.ai.listen_state() {
            return self.show_card(Card::NotListening);
        }
        let g = text::graphemes(&self.title);
        let title = if g.len() > TITLE_CHARS { format!("{}…", g[..TITLE_CHARS].concat()) } else { self.title.clone() };
        // For the selected part only, tells a number that can read just that part. The number of the document
        // is not told
        let mut prompt = match &order.part {
            Some(part) => t!("proofread-part", title = title, doc = self.ai.ask_part(part.clone())),
            None => {
                self.ai.asked = true;
                t!("proofread-whole", title = title, doc = self.ai.doc_id())
            }
        };
        // The points to look at and the steps do not fit in the link, so they are read from the answer of a
        // tool (`pw_core::proofread::guide`)
        prompt += &t!("proofread-steps");
        // An extension of an earlier version fetches the list before reading the text. The list is returned
        // with the text attached, so ask for just that
        if self.clients.get(CLAUDE).is_some_and(|(_, s)| *s == Status::ExtensionOld) {
            prompt += &t!("proofread-old");
        }
        // The message to the AI does not fit in the link, so Claude reads it with a tool
        if self.request().is_some() {
            prompt += &t!("proofread-wish");
        }
        self.open_claude(new_chat(&prompt), order);
    }

    fn open_claude(&mut self, url: String, order: Order) {
        let card = match (self.proof.open)(&url) {
            Ok(()) => Card::Sent(url, order),
            Err(e) => {
                eprintln!("claude://: {e}");
                Card::NotOpened(url, order)
            }
        };
        self.show_card(card);
    }

    /// Opens the right panel and shows the card.
    fn show_card(&mut self, card: Card) {
        self.proof.card = Some(card);
        self.show_proposal_list(true);
    }

    /// The "AI proposals" list on the right.
    pub(super) fn proposal_list(&mut self, ui: &mut Ui) -> Option<crate::ai::PanelAction> {
        let mut act = None;
        let card = &self.proof.card;
        let old = card.is_some() && self.clients.get(CLAUDE).is_some_and(|(_, s)| *s == Status::ExtensionOld);
        let out = self.ai.panel(ui, |ui| act = card.as_ref().and_then(|c| c.ui(ui, old)));
        if let Some(CardAct::Update) = act {
            // The proofreading asked for keeps waiting
            self.open_settings(super::SettingsTab::Connect);
            self.clients.open_guide(CLAUDE);
        } else if let Some(act) = act {
            match (act, self.proof.card.take()) {
                (CardAct::Allow, Some(Card::ReadOnly(order))) => {
                    self.set_ai_policy(AiPolicy::Approval);
                    self.start_order(order);
                }
                (CardAct::Open, Some(Card::Sent(url, order) | Card::NotOpened(url, order))) => self.open_claude(url, order),
                (CardAct::All, _) => self.start_proofreading(Range::All),
                _ => self.ai.free_part(),
            }
            if self.proof.card.is_none() {
                self.canvas.focus();
            }
        }
        out
    }

    /// Changes and keeps the choices.
    pub(super) fn update_proofread(&mut self, change: impl Fn(&mut ProofreadPrefs)) {
        change(&mut self.proof.prefs);
        if self.settings_path.is_some()
            && let Err(e) = self.update_settings(|s| change(&mut s.proofread))
        {
            self.notify(t!("proof-save-failed", error = e.to_string()));
        }
    }

    /// The name under which the notes and the preset are remembered for each document (the document
    /// identifier). Decided here if there is none yet.
    pub(super) fn document_key(&mut self) -> String {
        let meta = &mut self.titled_doc().meta;
        if meta.identifier.is_empty() {
            meta.identifier = pw_export::new_uuid_urn();
        }
        meta.identifier.clone()
    }

    /// The preset used for proofreading this document.
    pub(super) fn proof_kind(&self) -> Kind {
        self.proof.prefs.kinds.of(&self.session.doc().meta.identifier)
    }

    /// The message to the AI for this document.
    pub(super) fn request(&self) -> Option<&String> {
        self.proof.prefs.requests.get(&self.session.doc().meta.identifier)
    }

    /// "Which AI should proofread?".
    pub(super) fn proofread_pick_window(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        let Some(mut p) = self.proof.pick.take() else { return };
        self.clients.poll(ctx);
        let linked = claude_link(&mut self.clients) == Link::Linked;
        // If connected from this window, show it as chosen
        p.chosen = linked.then_some(Helper::Claude);
        let (title, close, cancel) = (t!("proof-pick-title"), t!("dialog-close"), t!("confirm-cancel"));
        let ok = if p.chosen.is_some() { t!("proof-open-claude") } else { t!("proof-start") };
        let d = Dialog {
            id: Id::unique("pw-proof-pick"),
            title: &title,
            header: Header::Closable(&close),
            width: 600.0,
            body: None,
            note: "",
            left_button: None,
            buttons: &[
                FooterButton { kind: ButtonKind::Primary, text: &ok, enabled: p.chosen.is_some() },
                FooterButton { kind: ButtonKind::Normal, text: &cancel, enabled: true },
            ],
            focus_button: Some(usize::from(p.chosen.is_none())),
        };
        let mut hit = RowHit::default();
        let out = show(ctx, &d, |ui, _| {
            widgets::fitted(ui, "pw-proof-pick", |ui| {
                ui.add(egui::Label::new(theme::body(t!("proof-pick-lead"))).wrap());
                ui.add_space(12.0);
                hit = widgets::row_list(ui, |ui| claude_row(ui, &mut self.clients, p.chosen == Some(Helper::Claude), true));
            });
        });
        if hit.connect {
            self.guide_before_connecting();
        } else if hit.training {
            self.guide = Some(Guide::look(Training::Claude));
        }
        match (out.button, p.chosen) {
            (Some(0), Some(ai)) => {
                self.update_proofread(|s| {
                    s.ai = Some(ai);
                    if !s.agreed.contains(&ai) {
                        s.agreed.push(ai);
                    }
                });
                self.ask_claude(p.order);
            }
            (None, _) if !out.cancelled => self.proof.pick = Some(p),
            _ => self.canvas.focus(),
        }
    }

    /// Shows guidance on the training setting before connecting to Claude Desktop.
    fn guide_before_connecting(&mut self) {
        if let Some((d, _)) = self.clients.get(CLAUDE) {
            self.guide = Some(Guide::before(Training::Claude, d.clone()));
        }
    }

    /// "AI for proofreading" in the settings.
    pub(super) fn proofread_tab(&mut self, ui: &mut Ui) {
        self.clients.poll(ui.ctx());
        ui.add(egui::Label::new(theme::body(t!("settings-proof-intro"))).wrap());
        ui.add_space(16.0);
        let chosen = self.proof.prefs.ai == Some(Helper::Claude);
        let hit = widgets::row_list(ui, |ui| claude_row(ui, &mut self.clients, chosen, false));
        ui.add_space(16.0);
        if widgets::link(ui, &t!("proof-steps-link")).clicked() {
            self.open_proof_steps();
        }
        if hit.pick && !chosen {
            self.update_proofread(|s| s.ai = Some(Helper::Claude));
        }
        if hit.connect {
            self.guide_before_connecting();
        } else if hit.training {
            self.guide = Some(Guide::look(Training::Claude));
        }
    }

    /// "Proofreading options". Pressing it again closes it.
    pub(super) fn toggle_proofread_options(&mut self, ctx: &egui::Context) {
        let button = pw_ui::ribbon::take_clicked_rect(ctx);
        if self.proof.options.take().is_some() {
            return;
        }
        let prefs = &self.proof.prefs;
        self.proof.options = Some(Options {
            button,
            range: if self.selected_part().is_some() { Range::Selection } else { Range::All },
            kind: self.proof_kind(),
            readability: prefs.readability,
            request: self.request().cloned().unwrap_or_default(),
            ai: prefs.ai,
            opened: true,
            height: 0.0,
        });
    }

    pub(super) fn proofread_options_window(&mut self, ctx: &egui::Context) {
        // The small window is put away while the instructions window is open
        if self.proof.steps.is_some() {
            return;
        }
        let Some(mut w) = self.proof.options.take() else { return };
        let opened = std::mem::take(&mut w.opened);
        let usable = [self.selected_part().is_some(), self.section_part().is_some(), true];
        // If the selection is dropped while it is open, returns to the whole document
        if !RANGES.iter().zip(usable).any(|(r, on)| *r == w.range && on) {
            w.range = Range::All;
        }
        // If a preset that was deleted in the instructions window is chosen, goes back to the one used for
        // this document
        let kinds = self.proof.prefs.kinds.clone();
        w.kind = kinds.known(w.kind).unwrap_or_else(|| self.proof_kind());
        let title = t!("cmd-review-proofread_options");
        let width = OPTIONS_WIDTH.min(ctx.content_rect().width() - 16.0);
        let at = w.button.map_or(egui::pos2(10.0, 150.0), |r| egui::pos2((r.left() - 6.0).max(4.0), r.bottom() + 5.0));
        let (mut start, mut cancel, mut steps) = (false, false, false);
        let area = egui::Area::new(Id::unique("pw-proof-options")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
            theme::apply_dialog(ui.style_mut());
            frame(16.0, theme::DIALOG_RADIUS).show(ui, |ui| {
                ui.set_width(width - 32.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                cancel |= title_row(ui, &title);
                // The title and buttons are always visible even in a low window
                let room = (ctx.content_rect().height() - 140.0).max(80.0);
                egui::ScrollArea::vertical().id_salt("pw-proof-options").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_clip_rect(ui.clip_rect().expand2(vec2(4.0, 0.0)));
                    ui.label(theme::heading(t!("proof-range")));
                    let names = [t!("proof-range-selection"), t!("proof-range-section"), t!("proof-range-all")];
                    let items = names.each_ref().map(String::as_str);
                    let row = widgets::segmented_width(ui, &items).min(ui.available_width());
                    let now = RANGES.iter().position(|r| *r == w.range).unwrap_or(2);
                    if let Some(i) = widgets::segmented_enabled(ui, row, now, &items.map(|t| (None, t)), |i| usable[i]) {
                        w.range = RANGES[i];
                    }
                    ui.add_space(4.0);
                    ui.label(theme::heading(t!("proof-kind")));
                    let link = t!("proof-steps-link");
                    let wide = 280.0 + 8.0 + widgets::link_width(ui, &link) <= ui.available_width();
                    let mut row = |ui: &mut Ui| {
                        if let Some(k) = super::proof_steps::kind_select(ui, "pw-proof-kind", 280.0, &kinds, w.kind) {
                            w.kind = k;
                        }
                        steps = widgets::link(ui, &link).clicked();
                    };
                    if wide { ui.horizontal(row) } else { ui.vertical(&mut row) };
                    ui.add_space(4.0);
                    ui.label(theme::heading(t!("proof-what")));
                    let names = [t!("proof-what-errors"), t!("proof-what-style")];
                    let items = names.each_ref().map(String::as_str);
                    let row = widgets::segmented_width(ui, &items).min(ui.available_width());
                    if let Some(i) = widgets::segmented(ui, row, usize::from(w.readability), &items.map(|t| (None, t))) {
                        w.readability = i == 1;
                    }
                    ui.add_space(4.0);
                    ui.label(theme::heading(t!("proof-wish")));
                    let r = widgets::text_area(ui, true, ui.available_width(), 3, &mut w.request, &t!("proof-wish"));
                    if let Some(s) = text::slice(&w.request, 0..REQUEST_CHARS) {
                        w.request.truncate(s.len());
                    }
                    if opened {
                        r.request_focus();
                    }
                    // The Enter that opened it does not start it
                    start |= !opened && r.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
                    ui.add_space(4.0);
                    ui.label(theme::heading(t!("proof-ai")));
                    let names: Vec<(bool, String)> = Helper::ALL.iter().map(|h| (w.ai == Some(*h), h.name().to_string())).collect();
                    let shown = w.ai.unwrap_or(Helper::ALL[0]).name();
                    if let Some(i) = widgets::select(ui, "pw-proof-ai", 280.0_f32.min(ui.available_width()), shown, &t!("proof-ai"), &names) {
                        w.ai = Some(Helper::ALL[i]);
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (ok, no) = (t!("proof-start"), t!("confirm-cancel"));
                    let need = widgets::button_width(ui, ButtonKind::Primary, &ok) + widgets::button_width(ui, ButtonKind::Normal, &no) + 8.0;
                    ui.add_space((ui.available_width() - need).max(0.0));
                    start |= widgets::button(ui, ButtonKind::Primary, &ok).clicked();
                    cancel |= widgets::button(ui, ButtonKind::Normal, &no).clicked();
                });
            });
        });
        finish(ctx, &area.response, &title, &mut w.height);
        cancel |= !start && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if start {
            let id = self.document_key();
            let request = w.request.trim().to_string();
            self.update_proofread(|s| {
                s.ai = w.ai.or(s.ai);
                s.readability = w.readability;
                s.kinds.choose(&id, w.kind);
                if request.is_empty() {
                    s.requests.remove(&id);
                } else {
                    s.requests.insert(id.clone(), request.clone());
                }
            });
            self.start_proofreading(w.range);
        } else if !cancel {
            self.proof.options = Some(w);
        }
        if steps {
            self.open_proof_steps();
        }
        if start || cancel {
            self.canvas.focus();
        }
    }
}
