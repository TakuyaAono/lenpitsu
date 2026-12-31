//! How the form of "Ask AI to proofread" in which Lenpitsu asks directly (ChatGPT) goes on, and its card.
//!
//! The document is divided, and each part is asked for on another thread. When an answer arrives, it is
//! checked against the current text and made into proposals. What is sent is the text just before asking,
//! without the paragraphs that have a proposal waiting for approval and those that must not be rewritten.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::vec2;
use ask_assistant::{AskError, Asker, Cancel, Page, Question, WAITS, ask_patiently};
use pw_core::AiPolicy;
use pw_core::proofread::{Asked, Part as Selected, Scope, Steps, Wish, parts, read_answer};
use pw_i18n::t;
use pw_model::{BlockId, Document};
use pw_ui::theme;
use pw_ui::widgets::{ButtonKind, Icon};

use super::App;
use super::proofread::{Card, CardAct, Face, Order, Range};
use crate::settings::Helper;

/// The number of characters asked for at a time.
const PART_CHARS: usize = 3000;
/// For a document longer than this, ask once before asking ChatGPT.
const LONG_CHARS: usize = 50_000;

/// Why it could not be asked.
pub(super) enum Trouble {
    Ask(AskError),
    /// The form of the answer was wrong, and still was after asking again.
    Answer,
}

enum Stage {
    /// Asking whether to start, because it is very long.
    Long(usize),
    /// Waiting for the login.
    SigningIn(bool),
    Asking(Part),
    Stopped,
    Done,
    Failed(Trouble),
}

/// The part being asked for.
struct Part {
    asked: Asked,
    ids: Vec<BlockId>,
    /// The answer could not be read, and it was asked for again.
    again: bool,
    answer: Receiver<Result<String, AskError>>,
}

/// A proofreading in progress. Dropping it cuts the connection.
pub(super) struct Run {
    pub(super) ai: Helper,
    range: Range,
    /// The range when only the selection is asked for.
    part: Option<Selected>,
    /// The proofreading instructions, and the name of the preset if it is not the standard one. They stay as
    /// at the start even if the preset is changed partway.
    steps: Steps,
    kind: Option<String>,
    /// The name of the chapter when only the chapter is asked for.
    chapter: Option<String>,
    rest: VecDeque<Vec<BlockId>>,
    total: usize,
    done: usize,
    failed: Vec<Vec<BlockId>>,
    /// The number of corrections that arrived.
    found: usize,
    /// The number of points that the writer should check.
    questions: usize,
    changed: usize,
    skipped: usize,
    protected: usize,
    stage: Stage,
    cancel: Cancel,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.cancel.stop();
    }
}

impl Run {
    /// Whether it is asking, or waiting for a login or a reply.
    pub(super) fn active(&self) -> bool {
        matches!(self.stage, Stage::Long(_) | Stage::SigningIn(_) | Stage::Asking(_))
    }

    pub(super) fn signing_in(&self) -> bool {
        matches!(self.stage, Stage::SigningIn(_))
    }

    /// Whether at least one part has been asked for.
    pub(super) fn started(&self) -> bool {
        self.done > 0
    }

    /// The progress (only while asking).
    pub(super) fn progress(&self) -> Option<(usize, usize)> {
        matches!(self.stage, Stage::Asking(_)).then_some((self.done, self.total))
    }

    /// What has not been asked for yet.
    pub(super) fn left(&self, doc: &Document) -> Order {
        let blocks = self.rest.iter().chain(&self.failed).flatten().cloned().collect();
        let scope = Scope { blocks, protected: self.protected };
        // If it is partway through a whole document, asks only for the remaining paragraphs
        let part = self.part.clone().or_else(|| Selected::of(doc, &scope).filter(|_| self.started()));
        Order { chars: part.as_ref().map_or(0, |p| p.chars(doc)), part, scope, range: self.range, chapter: self.chapter.clone(), told: true, steps: self.kind.clone() }
    }

    pub(super) fn stop(&mut self) {
        self.cancel.stop();
        if let Stage::Asking(p) = std::mem::replace(&mut self.stage, Stage::Stopped) {
            self.rest.push_front(p.ids);
        }
    }

    fn give_up(&mut self, ids: Vec<BlockId>, why: Trouble) {
        self.rest.push_front(ids);
        self.stage = Stage::Failed(why);
    }

    /// The contents of the card.
    pub(super) fn face(&self) -> Face {
        Face { beta: self.ai == Helper::ChatGpt && matches!(self.stage, Stage::Done | Stage::Failed(_)), ..self.words() }
    }

    fn words(&self) -> Face {
        let close = || (ButtonKind::Normal, t!("dialog-close"), CardAct::Close);
        let stop = || (ButtonKind::Normal, t!("confirm-cancel"), CardAct::Stop);
        let range = self.chapter.as_ref().map_or_else(|| self.range.name(), |c| t!("proof-range-chapter", name = c.as_str()));
        match &self.stage {
            Stage::Long(chars) => Face {
                title: t!("proof-long", count = if pw_i18n::language() == "en" { *chars } else { chars / 10_000 }),
                notes: vec![t!("proof-long-note")],
                buttons: vec![(ButtonKind::Primary, t!("proof-long-start"), CardAct::Resume), stop()],
                ..Face::default()
            },
            Stage::SigningIn(again) => Face {
                title: t!("proof-login-wait"),
                notes: vec![if *again { t!("proof-login-again-note") } else { t!("proof-login-wait-note") }],
                buttons: vec![(ButtonKind::Normal, t!("proof-open-again"), CardAct::Open), stop()],
                ..Face::default()
            },
            Stage::Asking(_) => Face {
                title: t!("proof-running"),
                progress: Some((self.done, self.total)),
                notes: vec![self.kind.as_ref().map_or(String::new(), |k| t!("proof-card-kind", name = k.as_str())) + &t!("proof-running-note", range = range, ai = self.ai.name())],
                buttons: vec![stop()],
                plan: self.ai == Helper::ChatGpt,
                ..Face::default()
            },
            Stage::Stopped => Face {
                title: t!("proof-stopped"),
                notes: vec![t!("proof-stopped-note", total = self.total, done = self.done)],
                buttons: vec![(ButtonKind::Normal, t!("proof-resume"), CardAct::Resume), close()],
                ..Face::default()
            },
            Stage::Done if !self.failed.is_empty() => {
                let mut notes = vec![t!("proof-partial-note", count = self.found)];
                notes.extend(self.left_out());
                Face {
                    mark: Some((Icon::Warn, theme::WARN)),
                    title: t!("proof-partial", total = self.total, failed = self.failed.len()),
                    notes,
                    buttons: vec![(ButtonKind::Primary, t!("proof-rest"), CardAct::Resume), close()],
                    ..Face::default()
                }
            }
            Stage::Done => {
                let mut notes = vec![if self.range == Range::All { t!("proof-finished-all") } else { t!("proof-finished-range", range = range) }];
                notes.extend(self.left_out());
                Face {
                    mark: Some((Icon::Check, theme::INSERT_GREEN)),
                    title: if self.found > 0 { t!("proof-found", count = self.found) } else { t!("proof-none") },
                    notes,
                    buttons: vec![close()],
                    ..Face::default()
                }
            }
            Stage::Failed(why) => {
                let (title, note, (text, act)) = why.words();
                let mut buttons = vec![(ButtonKind::Primary, text, act)];
                if !matches!(why, Trouble::Answer | Trouble::Ask(AskError::Plan)) {
                    buttons.push((ButtonKind::Normal, t!("proof-other-ai"), CardAct::OtherAi));
                }
                buttons.push(close());
                Face { mark: Some((Icon::Error, theme::DELETE_RED)), title, notes: vec![note], buttons, ..Face::default() }
            }
        }
    }

    /// The explanation of the paragraphs that were not proofread.
    fn left_out(&self) -> Vec<String> {
        let mut v = Vec::new();
        if self.questions > 0 {
            v.push(t!("panel-questions-left", count = self.questions));
        }
        if self.changed > 0 {
            v.push(t!("proof-changed", count = self.changed));
        }
        if self.skipped > 0 {
            v.push(t!("proof-skipped", count = self.skipped));
        }
        if self.protected > 0 {
            v.push(t!("proof-protected", count = self.protected));
        }
        v
    }
}

impl Trouble {
    /// What happened, how to fix it, and the main button.
    pub(super) fn words(&self) -> (String, String, (String, CardAct)) {
        let again = || (t!("proof-retry"), CardAct::Resume);
        match self {
            Self::Answer => (t!("proof-err-answer"), t!("proof-err-answer-note"), (t!("proof-choose-model"), CardAct::Models)),
            Self::Ask(e) => match e {
                AskError::Limit => (t!("proof-err-limit"), t!("proof-err-limit-note"), (t!("proof-usage"), CardAct::Usage)),
                AskError::Plan => (t!("proof-err-plan"), t!("proof-err-plan-note"), (t!("proof-other-ai"), CardAct::OtherAi)),
                AskError::Scope => (t!("proof-err-scope"), t!("proof-err-scope-note"), (t!("proof-allow"), CardAct::Resume)),
                AskError::Declined => (t!("proof-err-declined"), t!("proof-err-declined-note"), (t!("proof-open-again"), CardAct::Resume)),
                AskError::Refused(why) => (t!("proof-err-refused"), t!("proof-err-refused-note", error = why.as_str()), (t!("proof-login"), CardAct::Resume)),
                AskError::SignIn(why) => (t!("proof-err-declined"), t!("proof-err-sign-in-why", error = why.as_str()), (t!("proof-login"), CardAct::Resume)),
                AskError::Session => (t!("proof-err-session"), t!("proof-err-session-note"), (t!("proof-login"), CardAct::Resume)),
                AskError::Busy => (t!("proof-err-busy"), t!("proof-err-busy-note"), again()),
                AskError::Offline(_) => (t!("proof-err-offline"), t!("proof-err-offline-note"), again()),
                AskError::NoModel => (t!("proof-err-no-model"), t!("proof-err-other-note"), again()),
                AskError::Other(why) => (t!("proof-err-other"), t!("proof-err-other-why", error = why.as_str()), again()),
                AskError::Cancelled | AskError::TooLong => (t!("proof-err-other"), t!("proof-err-other-note"), again()),
            },
        }
    }
}

/// A login in the browser. Dropping it stops the waiting.
pub(super) struct Login {
    url: Option<String>,
    /// Asking for permission again.
    pub(super) again: bool,
    news: Receiver<News>,
    cancel: Cancel,
}

enum News {
    Url(String),
    /// Where permission is asked for again (the browser is already there).
    Moved(String),
    End(Result<(), AskError>),
}

impl Drop for Login {
    fn drop(&mut self) {
        self.cancel.stop();
    }
}

impl App {
    /// Starts asking. `order` is not empty.
    pub(super) fn run_proofreading(&mut self, ai: Helper, order: Order) {
        let doc = self.session.doc();
        let rest: VecDeque<_> = parts(doc, &order.scope, PART_CHARS).into();
        let chars = order.scope.blocks.iter().filter_map(|b| doc.block(b)).map(|b| b.len()).sum();
        let run = Run {
            ai,
            range: order.range,
            part: order.part,
            steps: self.proof.prefs.kinds.steps(self.proof_kind()),
            kind: order.steps,
            chapter: order.chapter,
            total: rest.len(),
            rest,
            done: 0,
            failed: Vec::new(),
            found: 0,
            questions: 0,
            changed: 0,
            skipped: 0,
            protected: order.scope.protected,
            stage: Stage::Long(chars),
            cancel: Cancel::new(),
        };
        if ai == Helper::ChatGpt && chars >= LONG_CHARS && !order.told {
            return self.show_card(Card::Run(Box::new(run)));
        }
        self.resume_proofreading(run);
    }

    /// Asks for the rest. Logs in first if not logged in.
    pub(super) fn resume_proofreading(&mut self, mut run: Run) {
        run.done -= run.failed.len();
        run.rest.extend(run.failed.drain(..));
        run.cancel = Cancel::new();
        if self.needs_sign_in(run.ai) {
            run.stage = Stage::SigningIn(false);
            self.sign_in();
        } else {
            self.ask_next(&mut run);
        }
        self.show_card(Card::Run(Box::new(run)));
    }

    fn needs_sign_in(&mut self, ai: Helper) -> bool {
        self.read_account();
        ai == Helper::ChatGpt && self.proof.account.is_none()
    }

    /// Asks for the next part. Ends if nothing is left.
    fn ask_next(&mut self, run: &mut Run) {
        let waiting: HashSet<BlockId> = self.ai.pending_edits().into_iter().filter_map(|e| e.2).collect();
        while let Some(ids) = run.rest.pop_front() {
            // If the document was made read-only partway, the answer could not be accepted
            if self.ai.policy == AiPolicy::ReadOnly {
                run.rest.push_front(ids);
                run.stage = Stage::Stopped;
                return;
            }
            let (skip, ids): (Vec<_>, Vec<_>) = ids.into_iter().partition(|b| waiting.contains(b));
            run.skipped += skip.len();
            if self.ask_part(run, ids, false) {
                return;
            }
            run.done += 1;
        }
        run.stage = Stage::Done;
    }

    /// Asks for one part. False if no paragraph that can be asked for is left.
    fn ask_part(&mut self, run: &mut Run, ids: Vec<BlockId>, again: bool) -> bool {
        let wish = Wish { steps: run.steps.clone(), readability: self.proof.prefs.readability, note: self.request().map(String::as_str) };
        let nonce = pw_export::new_uuid_urn().replace("urn:uuid:", "");
        let Some(asked) = Asked::new(self.session.doc(), &ids, run.part.as_ref(), wish, &nonce) else {
            run.changed += ids.len();
            return false;
        };
        let Some(ai) = self.proof.asker(run.ai) else { return false };
        let (q, model) = (Question { system: asked.system.clone(), user: asked.user.clone() }, self.proof.prefs.model.clone());
        let (cancel, wake) = (run.cancel.clone(), self.ai.context());
        let (tx, answer) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(ask_patiently(&*ai, &q, model.as_deref(), &cancel, &WAITS));
            if let Some(c) = wake {
                c.request_repaint();
            }
        });
        run.stage = Stage::Asking(Part { asked, ids, again, answer });
        true
    }

    /// Receives the answers that arrived (every frame).
    pub(super) fn poll_proofreading(&mut self, ctx: &egui::Context) {
        self.poll_sign_in(ctx);
        let Some(Card::Run(run)) = &self.proof.card else { return };
        let Stage::Asking(p) = &run.stage else { return };
        let answer = match p.answer.try_recv() {
            Ok(a) => a,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(AskError::Other("stopped".into())),
        };
        let Some(Card::Run(mut run)) = self.proof.card.take() else { return };
        if let Stage::Asking(p) = std::mem::replace(&mut run.stage, Stage::Stopped) {
            self.receive(&mut run, p, answer);
        }
        self.proof.card = Some(Card::Run(run));
        ctx.request_repaint();
    }

    fn receive(&mut self, run: &mut Run, p: Part, answer: Result<String, AskError>) {
        match answer.map(|a| read_answer(&a)) {
            Ok(Ok(a)) => {
                let c = p.asked.check(self.session.doc(), &a.fixes);
                let mut questions = p.asked.questions(&a.questions);
                questions.retain(|q| !q.1.trim().is_empty());
                let asked = questions.len();
                run.changed += c.changed;
                if !c.edits.is_empty() || asked > 0 {
                    let now = self.now_ms();
                    let busy = self.busy_block(now);
                    let ok = self.ai.propose_own(&mut self.session, run.ai.name(), p.asked.rev, c.edits, questions, &t!("proof-summary"), now, busy.as_ref());
                    match ok {
                        Ok(()) => (run.found, run.questions) = (run.found + c.used, run.questions + asked),
                        Err(e) => {
                            eprintln!("proofread: {e}");
                            run.failed.push(p.ids);
                        }
                    }
                }
                run.done += 1;
            }
            Ok(Err(_)) if !p.again => {
                if self.ask_part(run, p.ids, true) {
                    return;
                }
                run.done += 1;
            }
            // If the very first cannot be read, the other parts will be the same, so tell it here
            Ok(Err(_)) if run.done == 0 => return run.give_up(p.ids, Trouble::Answer),
            Err(AskError::TooLong) if p.ids.len() > 1 => {
                let (a, b) = p.ids.split_at(p.ids.len() / 2);
                run.rest.push_front(b.to_vec());
                run.rest.push_front(a.to_vec());
                run.total += 1;
            }
            Ok(Err(_)) | Err(AskError::TooLong) => {
                run.failed.push(p.ids);
                run.done += 1;
            }
            Err(AskError::Cancelled) => return run.rest.push_front(p.ids),
            Err(e) => {
                self.read_account();
                return run.give_up(p.ids, Trouble::Ask(e));
            }
        }
        self.ask_next(run);
    }

    /// Starts a login. The browser opens when the address is decided.
    pub(super) fn sign_in(&mut self) {
        (self.proof.login_failed, self.proof.signed_out) = (None, false);
        let Some(ai) = self.proof.chatgpt.clone() else { return };
        let (tx, news) = channel();
        let (cancel, wake) = (Cancel::new(), self.ai.context());
        let stop = cancel.clone();
        let page = Page { language: pw_i18n::language(), done: t!("proof-login-page-done"), failed: t!("proof-login-page-failed"), plan: t!("proof-login-page-plan") };
        std::thread::spawn(move || {
            let tell = |n| {
                let _ = tx.send(n);
                if let Some(c) = &wake {
                    c.request_repaint();
                }
            };
            let end = ai.sign_in().and_then(|w| {
                tell(News::Url(w.url().to_string()));
                w.finish(&page, &mut |url| tell(News::Moved(url.into())), &stop)
            });
            tell(News::End(end));
        });
        self.proof.login = Some(Login { url: None, again: false, news, cancel });
    }

    /// Opens the browser again.
    pub(super) fn open_sign_in(&self, ctx: &egui::Context) {
        if let Some(url) = self.proof.login.as_ref().and_then(|l| l.url.as_ref()) {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
    }

    fn poll_sign_in(&mut self, ctx: &egui::Context) {
        while let Some(l) = &mut self.proof.login {
            let end = match l.news.try_recv() {
                Ok(News::Url(u)) => {
                    l.url = Some(u);
                    self.open_sign_in(ctx);
                    continue;
                }
                Ok(News::Moved(u)) => {
                    (l.url, l.again) = (Some(u), true);
                    if let Some(Card::Run(run)) = &mut self.proof.card
                        && run.signing_in()
                    {
                        run.stage = Stage::SigningIn(true);
                    }
                    continue;
                }
                Ok(News::End(r)) => r,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err(AskError::Other("stopped".into())),
            };
            self.proof.login = None;
            self.read_account();
            if end.is_ok() {
                // Instead of having the browser come back, makes the button of Lenpitsu flash
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
            }
            match self.proof.card.take() {
                Some(Card::Run(mut run)) if run.signing_in() => {
                    match end {
                        Ok(()) => self.ask_next(&mut run),
                        Err(e) => run.stage = Stage::Failed(Trouble::Ask(e)),
                    }
                    self.proof.card = Some(Card::Run(run));
                }
                other => {
                    self.proof.card = other;
                    self.proof.login_failed = end.err();
                }
            }
        }
    }

    /// Reads again who is logged in (another Lenpitsu window may have changed it).
    pub(super) fn read_account(&mut self) {
        self.proof.account = self.proof.chatgpt.as_ref().and_then(|c| c.account());
        if self.proof.account.is_none() {
            self.proof.models = None;
        }
    }

    pub(super) fn sign_out(&mut self) {
        let Some(ai) = self.proof.chatgpt.clone() else { return };
        // Stops if it is asking
        if let Some(Card::Run(run)) = &mut self.proof.card
            && run.ai == Helper::ChatGpt
            && run.active()
        {
            run.stop();
        }
        match ai.sign_out() {
            Ok(()) => self.proof.signed_out = true,
            Err(e) => self.proof.login_failed = Some(AskError::Other(e.to_string())),
        }
        self.read_account();
    }

    /// Reads the models that can be used in the background, if not done yet.
    pub(super) fn load_models(&mut self) {
        let Some(ai) = self.proof.chatgpt.clone().filter(|_| self.proof.account.is_some()) else { return };
        if self.proof.models.is_none() {
            let (tx, rx) = channel();
            let wake = self.ai.context();
            std::thread::spawn(move || {
                let _ = tx.send(ai.models(&Cancel::new()).unwrap_or_default());
                if let Some(c) = wake {
                    c.request_repaint();
                }
            });
            self.proof.models = Some((Vec::new(), rx));
        }
        if let Some((list, rx)) = &mut self.proof.models
            && let Ok(m) = rx.try_recv()
        {
            *list = m;
        }
    }
}

/// The progress bar.
pub(super) fn bar(ui: &mut egui::Ui, done: usize, total: usize) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 2, theme::RULE);
    let part = done as f32 / total.max(1) as f32;
    let filled = egui::Rect::from_min_size(r.min, vec2(r.width() * part.min(1.0), r.height()));
    ui.painter().rect_filled(filled, 2, theme::AI_BLUE);
}

/// The way to ask (for each `Helper`).
pub(super) fn upcast(ai: &Arc<dyn ask_assistant::SignIn>) -> Arc<dyn Asker> {
    ai.clone()
}
