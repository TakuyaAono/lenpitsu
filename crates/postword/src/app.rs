//! The screen of the application (ribbon, outline, text, status bar) and execution of commands.

use std::path::PathBuf;
use std::time::Instant;

use egui::{Key, Modifiers, RichText, Ui};
use pw_canvas::{Canvas, edit};
use pw_core::command::{self, CommandId, ids};
use pw_i18n::t;
use pw_model::{
    Block, BlockAttrs, BlockKind, Document, Mark, MarkKind, Op, Position, Selection, Session,
    Transaction,
};
use pw_ui::side_panel::{Side, SidePanel};
use pw_ui::{CmdState, Ribbon, theme};

pub(crate) mod files;
pub use files::{Export, write_atomic};
mod card;
pub mod clip;
mod doc_settings;
pub use doc_settings::DocFormat;
mod find_panel;
mod font_embed;
mod font_warn;
mod font_first;
mod font_get;
mod font_list;
mod font_panel;
mod font_pick;
mod font_use;
pub mod fonts;
mod look;
mod math;
mod recover;
mod originals;
mod page_view;
mod print_window;
mod picture;
mod popup;
mod ruby;
mod footnote;
mod proof_run;
mod proofread;
mod proof_steps;
mod training;
mod history;
mod history_compare;
mod settings_window;
mod about;
mod status;
mod table;
mod toc;
mod trust;
pub use about::is_release;
pub use font_get::{SAMPLE_EN, SAMPLE_JA, SAMPLE_ZH};
mod strip;
mod update;
pub use settings_window::Tab as SettingsTab;

/// How many milliseconds after the last input to hold back proposals for the paragraph a person is typing in.
const TYPING_HOLD_MS: u64 = 3000;

/// Width left for the text even when the side panels are widened.
const BODY_RESERVE: f32 = 280.0;
/// Upper limit on the outline width computed from its contents.
const OUTLINE_MAX: f32 = 220.0;

/// State of the application.
pub struct App {
    session: Session,
    canvas: Canvas,
    canvas_fonts: Option<fonts::Used>,
    /// "See as pages" (`None` in the writing view).
    page_view: Option<page_view::PageView>,
    page_prefs: crate::settings::PagePrefs,
    print: Option<print_window::Print>,
    print_prefs: std::collections::BTreeMap<String, crate::settings::PrintPref>,
    /// The dialog for choosing a printer.
    pick_printer: Box<dyn FnMut(crate::print::Ask) -> crate::print::Picked>,
    ribbon: Ribbon,
    #[cfg(windows)]
    ime: Option<pw_canvas::ImeBridge>,
    #[cfg(not(windows))]
    ime: pw_canvas::ImeBridge,
    ime_status: ImeStatus,
    /// CapsLock is on.
    caps: bool,
    /// A save that takes time, about to start.
    saving: Option<status::Saving>,
    /// Seconds the previous save took.
    save_secs: Option<f32>,
    title: String,
    show_outline: bool,
    show_proposals: bool,
    /// The copy being changed in the "Document settings" window (only while open).
    doc_settings: Option<doc_settings::Draft>,
    /// The "Settings" window (only while open).
    settings: Option<settings_window::State>,
    about: Option<about::State>,
    /// The way of drawing and the name of the graphics (shown in "About Lenpitsu").
    graphics: Option<(String, String)>,
    /// Picture of the application (shown in "About Lenpitsu").
    logo: Option<egui::TextureHandle>,
    /// Location of the settings file (without one, settings are not kept).
    settings_path: Option<PathBuf>,
    /// Widths of the side panels as dragged.
    panels: crate::settings::PanelWidths,
    /// Things in the opened file that overwriting would lose.
    losses: Option<files::Losses>,
    /// Time and size of the file when it was opened or saved.
    on_disk: Option<files::OnDisk>,
    /// The copy of the original file kept at the last save.
    kept_original: Option<PathBuf>,
    /// Asking about an overwrite that would lose something.
    overwrite: Option<files::Overwrite>,
    /// The small table size picker.
    table_picker: Option<table::TablePicker>,
    /// The small "Add reading aid" window.
    ruby: Option<ruby::RubyWindow>,
    footnote: Option<footnote::FootnoteWindow>,
    /// "Ask AI to proofread".
    proof: proofread::Proofread,
    updates: update::Updates,
    /// The height of the notices above the text (in total).
    strips_height: f32,
    /// Guidance on "the setting that keeps your input out of training".
    guide: Option<training::Guide>,
    /// The small "Picture description" window.
    picture_note: Option<picture::PictureNote>,
    card: Option<card::Card>,
    /// Width being typed in the picture bar (%).
    picture_width: Option<(pw_model::BlockId, f32)>,
    /// Size of the picture bar (previous frame), and its width when laid out in one row.
    picture_bar_size: egui::Vec2,
    picture_bar_wide: f32,
    toc_bar: toc::TocBar,
    /// For the V or Insert key, either the key press or the paste event has arrived.
    paste_key: picture::PasteKey,
    /// The list of the font box on the "Home" tab.
    font_picker: Option<font_list::FontList>,
    /// The "Fonts in use" list on the right (`None` when not shown).
    font_panel: Option<font_panel::FontPanel>,
    /// The list of themes or colors under the ribbon.
    look_list: Option<look::LookList>,
    /// "Styles" on the right.
    style_panel: Option<look::StylePanel>,
    /// The "Find" list on the right.
    find: find_panel::Find,
    /// The "Add fonts" window and downloads in progress.
    font_get: font_get::FontGet,
    /// The "Choose fonts to include" window.
    font_embed: Option<font_embed::FontEmbed>,
    font_warn: Option<font_warn::FontWarn>,
    font_first: Option<font_first::FontFirst>,
    /// Getting fonts was suggested on the first start.
    fonts_offered: bool,
    doc_auto_fonts: Option<(doc_settings::AutoFontsKey, doc_settings::AutoFonts)>,
    embed_prefs: crate::settings::EmbedPrefs,
    /// Font categories chosen by the user (a setting of the PC).
    font_classes: std::collections::BTreeMap<String, crate::settings::FontClass>,
    /// Location of added fonts.
    font_dir: Option<PathBuf>,
    /// Notice about fonts not on this PC.
    font_notice: Option<font_use::Used>,
    /// Whether to tell that this PC has no Japanese Mincho font. Once closed, it is not shown until the next
    /// start.
    no_mincho: bool,
    no_mincho_closed: bool,
    /// The font list open in the document settings (body, headings).
    doc_font_lists: [Option<font_list::FontList>; 2],
    /// The window for inserting and editing math.
    math: Option<math::MathWindow>,
    math_view: pw_canvas::MathView,
    /// The table just pasted.
    pasted_table: Option<table::PastedTable>,
    /// The list of clients in "Connecting AI".
    clients: crate::clients::Panel,
    ai: crate::ai::Ai,
    /// The "Version history" panel, and the window for comparing versions.
    versions: history::Versions,
    /// Document revision when the staleness of proposals was last checked.
    ai_seen_rev: u64,
    /// Where to save (None if not saved yet).
    path: Option<PathBuf>,
    /// Document revision when last saved or opened.
    saved_rev: u64,
    autosaved_rev: u64,
    /// Document format settings when last saved or opened, and when last autosaved (compared separately,
    /// since they do not show in the revision).
    saved_format: DocFormat,
    autosaved_format: DocFormat,
    autosaved_at: f64,
    /// Autosave failed and the user has been told.
    autosave_failed: bool,
    /// An autosave being written.
    autosaving: Option<files::Autosaving>,
    /// Location of autosave (`%LOCALAPPDATA%\\PostWord\\autosave`; replaced in tests).
    autosave_root: Option<PathBuf>,
    /// The laid-out author's layout version (reused when saving if the text has not changed).
    layout_cache: pw_export::LayoutCache,
    /// Save this document with the reflowable version only (document format settings. New documents default
    /// to both versions; opened documents keep the form of the file).
    reflow_only: bool,
    /// Whether it was said in this document that text formatting looks the same on manuscript paper.
    told_same_look: bool,
    /// Documents that ended without being saved last time (looked for at startup).
    recoverable: Vec<recover::Recoverable>,
    /// The document for which "Discard" was pressed and is being asked about again (its autosave file).
    discarding: Option<PathBuf>,
    /// Why recovery failed (shown in the recovery window).
    recover_error: Option<String>,
    /// Original location of a recovered document (the initial value of the save dialog).
    save_hint: Option<PathBuf>,
    /// The setting for including fonts before the check box of "Save as" changed it (it goes back if the
    /// document is not saved).
    embed_before: Option<pw_model::FontEmbedding>,
    /// The operation to perform after asking about unsaved changes.
    pending: Option<files::Pending>,
    /// Closing has been confirmed.
    close_confirmed: bool,
    /// Rewrites the window title.
    title_changed: bool,
    shown_title: String,
    ctx: Option<egui::Context>,
    hwnd: Option<isize>,
    /// The paragraph a person last typed in, and when (to hold back the display of proposals).
    typed: Option<(pw_model::BlockId, u64)>,
    start: Instant,
    /// The message in the bottom bar (text, when it was shown, whether it needs attention).
    message: Option<(String, f64, bool)>,
    log: Option<DebugLog>,
}

/// Log for checking (`--log <file>`). Lets the state of the application be read from outside when Japanese
/// input is checked with automation.
struct DebugLog {
    file: std::fs::File,
    os_focus: Option<bool>,
    canvas_focus: Option<bool>,
    rev: u64,
    composing: String,
    search: String,
    /// Frames left before the IME state is written after a focus change.
    ime_probe_in: u8,
}

impl DebugLog {
    fn line(&mut self, s: &str) {
        use std::io::Write;
        let _ = writeln!(self.file, "{s}");
        let _ = self.file.flush();
    }
}

/// Whether text for the document has arrived (typed or pasted).
#[cfg(windows)]
fn typed(e: &egui::Event) -> bool {
    match e {
        egui::Event::Text(t) => t.chars().any(|c| !c.is_control()),
        egui::Event::Paste(_) => true,
        _ => false,
    }
}

impl App {
    /// Prepares the egui context (UI fonts and colors). True if a UI font was found.
    pub fn setup_context(ctx: &egui::Context) -> bool {
        let font = pw_ui::fonts::install_ui_font(ctx);
        theme::apply(ctx);
        font.is_some()
    }

    /// Creates it. `hwnd` is the window handle (when TSF is used for Japanese input on Windows).
    /// Call [`App::setup_context`] first.
    pub fn new(doc: Document, hwnd: Option<isize>) -> Self {
        let canvas = Canvas::new(&doc);
        #[cfg(windows)]
        let (ime, ime_status) = match hwnd.map(pw_canvas::ImeBridge::new) {
            Some(Ok(b)) => (Some(b), ImeStatus::Tsf),
            Some(Err(e)) => (None, ImeStatus::TsfFailed(e.to_string())),
            None => (None, ImeStatus::None),
        };
        #[cfg(not(windows))]
        let (ime, ime_status) = (pw_canvas::ImeBridge::new(), ImeStatus::System);
        let saved_rev = doc.rev();
        let mut canvas = canvas;
        canvas.set_warn_mark(|ui, r| {
            let i = pw_ui::widgets::Icon::Warn;
            i.paint(ui.painter(), r.center() - i.size() / 2.0, theme::WARN);
        });
        let mut app = Self {
            session: Session::new(doc),
            canvas,
            canvas_fonts: None,
            page_view: None,
            page_prefs: Default::default(),
            print: None,
            print_prefs: Default::default(),
            pick_printer: print_window::picker(),
            ribbon: Ribbon::new(),
            ime,
            ime_status,
            caps: false,
            saving: None,
            save_secs: None,
            title: pw_export::UNTITLED.into(),
            show_outline: true,
            show_proposals: false,
            doc_settings: None,
            settings: None,
            about: None,
            graphics: None,
            logo: None,
            settings_path: None,
            panels: Default::default(),
            losses: None,
            on_disk: None,
            kept_original: None,
            overwrite: None,
            table_picker: None,
            ruby: None,
            footnote: None,
            proof: Default::default(),
            updates: Default::default(),
            strips_height: 0.0,
            guide: None,
            picture_note: None,
            card: None,
            picture_width: None,
            picture_bar_size: egui::vec2(480.0, 46.0),
            picture_bar_wide: 0.0,
            toc_bar: Default::default(),
            paste_key: Default::default(),
            font_picker: None,
            font_panel: None,
            look_list: None,
            style_panel: None,
            find: Default::default(),
            font_get: Default::default(),
            font_embed: None,
            font_warn: None,
            font_first: None,
            fonts_offered: false,
            doc_auto_fonts: None,
            embed_prefs: Default::default(),
            font_classes: Default::default(),
            font_dir: fonts::added_dir(),
            font_notice: None,
            no_mincho: false,
            no_mincho_closed: false,
            doc_font_lists: [None, None],
            math: None,
            math_view: Default::default(),
            pasted_table: None,
            clients: crate::clients::Panel::default(),
            ai: crate::ai::Ai::new(),
            versions: history::Versions::new(pw_dirs::local().map(|d| d.join("history"))),
            ai_seen_rev: 0,
            path: None,
            saved_rev: 0,
            autosaved_rev: 0,
            saved_format: DocFormat::default(),
            autosaved_format: DocFormat::default(),
            autosaved_at: 0.0,
            autosave_failed: false,
            autosaving: None,
            autosave_root: pw_dirs::local().map(|d| d.join("autosave")),
            layout_cache: pw_export::LayoutCache::default(),
            reflow_only: false,
            told_same_look: false,
            recoverable: Vec::new(),
            discarding: None,
            recover_error: None,
            save_hint: None,
            embed_before: None,
            pending: None,
            close_confirmed: false,
            title_changed: true,
            shown_title: String::new(),
            ctx: None,
            hwnd,
            typed: None,
            start: Instant::now(),
            message: None,
            log: None,
        };
        let meta = &mut app.session.doc_for_ops().meta;
        meta.title_from_file = meta.title.is_empty();
        app.saved_rev = saved_rev;
        app.autosaved_rev = saved_rev;
        app.ai_seen_rev = saved_rev;
        app.saved_format = app.format();
        app.autosaved_format = app.format();
        app
    }

    /// The connection with Japanese input (for investigation and tests).
    #[cfg(windows)]
    pub fn ime(&self) -> Option<&pw_canvas::ImeBridge> {
        self.ime.as_ref()
    }

    /// Starts the log for checking.
    pub fn set_log(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        let file = std::fs::File::create(path)?;
        let mut l = DebugLog {
            file,
            os_focus: None,
            canvas_focus: None,
            rev: u64::MAX,
            composing: String::new(),
            search: String::new(),
            ime_probe_in: 0,
        };
        l.line(&self.ime_status.text());
        self.log = Some(l);
        Ok(())
    }

    fn write_log(&mut self, ctx: &egui::Context) {
        let Some(l) = &mut self.log else { return };
        #[cfg(windows)]
        if let Some(ime) = &self.ime {
            for e in ime.recent_events() {
                l.line(&format!("  IME: {e:?}"));
            }
            for (index, quarter, pressed, eaten) in ime.recent_mouse() {
                l.line(&format!(
                    "  マウス → IME: 字 {index}、位置 {quarter}/4、{}、IME が{}",
                    if *pressed { "押した" } else { "離した" },
                    if *eaten { "受け取った" } else { "受け取らなかった" }
                ));
            }
        }
        let os = ctx.input(|i| i.focused);
        if l.os_focus != Some(os) {
            l.os_focus = Some(os);
            l.line(&format!("OS のウィンドウフォーカス: {os}"));
        }
        let cf = self.canvas.is_focused();
        if l.canvas_focus != Some(cf) {
            l.canvas_focus = Some(cf);
            l.line(if cf { "編集面にフォーカス" } else { "編集面からフォーカスが外れた" });
            l.ime_probe_in = 3;
        }
        let search = self.ribbon.search_text().to_string();
        if search != l.search {
            l.line(&format!("検索欄: {search}"));
            l.search = search;
            l.ime_probe_in = 1;
        }
        #[cfg(windows)]
        if l.ime_probe_in > 0 {
            l.ime_probe_in -= 1;
            if l.ime_probe_in == 0
                && let Some(ime) = &self.ime
            {
                l.line(&format!("IME の状態: {}", ime.debug_state()));
            }
        }
        let comp = self.canvas.composition();
        let c = if comp.block.is_some() {
            comp.text.clone()
        } else {
            String::new()
        };
        if c != l.composing {
            if c.is_empty() {
                l.line("変換終了");
            } else {
                let clauses: Vec<String> = comp
                    .clauses
                    .iter()
                    .map(|(r, t)| format!("{}{:?}", if *t { "*" } else { "" }, r))
                    .collect();
                l.line(&format!("変換中: {c}（文節 {}）", clauses.join(" ")));
            }
            l.composing = c;
        }
        let rev = self.session.doc().rev();
        if rev != l.rev {
            l.rev = rev;
            let t = self.session.doc().plain_text().replace('\n', " / ");
            l.line(&format!("文書（版 {rev}）: {t}"));
        }
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn ribbon(&self) -> &Ribbon {
        &self.ribbon
    }

    pub fn ribbon_mut(&mut self) -> &mut Ribbon {
        &mut self.ribbon
    }

    pub fn canvas(&self) -> &Canvas {
        &self.canvas
    }

    pub fn canvas_mut(&mut self) -> &mut Canvas {
        &mut self.canvas
    }

    pub fn ai(&self) -> &crate::ai::Ai {
        &self.ai
    }

    pub fn ai_mut(&mut self) -> &mut crate::ai::Ai {
        &mut self.ai
    }

    /// Borrows the document and the AI state together (for tests and screenshots that insert proposals
    /// without a connection).
    pub fn session_and_ai(&mut self) -> (&mut Session, &mut crate::ai::Ai) {
        (&mut self.session, &mut self.ai)
    }

    /// Starts listening for connections from AI (MCP clients), on the named pipe or socket of this user.
    pub fn start_mcp(&self) {
        self.ai.listen();
    }

    /// Handles AI proposals (calls that arrived, proposals made stale by human edits).
    fn ai_frame(&mut self, ctx: &egui::Context) {
        self.ai.set_context(ctx);
        let now = self.now_ms();
        let title = self.title.clone();
        let busy = self.busy_block(now);
        self.ai.request = self.request().cloned();
        self.ai.readability = self.proof.prefs.readability;
        self.ai.steps = self.proof.prefs.kinds.steps(self.proof_kind());
        let held = pw_canvas::edit::Held::new(self.session.doc(), self.canvas.selection());
        self.ai.process(&mut self.session, &title, self.path.as_deref(), now, busy.as_ref());
        self.poll_proofreading(ctx);
        // So that corrections put in by automatic approval do not shift the selected range
        if let Some(sel) = held.map(|h| h.now(self.session.doc())).filter(|s| s != self.canvas.selection()) {
            self.canvas.set_selection(self.session.doc(), sel);
        }
        // If fonts or characters are being replaced, it is shown after that closes
        let arrived = std::mem::take(&mut self.ai.arrived);
        if let Some(p) = self.ai.queue.proposals().last().filter(|_| arrived)
            && self.proof.arrived(&p.client)
        {
            self.ai.asked = false;
        }
        if arrived && self.ai.queue.wants_attention() && !self.fonts_shown() && !self.styles_shown() && !self.find_shown() && !self.history_shown() {
            self.show_proposals = true;
        }
        let rev = self.session.doc().rev();
        if rev != self.ai_seen_rev {
            self.ai_seen_rev = rev;
            self.sync_title();
            self.ai.refresh(self.session.doc());
        }
    }

    /// The selection after undo and redo. If the change did not record one (accepting a proposal), the
    /// selected range is moved to the same text.
    fn restore_selection(&mut self, kept: Option<Selection>, held: Option<edit::Held>) {
        let doc = self.session.doc();
        if let Some(s) = kept.or_else(|| held.map(|h| h.now(doc))) {
            self.canvas.set_selection(doc, s);
        }
    }

    /// The paragraph a person is typing in (composing, or less than 3 seconds since the last input).
    fn busy_block(&self, now: u64) -> Option<pw_model::BlockId> {
        if let Some(b) = &self.canvas.composition().block {
            return Some(b.clone());
        }
        self.typed
            .as_ref()
            .filter(|(_, t)| now.saturating_sub(*t) < TYPING_HOLD_MS)
            .map(|(b, _)| b.clone())
    }

    /// Does what was chosen in the proposal panel or on a tag in the text.
    pub fn ai_action(&mut self, a: crate::ai::PanelAction) {
        use crate::ai::PanelAction;
        if let PanelAction::Jump(id) = &a {
            let doc = self.session.doc();
            if let Some(v) = self.page_view.as_mut().filter(|_| doc.block(id).is_some()) {
                v.go_to(id.clone());
            } else if doc.block(id).is_some() {
                self.canvas
                    .set_selection(doc, Selection::caret(Position::new(id.clone(), 0)));
                self.canvas.open_card_at(id);
                self.canvas.focus();
            }
            return;
        }
        // Commit the text being composed first (committing it later would cancel the change about to be made)
        self.commit_ime();
        let now = self.now_ms();
        let held = pw_canvas::edit::Held::new(self.session.doc(), self.canvas.selection());
        if let Err(e) = self.ai.apply(&a, &mut self.session, now) {
            self.notify(t!("proposal-apply-failed", error = e.to_string()));
        }
        let doc = self.session.doc();
        self.canvas.set_selection(doc, held.map_or_else(|| self.canvas.selection().clone(), |h| h.now(doc)));
        self.ai.refresh(self.session.doc());
    }

    /// The pending change for the paragraph with the caret, or else the first pending change.
    fn current_pending(&self) -> Option<(String, usize, Option<pw_model::BlockId>)> {
        let list = self.ai.pending_edits();
        let caret = &self.canvas.selection().focus.block;
        list.iter()
            .find(|(_, _, b)| b.as_ref() == Some(caret))
            .cloned()
            .or_else(|| list.first().cloned())
    }

    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    /// The message shown in the bottom bar.
    pub fn message(&self) -> Option<&str> {
        self.message.as_ref().map(|m| m.0.as_str())
    }

    pub fn notify(&mut self, s: impl Into<String>) {
        self.message = Some((s.into(), self.start.elapsed().as_secs_f64(), false));
    }

    /// Shows a message with a "!" mark (when something requested could not be done).
    pub fn warn(&mut self, s: impl Into<String>) {
        self.message = Some((s.into(), self.start.elapsed().as_secs_f64(), true));
    }

    /// Whether a modal window is open. While it is, the text takes no input.
    pub(crate) fn dialog_open(&self) -> bool {
        self.pending.is_some() || self.overwrite.is_some() || !self.recoverable.is_empty() || self.doc_settings.is_some() || self.settings.is_some() || self.about.is_some() || self.ai.comparing.is_some() || self.math.is_some() || self.font_get.open || self.font_embed.is_some() || self.font_warn.is_some() || self.font_first.is_some() || self.print.is_some() || self.versions.compare.is_some() || self.is_going_back() || self.proof.dialog_open() || self.guide.is_some()
    }

    /// Whether a small window (table size, font list) is open below the ribbon. While it is, the selection in
    /// the text stays visible.
    fn popup_open(&self) -> bool {
        self.table_picker.is_some() || self.font_picker.is_some() || self.look_list.is_some() || self.ruby.is_some() || self.footnote.is_some() || self.picture_note.is_some() || self.proof.popup_open()
    }

    /// Shows or hides the list of AI proposals. Only one right panel is shown at a time.
    fn show_proposal_list(&mut self, on: bool) {
        self.show_fonts(false);
        self.close_find(false);
        self.show_history(false);
        self.show_proposals = on;
    }

    /// Changes the AI permission of this document.
    fn set_ai_policy(&mut self, policy: pw_core::AiPolicy) {
        self.ai.policy = policy;
        self.notify(t!("ai-permission-changed", policy = policy.label()));
    }

    /// The narrowest width of the panel on the right. "Edit styles" needs a width where a name, a field and a
    /// unit fit in one row.
    fn right_min(&self) -> f32 {
        if self.styles_shown() { look::PANEL_MIN } else { 200.0 }
    }

    /// Whether one of the lists on the right (AI proposals, fonts in use, styles, find, version history) is
    /// shown.
    fn right_shown(&self) -> bool {
        self.show_proposals || self.fonts_shown() || self.styles_shown() || self.find_shown() || self.history_shown()
    }

    /// Window that compares a rewrite side by side. Closing it returns to the text.
    fn compare_window(&mut self, ctx: &egui::Context) {
        if self.ai.comparing.is_none() || self.pending.is_some() {
            return;
        }
        if let Some(a) = self.ai.compare_window(ctx) {
            self.ai_action(a);
        }
        if self.ai.comparing.is_none() {
            self.canvas.focus();
        }
    }

    /// The screen of one frame.
    pub fn ui(&mut self, ui: &mut Ui) {
        let now = self.now_ms();
        // Text that does not go through the IME can also arrive during a composition (tools that type canned
        // text, handwriting and emoji input and so on). The canvas takes no keys during a composition, so to
        // avoid losing the text, the composition is committed first and the text is inserted after it
        #[cfg(windows)]
        if self.canvas.is_focused() && ui.input(|i| i.events.iter().any(typed)) {
            self.commit_ime();
        }
        #[cfg(windows)]
        if let Some(ime) = &mut self.ime {
            ime.before(&mut self.canvas, &mut self.session, now);
        }
        #[cfg(not(windows))]
        self.ime.before(ui.ctx(), &mut self.canvas, &mut self.session, now);
        if self.ctx.is_none() {
            self.ctx = Some(ui.ctx().clone());
        }
        self.finish_shown_save();
        self.watch_caps_lock(ui.ctx());
        self.on_close_request(ui.ctx());
        self.shortcuts(ui.ctx());
        self.watch_paste_key(ui.ctx());
        self.picture_drop(ui.ctx());
        self.ai_frame(ui.ctx());
        self.history_frame();
        self.updates_frame(ui.ctx());

        let mut clicked: Option<CommandId> = None;
        // Compute the command states together before drawing the ribbon
        let states: std::collections::HashMap<CommandId, CmdState> = command::COMMANDS
            .iter()
            .map(|c| (c.id, self.cmd_state(c.id)))
            .collect();
        let state = |c: CommandId| states.get(&c).copied().unwrap_or_default();
        // Top: title bar and ribbon
        self.ribbon.set_font_field(self.font_field());
        let range = self.proof_range();
        self.ribbon.set_proof_range(range);
        let (a, b) = {
            let ribbon = &mut self.ribbon;
            let mut a = None;
            let mut b = None;
            egui::Panel::top("pw-ribbon")
                .frame(egui::Frame::new().fill(theme::KINARI).inner_margin(egui::Margin::symmetric(8, 4)))
                .show(ui, |ui| {
                    a = ribbon.show_title_bar(ui, &self.title, &state);
                    b = ribbon.show(ui, &state);
                });
            (a, b)
        };
        clicked = clicked.or(a).or(b);

        // Bottom: status bar
        clicked = clicked.or(self.status_bar(ui));

        // Left: outline (moves the caret to the clicked heading; unrelated to switching ribbon tabs)
        if self.show_outline {
            let mut jump = None;
            let here = self.page_view.as_ref().and_then(|v| v.heading(self.session.doc()));
            let edge = t!("outline-edge");
            let panel = SidePanel {
                id: "pw-outline",
                side: Side::Left,
                edge_name: &edge,
                auto: self.outline_width(ui),
                min: 110.0,
                // If the right panel is open too, leave room for it
                reserve: BODY_RESERVE + if self.right_shown() { self.right_min() } else { 0.0 },
            };
            let mut width = self.panels.outline;
            let resized = panel.show(ui, &mut width, |ui| {
                    ui.label(RichText::new(t!("outline-title")).strong().size(13.0));
                    ui.add_space(4.0);
                    // Allow scrolling when there are many headings (the title row does not move)
                    egui::ScrollArea::vertical().id_salt("pw-outline-scroll").auto_shrink(false).show(ui, |ui| {
                        let mut any = false;
                        for b in self.session.doc().blocks() {
                            if let BlockKind::Heading(l) = b.kind() {
                                any = true;
                                let indent = (l.saturating_sub(1)) as f32 * 12.0;
                                ui.horizontal(|ui| {
                                    ui.add_space(indent);
                                    let empty = t!("outline-empty-heading");
                                    let label = b.label();
                                    let t = if label.trim().is_empty() { empty.as_str() } else { label.as_ref() };
                                    let size = if l == 1 { 13.5 } else { 12.5 };
                                    let back = ui.painter().add(egui::Shape::Noop);
                                    let r = ui.add(egui::Button::new(RichText::new(t).size(size)).frame(false));
                                    if here.as_ref() == Some(&b.id) {
                                        // Heading of the page being viewed
                                        let area = r.rect.expand2(egui::vec2(6.0, 1.0));
                                        ui.painter().set(back, egui::Shape::rect_filled(area, theme::RADIUS, theme::AI_TINT));
                                    }
                                    if r.clicked() {
                                        jump = Some(b.id.clone());
                                    }
                                });
                            }
                        }
                        if !any {
                            ui.label(
                                RichText::new(t!("outline-none"))
                                    .size(12.0)
                                    .color(theme::INK_SOFT),
                            );
                        }
                    });
                });
            self.panels.outline = width;
            if resized {
                self.save_panel_widths();
                self.canvas.focus();
            }
            if let Some(v) = self.page_view.as_mut().filter(|_| jump.is_some()) {
                jump.into_iter().for_each(|id| v.go_to(id));
            } else if let Some(id) = jump {
                let doc = self.session.doc();
                self.canvas
                    .set_selection(doc, Selection::caret(Position::new(id.clone(), 0)));
                self.canvas.reveal(pw_canvas::Reveal::Top(Position::new(id, 0)));
                self.canvas.focus();
            }
        }
        if self.right_shown() {
            let mut action = None;
            let edge = t!("right-panel-edge");
            let panel = SidePanel {
                id: "pw-proposals",
                side: Side::Right,
                edge_name: &edge,
                auto: 320.0,
                min: self.right_min(),
                reserve: BODY_RESERVE,
            };
            let mut width = self.panels.right;
            let resized = panel.show(ui, &mut width, |ui| {
                if self.find_shown() {
                    self.find_panel_body(ui);
                } else if self.fonts_shown() {
                    self.font_panel_body(ui);
                } else if self.styles_shown() {
                    self.style_panel_body(ui);
                } else if self.history_shown() {
                    self.history_panel_body(ui);
                } else {
                    action = self.proposal_list(ui);
                }
            });
            self.panels.right = width;
            if resized {
                self.save_panel_widths();
                self.canvas.focus();
            }
            if let Some(a) = action {
                self.ai_action(a);
            }
        }
        self.strips(ui);
        // Center: text
        let mut view = egui::Rect::NOTHING;
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                view = ui.max_rect();
                if self.page_view.is_some() {
                    self.page_view_body(ui);
                    return;
                }
                let now = self.now_ms();
                let busy = self.busy_block(now);
                let doc = self.session.doc();
                let sug = self.ai.suggestions(doc, busy.as_ref());
                if busy.is_some() {
                    // Show the held-back proposals 3 seconds after typing stops
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
                }
                self.canvas.set_suggestions(sug);
                self.update_canvas_fonts();
                let rev = self.session.doc().rev();
                self.canvas.set_suspended(self.dialog_open() || self.popup_open());
                let out = self.canvas.show(ui, &mut self.session, now);
                if out.overwrite_key {
                    self.overwrite_key();
                }
                if let Some(o) = out.open {
                    self.open_object(o);
                }
                if let Some(i) = out.image {
                    self.paste_picture(&i);
                }
                if let Some(p) = out.pasted {
                    self.table_pasted(p);
                }
                if out.cut_failed {
                    self.warn(t!("cut-failed"));
                }
                if out.note_removed {
                    self.notify(t!("footnote-removed"));
                }
                if self.session.doc().rev() != rev {
                    self.typed = Some((self.canvas.selection().focus.block.clone(), now));
                }
                if let Some(a) = out.suggestion {
                    use crate::ai::PanelAction;
                    use pw_canvas::SuggestionAction;
                    let a = match a {
                        SuggestionAction::Accept((p, i)) => PanelAction::Accept(p, Some(i)),
                        SuggestionAction::Reject((p, i)) => PanelAction::Reject(p, Some(i)),
                    };
                    self.ai_action(a);
                }
            });
        if self.page_view.is_none() {
            self.table_bar(ui.ctx(), view);
            self.picture_bar(ui.ctx(), view);
            self.toc_bar(ui.ctx(), view);
        }

        if let Some(c) = clicked {
            self.run(c, ui.ctx());
            // Let typing continue in the text after a button is pressed
            if !matches!(c, ids::COMMAND_SEARCH | ids::FIND | ids::REPLACE | ids::KEEP_VERSION) && !self.popup_open() {
                self.canvas.focus();
            }
        }

        self.table_picker_window(ui.ctx());
        self.ruby_window(ui.ctx(), view);
        self.footnote_window(ui.ctx(), view);
        self.picture_note_window(ui.ctx(), view);
        self.suggestion_card(ui.ctx(), view);
        self.font_picker_window(ui.ctx());
        self.look_list_window(ui.ctx());
        self.compare_window(ui.ctx());
        self.history_compare_window(ui.ctx());
        self.math_window(ui.ctx());
        self.doc_settings_window(ui.ctx());
        self.font_embed_window(ui.ctx());
        self.font_warn_window(ui.ctx());
        self.font_get_window(ui.ctx());
        self.font_first_window(ui.ctx());
        self.settings_window(ui.ctx());
        self.proofread_options_window(ui.ctx());
        self.proofread_choose_window(ui.ctx());
        self.proofread_pick_window(ui.ctx());
        self.proof_steps_window(ui.ctx());
        self.training_window(ui.ctx());
        self.about_window(ui.ctx());
        self.confirm_window(ui.ctx());
        self.overwrite_window(ui.ctx());
        self.print_window(ui.ctx());
        self.recover_window(ui.ctx());
        #[cfg(windows)]
        if let Some(ime) = &mut self.ime {
            let ctx = ui.ctx();
            let ppp = ctx.pixels_per_point();
            let window_focused = ctx.input(|i| i.focused);
            if ime.after(&self.canvas, &self.session, ppp, window_focused, ctx.text_edit_focused()) {
                ctx.request_repaint();
            }
        }
        #[cfg(not(windows))]
        {
            let ctx = ui.ctx();
            if self.ime.after(ctx, &mut self.canvas, &mut self.session, ctx.text_edit_focused(), now) {
                ctx.request_repaint();
            }
        }
        self.autosave();
        // Window title (prefixed with ● when there are unsaved changes)
        let t = t!("window-title", dirty = if self.is_dirty() { "● " } else { "" }, title = self.title.as_str());
        if self.title_changed || t != self.shown_title {
            self.title_changed = false;
            self.shown_title = t.clone();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(t));
        }
        self.write_log(ui.ctx());
    }

    /// Computes the outline width from its contents (the longest line; lines beyond [`OUTLINE_MAX`] wrap).
    fn outline_width(&self, ui: &egui::Ui) -> f32 {
        let measure = |text: String, size: f32| {
            let font = egui::FontId::proportional(size);
            ui.painter().layout_no_wrap(text, font, theme::INK).size().x
        };
        let mut w = measure(t!("outline-title"), 13.0);
        let mut any = false;
        for b in self.session.doc().blocks() {
            let BlockKind::Heading(l) = b.kind() else { continue };
            any = true;
            let text = if b.label().trim().is_empty() { t!("outline-empty-heading") } else { b.label().to_string() };
            w = w.max(f32::from(l.saturating_sub(1)) * 12.0 + measure(text, if l == 1 { 13.5 } else { 12.5 }));
            if w >= OUTLINE_MAX {
                break;
            }
        }
        if !any {
            w = w.max(measure(t!("outline-none"), 12.0));
        }
        // Left and right margins, plus rounding
        (w + 22.0).ceil().min(OUTLINE_MAX)
    }

    fn is_composing(&self) -> bool {
        #[cfg(windows)]
        return self.ime.as_ref().is_some_and(|i| i.is_composing());
        #[cfg(not(windows))]
        self.ime.is_composing()
    }

    /// If composing, commits the text into the document.
    fn commit_ime(&mut self) {
        let now = self.now_ms();
        #[cfg(windows)]
        if let Some(ime) = &mut self.ime {
            ime.commit_now(&mut self.canvas, &mut self.session, now);
        }
        #[cfg(not(windows))]
        self.ime.commit_now(&mut self.canvas, &mut self.session, now);
    }

    /// Shortcuts (as listed in pw-core). Taken only when the text has the focus, or when no input box other
    /// than the text has it. Not taken while a window is open.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.dialog_open() || self.popup_open() {
            return;
        }
        // For Alt+letter keys, the letter also arrives as text input (Windows). Drop text input while only
        // Alt is held (so that "q" does not go in when Alt+Q moves to the search box). Keep Ctrl+Alt (AltGr),
        // which is text input
        ctx.input_mut(|i| {
            let alt_only = |m: &Modifiers| m.alt && !m.ctrl;
            let alt_key = i.events.iter().any(|e| {
                matches!(e, egui::Event::Key { pressed: true, modifiers, .. } if alt_only(modifiers))
            });
            if alt_key || alt_only(&i.modifiers) {
                i.events.retain(|e| !matches!(e, egui::Event::Text(_)));
            }
        });
        // There is no canvas in page view, so only check whether the focus is in the number box and the like
        let text_edit_focused = if self.page_view.is_some() { ctx.text_edit_focused() } else { !self.canvas.is_focused() && ctx.memory(|m| m.focused().is_some()) };
        let mut list: Vec<_> = command::COMMANDS
            .iter()
            .filter_map(|c| c.shortcut.map(|s| (c.id, s)))
            .collect();
        // Those with more modifiers first (Ctrl+Shift+X before Ctrl+X)
        list.sort_by_key(|(_, s)| std::cmp::Reverse(s.ctrl as u8 + s.shift as u8 + s.alt as u8));
        if self.find_shown() {
            for (m, on) in [(Modifiers::SHIFT, false), (Modifiers::NONE, true)] {
                if ctx.input_mut(|i| i.consume_key(m, Key::F3)) {
                    self.commit_ime();
                    self.step_find(on);
                }
            }
        }
        for (id, sc) in list {
            // Copy, cut and paste reach the canvas as egui events
            if matches!(id, ids::COPY | ids::CUT | ids::PASTE) {
                continue;
            }
            let through = match id {
                ids::COMMAND_SEARCH => true,
                ids::FIND | ids::REPLACE => self.find_shown(),
                ids::UNDO | ids::REDO => self.on_find_button(ctx),
                _ => false,
            };
            if text_edit_focused && !through {
                continue;
            }
            let Some(key) = egui_key(sc.key) else { continue };
            // On layouts where Ctrl+Alt is the same as AltGr, if the key combination types a character, the
            // character comes first
            if sc.ctrl && sc.alt && ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_)))) {
                continue;
            }
            let mut m = Modifiers::NONE;
            if sc.ctrl {
                m |= Modifiers::COMMAND;
            }
            if sc.shift {
                m |= Modifiers::SHIFT;
            }
            if sc.alt {
                m |= Modifiers::ALT;
            }
            if ctx.input_mut(|i| i.consume_key(m, key)) {
                self.run(id, ctx);
            }
        }
    }

    /// State of the commands (only those that work in M1 can be pressed).
    pub fn cmd_state(&self, c: CommandId) -> CmdState {
        let doc = self.session.doc();
        let sel = self.canvas.selection();
        let kind_is = |k: BlockKind| edit::selected(doc, sel).iter().all(|b| b.kind() == k);
        let list_is = |ordered: bool| {
            edit::selected(doc, sel).iter().all(|b| matches!(b.kind(), BlockKind::ListItem { ordered: o, .. } if o == ordered))
        };
        let on = |checked: bool| CmdState {
            enabled: true,
            checked,
            why: None,
        };
        if NOT_YET.contains(&c) {
            return CmdState { enabled: false, checked: false, why: Some("not-yet") };
        }
        if self.page_view.is_some() && edits_text(c) {
            return CmdState { enabled: false, checked: false, why: Some("only-in-writing") };
        }
        match c {
            ids::UNDO => CmdState {
                enabled: self.session.can_undo(),
                checked: false,
                why: None,
            },
            ids::REDO => CmdState {
                enabled: self.session.can_redo(),
                checked: false,
                why: None,
            },
            ids::HOME_FONT => CmdState {
                enabled: font_pick::picked(doc, &self.canvas) != font_pick::Picked::Math,
                checked: self.font_picker.is_some(),
                why: None,
            },
            ids::BOLD => on(self.canvas.mark_active(doc, &MarkKind::Bold)),
            ids::ITALIC => on(self.canvas.mark_active(doc, &MarkKind::Italic)),
            ids::UNDERLINE => on(self.canvas.mark_active(doc, &MarkKind::Underline)),
            ids::STRIKE => on(self.canvas.mark_active(doc, &MarkKind::Strike)),
            ids::SUPERSCRIPT => on(self.canvas.mark_active(doc, &MarkKind::Superscript)),
            ids::SUBSCRIPT => on(self.canvas.mark_active(doc, &MarkKind::Subscript)),
            ids::BULLETS => on(list_is(false)),
            ids::NUMBERING => on(list_is(true)),
            ids::INDENT_LESS | ids::INDENT_MORE => on(false),
            ids::STYLE_BODY => on(kind_is(BlockKind::Paragraph)),
            ids::HEADING1 => on(kind_is(BlockKind::Heading(1))),
            ids::HEADING2 => on(kind_is(BlockKind::Heading(2))),
            ids::HEADING3 => on(kind_is(BlockKind::Heading(3))),
            ids::CUT | ids::COPY => CmdState {
                enabled: !sel.is_caret(),
                checked: false,
                why: None,
            },
            ids::PASTE | ids::SELECT_ALL | ids::WORD_COUNT | ids::PAGE_BREAK => on(false),
            ids::PROOFREAD | ids::PROOFREAD_OPTIONS => CmdState {
                enabled: self.can_proofread() && (c != ids::PROOFREAD || !self.nothing_selected_to_proofread()),
                checked: c == ids::PROOFREAD_OPTIONS && self.proof.popup_open(),
                why: Some(if self.can_proofread() { "proof-selection-nothing" } else { "proof-nothing" }),
            },
            ids::ZOOM_IN | ids::ZOOM_OUT | ids::ZOOM_100 => on(false),
            ids::VIEW_EDIT => on(self.page_view.is_none()),
            ids::VIEW_PAGE => on(self.page_view.is_some()),
            ids::VIEW_OUTLINE => on(self.show_outline),
            ids::VIEW_PROPOSALS => on(self.show_proposals),
            ids::USED_FONTS => on(self.fonts_shown()),
            ids::THEME | ids::COLORS => on(self.look_list_shown(c == ids::THEME)),
            ids::EDIT_STYLES => on(self.styles_shown()),
            ids::HISTORY => on(self.history_shown()),
            ids::FIND => on(self.find_shown() && !self.find.replacing()),
            ids::REPLACE => on(self.find.replacing()),
            ids::FONTS => on(false),
            ids::NEW
            | ids::OPEN
            | ids::SAVE
            | ids::SAVE_AS
            | ids::EXPORT_PDF
            | ids::EXPORT_DOCX
            | ids::EXPORT_MD
            | ids::EXPORT_EPUB_FIXED
            | ids::EXPORT_EPUB_REFLOW
            | ids::PRINT
            | ids::KEEP_VERSION
            | ids::ABOUT => on(false),
            ids::ACCEPT | ids::REJECT | ids::PREV_PROPOSAL | ids::NEXT_PROPOSAL => CmdState {
                enabled: !self.ai.pending_edits().is_empty(),
                checked: false,
                why: None,
            },
            ids::ACCEPT_ALL_BUT_DELETE => CmdState {
                enabled: self.ai.pending_edits().iter().any(|(p, i, _)| {
                    self.ai.queue.get(p).is_some_and(|p| p.edits[*i].edit.kind != pw_core::EditKind::Delete)
                }),
                checked: false,
                why: None,
            },
            ids::AI_READ_ONLY => on(self.ai.policy == pw_core::AiPolicy::ReadOnly),
            ids::AI_APPROVAL => on(self.ai.policy == pw_core::AiPolicy::Approval),
            ids::AI_AUTO => on(self.ai.policy == pw_core::AiPolicy::Auto),
            ids::AI_REVERT => CmdState {
                enabled: self
                    .ai
                    .queue
                    .shown()
                    .any(|p| p.edits.iter().any(|e| e.state == pw_core::EditState::Accepted)),
                checked: false,
                why: None,
            },
            ids::AI_PROTECT => on(doc
                .block(&sel.focus.block)
                .is_some_and(|b| b.attrs.protected)),
            ids::YOKOGAKI => on(doc.mode == pw_model::Mode::Yokogaki),
            ids::GENKO => on(doc.mode == pw_model::Mode::Genko),
            ids::GRID => CmdState { enabled: doc.mode == pw_model::Mode::Genko, checked: false, why: Some("only-in-genko") },
            ids::RIBBON_COMPACT => on(self.ribbon.is_compact()),
            ids::COMMAND_SEARCH => on(false),
            ids::DOCUMENT_FORMAT | ids::PAPER | ids::MARGINS | ids::AI_CONNECT | ids::AI_LOG | ids::LANGUAGE => on(false),
            ids::ORIENTATION => on(doc.page_setup().is_landscape()),
            // Tables cannot be inserted on manuscript paper
            ids::INSERT_TABLE => CmdState { enabled: doc.mode == pw_model::Mode::Yokogaki, checked: self.table_picker.is_some(), why: Some("table-not-in-genko") },
            ids::INSERT_IMAGE => {
                let why = self.picture_refused();
                CmdState { enabled: why.is_none(), checked: false, why }
            }
            ids::INSERT_TOC => {
                let why = self.toc_refused();
                CmdState { enabled: why.is_none(), checked: false, why }
            }
            // Math appears as plain characters on manuscript paper, so it cannot be inserted
            ids::INSERT_MATH => CmdState { enabled: doc.mode == pw_model::Mode::Yokogaki, checked: false, why: Some("math-not-in-genko") },
            ids::INSERT_RUBY => {
                let t = ruby::target(doc, sel);
                CmdState { enabled: self.ruby.is_some() || t.is_ok(), checked: self.ruby.is_some(), why: t.err() }
            }
            ids::INSERT_FOOTNOTE => {
                let open = self.footnote.is_some();
                CmdState { enabled: open || edit::footnote_place(doc, sel).is_some(), checked: open, why: Some("footnote-need-text") }
            }
            ids::INSERT_TCY if doc.mode != pw_model::Mode::Genko => CmdState { enabled: false, checked: false, why: Some("only-in-genko") },
            ids::INSERT_TCY => {
                let t = edit::tcy_state(doc, sel);
                CmdState { enabled: t.is_ok(), checked: t == Ok(true), why: t.err() }
            }
            _ => CmdState {
                enabled: false,
                checked: false,
                why: None,
            },
        }
    }

    /// Executes a command.
    pub fn run(&mut self, c: CommandId, ctx: &egui::Context) {
        // If composing, commit first (as Word does)
        self.commit_ime();
        if self.ribbon.handle_builtin(c) {
            return;
        }
        if !self.cmd_state(c).enabled {
            return;
        }
        let now = self.now_ms();
        let sel = self.canvas.selection().clone();
        let looks = [
            ids::BOLD, ids::ITALIC, ids::UNDERLINE, ids::STRIKE, ids::SUPERSCRIPT, ids::SUBSCRIPT, ids::BULLETS, ids::NUMBERING, ids::HEADING1, ids::HEADING2, ids::HEADING3,
        ];
        if self.canvas.is_vertical() && looks.contains(&c) && !std::mem::replace(&mut self.told_same_look, true) {
            self.notify(t!("sheet-same-look"));
        }
        let mark = |k: MarkKind| Some(k);
        let toggle = match c {
            ids::BOLD => mark(MarkKind::Bold),
            ids::ITALIC => mark(MarkKind::Italic),
            ids::UNDERLINE => mark(MarkKind::Underline),
            ids::STRIKE => mark(MarkKind::Strike),
            ids::SUPERSCRIPT => mark(MarkKind::Superscript),
            ids::SUBSCRIPT => mark(MarkKind::Subscript),
            _ => None,
        };
        if let Some(k) = toggle {
            if sel.is_caret() {
                self.canvas.toggle_pending_mark(self.session.doc(), k);
            } else if let Ok(s) = edit::toggle_mark(&mut self.session, &sel, k, now) {
                self.canvas.set_selection(self.session.doc(), s);
            }
            return;
        }
        if c == ids::INSERT_TCY {
            if let Ok(s) = edit::toggle_tcy(&mut self.session, &sel, now) {
                self.canvas.set_selection(self.session.doc(), s);
            }
            return;
        }
        let result = match c {
            ids::UNDO => {
                let held = edit::Held::new(self.session.doc(), &sel);
                if let Some(r) = self.session.undo() {
                    // When an acceptance or a revert is undone, update the state of the proposal too (back to
                    // pending or accepted)
                    self.ai.queue.undone(r.seq, self.session.doc());
                    self.restore_selection(r.selection, held);
                }
                return;
            }
            ids::REDO => {
                let held = edit::Held::new(self.session.doc(), &sel);
                if let Some(r) = self.session.redo() {
                    self.ai.queue.redone(r.seq, self.session.doc());
                    self.restore_selection(r.selection, held);
                }
                return;
            }
            ids::BULLETS => edit::toggle_list(&mut self.session, &sel, false, now),
            ids::NUMBERING => edit::toggle_list(&mut self.session, &sel, true, now),
            ids::INDENT_LESS => edit::indent(&mut self.session, &sel, -1, now),
            ids::INDENT_MORE => edit::indent(&mut self.session, &sel, 1, now),
            ids::STYLE_BODY => edit::set_kind(&mut self.session, &sel, BlockKind::Paragraph, now),
            ids::HEADING1 => edit::set_kind(&mut self.session, &sel, BlockKind::Heading(1), now),
            ids::HEADING2 => edit::set_kind(&mut self.session, &sel, BlockKind::Heading(2), now),
            ids::HEADING3 => edit::set_kind(&mut self.session, &sel, BlockKind::Heading(3), now),
            ids::PAGE_BREAK => {
                edit::insert_page_break(&mut self.session, &sel, now).map(|(s, before)| {
                    match before {
                        Some(edit::BrokeBefore::Table) => self.notify(t!("page-break-before-table")),
                        Some(edit::BrokeBefore::Picture) => self.notify(t!("page-break-before-picture")),
                        Some(edit::BrokeBefore::Toc) => self.notify(t!("page-break-before-toc")),
                        None => {}
                    }
                    s
                })
            }
            ids::INSERT_TOC => self.insert_toc(&sel, now),
            ids::SELECT_ALL => Ok(edit::select_all(self.session.doc())),
            ids::COPY => {
                self.canvas.copy(ctx, self.session.doc());
                return;
            }
            ids::CUT => {
                if !self.canvas.copy(ctx, self.session.doc()) {
                    self.warn(t!("cut-failed"));
                    return;
                }
                edit::backspace(&mut self.session, &sel, now)
            }
            ids::PASTE => {
                // For pasting, eframe reads the clipboard and the canvas receives it as a paste event
                if !self.paste_files_command() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                }
                return;
            }
            ids::ZOOM_IN | ids::ZOOM_OUT | ids::ZOOM_100 if self.page_view.is_some() => {
                if let Some(v) = &mut self.page_view {
                    v.set_zoom(match c {
                        ids::ZOOM_IN => v.zoom() + 0.1,
                        ids::ZOOM_OUT => v.zoom() - 0.1,
                        _ => 1.0,
                    });
                }
                return;
            }
            ids::VIEW_EDIT => {
                self.close_page_view(None);
                return;
            }
            ids::VIEW_PAGE => {
                self.open_page_view(ctx);
                return;
            }
            ids::ZOOM_IN => {
                self.canvas.set_zoom(self.canvas.zoom() + 0.1);
                return;
            }
            ids::ZOOM_OUT => {
                self.canvas.set_zoom(self.canvas.zoom() - 0.1);
                return;
            }
            ids::ZOOM_100 => {
                self.canvas.set_zoom(1.0);
                return;
            }
            ids::FONTS => {
                self.open_doc_settings(doc_settings::Tab::Fonts);
                return;
            }
            ids::USED_FONTS => {
                self.show_fonts(!self.fonts_shown());
                return;
            }
            ids::THEME | ids::COLORS => {
                self.toggle_look_list(c == ids::THEME, ctx);
                return;
            }
            ids::EDIT_STYLES => {
                self.show_styles(!self.styles_shown());
                return;
            }
            ids::FIND | ids::REPLACE => {
                self.open_find(c == ids::REPLACE);
                return;
            }
            ids::HOME_FONT => {
                // Show it below the box even when chosen through search
                self.ribbon.set_active_tab("home");
                self.toggle_font_picker();
                return;
            }
            ids::INSERT_TABLE => {
                self.toggle_table_picker(ctx);
                return;
            }
            ids::INSERT_IMAGE => {
                self.insert_picture_dialog();
                return;
            }
            ids::INSERT_RUBY => {
                self.toggle_ruby(ctx);
                return;
            }
            ids::INSERT_FOOTNOTE => {
                self.toggle_footnote(ctx);
                return;
            }
            ids::PROOFREAD => {
                self.ask_to_proofread();
                return;
            }
            ids::PROOFREAD_OPTIONS => {
                self.toggle_proofread_options(ctx);
                return;
            }
            ids::INSERT_MATH => {
                self.open_math();
                return;
            }
            ids::VIEW_OUTLINE => {
                self.show_outline = !self.show_outline;
                return;
            }
            ids::VIEW_PROPOSALS => {
                self.show_proposal_list(!self.show_proposals);
                return;
            }
            ids::HISTORY => {
                self.show_history(!self.history_shown());
                return;
            }
            ids::KEEP_VERSION => {
                self.open_keep_version();
                return;
            }
            ids::NEW
            | ids::OPEN
            | ids::SAVE
            | ids::SAVE_AS
            | ids::EXPORT_PDF
            | ids::EXPORT_DOCX
            | ids::EXPORT_MD
            | ids::EXPORT_EPUB_FIXED
            | ids::EXPORT_EPUB_REFLOW => {
                self.file_command(c);
                return;
            }
            ids::PRINT => {
                self.open_print(ctx);
                return;
            }
            ids::ABOUT => {
                self.open_about();
                return;
            }
            ids::ACCEPT | ids::REJECT => {
                if let Some((p, i, _)) = self.current_pending() {
                    let a = if c == ids::ACCEPT {
                        crate::ai::PanelAction::Accept(p, Some(i))
                    } else {
                        crate::ai::PanelAction::Reject(p, Some(i))
                    };
                    self.ai_action(a);
                }
                return;
            }
            ids::PREV_PROPOSAL | ids::NEXT_PROPOSAL => {
                let list = self.ai.pending_edits();
                let doc = self.session.doc();
                let caret = doc.index_of(&sel.focus.block).unwrap_or(0);
                let mut targets: Vec<(usize, pw_model::BlockId)> = list
                    .into_iter()
                    .filter_map(|(_, _, b)| b.and_then(|b| doc.index_of(&b).map(|i| (i, b))))
                    .collect();
                targets.sort_by_key(|t| t.0);
                targets.dedup_by_key(|t| t.0);
                let pick = if c == ids::NEXT_PROPOSAL {
                    targets.iter().find(|t| t.0 > caret).or(targets.first())
                } else {
                    targets.iter().rev().find(|t| t.0 < caret).or(targets.last())
                };
                if let Some((_, b)) = pick.cloned() {
                    self.ai_action(crate::ai::PanelAction::Jump(b));
                }
                return;
            }
            ids::ACCEPT_ALL_BUT_DELETE => {
                self.ai_action(crate::ai::PanelAction::AcceptAllButDelete);
                return;
            }
            ids::AI_READ_ONLY | ids::AI_APPROVAL | ids::AI_AUTO => {
                self.set_ai_policy(match c {
                    ids::AI_READ_ONLY => pw_core::AiPolicy::ReadOnly,
                    ids::AI_APPROVAL => pw_core::AiPolicy::Approval,
                    _ => pw_core::AiPolicy::Auto,
                });
                return;
            }
            ids::AI_LOG => {
                self.open_settings(SettingsTab::Log);
                return;
            }
            ids::LANGUAGE => {
                self.open_settings(SettingsTab::Language);
                return;
            }
            ids::DOCUMENT_FORMAT => {
                self.open_doc_settings(doc_settings::Tab::Form);
                return;
            }
            ids::PAPER | ids::MARGINS => {
                self.open_doc_settings(doc_settings::Tab::Page);
                return;
            }
            ids::YOKOGAKI => {
                self.make_horizontal();
                return;
            }
            ids::GENKO => {
                self.open_genko_settings();
                return;
            }
            ids::GRID => {
                self.open_doc_settings(doc_settings::Tab::Layout);
                return;
            }
            ids::ORIENTATION => {
                self.rotate_page();
                return;
            }
            ids::AI_REVERT => {
                self.ai_action(crate::ai::PanelAction::Revert(None));
                return;
            }
            ids::AI_CONNECT => {
                self.open_settings(SettingsTab::Connect);
                return;
            }
            ids::AI_PROTECT => edit::toggle_protect(&mut self.session, &sel, now),
            ids::WORD_COUNT => {
                let doc = self.session.doc();
                let all: usize = doc.blocks().iter().map(|b| b.len() - b.footnotes().len()).sum();
                let no_space: usize = doc
                    .blocks()
                    .iter()
                    .map(|b| b.text().chars().filter(|c| !c.is_whitespace() && *c != pw_model::OBJECT).count())
                    .sum();
                self.notify(t!("word-count-result", all = all, no_space = no_space, paragraphs = doc.blocks().len() - usize::from(doc.toc().is_some())));
                return;
            }
            _ => return,
        };
        if let Ok(s) = result {
            self.canvas.set_selection(self.session.doc(), s);
        }
    }
}

/// Commands that change the text (or use its selection). Not available in page view.
fn edits_text(c: CommandId) -> bool {
    matches!(
        c,
        ids::PASTE
            | ids::CUT
            | ids::COPY
            | ids::SELECT_ALL
            | ids::HOME_FONT
            | ids::BOLD
            | ids::ITALIC
            | ids::UNDERLINE
            | ids::STRIKE
            | ids::SUPERSCRIPT
            | ids::SUBSCRIPT
            | ids::BULLETS
            | ids::NUMBERING
            | ids::INDENT_LESS
            | ids::INDENT_MORE
            | ids::STYLE_BODY
            | ids::HEADING1
            | ids::HEADING2
            | ids::HEADING3
            | ids::INSERT_TABLE
            | ids::INSERT_IMAGE
            | ids::INSERT_MATH
            | ids::INSERT_RUBY
            | ids::INSERT_FOOTNOTE
            | ids::INSERT_TCY
            | ids::INSERT_TOC
            | ids::PAGE_BREAK
            | ids::AI_PROTECT
    )
}

/// Commands that have a button but are not made yet. The button is gray, and says so on hover.
const NOT_YET: [CommandId; 1] = [ids::COLUMNS];

/// State of Japanese input (shown in the bar at the bottom when it cannot be used. Kept as a kind rather than
/// text, so that it can be shown again after the language changes).
#[derive(Clone, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
enum ImeStatus {
    Tsf,
    TsfFailed(String),
    #[cfg_attr(not(windows), allow(dead_code))]
    None,
    /// The standard one of the OS (IBus, Fcitx and so on on Linux).
    #[cfg_attr(windows, allow(dead_code))]
    System,
}

impl ImeStatus {
    fn text(&self) -> String {
        match self {
            Self::Tsf => t!("ime-tsf"),
            Self::TsfFailed(e) => t!("ime-tsf-failed", error = e.as_str()),
            Self::None => t!("ime-none"),
            Self::System => t!("ime-system"),
        }
    }
}

fn egui_key(k: pw_core::Key) -> Option<Key> {
    match k {
        pw_core::Key::Letter(c) => Key::from_name(&c.to_string()),
        pw_core::Key::Digit(d) => Key::from_name(&d.to_string()),
        pw_core::Key::Enter => Some(Key::Enter),
        pw_core::Key::Equals => Some(Key::Equals),
        pw_core::Key::F(n) => Key::from_name(&format!("F{n}")),
    }
}

/// Sample document (opened with `--sample`, for checking the UI).
pub fn sample_document() -> Document {
    let mut d = Document::new();
    let first = d.blocks()[0].id.clone();
    let mut ops = vec![d.delete_block_op(&first).expect("最初の段落")];
    let mut after = None;
    let mut push = |d: &mut Document, kind: BlockKind, text: &str, marks: Vec<Mark>| {
        let b: Block = d.new_block(BlockAttrs::new(kind), text).with_marks(marks);
        let id = b.id.clone();
        ops.push(Op::InsertBlock {
            after: after.clone(),
            block: b,
        });
        after = Some(id);
    };
    use BlockKind::*;
    push(&mut d, Heading(1), "連筆で書く", vec![]);
    push(
        &mut d,
        Paragraph,
        "連筆は、書いた文章を AI に添削してもらいながら仕上げるためのワープロです。本文はリフロー版として保存され、ページの体裁は筆者レイアウト版として同じ EPUB に収まります。",
        vec![Mark::new(MarkKind::Bold, 0..2)],
    );
    push(&mut d, Heading(2), "この試作でできること", vec![]);
    push(&mut d, ListItem { ordered: false, depth: 0 }, "見出し・段落・箇条書きを書く", vec![]);
    push(&mut d, ListItem { ordered: false, depth: 0 }, "文字を太く・斜めに・下線付きにする", vec![
        Mark::new(MarkKind::Bold, 3..5),
        Mark::new(MarkKind::Italic, 6..9),
        Mark::new(MarkKind::Underline, 10..13),
    ]);
    push(&mut d, ListItem { ordered: false, depth: 1 }, "取り消しとやり直し（連続した入力はまとめて戻る）", vec![]);
    push(&mut d, ListItem { ordered: false, depth: 0 }, "日本語入力（変換中の文節、候補ウィンドウの位置、再変換）", vec![]);
    push(&mut d, Heading(2), "手順", vec![]);
    push(&mut d, ListItem { ordered: true, depth: 0 }, "文章を書く", vec![]);
    push(&mut d, ListItem { ordered: true, depth: 0 }, "AI に提案させる（M2 で対応）", vec![]);
    push(&mut d, ListItem { ordered: true, depth: 0 }, "提案を確かめて受け入れる", vec![]);
    push(
        &mut d,
        Paragraph,
        "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。",
        vec![],
    );
    let tx = Transaction {
        ops,
        ..Transaction::new(pw_model::Origin::System)
    };
    d.apply(tx).expect("見本の文書");
    d
}
