//! AI features (MCP): listening, proposal queue, permissions, operation log and proposal panel.
//!
//! MCP connections run on another thread, and tool calls reach the UI thread through [`Bridge`].
//! Only the UI thread holds the document, so human input and AI proposals are handled in order in one place.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use egui::text::LayoutJob;
use egui::{Color32, FontId, RichText, TextFormat, Ui};
use pw_i18n::t;
use pw_core::{
    AiPolicy, DeleteGuard, Edit, EditKind, EditState, Proposal, ProposalQueue, ProposalStatus,
    Submitted, proposal::split_replace,
};
use pw_mcp::{Bridge, DocEntry, DocServer, FailReason, Host, ListenState, LogEntry, LogResult, Proposed};
use pw_model::{BlockId, Document, Session, text};
use pw_ui::theme;
use pw_ui::widgets::{Cell, Icon, table};

/// ID of the open document (only one document for now).
pub const DOC_ID: &str = "doc-1";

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
    /// Revert accepted changes (`None` means every change by the AI).
    Revert(Option<String>),
    RejectAll,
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
            arrived: false,
            editing: None,
            comparing: None,
            http: None,
            http_state: None,
            http_port: pw_mcp::http::DEFAULT_PORT,
            token: None,
        }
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
    /// If listening, listens again with the new token.
    #[cfg(windows)]
    pub fn regenerate_token(&mut self) -> Result<(), String> {
        let t = pw_mcp::http::token::generate().map_err(|e| e.to_string())?;
        pw_mcp::http::token::store(&t).map_err(|e| e.to_string())?;
        self.token = Some(t);
        if self.http.is_some() {
            self.http = None;
            self.set_http(true);
        }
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

    /// Starts listening on the named pipe of this user.
    #[cfg(windows)]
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

    /// The state shown in the title bar.
    pub fn status_text(&self) -> String {
        let conn = match self.listen_state() {
            Some(ListenState::Listening(_)) => t!("ai-status-listening"),
            Some(ListenState::Failed(_)) => t!("ai-status-failed"),
            None => t!("ai-status-none"),
        };
        let pending = self.queue.pending_count();
        if pending > 0 {
            format!("{conn} · {} · {}", self.policy.label(), t!("ai-status-pending", count = pending))
        } else {
            format!("{conn} · {}", self.policy.label())
        }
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
            session,
            queue: &mut self.queue,
            policy: self.policy,
            guard: self.guard,
            title,
            path,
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

    /// Call this when the document changed (marks proposals whose target a person edited as stale).
    pub fn refresh(&mut self, doc: &Document) {
        self.queue.refresh(doc);
    }

    /// Applies an action from the panel or elsewhere to the document.
    pub fn apply(&mut self, a: &PanelAction, session: &mut Session, now_ms: u64) -> Result<(), String> {
        match a {
            PanelAction::Accept(id, which) => self
                .queue
                .accept(session, id, *which, now_ms)
                .map_err(|e| e.to_string()),
            PanelAction::AcceptAmended(id, which, text) => {
                self.editing = None;
                self.queue
                    .accept_amended(session, id, *which, text, now_ms)
                    .map_err(|e| e.to_string())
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

    /// Changes waiting for approval (proposal ID, number, target), in order.
    pub fn pending_edits(&self) -> Vec<(String, usize, BlockId)> {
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
                if e.state != EditState::Pending || hold == Some(&e.edit.target) {
                    continue;
                }
                let Some(b) = doc.block(&e.edit.target) else { continue };
                if b.text() != e.base_text {
                    continue;
                }
                let n = b.len();
                let mut strike = Vec::new();
                let mut after = Vec::new();
                match e.edit.kind {
                    EditKind::Delete => strike.push(0..n),
                    EditKind::InsertAfter => after.push((e.edit.text.clone(), true)),
                    EditKind::Replace => {
                        let (_, first, lines) = split_replace(&e.edit.text);
                        let d = cached_diff(&e.base_text, first);
                        if d.rewrite {
                            strike.push(0..n);
                            after.push((first.to_string(), true));
                        } else {
                            let ng = text::graphemes(first);
                            let mut pos = 0;
                            for h in &d.hunks {
                                if !h.old.is_empty() {
                                    strike.push(h.old.clone());
                                }
                                after.push((ng[pos..h.new.start].concat(), false));
                                after.push((h.new_text.clone(), true));
                                pos = h.new.end;
                            }
                            after.push((ng[pos..].concat(), false));
                        }
                        for l in lines {
                            after.push(("\n".into(), false));
                            after.push((l.to_string(), true));
                        }
                        after.retain(|(s, _)| !s.is_empty());
                    }
                }
                let summary = if p.summary.is_empty() { String::new() } else { t!("in-parens", text = p.summary.as_str()) };
                let change = kind_change(e).map(|c| t!("in-parens", text = c)).unwrap_or_default();
                out.push(pw_canvas::Suggestion {
                    key: (p.id.clone(), i),
                    block: e.edit.target.clone(),
                    strike,
                    label: format!("{} #{} {}{change}{summary}", t!("ai-proposal"), i + 1, kind_label(e.edit.kind)),
                    after,
                });
            }
        }
        out
    }

    /// The proposal panel.
    pub fn panel(&mut self, ui: &mut Ui) -> Option<PanelAction> {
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
        let pending = self.queue.pending_count();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(ui.available_height() - if pending > 0 { 92.0 } else { 0.0 })
            .show(ui, |ui| {
                let mut any = false;
                for p in self.queue.proposals().iter().rev() {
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
            ui.horizontal(|ui| {
                ui.label(RichText::new(t!("panel-reject-reason")).size(12.0));
                let r = ui.add(egui::TextEdit::singleline(&mut self.comment).hint_text(t!("panel-reject-reason.hint")).desired_width(f32::INFINITY));
                // Name for screen readers (the text on the left is a separate widget, so name the box itself)
                ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(t!("panel-reject-reason")));
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button(t!("panel-accept-all-but-delete")).clicked() {
                    out = Some(PanelAction::AcceptAllButDelete);
                }
                if ui.button(t!("panel-reject-all")).clicked() {
                    out = Some(PanelAction::RejectAll);
                }
            });
        }
        out
    }

    /// Window that compares a large rewrite side by side.
    pub fn compare_window(&mut self, ctx: &egui::Context) -> Option<PanelAction> {
        let (id, i) = self.comparing.clone()?;
        let Some(e) = self.queue.get(&id).and_then(|p| p.edits.get(i)).cloned() else {
            self.comparing = None;
            return None;
        };
        let mut open = true;
        let mut out = None;
        egui::Window::new(t!("compare-title"))
            .id(egui::Id::unique("pw-compare"))
            .open(&mut open)
            .default_width(820.0)
            .show(ctx, |ui| {
                ui.columns(2, |cols| {
                    cols[0].label(RichText::new(t!("compare-current")).strong());
                    egui::ScrollArea::vertical().id_salt("cmp-old").max_height(380.0).show(&mut cols[0], |ui| {
                        ui.label(RichText::new(&e.base_text).size(14.0).color(theme::DELETE_RED));
                    });
                    cols[1].label(RichText::new(t!("ai-proposal")).strong());
                    egui::ScrollArea::vertical().id_salt("cmp-new").max_height(380.0).show(&mut cols[1], |ui| {
                        ui.label(RichText::new(&e.edit.text).size(14.0).color(theme::INSERT_GREEN));
                    });
                });
                if e.state == EditState::Pending {
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button(t!("accept")).clicked() {
                            out = Some(PanelAction::Accept(id.clone(), Some(i)));
                        }
                        if ui.button(t!("reject")).clicked() {
                            out = Some(PanelAction::Reject(id.clone(), Some(i)));
                        }
                    });
                }
            });
        if !open || out.is_some() {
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
                let app = l.entry.client.rsplit_once('#').map_or(l.entry.client.as_str(), |(name, _)| name);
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

/// Number of lines shown in the activity log (newest first).
const LOG_SHOWN: usize = 200;

/// How long ago.
fn ago(secs: u64) -> String {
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
        "propose_edit" => t!("log-did-propose"),
        "get_proposal_status" => t!("log-did-status"),
        other => other.to_string(),
    }
}

/// The side that holds the document (the application as seen from the MCP tools).
struct AppHost<'a> {
    session: &'a mut Session,
    queue: &'a mut ProposalQueue,
    policy: AiPolicy,
    guard: DeleteGuard,
    title: &'a str,
    path: Option<&'a std::path::Path>,
    log: &'a mut Vec<LogLine>,
    now_ms: u64,
    busy: Option<&'a BlockId>,
}

impl Host for AppHost<'_> {
    fn documents(&self) -> Vec<DocEntry> {
        // A document without a title is passed as empty, not as "Untitled" in the UI language (the AI sees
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
            id: DOC_ID.into(),
            title,
            path: self.path.map(|p| p.display().to_string()),
            mode: self.session.doc().mode,
            policy: self.policy,
        }]
    }

    fn document(&self, id: &str) -> Option<&Document> {
        (id == DOC_ID).then(|| self.session.doc())
    }

    fn propose(
        &mut self,
        doc_id: &str,
        client: &str,
        base_rev: u64,
        edits: Vec<Edit>,
        summary: &str,
        reason: &str,
    ) -> Result<Submitted, String> {
        if doc_id != DOC_ID {
            return Err(format!("document {doc_id} is not open"));
        }
        let policy = if self.policy == AiPolicy::Auto
            && self.busy.is_some_and(|b| edits.iter().any(|e| &e.target == b))
        {
            AiPolicy::Approval
        } else {
            self.policy
        };
        self.queue
            .propose(self.session, policy, self.guard, client, base_rev, edits, summary, reason, self.now_ms)
            .map_err(|e| e.to_string())
    }

    fn proposal(&self, id: &str) -> Option<Proposal> {
        self.queue.get(id).cloned()
    }

    fn record(&mut self, entry: LogEntry) {
        self.log.push(LogLine { at: Instant::now(), entry });
    }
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

fn kind_label(k: EditKind) -> String {
    match k {
        EditKind::Replace => t!("edit-replace"),
        EditKind::InsertAfter => t!("edit-insert"),
        EditKind::Delete => t!("edit-delete"),
    }
}

/// Shows one proposal (set).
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
                ui.label(RichText::new(&p.id).size(11.0).color(theme::INK_SOFT));
                ui.label(RichText::new(st).size(11.0).color(color).strong());
                ui.label(RichText::new(&p.client).size(11.0).color(theme::INK_SOFT));
            });
            if !p.summary.is_empty() {
                ui.label(RichText::new(&p.summary).size(13.0).strong());
            }
            if !p.reason.is_empty() {
                ui.label(RichText::new(t!("panel-reason", reason = p.reason.as_str())).size(12.0).color(theme::INK_SOFT));
            }
            for (i, e) in p.edits.iter().enumerate() {
                ui.separator();
                ui.horizontal(|ui| {
                    let head = format!("#{} {}", i + 1, kind_label(e.edit.kind));
                    if ui
                        .add(egui::Button::new(RichText::new(head).size(12.0).strong()).frame(false))
                        .on_hover_text(t!("panel-jump"))
                        .clicked()
                    {
                        out = Some(PanelAction::Jump(e.edit.target.clone()));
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
                ui.label(diff_job(e.edit.kind, &e.base_text, &e.edit.text, ui.available_width()));
                if e.original_text.is_some() {
                    ui.label(RichText::new(t!("panel-amended")).size(11.0).color(theme::INK_SOFT));
                }
                let here = editing.as_ref().is_some_and(|(id, n, _)| id == &p.id && *n == i);
                if here && e.state == EditState::Pending {
                    // Edit and accept
                    let mut done = None;
                    if let Some((_, _, t)) = editing.as_mut() {
                        let r = ui.add(egui::TextEdit::multiline(t).desired_rows(3).desired_width(f32::INFINITY));
                        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(t!("panel-amend-text")));
                        ui.horizontal(|ui| {
                            if ui.button(t!("panel-accept-amended")).clicked() {
                                done = Some(Some(t.clone()));
                            }
                            if ui.button(t!("panel-cancel-amend")).clicked() {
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
                    ui.horizontal(|ui| {
                        if ui.button(t!("accept")).clicked() {
                            out = Some(PanelAction::Accept(p.id.clone(), Some(i)));
                        }
                        if ui.button(t!("reject")).clicked() {
                            out = Some(PanelAction::Reject(p.id.clone(), Some(i)));
                        }
                        if e.edit.kind != EditKind::Delete && ui.button(t!("panel-amend")).on_hover_text(t!("panel-amend.tip")).clicked() {
                            *editing = Some((p.id.clone(), i, e.edit.text.clone()));
                        }
                        let big = e.edit.kind == EditKind::Replace
                            && cached_diff(&e.base_text, split_replace(&e.edit.text).1).rewrite;
                        if big && ui.button(t!("panel-compare")).on_hover_text(t!("panel-compare.tip")).clicked() {
                            *comparing = Some((p.id.clone(), i));
                        }
                    });
                }
            }
            if p.edits.iter().any(|e| e.state == EditState::Accepted) {
                ui.separator();
                if ui.button(t!("panel-revert")).clicked() {
                    out = Some(PanelAction::Revert(Some(p.id.clone())));
                }
            }
            if p.status() == ProposalStatus::Pending && p.edits.len() > 1 {
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(t!("panel-accept-proposal")).clicked() {
                        out = Some(PanelAction::Accept(p.id.clone(), None));
                    }
                    if ui.button(t!("panel-reject-all")).clicked() {
                        out = Some(PanelAction::Reject(p.id.clone(), None));
                    }
                });
            }
        });
    out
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
    (old, new).hash(&mut h);
    let key = h.finish();
    CACHE.with_borrow_mut(|c| {
        if let Some(d) = c.get(&key).and_then(|v| v.iter().find(|(o, n, _)| o == old && n == new)) {
            return d.2.clone();
        }
        // Drop them when there are many, so that diffs of old proposals do not pile up
        if c.len() > 512 {
            c.clear();
        }
        let d = std::rc::Rc::new(ja_diff::diff(old, new));
        c.entry(key).or_default().push((old.to_string(), new.to_string(), d.clone()));
        d
    })
}

/// "Make the paragraph Heading 1" if the replacement changes the kind of the block, `None` if it does not.
fn kind_change(e: &pw_core::ProposedEdit) -> Option<String> {
    if e.edit.kind != EditKind::Replace {
        return None;
    }
    let (kind, _, _) = split_replace(&e.edit.text);
    if kind == e.base_kind {
        return None;
    }
    Some(t!("kind-change", from = block_kind_name(e.base_kind), to = block_kind_name(kind)))
}

fn block_kind_name(k: pw_model::BlockKind) -> String {
    match k {
        pw_model::BlockKind::Paragraph => t!("block-paragraph"),
        pw_model::BlockKind::Heading(l) => t!("block-heading", level = l),
        pw_model::BlockKind::ListItem { ordered: false, .. } => t!("block-bullet"),
        pw_model::BlockKind::ListItem { ordered: true, .. } => t!("block-numbered"),
    }
}

pub fn diff_job(kind: EditKind, old: &str, new: &str, width: f32) -> LayoutJob {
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
        EditKind::Delete => job.append(&cut(old, 120), 0.0, del),
        EditKind::InsertAfter => job.append(&cut(new, 200), 0.0, ins),
        EditKind::Replace => {
            let (_, first, lines) = split_replace(new);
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
                job.append(&cut(l, 160), 0.0, ins.clone());
            }
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_i18n::{Catalog, override_for_thread};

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
