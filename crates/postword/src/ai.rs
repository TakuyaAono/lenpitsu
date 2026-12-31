//! AI features (MCP): listening, proposal queue, permissions, operation log and proposal panel.
//!
//! MCP connections run on another thread, and tool calls reach the UI thread through [`Bridge`].
//! Only the UI thread holds the document, so human input and AI proposals are handled in order in one place.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use egui::text::LayoutJob;
use egui::{Color32, FontId, RichText, TextFormat, Ui};
use pw_export::typeset::Typeset;
use pw_i18n::t;
use pw_core::proofread::{Part, Steps};
use pw_core::{
    AiPolicy, DeleteGuard, Edit, EditKind, EditState, Proposal, ProposalQueue, ProposalStatus,
    Submitted, proposal::split_replace,
};
use pw_mcp::{Bridge, DocEntry, DocServer, FailReason, Host, ListenState, LogEntry, LogResult, Proposed};
use pw_model::{BlockId, Document, Session, text};
use pw_ui::theme;
use pw_ui::dialog::{Dialog, FooterButton, Header};
use pw_ui::widgets::{ButtonKind, Cell, Icon, button, button_width, icon_button, link, table, text_field};


/// One line of the operation log.
pub struct LogLine {
    pub at: Instant,
    pub entry: LogEntry,
}

/// An action in the proposal panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelAction {
    Accept(String, Option<usize>),
    /// Accept with text edited by the person.
    AcceptAmended(String, usize, String),
    Reject(String, Option<usize>),
    /// Accept everything except deletions.
    AcceptAllButDelete,
    /// Rolls back accepted changes (`None` for all except those closed from the list).
    Revert(Option<String>),
    RejectAll,
    /// A point for the author to check was checked.
    CheckNote(String, usize),
    /// Closes finished proposals from the list (`None` for all finished ones).
    Close(Option<String>),
    /// Go to the target of the change.
    Jump(BlockId),
}

/// State of the AI features.
pub struct Ai {
    pub queue: ProposalQueue,
    pub policy: AiPolicy,
    pub guard: DeleteGuard,
    pub log: Vec<LogLine>,
    bridge: Bridge,
    ctx: Arc<Mutex<Option<egui::Context>>>,
    listen: Arc<Mutex<Option<ListenState>>>,
    /// Comment attached to a rejection (the input box of the panel).
    pub comment: String,
    /// What the author wrote in "Proofreading options" (told to the connected AI app).
    pub request: Option<String>,
    /// "Also improve readability" is chosen.
    pub readability: bool,
    /// The proofreading steps.
    pub steps: Steps,
    /// The ranges for which proofreading of only the selected part was asked (number and range). While this
    /// document is open, corrections are accepted by the number.
    parts: Vec<(String, Part)>,
    /// The number of the selection proofreading that is waiting for an answer. Meanwhile, the rest of the
    /// document is not given to the AI.
    only: Option<String>,
    /// Proofreading of the whole document was asked with the button, and it is waiting for an answer.
    pub asked: bool,
    /// A new proposal arrived (signal to open the panel).
    pub arrived: bool,
    /// The change being edited (proposal ID, number, the text being edited).
    pub editing: Option<(String, usize, String)>,
    /// The change being compared side by side (proposal ID, number).
    pub comparing: Option<(String, usize)>,
    /// HTTP listener (only when turned on in the connection window).
    http: Option<pw_mcp::http::HttpServer>,
    pub http_state: Option<ListenState>,
    pub http_port: u16,
    token: Option<String>,
    /// Which document this is, in the order opened.
    doc_no: u32,
    doc_id: String,
}

impl Default for Ai {
    fn default() -> Self {
        Self::new()
    }
}

impl Ai {
    pub fn new() -> Self {
        let ctx: Arc<Mutex<Option<egui::Context>>> = Arc::default();
        let c = ctx.clone();
        let bridge = Bridge::new(Arc::new(move || {
            if let Some(ctx) = c.lock().ok().and_then(|g| g.clone()) {
                ctx.request_repaint();
            }
        }));
        Self {
            queue: ProposalQueue::new(),
            policy: AiPolicy::default(),
            guard: DeleteGuard::default(),
            log: Vec::new(),
            bridge,
            ctx,
            listen: Arc::default(),
            comment: String::new(),
            request: None,
            readability: false,
            steps: Steps::default(),
            parts: Vec::new(),
            only: None,
            asked: false,
            arrived: false,
            editing: None,
            comparing: None,
            http: None,
            http_state: None,
            http_port: pw_mcp::http::DEFAULT_PORT,
            token: None,
            doc_no: 1,
            doc_id: "doc-1".into(),
        }
    }

    /// ID of the open document (passed to the AI).
    pub fn doc_id(&self) -> &str {
        &self.doc_id
    }

    /// Starts proofreading only the selected part. Returns the number to tell the AI.
    pub fn ask_part(&mut self, part: Part) -> String {
        let id = format!("{}-s{}", self.doc_id, self.parts.len() + 1);
        self.parts.push((id.clone(), part));
        self.only = Some(id.clone());
        id
    }

    /// Stops waiting for the selection proofreading (the rest of the document can be read as before).
    pub fn free_part(&mut self) {
        self.asked = false;
        self.only = None;
    }

    /// The document was replaced. Resets proposals and permissions and changes the document ID (to refuse
    /// calls by an AI that read the previous document).
    pub fn next_document(&mut self) {
        self.doc_no += 1;
        self.doc_id = format!("doc-{}", self.doc_no);
        self.queue = self.queue.for_next_document();
        self.policy = AiPolicy::default();
        self.request = None;
        self.parts.clear();
        self.free_part();
        self.editing = None;
        self.comparing = None;
        self.comment.clear();
    }

    pub fn http_on(&self) -> bool {
        self.http.is_some()
    }

    /// Turns the HTTP listener on or off. The token is read from Credential Manager (created and stored there
    /// if missing).
    #[cfg(windows)]
    pub fn set_http(&mut self, on: bool) {
        if !on {
            self.http = None;
            self.http_state = None;
            self.bridge.forget_http();
            return;
        }
        if self.http.is_some() {
            return;
        }
        let token = match self.token.clone().map(Ok).unwrap_or_else(pw_mcp::http::token::load_or_create) {
            Ok(t) => t,
            Err(e) => {
                self.http_state = Some(ListenState::Failed(t!("connect-token-failed", error = e.to_string())));
                return;
            }
        };
        self.token = Some(token.clone());
        let (s, st) = pw_mcp::http::start_with_state(&self.bridge, self.http_port, token);
        self.http = s;
        self.http_state = Some(st);
    }

    /// Regenerates the token (when it may have leaked). The previous token can no longer connect.
    /// If listening, keeps listening and replaces only the token.
    #[cfg(windows)]
    pub fn regenerate_token(&mut self) -> Result<(), String> {
        let t = pw_mcp::http::token::generate().map_err(|e| e.to_string())?;
        pw_mcp::http::token::store(&t).map_err(|e| e.to_string())?;
        if let Some(h) = &self.http {
            h.set_token(&t);
        }
        self.token = Some(t);
        Ok(())
    }

    /// Settings for clients that connect over HTTP (URL and token).
    pub fn http_config(&self) -> Option<String> {
        let url = self.http.as_ref()?.url.clone();
        let token = self.token.as_ref()?;
        Some(format!(
            "{{\n  \"mcpServers\": {{\n    \"lenpitsu\": {{\n      \"type\": \"http\",\n      \"url\": \"{url}\",\n      \"headers\": {{ \"Authorization\": \"Bearer {token}\" }}\n    }}\n  }}\n}}"
        ))
    }

    /// Where to ask for a repaint (wakes the UI when a call arrives).
    pub fn set_context(&self, ctx: &egui::Context) {
        if let Ok(mut g) = self.ctx.lock()
            && g.is_none()
        {
            *g = Some(ctx.clone());
        }
    }

    /// What to wake up when the work in the background ends.
    pub fn context(&self) -> Option<egui::Context> {
        self.ctx.lock().ok().and_then(|g| g.clone())
    }

    /// Makes proposals from the corrections of an AI that Lenpitsu asked. They follow the same rules as the
    /// proposals of a connected AI app, and are kept in the record of actions too.
    #[allow(clippy::too_many_arguments)]
    pub fn propose_own(
        &mut self,
        session: &mut Session,
        client: &str,
        base_rev: u64,
        edits: Vec<Edit>,
        questions: Vec<(Option<BlockId>, String)>,
        summary: &str,
        now_ms: u64,
        busy: Option<&BlockId>,
    ) -> Result<(), String> {
        let policy = held(self.policy, &edits, busy);
        // If there are no corrections, only the points to check are shown
        if edits.is_empty() {
            return self.queue.add_notes(session.doc(), policy, client, None, base_rev, summary, questions).map(drop).map_err(|e| e.to_string());
        }
        let r = self.queue.propose(session, policy, self.guard, client, base_rev, edits, summary, "", now_ms).map_err(|e| e.to_string())?;
        let (id, state) = match r {
            Submitted::Pending(id) => (id, Proposed::Pending),
            Submitted::Applied(id) => (id, Proposed::Applied),
            Submitted::NeedsConfirmation(id) => (id, Proposed::NeedsConfirmation),
        };
        if !questions.is_empty()
            && let Err(e) = self.queue.add_notes(session.doc(), policy, client, Some(&id), base_rev, summary, questions)
        {
            eprintln!("questions: {e}");
        }
        let entry = LogEntry { client: client.into(), tool: "propose_edit", target: id.clone(), ok: true, result: LogResult::Proposed { id, state } };
        self.log.push(LogLine { at: Instant::now(), entry });
        Ok(())
    }

    /// Starts listening on the named pipe of this user (a socket on Linux).
    pub fn listen(&self) {
        let st = self.listen.clone();
        let ctx = self.ctx.clone();
        let r = pw_mcp::start_pipe_server(&self.bridge, move |s| {
            if let Ok(mut g) = st.lock() {
                *g = Some(s);
            }
            if let Some(c) = ctx.lock().ok().and_then(|g| g.clone()) {
                c.request_repaint();
            }
        });
        if let Err(e) = r
            && let Ok(mut g) = self.listen.lock()
        {
            *g = Some(ListenState::Failed(e.to_string()));
        }
    }

    pub fn listen_state(&self) -> Option<ListenState> {
        self.listen.lock().ok().and_then(|g| g.clone())
    }

    /// Server for one connection (for tests that connect without going through the pipe).
    pub fn server(&self) -> DocServer {
        self.bridge.server()
    }

    /// Sets the listening state (for tests and screenshots).
    pub fn set_listen_state(&self, s: ListenState) {
        if let Ok(mut g) = self.listen.lock() {
            *g = Some(s);
        }
    }

    /// Names of the AI apps connected now (the same names as in the "Connecting AI" list), and when each last
    /// used a tool. Several connections from the same app count as one.
    pub fn apps(&self, now: std::time::Instant) -> Vec<(String, Option<std::time::Instant>)> {
        let mut out: Vec<(String, Option<std::time::Instant>)> = Vec::new();
        for c in self.bridge.clients(now) {
            let name = crate::clients::display_name(&c.name);
            match out.iter_mut().find(|a| a.0 == name) {
                Some(a) => a.1 = a.1.max(c.used),
                None => out.push((name, c.used)),
            }
        }
        out
    }

    /// The earliest of the times at which a connection is taken to be cut (HTTP only. The screen is redrawn
    /// at that time).
    pub fn next_expiry(&self, now: std::time::Instant) -> Option<std::time::Duration> {
        self.bridge.clients(now).iter().filter_map(|c| c.until).min().map(|t| t.saturating_duration_since(now))
    }

    /// Handles the tool calls that have arrived. True if the document or the proposals changed. `busy` is the
    /// paragraph a person is typing in (even with automatic approval, changes to it are not applied at once
    /// but wait for approval). `path` is the file of the document (`None` if not saved yet).
    pub fn process(
        &mut self,
        session: &mut Session,
        title: &str,
        path: Option<&std::path::Path>,
        now_ms: u64,
        busy: Option<&BlockId>,
    ) -> bool {
        let before = (session.doc().rev(), self.queue.proposals().len());
        let mut host = AppHost {
            doc_id: &self.doc_id,
            session,
            queue: &mut self.queue,
            policy: self.policy,
            guard: self.guard,
            title,
            path,
            request: self.request.as_deref(),
            readability: self.readability,
            steps: &self.steps,
            parts: &self.parts,
            only: &mut self.only,
            asked: &mut self.asked,
            log: &mut self.log,
            now_ms,
            busy,
        };
        let n = self.bridge.process(&mut host);
        let after = (session.doc().rev(), self.queue.proposals().len());
        if after.1 > before.1 {
            self.arrived = true;
        }
        n > 0 && after != before
    }

    /// When going back to an earlier version. Pending proposals can no longer be used.
    pub fn went_back(&mut self) {
        self.queue.expire_all();
        self.editing = None;
        self.comparing = None;
        self.comment.clear();
    }

    /// Call this when the document changed (marks proposals whose target a person edited as stale).
    pub fn refresh(&mut self, doc: &Document) {
        self.queue.refresh(doc);
        DIFF_EXPAND.set(Typeset::of_doc(doc).diff_expand());
    }

    /// Applies an action from the panel or elsewhere to the document.
    pub fn apply(&mut self, a: &PanelAction, session: &mut Session, now_ms: u64) -> Result<(), String> {
        match a {
            PanelAction::Accept(id, which) => self
                .queue
                .accept(session, id, *which, now_ms)
                .map_err(|e| e.to_string()),
            PanelAction::AcceptAmended(id, which, text) => {
                // If refused, keep the edited text
                self.queue.accept_amended(session, id, *which, text, now_ms).map_err(|e| e.to_string())?;
                self.editing = None;
                Ok(())
            }
            PanelAction::Reject(id, which) => {
                let c = std::mem::take(&mut self.comment);
                let c = (!c.trim().is_empty()).then_some(c);
                self.queue.reject(id, *which, c);
                Ok(())
            }
            PanelAction::AcceptAllButDelete => {
                let todo: Vec<(String, usize)> = self
                    .queue
                    .proposals()
                    .iter()
                    .flat_map(|p| {
                        p.edits
                            .iter()
                            .enumerate()
                            .filter(|(_, e)| e.state == EditState::Pending && e.edit.kind != EditKind::Delete)
                            .map(|(i, _)| (p.id.clone(), i))
                    })
                    .collect();
                for (id, i) in todo {
                    self.queue
                        .accept(session, &id, Some(i), now_ms)
                        .map_err(|e| e.to_string())?;
                }
                Ok(())
            }
            PanelAction::CheckNote(id, i) => {
                self.queue.check_note(id, *i);
                Ok(())
            }
            PanelAction::Close(id) => {
                self.queue.close(id.as_deref());
                Ok(())
            }
            PanelAction::RejectAll => {
                let ids: Vec<String> = self.queue.proposals().iter().map(|p| p.id.clone()).collect();
                for id in ids {
                    self.queue.reject(&id, None, None);
                }
                Ok(())
            }
            PanelAction::Revert(id) => self
                .queue
                .revert(session, id.as_deref(), now_ms)
                .map_err(|e| e.to_string()),
            PanelAction::Jump(_) => Ok(()),
        }
    }

    /// Changes waiting for approval (proposal ID, number, target block), in order. A title change has no
    /// target.
    pub fn pending_edits(&self) -> Vec<(String, usize, Option<BlockId>)> {
        self.queue
            .proposals()
            .iter()
            .flat_map(|p| {
                p.edits
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.state == EditState::Pending)
                    .map(|(i, e)| (p.id.clone(), i, e.edit.target.clone()))
            })
            .collect()
    }

    /// Proposals drawn over the text (one per change waiting for approval). Proposals for the `hold`
    /// paragraph (being typed in) are left out.
    pub fn suggestions(&self, doc: &Document, hold: Option<&BlockId>) -> Vec<pw_canvas::Suggestion> {
        let mut out = Vec::new();
        for p in self.queue.proposals() {
            for (i, e) in p.edits.iter().enumerate() {
                // A title change is not shown in the text (only in the panel)
                let Some(target) = &e.edit.target else { continue };
                if e.state != EditState::Pending || hold == Some(target) {
                    continue;
                }
                let Some(b) = doc.block(target) else { continue };
                let source = pw_model::Source::of(b);
                if source.text != e.base_text {
                    continue;
                }
                // People are not shown the markup (the diff is taken in that form too)
                let source = pw_model::Source::shown(b, &note_in_words);
                let n = b.len();
                let mut strike = Vec::new();
                let mut insert = Vec::new();
                let mut after = Vec::new();
                let page_break = (e.edit.kind == EditKind::PageBreak).then_some(e.edit.page_break);
                match e.edit.kind {
                    EditKind::PageBreak => {}
                    EditKind::Delete => strike.push(0..n),
                    EditKind::Title => continue,
                    EditKind::InsertAfter => {
                        insert.push(n);
                        after.push((shown(&e.edit.text).into_owned(), true));
                    }
                    EditKind::Replace => {
                        let (_, first, lines) = split_replace(e.base_kind, &e.edit.text);
                        let first = shown(first);
                        let d = cached_diff(&source.text, &first);
                        if d.rewrite {
                            strike.push(0..n);
                            after.push((first.to_string(), true));
                        } else {
                            let ng = text::graphemes(&first);
                            let mut pos = 0;
                            for h in &d.hunks {
                                let old = source.to_block(&h.old);
                                if h.old.is_empty() {
                                    insert.push(old.start);
                                } else {
                                    strike.push(old);
                                }
                                after.push((ng[pos..h.new.start].concat(), false));
                                after.push((h.new_text.clone(), true));
                                pos = h.new.end;
                            }
                            after.push((ng[pos..].concat(), false));
                        }
                        for l in lines {
                            if insert.last() != Some(&n) {
                                insert.push(n);
                            }
                            after.push(("\n".into(), false));
                            after.push((shown(l).into_owned(), true));
                        }
                        after.retain(|(s, _)| !s.is_empty());
                    }
                }
                let summary = if p.summary.is_empty() { String::new() } else { t!("in-parens", text = p.summary.as_str()) };
                let change = kind_change(e).map(|c| t!("in-parens", text = c)).unwrap_or_default();
                out.push(pw_canvas::Suggestion {
                    key: (p.id.clone(), i),
                    block: target.clone(),
                    strike,
                    insert,
                    page_break,
                    label: format!("{} #{} {}{change}{summary}", t!("ai-proposal"), i + 1, kind_label(&e.edit)),
                    after,
                });
            }
        }
        out
    }

    /// The proposal panel. `top` is placed above the list and does not scroll with it (the proofreading
    /// card).
    pub fn panel(&mut self, ui: &mut Ui, top: impl FnOnce(&mut Ui)) -> Option<PanelAction> {
        let mut out = None;
        ui.label(RichText::new(t!("ai-proposal")).strong().size(13.0));
        ui.label(
            RichText::new(match self.policy {
                AiPolicy::ReadOnly => t!("panel-policy-read-only"),
                AiPolicy::Approval => t!("panel-policy-approval"),
                AiPolicy::Auto => t!("panel-policy-auto"),
            })
            .size(12.0)
            .color(theme::INK_SOFT),
        );
        ui.add_space(6.0);
        // In a low window, it scrolls together with the list so that the card alone does not fill the panel
        let mut top = Some(top);
        if ui.available_height() >= 280.0
            && let Some(top) = top.take()
        {
            top(ui);
        }
        // When only points to check remain, the accept and reject buttons are not needed
        let pending = self.pending_edits().len();
        let (rest, all) = (t!("panel-accept-all-but-delete"), t!("panel-reject-all"));
        // Height of the rejection reason and the buttons at the bottom. Two rows if the buttons do not fit in
        // one
        let one_line = button_width(ui, ButtonKind::Normal, &rest) + 8.0 + button_width(ui, ButtonKind::Normal, &all) <= ui.available_width();
        let below = match (pending, one_line) {
            (0, _) => 0.0,
            (_, true) => 118.0,
            (_, false) => 158.0,
        };
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height((ui.available_height() - below).max(80.0))
            .show(ui, |ui| {
                if let Some(top) = top {
                    top(ui);
                }
                if self.queue.shown().filter(|p| p.is_done()).count() > 1 {
                    if link(ui, &t!("panel-close-done")).on_hover_text(t!("panel-close.tip")).clicked() {
                        out = Some(PanelAction::Close(None));
                    }
                    ui.add_space(6.0);
                }
                let mut any = false;
                for p in self.queue.shown().rev() {
                    any = true;
                    if let Some(a) = proposal_card(ui, p, &mut self.editing, &mut self.comparing) {
                        out = Some(a);
                    }
                    ui.add_space(6.0);
                }
                if !any {
                    ui.label(
                        RichText::new(t!("panel-empty"))
                            .size(12.0)
                            .color(theme::INK_SOFT),
                    );
                }
            });
        if pending > 0 {
            ui.separator();
            ui.label(theme::note(t!("panel-reject-reason")));
            ui.scope(|ui| {
                theme::apply_dialog(ui.style_mut());
                let (hint, name) = (t!("panel-reject-reason.hint"), t!("panel-reject-reason"));
                text_field(ui, ui.available_width(), &mut self.comment, &hint, &name, false);
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                if button(ui, ButtonKind::Normal, &rest).clicked() {
                    out = Some(PanelAction::AcceptAllButDelete);
                }
                if button(ui, ButtonKind::Normal, &all).clicked() {
                    out = Some(PanelAction::RejectAll);
                }
            });
        }
        out
    }

    /// Window that compares a large rewrite side by side. Only the changed parts are colored.
    pub fn compare_window(&mut self, ctx: &egui::Context) -> Option<PanelAction> {
        let (id, i) = self.comparing.clone()?;
        let found = self.queue.get(&id).and_then(|p| Some((p, p.edits.get(i)?)));
        // Close a change that was decided or went stale while open, since it can no longer be chosen
        let Some((p, e)) = found.filter(|(_, e)| e.state == EditState::Pending) else {
            self.comparing = None;
            return None;
        };
        const PAD: f32 = 24.0;
        let width = 960.0_f32.min(ctx.content_rect().width() - 32.0);
        let half = width / 2.0;
        let about = about_job(p, e, width - PAD * 2.0);
        let (old, new) = compare_jobs(e.base_kind, &e.base_text, &e.edit.text, half - PAD * 2.0);
        let height = |job: &LayoutJob| ctx.fonts_mut(|f| f.layout_job(job.clone())).size().y.ceil();
        let about_h = height(&about) + 24.0;
        let columns_h = (height(&old).max(height(&new)) + 20.0 * 2.0 + 32.0).max(264.0);

        let (title, close, note) = (t!("compare-title"), t!("dialog-close"), t!("compare-note"));
        let (accept, reject) = (t!("accept"), t!("reject"));
        let d = Dialog {
            id: egui::Id::unique("pw-compare"),
            title: &title,
            header: Header::Closable(&close),
            width,
            body: Some(about_h + columns_h),
            note: &note,
            left_button: None,
            buttons: &[
                FooterButton { kind: ButtonKind::Primary, text: &accept, enabled: true },
                FooterButton { kind: ButtonKind::Normal, text: &reject, enabled: true },
            ],
            focus_button: Some(0),
        };
        let shown = pw_ui::dialog::show(ctx, &d, |ui, _| {
            let all = ui.max_rect();
            let (head, body) = all.split_top_bottom_at_y(all.top() + about_h);
            let mut h = ui.new_child(egui::UiBuilder::new().max_rect(head.shrink2(egui::vec2(PAD, 12.0))));
            h.add(egui::Label::new(about));
            ui.painter().hline(head.x_range(), head.bottom(), egui::Stroke::new(1.0, theme::RULE));
            let mut b = ui.new_child(egui::UiBuilder::new().max_rect(body));
            b.painter().rect_filled(body.with_max_x(body.left() + half), 0.0, theme::KINARI);
            // Scroll left and right together (so that the lines being compared stay aligned)
            egui::ScrollArea::vertical().id_salt("pw-compare-body").auto_shrink([false, false]).show(&mut b, |ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(width, columns_h), egui::Sense::hover());
                for (n, (name, job)) in [(t!("compare-current"), old), (t!("ai-proposal"), new)].into_iter().enumerate() {
                    let left = rect.left() + half * n as f32;
                    let at = egui::Rect::from_min_size(egui::pos2(left, rect.top()), egui::vec2(half, columns_h));
                    let mut c = ui.new_child(egui::UiBuilder::new().id_salt(n).max_rect(at.shrink2(egui::vec2(PAD, 20.0))));
                    c.spacing_mut().item_spacing.y = 12.0;
                    c.label(theme::heading(name));
                    c.add(egui::Label::new(job));
                }
            });
        });
        let out = match shown.button {
            Some(0) => Some(PanelAction::Accept(id, Some(i))),
            Some(_) => Some(PanelAction::Reject(id, Some(i))),
            None => None,
        };
        if shown.cancelled || out.is_some() {
            self.comparing = None;
        }
        out
    }

    /// Contents of "AI activity log".
    pub fn log_view(&self, ui: &mut Ui) {
        let wrap = |ui: &mut Ui, text: RichText| ui.add(egui::Label::new(text).wrap());
        let Some(last) = self.log.last() else {
            wrap(ui, theme::body(t!("ai-log-empty")));
            return;
        };
        // Keep the times moving while it stays open
        let fresh = last.at.elapsed().as_secs() < 60;
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(if fresh { 1 } else { 20 }));
        wrap(ui, theme::body(t!("ai-log-intro")));
        ui.add_space(16.0);
        let lines: Vec<_> = self
            .log
            .iter()
            .rev()
            .take(LOG_SHOWN)
            .map(|l| {
                let app = app_name(&l.entry.client);
                let tip = match &l.entry.result {
                    LogResult::Failed { message, .. } => Some(t!("log-sent-to-ai", text = message.as_str())),
                    _ => None,
                };
                (l.entry.ok, ago(l.at.elapsed().as_secs()), app, log_action_text(l.entry.tool), log_result_text(&l.entry.result), tip)
            })
            .collect();
        let rows: Vec<_> = lines
            .iter()
            .map(|(ok, when, app, action, result, tip)| {
                let (fill, icon, mark, ink) = if *ok {
                    (theme::PAPER, Icon::Check, theme::INSERT_GREEN, theme::INK)
                } else {
                    (theme::DELETE_TINT, Icon::Error, theme::DELETE_RED, theme::DELETE_RED)
                };
                let result = Cell::Mark(icon, mark, ink, result, tip.as_deref());
                (fill, vec![Cell::Soft(when), Cell::Plain(app), Cell::Bold(action), result])
            })
            .collect();
        let heads = [t!("log-head-time"), t!("log-head-app"), t!("log-head-action"), t!("log-head-result")];
        let share = [19.0, 21.5, 26.0, 33.5];
        let columns: Vec<(&str, f32)> = heads.iter().map(String::as_str).zip(share).collect();
        table(ui, &columns, &rows);
        if self.log.len() > LOG_SHOWN {
            ui.add_space(8.0);
            wrap(ui, theme::note(t!("ai-log-capped", count = LOG_SHOWN)));
        }
    }
}

/// The name used for an AI app (without the connection number, the same name as in the list of "Connecting
/// AI").
pub(crate) fn app_name(client: &str) -> String {
    crate::clients::display_name(client.rsplit_once('#').map_or(client, |(name, _)| name))
}

/// Number of lines shown in the activity log (newest first).
const LOG_SHOWN: usize = 200;

/// How long ago.
pub(crate) fn ago(secs: u64) -> String {
    match secs {
        0..60 => t!("seconds-ago", count = secs),
        60..3600 => t!("minutes-ago", count = secs / 60),
        3600..86_400 => t!("hours-ago", count = secs / 3600),
        _ => t!("days-ago", count = secs / 86_400),
    }
}

/// The "What it did" column of the activity log. Unknown names are shown as they are.
fn log_action_text(tool: &str) -> String {
    match tool {
        "list_documents" => t!("log-did-documents"),
        "get_outline" => t!("log-did-outline"),
        "read_range" => t!("log-did-read"),
        "search" => t!("log-did-search"),
        "get_layout_info" => t!("log-did-layout"),
        "propose_edit" | "propose_corrections" => t!("log-did-propose"),
        "propose_title" => t!("log-did-title"),
        "get_proposal_status" => t!("log-did-status"),
        other => other.to_string(),
    }
}

/// The side that holds the document (the application as seen from the MCP tools).
struct AppHost<'a> {
    doc_id: &'a str,
    session: &'a mut Session,
    queue: &'a mut ProposalQueue,
    policy: AiPolicy,
    guard: DeleteGuard,
    title: &'a str,
    path: Option<&'a std::path::Path>,
    request: Option<&'a str>,
    readability: bool,
    steps: &'a Steps,
    parts: &'a [(String, Part)],
    only: &'a mut Option<String>,
    asked: &'a mut bool,
    log: &'a mut Vec<LogLine>,
    now_ms: u64,
    busy: Option<&'a BlockId>,
}

impl Host for AppHost<'_> {
    fn documents(&self) -> Vec<DocEntry> {
        // A document without a title is passed as empty, not as the temporary "NewDocument" (the AI sees
        // "(none)"; text passed to the AI is English). For a document that has been saved, pass the window
        // title (the file name)
        let meta = &self.session.doc().meta.title;
        let title = if !meta.is_empty() {
            meta.clone()
        } else if self.path.is_some() {
            self.title.to_string()
        } else {
            String::new()
        };
        vec![DocEntry {
            id: self.doc_id.into(),
            title,
            title_from_file: self.session.doc().meta.title_from_file,
            path: self.path.map(|p| p.display().to_string()),
            mode: self.session.doc().mode,
            policy: self.policy,
            request: self.request.map(str::to_string),
            readability: self.readability,
            steps: self.steps.clone(),
        }]
    }

    fn document(&self, id: &str) -> Option<&Document> {
        (id == self.doc_id).then(|| self.session.doc())
    }

    fn propose(
        &mut self,
        doc_id: &str,
        client: &str,
        base_rev: u64,
        edits: Vec<Edit>,
        summary: &str,
        reason: &str,
        hold: bool,
    ) -> Result<Submitted, String> {
        if doc_id != self.doc_id {
            return Err(format!("document {doc_id} is not open"));
        }
        let policy = if hold && self.policy == AiPolicy::Auto { AiPolicy::Approval } else { held(self.policy, &edits, self.busy) };
        self.queue
            .propose(self.session, policy, self.guard, client, base_rev, edits, summary, reason, self.now_ms)
            .map_err(|e| e.to_string())
    }

    fn ask_author(
        &mut self,
        doc_id: &str,
        client: &str,
        proposal: Option<&str>,
        base_rev: u64,
        summary: &str,
        questions: Vec<(Option<BlockId>, String)>,
    ) -> Result<String, String> {
        let doc = self.document(doc_id).ok_or("document is not open")?.clone();
        self.queue.add_notes(&doc, self.policy, client, proposal, base_rev, summary, questions).map_err(|e| e.to_string())
    }

    fn part(&self, id: &str) -> Option<(String, Part)> {
        self.parts.iter().find(|p| p.0 == id).map(|p| (self.doc_id.to_string(), p.1.clone()))
    }

    fn only_part(&self, doc_id: &str) -> Option<String> {
        self.only.clone().filter(|_| doc_id == self.doc_id)
    }

    fn proofread_asked(&self, doc_id: &str) -> bool {
        *self.asked && doc_id == self.doc_id
    }

    fn part_answered(&mut self, id: &str) {
        self.only.take_if(|o| o == id);
    }

    fn proposal(&self, id: &str) -> Option<Proposal> {
        self.queue.get(id).cloned()
    }

    fn record(&mut self, entry: LogEntry) {
        self.log.push(LogLine { at: Instant::now(), entry });
    }
}

/// Even if changes go in directly, a change to the paragraph where the person is typing waits for approval.
fn held(policy: AiPolicy, edits: &[Edit], busy: Option<&BlockId>) -> AiPolicy {
    let typing = busy.is_some_and(|b| edits.iter().any(|e| e.target.as_ref() == Some(b)));
    if policy == AiPolicy::Auto && typing { AiPolicy::Approval } else { policy }
}

/// The result column of the activity log (in the UI language).
pub fn log_result_text(r: &LogResult) -> String {
    match r {
        LogResult::Documents { count } => t!("log-documents", count = *count),
        LogResult::Outline { blocks } => t!("log-outline", count = *blocks),
        LogResult::Read { chars, more: false } => t!("log-read", count = *chars),
        LogResult::Read { chars, more: true } => t!("log-read-more", count = *chars),
        LogResult::Search { hits, capped: false } => t!("log-search", count = *hits),
        LogResult::Search { hits, capped: true } => t!("log-search-capped", count = *hits),
        LogResult::LayoutInfo => t!("log-layout"),
        LogResult::Proposed { state: Proposed::Pending, .. } => t!("log-proposed-pending"),
        LogResult::Proposed { state: Proposed::Applied, .. } => t!("log-proposed-applied"),
        LogResult::Proposed { state: Proposed::NeedsConfirmation, .. } => {
            t!("log-proposed-confirm")
        }
        LogResult::Status { status, .. } => status_label(*status).0,
        LogResult::Failed { reason, .. } => match reason {
            FailReason::DocumentNotOpen => t!("log-failed-not-open"),
            FailReason::BlockMissing => t!("log-failed-no-block"),
            FailReason::ProposalMissing => t!("log-failed-no-proposal"),
            FailReason::BadRequest => t!("log-failed-bad-request"),
            FailReason::Refused => t!("log-failed-refused"),
        },
    }
}

fn status_label(s: ProposalStatus) -> (String, Color32) {
    match s {
        ProposalStatus::Pending => (t!("state-pending"), theme::AI_BLUE),
        ProposalStatus::Accepted => (t!("state-accepted"), theme::INSERT_GREEN),
        ProposalStatus::Rejected => (t!("state-rejected"), theme::INK_SOFT),
        ProposalStatus::Stale => (t!("state-stale"), theme::INK_SOFT),
        ProposalStatus::Partial => (t!("state-partial"), theme::INSERT_GREEN),
        ProposalStatus::Reverted => (t!("state-reverted"), theme::INK_SOFT),
    }
}

fn kind_label(e: &Edit) -> String {
    match e.kind {
        EditKind::PageBreak if e.page_break => t!("page-break-add"),
        EditKind::PageBreak => t!("page-break-drop"),
        EditKind::InsertAfter if e.page_break => format!("{}{}", t!("edit-insert"), t!("in-parens", text = t!("page-break-add"))),
        EditKind::Replace => t!("edit-replace"),
        EditKind::InsertAfter => t!("edit-insert"),
        EditKind::Delete => t!("edit-delete"),
        EditKind::Title => t!("edit-title"),
    }
}

/// Shows one proposal (set).
/// Buttons are laid out in a row (wrapping if they do not fit).
fn button_row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        add(ui);
    });
}

fn proposal_card(
    ui: &mut Ui,
    p: &Proposal,
    editing: &mut Option<(String, usize, String)>,
    comparing: &mut Option<(String, usize)>,
) -> Option<PanelAction> {
    let mut out = None;
    let (st, color) = status_label(p.status());
    egui::Frame::new()
        .fill(theme::PAPER)
        .stroke(egui::Stroke::new(1.0, theme::RULE))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                // A proposal with only points to check is neither accepted nor rejected
                if !p.edits.is_empty() {
                    ui.label(RichText::new(st).size(11.0).color(color).strong());
                }
                ui.label(RichText::new(app_name(&p.client)).size(11.0).color(theme::INK_SOFT));
                if !p.is_waiting() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, &t!("panel-close")).on_hover_text(t!("panel-close.tip")).clicked() {
                            out = Some(PanelAction::Close(Some(p.id.clone())));
                        }
                    });
                }
            });
            if !p.summary.is_empty() {
                ui.label(RichText::new(&p.summary).size(13.0).strong());
            }
            if !p.reason.is_empty() {
                ui.label(RichText::new(t!("panel-reason", reason = p.reason.as_str())).size(12.0).color(theme::INK_SOFT));
            }
            // After the corrections are settled, shows near the close button that points not checked remain
            let left = p.notes.iter().filter(|n| !n.done).count();
            let left = (left > 0 && !p.is_waiting()).then(|| RichText::new(t!("panel-questions-left", count = left)).size(12.0).color(theme::INK_SOFT));
            if let Some(left) = left.clone() {
                ui.label(left);
            }
            for (i, n) in p.notes.iter().enumerate() {
                ui.separator();
                let head = RichText::new(t!("panel-question")).size(12.0).strong();
                match &n.target {
                    Some(target) => {
                        if ui.add(egui::Button::new(head).frame(false)).on_hover_text(t!("panel-jump")).clicked() {
                            out = Some(PanelAction::Jump(target.clone()));
                        }
                    }
                    None => drop(ui.label(head)),
                }
                ui.label(RichText::new(&n.text).size(12.0).color(if n.done { theme::INK_SOFT } else { theme::INK }));
                if n.done {
                    ui.label(RichText::new(t!("panel-question-done")).size(11.0).color(theme::INK_SOFT));
                } else {
                    button_row(ui, |ui| {
                        if button(ui, ButtonKind::Normal, &t!("panel-question-check")).clicked() {
                            out = Some(PanelAction::CheckNote(p.id.clone(), i));
                        }
                    });
                }
            }
            for (i, e) in p.edits.iter().enumerate() {
                ui.separator();
                // Wraps when the state is long (if it overflowed, both sides of the list would be cut off)
                ui.horizontal_wrapped(|ui| {
                    let head = format!("#{} {}", i + 1, kind_label(&e.edit));
                    let head = RichText::new(head).size(12.0).strong();
                    match &e.edit.target {
                        Some(target) => {
                            if ui.add(egui::Button::new(head).frame(false)).on_hover_text(t!("panel-jump")).clicked() {
                                out = Some(PanelAction::Jump(target.clone()));
                            }
                        }
                        None => {
                            ui.label(head);
                        }
                    }
                    let st = match e.state {
                        EditState::Pending => String::new(),
                        EditState::Accepted => t!("state-accepted"),
                        EditState::Rejected => t!("state-rejected"),
                        EditState::Stale => t!("state-stale.edit"),
                        EditState::Reverted => t!("state-reverted"),
                    };
                    ui.label(RichText::new(st).size(11.0).color(theme::INK_SOFT));
                });
                if let Some(change) = kind_change(e) {
                    ui.label(RichText::new(change).size(11.0).color(theme::INK_SOFT));
                }
                // A page break does not change any characters, so the text before and after is not shown
                if e.edit.kind != EditKind::PageBreak {
                    let mut job = diff_job(e.edit.kind, e.base_kind, &e.base_text, &e.edit.text, ui.available_width());
                    pw_canvas::keep_underlines(ui, &mut job);
                    ui.label(job);
                }
                if !e.edit.reason.is_empty() {
                    ui.label(RichText::new(t!("panel-reason", reason = e.edit.reason.as_str())).size(12.0).color(theme::INK_SOFT));
                }
                if e.original_text.is_some() {
                    ui.label(RichText::new(t!("panel-amended")).size(11.0).color(theme::INK_SOFT));
                }
                let here = editing.as_ref().is_some_and(|(id, n, _)| id == &p.id && *n == i);
                if here && e.state == EditState::Pending {
                    // Edit and accept
                    let mut done = None;
                    if let Some((_, _, t)) = editing.as_mut() {
                        let r = ui.scope(|ui| {
                            theme::apply_dialog(ui.style_mut());
                            ui.add(egui::TextEdit::multiline(t).desired_rows(if e.edit.kind == EditKind::Title { 1 } else { 3 }).desired_width(f32::INFINITY))
                        }).inner;
                        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(t!("panel-amend-text")));
                        button_row(ui, |ui| {
                            if button(ui, ButtonKind::Accent, &t!("panel-accept-amended")).clicked() {
                                done = Some(Some(t.clone()));
                            }
                            if button(ui, ButtonKind::Normal, &t!("panel-cancel-amend")).clicked() {
                                done = Some(None);
                            }
                        });
                    }
                    match done {
                        Some(Some(t)) => out = Some(PanelAction::AcceptAmended(p.id.clone(), i, t)),
                        Some(None) => *editing = None,
                        None => {}
                    }
                } else if e.state == EditState::Pending {
                    button_row(ui, |ui| {
                        if button(ui, ButtonKind::Accent, &t!("accept")).clicked() {
                            out = Some(PanelAction::Accept(p.id.clone(), Some(i)));
                        }
                        if button(ui, ButtonKind::Normal, &t!("reject")).clicked() {
                            out = Some(PanelAction::Reject(p.id.clone(), Some(i)));
                        }
                        if !matches!(e.edit.kind, EditKind::Delete | EditKind::PageBreak) && button(ui, ButtonKind::Quiet, &t!("panel-amend")).on_hover_text(t!("panel-amend.tip")).clicked() {
                            *editing = Some((p.id.clone(), i, e.edit.text.clone()));
                        }
                        let big = e.edit.kind == EditKind::Replace
                            && cached_diff(&shown(&e.base_text), &shown(split_replace(e.base_kind, &e.edit.text).1)).rewrite;
                        if big && button(ui, ButtonKind::Quiet, &t!("panel-compare")).on_hover_text(t!("panel-compare.tip")).clicked() {
                            *comparing = Some((p.id.clone(), i));
                        }
                    });
                }
            }
            // In a long proposal the × at the top right goes out of view, so there is a close button at the
            // bottom too
            let revert = p.edits.iter().any(|e| e.state == EditState::Accepted);
            if revert || !p.is_waiting() {
                ui.separator();
                if let Some(left) = left {
                    ui.label(left);
                }
                // When the list is too narrow for a button with a long name, it becomes a link that can wrap
                // (otherwise the left side of the list is cut off)
                let name = t!("panel-revert");
                let fits = button_width(ui, ButtonKind::Normal, &name) <= ui.available_width();
                button_row(ui, |ui| {
                    if revert && (if fits { button(ui, ButtonKind::Normal, &name) } else { link(ui, &name) }).clicked() {
                        out = Some(PanelAction::Revert(Some(p.id.clone())));
                    }
                    if !p.is_waiting() && button(ui, ButtonKind::Normal, &t!("dialog-close")).on_hover_text(t!("panel-close.tip")).clicked() {
                        out = Some(PanelAction::Close(Some(p.id.clone())));
                    }
                });
            }
            if p.status() == ProposalStatus::Pending && p.edits.len() > 1 {
                ui.separator();
                button_row(ui, |ui| {
                    if button(ui, ButtonKind::Accent, &t!("panel-accept-proposal")).clicked() {
                        out = Some(PanelAction::Accept(p.id.clone(), None));
                    }
                    if button(ui, ButtonKind::Normal, &t!("panel-reject-all")).clicked() {
                        out = Some(PanelAction::Reject(p.id.clone(), None));
                    }
                });
            }
        });
    out
}

/// How a footnote is written in a proposal.
fn note_in_words(text: &str) -> String {
    t!("footnote-in-proposal", text = text)
}

/// Turns text exchanged with the AI into the form shown to people (furigana as 「記録（きろく）」).
fn shown(s: &str) -> std::borrow::Cow<'_, str> {
    if ["<ruby>", "<footnote>", "\\"].iter().any(|t| s.contains(t)) { pw_model::shown_source(s, &note_in_words).into() } else { s.into() }
}

thread_local! {
    /// Number of characters for widening the diff to phrases. A window has one document, so [`Ai::refresh`]
    /// matches it to the language of the document.
    static DIFF_EXPAND: std::cell::Cell<usize> = const { std::cell::Cell::new(ja_diff::MAX_EXPAND) };
}

/// Shows a diff (deletions with a red strikethrough, additions with a green underline). Unchanged parts are
/// shortened to 12 characters on each side. Diffs are remembered and reused (the screen is redrawn every
/// frame, but the text of a proposal rarely changes).
pub fn cached_diff(old: &str, new: &str) -> std::rc::Rc<ja_diff::Diff> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::hash::{Hash, Hasher};
    type Cache = HashMap<u64, Vec<(String, String, std::rc::Rc<ja_diff::Diff>)>>;
    thread_local! {
        static CACHE: RefCell<Cache> = RefCell::new(HashMap::new());
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let expand = DIFF_EXPAND.get();
    (old, new, expand).hash(&mut h);
    let key = h.finish();
    CACHE.with_borrow_mut(|c| {
        if let Some(d) = c.get(&key).and_then(|v| v.iter().find(|(o, n, _)| o == old && n == new)) {
            return d.2.clone();
        }
        // Drop them when there are many, so that diffs of old proposals do not pile up
        if c.len() > 512 {
            c.clear();
        }
        let d = std::rc::Rc::new(ja_diff::diff_by(old, new, expand));
        c.entry(key).or_default().push((old.to_string(), new.to_string(), d.clone()));
        d
    })
}

/// Top row of the side-by-side window: the summary of the proposal, the app it came from, and the reason.
fn about_job(p: &Proposal, e: &pw_core::ProposedEdit, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let reason = if e.edit.reason.is_empty() { &p.reason } else { &e.edit.reason };
    let by = if reason.is_empty() {
        t!("compare-by", app = app_name(&p.client))
    } else {
        t!("compare-by-reason", app = app_name(&p.client), reason = reason.as_str())
    };
    let soft = TextFormat { font_id: FontId::proportional(13.0), color: theme::INK_SOFT, valign: egui::Align::BOTTOM, ..Default::default() };
    if !p.summary.is_empty() {
        let bold = TextFormat { font_id: theme::bold(14.0), color: theme::INK, valign: egui::Align::BOTTOM, ..Default::default() };
        job.append(&p.summary, 0.0, bold);
    }
    job.append(&by, if p.summary.is_empty() { 0.0 } else { 16.0 }, soft.clone());
    if let Some(change) = kind_change(e) {
        job.append(&change, 16.0, soft);
    }
    job
}

/// Character formats of the side-by-side window.
pub struct CompareFormats {
    pub plain: TextFormat,
    pub delete: TextFormat,
    pub insert: TextFormat,
}

impl Default for CompareFormats {
    fn default() -> Self {
        let plain = TextFormat {
            font_id: FontId::new(16.0, pw_ui::fonts::serif_family()),
            color: theme::INK,
            line_height: Some(31.0),
            valign: egui::Align::Center,
            ..Default::default()
        };
        let delete = TextFormat {
            color: theme::DELETE_RED,
            background: theme::DELETE_MARK,
            strikethrough: egui::Stroke::new(1.0, theme::DELETE_RED),
            ..plain.clone()
        };
        let insert = TextFormat {
            color: theme::INSERT_GREEN,
            background: theme::INSERT_MARK,
            underline: egui::Stroke::new(1.0, theme::INSERT_GREEN),
            ..plain.clone()
        };
        Self { plain, delete, insert }
    }
}

/// Lays out `text` with only the ranges `marks` (in characters) in the format `mark`.
pub fn marked_job(text: &str, marks: &[std::ops::Range<usize>], plain: &TextFormat, mark: &TextFormat, width: f32) -> LayoutJob {
    let g = text::graphemes(text);
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let mut pos = 0;
    for r in marks.iter().filter(|r| !r.is_empty()) {
        job.append(&g[pos..r.start].concat(), 0.0, plain.clone());
        job.append(&g[r.clone()].concat(), 0.0, mark.clone());
        pos = r.end;
    }
    job.append(&g[pos..].concat(), 0.0, plain.clone());
    job
}

/// Left (current text) and right (AI proposal) of the side-by-side window. Only the changed parts get color
/// and lines; the text is shown in full, not shortened.
fn compare_jobs(base: pw_model::BlockKind, old: &str, new: &str, width: f32) -> (LayoutJob, LayoutJob) {
    let f = CompareFormats::default();
    let (_, first, lines) = split_replace(base, new);
    let (old, first) = (&*shown(old), &*shown(first));
    let d = cached_diff(old, first);
    let (a, b): (Vec<_>, Vec<_>) = d.hunks.iter().map(|h| (h.old.clone(), h.new.clone())).unzip();
    let left = marked_job(old, &a, &f.plain, &f.delete, width);
    let mut right = marked_job(first, &b, &f.plain, &f.insert, width);
    for l in lines {
        right.append("\n", 0.0, f.plain.clone());
        right.append(&shown(l), 0.0, f.insert.clone());
    }
    (left, right)
}

/// "Make the paragraph Heading 1" if the replacement changes the kind of the block, `None` if it does not.
fn kind_change(e: &pw_core::ProposedEdit) -> Option<String> {
    if e.edit.kind != EditKind::Replace {
        return None;
    }
    let (kind, _, _) = split_replace(e.base_kind, &e.edit.text);
    if kind == e.base_kind {
        return None;
    }
    Some(t!("kind-change", from = block_kind_name(e.base_kind), to = block_kind_name(kind)))
}

fn block_kind_name(k: pw_model::BlockKind) -> String {
    match k {
        pw_model::BlockKind::Paragraph => t!("block-paragraph"),
        pw_model::BlockKind::Cell(_) => t!("block-cell"),
        pw_model::BlockKind::Picture => t!("picture-title"),
        pw_model::BlockKind::Toc(_) => t!("toc"),
        pw_model::BlockKind::Heading(l) => t!("block-heading", level = l),
        pw_model::BlockKind::ListItem { ordered: false, .. } => t!("block-bullet"),
        pw_model::BlockKind::ListItem { ordered: true, .. } => t!("block-numbered"),
    }
}

pub fn diff_job(kind: EditKind, base: pw_model::BlockKind, old: &str, new: &str, width: f32) -> LayoutJob {
    const CONTEXT: usize = 12;
    let font = FontId::proportional(13.0);
    let plain = TextFormat {
        font_id: font.clone(),
        color: theme::INK,
        ..Default::default()
    };
    let del = TextFormat {
        font_id: font.clone(),
        color: theme::DELETE_RED,
        strikethrough: egui::Stroke::new(1.0, theme::DELETE_RED),
        background: Color32::from_rgb(0xF8, 0xE5, 0xE2),
        ..Default::default()
    };
    let ins = TextFormat {
        font_id: font.clone(),
        color: theme::INSERT_GREEN,
        underline: egui::Stroke::new(1.0, theme::INSERT_GREEN),
        background: Color32::from_rgb(0xE3, 0xF2, 0xE8),
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let cut = |s: &str, n: usize| -> String {
        let g = text::graphemes(s);
        if g.len() > n {
            format!("{}…", g[..n].concat())
        } else {
            s.to_string()
        }
    };
    match kind {
        EditKind::PageBreak => {}
        EditKind::Delete => job.append(&cut(&shown(old), 120), 0.0, del),
        EditKind::InsertAfter => job.append(&cut(&shown(new), 200), 0.0, ins),
        EditKind::Title => {
            if !old.is_empty() {
                job.append(old, 0.0, del);
                job.append("\n", 0.0, plain);
            }
            job.append(new, 0.0, ins);
        }
        EditKind::Replace => {
            let (_, first, lines) = split_replace(base, new);
            let (old, first) = (&*shown(old), &*shown(first));
            let d = cached_diff(old, first);
            if d.rewrite {
                job.append(&cut(old, 120), 0.0, del);
                job.append("\n", 0.0, plain.clone());
                job.append(&cut(first, 160), 0.0, ins.clone());
            } else {
                let og = text::graphemes(old);
                let mut pos = 0;
                for (k, h) in d.hunks.iter().enumerate() {
                    let gap = &og[pos..h.old.start];
                    let s = if gap.len() > CONTEXT * 2 {
                        let head = if k == 0 { String::new() } else { gap[..CONTEXT].concat() };
                        format!("{head}…{}", gap[gap.len() - CONTEXT..].concat())
                    } else {
                        gap.concat()
                    };
                    job.append(&s, 0.0, plain.clone());
                    job.append(&h.old_text, 0.0, del.clone());
                    job.append(&h.new_text, 0.0, ins.clone());
                    pos = h.old.end;
                }
                let tail = &og[pos..];
                let s = if tail.len() > CONTEXT {
                    format!("{}…", tail[..CONTEXT].concat())
                } else {
                    tail.concat()
                };
                job.append(&s, 0.0, plain.clone());
            }
            for l in lines {
                job.append("\n", 0.0, plain.clone());
                job.append(&cut(&shown(l), 160), 0.0, ins.clone());
            }
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_i18n::{Catalog, override_for_thread};

    /// If "edit and accept" is refused, keep the edited text in the box.
    #[test]
    fn a_refused_amendment_keeps_the_text() {
        let mut ai = Ai::new();
        let mut session = Session::new(Document::new());
        let typed = ("pr_9".to_string(), 0, "直した文".to_string());
        ai.editing = Some(typed.clone());
        assert!(ai.apply(&PanelAction::AcceptAmended("pr_9".into(), 0, "直した文".into()), &mut session, 0).is_err());
        assert_eq!(ai.editing, Some(typed));
    }

    /// When the document is changed for another, reasons for rejection and half-edited text written for the
    /// previous document are not carried over.
    #[test]
    fn a_new_document_starts_with_an_empty_panel() {
        let mut ai = Ai::new();
        ai.comment = "前の文書の理由".into();
        ai.editing = Some(("pr_1".into(), 0, "x".into()));
        ai.comparing = Some(("pr_1".into(), 0));
        ai.next_document();
        assert!(ai.comment.is_empty() && ai.editing.is_none() && ai.comparing.is_none());
    }

    /// The result column of the activity log uses the UI language, not the English text returned to the AI.
    #[test]
    fn log_result_follows_screen_language() {
        let results = [
            LogResult::Read { chars: 120, more: true },
            LogResult::Proposed { id: "pr_3".into(), state: Proposed::Pending },
            LogResult::Status { id: "pr_3".into(), status: ProposalStatus::Accepted },
            LogResult::Failed { reason: FailReason::Refused, message: "the AI permission ... read only".into() },
        ];
        let text = |tag: &str| {
            let _g = override_for_thread(Catalog::embedded().localizer(tag));
            results.iter().map(log_result_text).collect::<Vec<_>>()
        };
        let ja = text("ja");
        assert_eq!(ja[0], "120 字（続きあり）");
        assert_eq!(ja[1], "提案 1 件を承認待ちに入れた");
        assert_eq!(ja[2], "承認済み");
        assert!(ja[3].starts_with("断った"), "{}", ja[3]);
        let en = text("en");
        assert_eq!(en[0], "120 characters (more follows)");
        assert_eq!(en[1], "1 proposal is waiting for approval");
        assert_eq!(en[2], "Accepted");
        assert!(en[3].starts_with("Refused"), "{}", en[3]);
        // The English text returned to the AI never appears in the result column, in either language
        assert!(ja.iter().chain(&en).all(|s| !s.contains("read only")));
    }
}
