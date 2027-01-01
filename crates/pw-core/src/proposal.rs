//! The queue of AI proposals, and permissions.
//!
//! One tool call makes one proposal set, and each edit in the set is one change. States: pending (just
//! registered) → accepted (accepted by a person) / rejected (rejected by a person) / stale (the target block
//! changed after the proposal). Accepted changes become Ops and go into the document in one transaction
//! (originating from the AI).

use std::collections::HashSet;
use std::fmt;

use pw_model::{
    Block, BlockAttrs, BlockId, BlockKind, Coalesce, Document, Mark as ContentMark, MarkKind, MarkSet, Mode, ModelError, Op, Picture,
    Origin, Session, Transaction, read_source, table_blocks, table_range, text,
};

/// Result of taking a proposal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Submitted {
    /// Waiting for approval (approval mode).
    Pending(String),
    /// Put into the document at once (automatic approval).
    Applied(String),
    /// Automatic approval, but the deletion is large, so it waits for confirmation by a person.
    NeedsConfirmation(String),
}

impl Submitted {
    pub fn id(&self) -> &str {
        match self {
            Submitted::Pending(s) | Submitted::Applied(s) | Submitted::NeedsConfirmation(s) => s,
        }
    }
}

/// Permission of the AI. The default is approval mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AiPolicy {
    /// Read only. Writing tools are refused with a reason.
    ReadOnly,
    /// Writes go into the proposal queue, and into the document once a person accepts them.
    #[default]
    Approval,
    /// Writes go into the document at once (only large deletions ask for confirmation).
    Auto,
}

impl AiPolicy {
    /// Name shown on screen (in the current language).
    pub fn label(self) -> String {
        match self {
            AiPolicy::ReadOnly => pw_i18n::tr("policy-read-only"),
            AiPolicy::Approval => pw_i18n::tr("policy-approval"),
            AiPolicy::Auto => pw_i18n::tr("policy-auto"),
        }
    }
}

/// Size of deletion that asks for confirmation even with automatic approval (a share of the document and a
/// number of characters; exceeding either asks).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeleteGuard {
    pub ratio: f32,
    pub chars: usize,
}

impl Default for DeleteGuard {
    fn default() -> Self {
        Self {
            ratio: 0.3,
            chars: 2000,
        }
    }
}

/// Kind of change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditKind {
    /// Replaces the text of the target block.
    Replace,
    /// Inserts new blocks after the target block.
    InsertAfter,
    /// Deletes the target block.
    Delete,
    /// Changes the title of the document (there is no target block).
    Title,
    /// Adds or removes the page break before the target block ([`Edit::page_break`]).
    PageBreak,
}

/// One change requested by the AI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// The target block. A title change has none.
    pub target: Option<BlockId>,
    pub kind: EditKind,
    /// Text for Replace and InsertAfter. Line breaks separate paragraphs. At the start of a line, `# ` to
    /// `###### ` is a heading, `- ` a bulleted list item, and `1. ` a numbered list item (for InsertAfter,
    /// and from the 2nd paragraph on for Replace). For Title, the new title.
    pub text: String,
    /// With PageBreak, true to add and false to remove. With InsertAfter, if true the page breaks before the
    /// first inserted paragraph.
    pub page_break: bool,
    /// The reason for this change alone (empty if none; the reason for the whole proposal is
    /// [`Proposal::reason`]).
    pub reason: String,
}

impl Edit {
    /// A change to a block.
    pub fn block(target: BlockId, kind: EditKind, text: impl Into<String>) -> Self {
        Self { target: Some(target), kind, text: text.into(), page_break: false, reason: String::new() }
    }

    /// Adds (`on`) or removes the page break before `target`.
    pub fn page_break(target: BlockId, on: bool) -> Self {
        Self { page_break: on, ..Self::block(target, EditKind::PageBreak, "") }
    }

    /// A title change.
    pub fn title(text: impl Into<String>) -> Self {
        Self { target: None, kind: EditKind::Title, text: text.into(), page_break: false, reason: String::new() }
    }
}

/// Upper limit on the characters of a title.
pub const TITLE_MAX_CHARS: usize = 200;

/// Normalizes a title to one line (control characters such as line breaks become spaces, and surrounding
/// spaces are removed). `None` if empty or too long.
pub fn clean_title(s: &str) -> Option<String> {
    let t: String = s.trim().chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    (!t.is_empty() && text::grapheme_len(&t) <= TITLE_MAX_CHARS).then_some(t)
}

/// State of one change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditState {
    Pending,
    Accepted,
    Rejected,
    /// The target block changed or disappeared after the proposal.
    Stale,
    /// A person reverted it after accepting it.
    Reverted,
}

/// One registered change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposedEdit {
    pub edit: Edit,
    /// Text of the target block at the time of the proposal (used for showing the diff and for judging
    /// whether it is stale).
    pub base_text: String,
    /// Kind of the target block at the time of the proposal (used for showing whether a replacement changes
    /// the kind).
    pub base_kind: BlockKind,
    pub state: EditState,
    /// A person edited it before accepting (the text by the AI is `original_text`).
    pub original_text: Option<String>,
    /// The last block that an approval added after another one, and the revisions at which it came into the
    /// document, went out, came in again, and so on (these grow with undo and redo). Used to place changes
    /// approved later after it.
    added: Option<(BlockId, Vec<u64>)>,
}

impl ProposedEdit {
    /// With undo or redo, the added block went out of the document or came in again.
    fn set_state(&mut self, state: EditState, rev: u64) {
        if (self.state == EditState::Accepted) != (state == EditState::Accepted)
            && let Some(a) = &mut self.added
        {
            a.1.push(rev);
        }
        self.state = state;
    }
}

/// A point for the author to check (a contradiction or the like that the AI cannot decide). It does not
/// change the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub target: Option<BlockId>,
    pub text: String,
    /// A person has checked it.
    pub done: bool,
}

/// Upper limits on the characters of one point to check, and on their number at a time (so that the list does
/// not overflow).
const NOTE_MAX_CHARS: usize = 500;
const NOTES_MAX: usize = 100;

/// A proposal set (one tool call).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub id: String,
    /// Name and connection number of the MCP client.
    pub client: String,
    pub summary: String,
    pub reason: String,
    /// Revision of the document when the AI read it.
    pub base_rev: u64,
    pub edits: Vec<ProposedEdit>,
    /// In a proposal with only points to check, `edits` is empty.
    pub notes: Vec<Note>,
    /// Comment by the person when rejecting.
    pub comment: Option<String>,
}

/// State of the whole set (returned by get_proposal_status).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalStatus {
    Pending,
    Accepted,
    Rejected,
    Stale,
    /// Partly accepted and partly rejected.
    Partial,
    /// A person reverted all of it after accepting it.
    Reverted,
}

impl ProposalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ProposalStatus::Pending => "pending",
            ProposalStatus::Accepted => "accepted",
            ProposalStatus::Rejected => "rejected",
            ProposalStatus::Stale => "stale",
            ProposalStatus::Partial => "partial",
            ProposalStatus::Reverted => "reverted",
        }
    }
}

impl Proposal {
    pub fn has_open_notes(&self) -> bool {
        self.notes.iter().any(|n| !n.done)
    }

    /// There are changes waiting to be accepted or rejected.
    pub fn is_waiting(&self) -> bool {
        self.edits.iter().any(|e| e.state == EditState::Pending)
    }

    /// There are neither unsettled changes nor points not checked.
    pub fn is_done(&self) -> bool {
        !self.is_waiting() && !self.has_open_notes()
    }

    pub fn status(&self) -> ProposalStatus {
        let all = |s: &EditState| self.edits.iter().all(|e| &e.state == s);
        let any = |s: &EditState| self.edits.iter().any(|e| &e.state == s);
        if any(&EditState::Pending) || self.edits.is_empty() && self.has_open_notes() {
            ProposalStatus::Pending
        } else if all(&EditState::Accepted) {
            ProposalStatus::Accepted
        } else if all(&EditState::Rejected) {
            ProposalStatus::Rejected
        } else if all(&EditState::Stale) {
            ProposalStatus::Stale
        } else if all(&EditState::Reverted) {
            ProposalStatus::Reverted
        } else {
            ProposalStatus::Partial
        }
    }
}

/// Why a proposal cannot be taken (returned to the AI).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProposeError {
    ReadOnly,
    NoEdits,
    NoBlock(BlockId),
    Protected(BlockId),
    /// The target block changed after the AI read it (please read again).
    Changed(BlockId),
    /// The same set tried to change the same block more than once.
    Duplicate(BlockId),
    /// The current document does not have the rev it claims to have read (it read another document).
    OtherDocument,
    /// The title is empty or too long.
    BadTitle,
    /// A change to a block without a target.
    NoTarget,
    /// A picture cannot be deleted (only its description can be rewritten).
    Picture(BlockId),
    /// The table of contents cannot be changed.
    Toc(BlockId),
    /// The math cannot be read (formula and reason).
    BadFormula(String, String),
    /// There is an empty footnote, or a footnote within a footnote.
    BadFootnote,
    /// The text contained the page break mark ([`PAGE_BREAK_TAG`]).
    PageBreakTag,
    /// The page cannot break before the first paragraph of the document.
    FirstBlock(BlockId),
    /// The page break is already in that state (true if there is one).
    PageBreakIsSo(BlockId, bool),
}

/// In the text shown to the AI, the mark put after the `[ID]` of a paragraph with a page break before it.
pub const PAGE_BREAK_TAG: &str = "<page-break>";

impl fmt::Display for ProposeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProposeError::BadFootnote => write!(f, "a <footnote> must contain text, and must not contain another <footnote>"),
            ProposeError::ReadOnly => write!(f, "the AI permission for this document is read only; it cannot be written"),
            ProposeError::NoEdits => write!(f, "there are no edits"),
            ProposeError::NoBlock(id) => write!(f, "block {id} does not exist (check the ID with get_outline)"),
            ProposeError::Protected(id) => write!(f, "block {id} is protected; the AI cannot rewrite it"),
            ProposeError::Changed(id) => write!(
                f,
                "block {id} changed after you read it; read it again with read_range and propose with the new rev"
            ),
            ProposeError::OtherDocument => write!(
                f,
                "base_rev is newer than this document; another document may have been opened since you read it. Call list_documents and read_range again"
            ),
            ProposeError::Duplicate(id) => write!(f, "the proposal changes block {id} more than once"),
            ProposeError::BadTitle => write!(f, "the title must be one line of 1 to {TITLE_MAX_CHARS} characters"),
            ProposeError::NoTarget => write!(f, "an edit has no target block"),
            ProposeError::Picture(id) => write!(
                f,
                "block {id} is a picture; the AI can only rewrite its description (replace), not delete it"
            ),
            ProposeError::Toc(id) => write!(
                f,
                "block {id} is the table of contents, made automatically from the headings; the AI cannot change or delete it. Edit the headings instead"
            ),
            ProposeError::BadFormula(latex, why) => write!(
                f,
                "the formula ${latex}$ cannot be read: {why}. Fix the LaTeX, or write \\$ for a literal dollar sign"
            ),
            ProposeError::PageBreakTag => write!(
                f,
                "do not write {PAGE_BREAK_TAG} in the text; use op: page_break on the block that starts the new page, or page_break: true with insert_after"
            ),
            ProposeError::FirstBlock(id) => write!(f, "block {id} is the first block of the document; there is no page before it"),
            ProposeError::PageBreakIsSo(id, true) => write!(f, "there is already a page break before block {id}"),
            ProposeError::PageBreakIsSo(id, false) => write!(f, "there is no page break before block {id}"),
        }
    }
}

impl std::error::Error for ProposeError {}

/// The part of one change that undo and redo restore.
#[derive(Clone, Debug, PartialEq, Eq)]
struct EditSnap {
    state: EditState,
    text: String,
    original_text: Option<String>,
}

/// Changes that changed together with a document transaction (serial number `seq`), before and after.
#[derive(Clone, Debug)]
struct Mark {
    seq: u64,
    /// (proposal ID, number of the change, before, after)
    changes: Vec<(String, usize, EditSnap, EditSnap)>,
}

/// Number of transactions to remember (the same as the limit of the document history).
const MARKS_LIMIT: usize = 1000;

/// The proposal queue.
#[derive(Clone, Debug, Default)]
pub struct ProposalQueue {
    items: Vec<Proposal>,
    next: u64,
    /// A person closed this proposal from the list. It is only hidden, not deleted, so the AI can ask for the
    /// result, and undoing the acceptance shows it again.
    closed: HashSet<String>,
    /// The states of changes before and after each accepting or reverting transaction, so that undo and redo
    /// keep the states in step with the text (undoing an acceptance goes back to pending, undoing a revert
    /// goes back to accepted).
    marks: Vec<Mark>,
    /// Characters deleted by automatic approval, and when (to detect a large deletion sent in small pieces).
    deleted: Vec<(u64, usize)>,
}

/// The time over which characters deleted by automatic approval are added up (milliseconds).
const DELETE_WINDOW_MS: u64 = 5 * 60 * 1000;

/// Checks one change and puts it into the form to be registered. `seen` holds the blocks already set to
/// change in the same proposal.
fn checked(doc: &Document, base_rev: u64, mut e: Edit, seen: &mut HashSet<(BlockId, bool)>) -> Result<ProposedEdit, ProposeError> {
    if e.kind == EditKind::Title {
        e.text = clean_title(&e.text).ok_or(ProposeError::BadTitle)?;
        return Ok(ProposedEdit {
            base_text: doc.meta.title.clone(),
            base_kind: BlockKind::Paragraph,
            edit: e,
            state: EditState::Pending,
            original_text: None,
            added: None,
        });
    }
    let mut target = e.target.clone().ok_or(ProposeError::NoTarget)?;
    let i = doc.index_of(&target).ok_or_else(|| ProposeError::NoBlock(target.clone()))?;
    let page = e.kind == EditKind::PageBreak;
    if page {
        // The page cannot break inside a table, so it goes before the table
        let i = doc.page_break_owner(i);
        target = doc.blocks()[i].id.clone();
        e.target = Some(target.clone());
        if i == 0 {
            return Err(ProposeError::FirstBlock(target));
        }
        if doc.page_break_at(i) == e.page_break {
            return Err(ProposeError::PageBreakIsSo(target, e.page_break));
        }
    }
    let b = doc.block(&target).expect("上で確かめた");
    if e.text.contains(PAGE_BREAK_TAG) && !b.text().contains(PAGE_BREAK_TAG) {
        return Err(ProposeError::PageBreakTag);
    }
    if b.kind().toc().is_some() && matches!(e.kind, EditKind::Replace | EditKind::Delete) {
        return Err(ProposeError::Toc(target));
    }
    let described = b.picture().is_some() && matches!(e.kind, EditKind::Replace | EditKind::Delete);
    if described && e.kind == EditKind::Delete {
        return Err(ProposeError::Picture(target));
    }
    if described {
        // The description of a picture is held in one line, with symbols as plain characters
        e.text = Picture::clean_alt(&e.text);
    } else if e.kind != EditKind::Delete {
        check_formulas(&e.text)?;
    }
    if e.kind != EditKind::InsertAfter {
        if b.attrs.protected {
            return Err(ProposeError::Protected(target));
        }
        if doc.changed_at(&target) > base_rev {
            return Err(ProposeError::Changed(target));
        }
        if !seen.insert((target.clone(), page)) {
            return Err(ProposeError::Duplicate(target));
        }
    }
    Ok(ProposedEdit {
        base_text: b.source(),
        base_kind: b.attrs.kind,
        edit: e,
        state: EditState::Pending,
        original_text: None,
        added: None,
    })
}

/// Checks changes one by one and separates those that can be accepted from the reasons for refusing (in the
/// same order). Used when all should not be refused because of one.
pub fn sort_out(doc: &Document, base_rev: u64, edits: Vec<Edit>) -> Vec<Result<Edit, ProposeError>> {
    let mut seen = HashSet::new();
    edits.into_iter().map(|e| checked(doc, base_rev, e, &mut seen).map(|p| p.edit)).collect()
}

impl ProposalQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty queue for when the document is replaced. Proposal numbers continue (so that they are not
    /// confused with proposals for the previous document).
    pub fn for_next_document(&self) -> Self {
        Self { next: self.next, ..Self::default() }
    }

    pub fn proposals(&self) -> &[Proposal] {
        &self.items
    }

    pub fn get(&self, id: &str) -> Option<&Proposal> {
        self.items.iter().find(|p| p.id == id)
    }

    /// The proposals shown in the list (except closed ones).
    pub fn shown(&self) -> impl DoubleEndedIterator<Item = &Proposal> {
        self.items.iter().filter(|p| !self.closed.contains(&p.id))
    }

    /// Closes finished proposals from the list. Those with changes waiting for approval are not closed. The
    /// text does not change. All finished ones if `id` is `None`. Those with points not checked can only be
    /// closed one by one, so that they are not overlooked.
    pub fn close(&mut self, id: Option<&str>) {
        let done = self.items.iter().filter(|p| id.map_or_else(|| p.is_done(), |id| id == p.id && !p.is_waiting()));
        self.closed.extend(done.map(|p| p.id.clone()));
    }

    /// Number of proposals with changes waiting to be accepted or rejected. Points to check are not counted.
    pub fn pending_count(&self) -> usize {
        self.items.iter().filter(|p| p.is_waiting()).count()
    }

    /// The list has something that still needs to be looked at (changes waiting for approval, or points not
    /// checked).
    pub fn wants_attention(&self) -> bool {
        self.shown().any(|p| !p.is_done())
    }

    /// Attaches points to check to the proposal `id`. Without `id`, makes a proposal with only them.
    #[allow(clippy::too_many_arguments)]
    pub fn add_notes(
        &mut self,
        doc: &Document,
        policy: AiPolicy,
        client: &str,
        id: Option<&str>,
        base_rev: u64,
        summary: &str,
        notes: Vec<(Option<BlockId>, String)>,
    ) -> Result<String, ProposeError> {
        if policy == AiPolicy::ReadOnly {
            return Err(ProposeError::ReadOnly);
        }
        if base_rev > doc.rev() {
            return Err(ProposeError::OtherDocument);
        }
        let clean = |(target, s): (Option<BlockId>, String)| {
            let s: String = s.trim().chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
            let g = text::graphemes(&s);
            let text = if g.len() > NOTE_MAX_CHARS { format!("{}…", g[..NOTE_MAX_CHARS].concat()) } else { s };
            // Even if the paragraph is not found, pass on what is written
            (!text.is_empty()).then(|| Note { target: target.filter(|t| doc.block(t).is_some()), text, done: false })
        };
        let notes: Vec<Note> = notes.into_iter().filter_map(clean).take(NOTES_MAX).collect();
        if notes.is_empty() {
            return Err(ProposeError::NoEdits);
        }
        if let Some(p) = id.and_then(|id| self.items.iter_mut().find(|p| p.id == id)) {
            p.notes.extend(notes);
            return Ok(p.id.clone());
        }
        self.next += 1;
        let id = format!("pr_{}", self.next);
        let (client, summary) = (client.to_string(), summary.to_string());
        self.items.push(Proposal { id: id.clone(), client, summary, reason: String::new(), base_rev, edits: Vec::new(), notes, comment: None });
        Ok(id)
    }

    /// A person has checked it.
    pub fn check_note(&mut self, id: &str, which: usize) {
        if let Some(n) = self.items.iter_mut().find(|p| p.id == id).and_then(|p| p.notes.get_mut(which)) {
            n.done = true;
        }
    }

    /// Checks and registers a proposal. Refuses it if the target is missing, protected, or changed after it
    /// was read.
    #[allow(clippy::too_many_arguments)]
    pub fn submit(
        &mut self,
        doc: &Document,
        policy: AiPolicy,
        client: &str,
        base_rev: u64,
        edits: Vec<Edit>,
        summary: &str,
        reason: &str,
    ) -> Result<String, ProposeError> {
        if policy == AiPolicy::ReadOnly {
            return Err(ProposeError::ReadOnly);
        }
        if edits.is_empty() {
            return Err(ProposeError::NoEdits);
        }
        // A reopened document starts at rev 0. A larger rev belongs to the document opened before
        if base_rev > doc.rev() {
            return Err(ProposeError::OtherDocument);
        }
        // A page break can be proposed together with a rewrite of the text, so overlaps are checked
        // separately
        let mut seen = HashSet::new();
        let mut items = Vec::with_capacity(edits.len());
        for e in edits {
            items.push(checked(doc, base_rev, e, &mut seen)?);
        }
        self.next += 1;
        let id = format!("pr_{}", self.next);
        self.items.push(Proposal {
            id: id.clone(),
            client: client.to_string(),
            summary: summary.to_string(),
            reason: reason.to_string(),
            base_rev,
            edits: items,
            notes: Vec::new(),
            comment: None,
        });
        Ok(id)
    }

    /// Takes a proposal according to the permission. With automatic approval it goes into the document at
    /// once (unless the deletion is large).
    #[allow(clippy::too_many_arguments)]
    pub fn propose(
        &mut self,
        session: &mut Session,
        policy: AiPolicy,
        guard: DeleteGuard,
        client: &str,
        base_rev: u64,
        edits: Vec<Edit>,
        summary: &str,
        reason: &str,
        now_ms: u64,
    ) -> Result<Submitted, ProposeError> {
        let id = self.submit(session.doc(), policy, client, base_rev, edits, summary, reason)?;
        if policy != AiPolicy::Auto {
            return Ok(Submitted::Pending(id));
        }
        self.deleted.retain(|(at, _)| now_ms.saturating_sub(*at) < DELETE_WINDOW_MS);
        let recent = self.deleted.iter().map(|d| d.1).sum();
        if self.needs_confirmation(session.doc(), &id, guard, recent) {
            return Ok(Submitted::NeedsConfirmation(id));
        }
        let n = self.get(&id).map_or(0, deleted_chars);
        match self.accept(session, &id, None, now_ms) {
            Ok(()) => {
                if n > 0 {
                    self.deleted.push((now_ms, n));
                }
                Ok(Submitted::Applied(id))
            }
            // If it cannot be applied, leave it pending (a person looks and decides)
            Err(_) => Ok(Submitted::Pending(id)),
        }
    }

    /// Accepts changes and puts them into the document (all pending ones of the set if `which` is `None`).
    /// Undo reverts it.
    pub fn accept(
        &mut self,
        session: &mut Session,
        id: &str,
        which: Option<usize>,
        now_ms: u64,
    ) -> Result<(), ModelError> {
        let before = self.snapshot();
        self.accept_inner(session, id, which, now_ms, before)
    }

    fn accept_inner(
        &mut self,
        session: &mut Session,
        id: &str,
        which: Option<usize>,
        now_ms: u64,
        before: Vec<(String, usize, EditSnap)>,
    ) -> Result<(), ModelError> {
        let (tx, done, added) = self.plan(session.doc(), id, which)?;
        if done.is_empty() {
            return Ok(());
        }
        // An approval that does not change the text makes no transaction. Do not rewrite the record of the
        // transaction before it
        let made = !tx.ops.is_empty();
        session.break_coalescing();
        session.commit(tx, Coalesce::Never, now_ms)?;
        self.mark_accepted(id, &done);
        let rev = session.doc().rev();
        if let Some(p) = self.items.iter_mut().find(|p| p.id == id) {
            for (i, last) in added {
                p.edits[i].added = Some((last, vec![rev]));
            }
        }
        if made {
            self.record(session.last_seq(), before);
        }
        self.refresh(session.doc());
        Ok(())
    }

    /// Accepts with text edited by a person. Undoing it goes back to the unedited AI text waiting for
    /// approval.
    pub fn accept_amended(
        &mut self,
        session: &mut Session,
        id: &str,
        which: usize,
        text: &str,
        now_ms: u64,
    ) -> Result<(), ModelError> {
        let before = self.snapshot();
        if !self.amend(id, which, text) {
            return Err(ModelError::Invalid("この変更はもう直せません".into()));
        }
        let r = self.accept_inner(session, id, Some(which), now_ms, before.clone());
        if r.is_err() {
            // If it could not be applied, go back to before the edit
            self.restore(before, session.doc().rev());
        }
        r
    }

    /// Call after an undo of the document ([`Session::undo`]). Restores the states of the changes accepted or
    /// reverted in that transaction to before it. True if a state changed.
    pub fn undone(&mut self, seq: u64, doc: &Document) -> bool {
        let Some(m) = self.marks.iter().find(|m| m.seq == seq) else { return false };
        let back: Vec<_> = m.changes.iter().map(|(id, i, before, _)| (id.clone(), *i, before.clone())).collect();
        self.restore(back, doc.rev());
        self.refresh(doc);
        true
    }

    /// Call after a redo of the document ([`Session::redo`]). Restores the states of the changes accepted or
    /// reverted in that transaction to after it. True if a state changed.
    pub fn redone(&mut self, seq: u64, doc: &Document) -> bool {
        let Some(m) = self.marks.iter().find(|m| m.seq == seq) else { return false };
        let fwd: Vec<_> = m.changes.iter().map(|(id, i, _, after)| (id.clone(), *i, after.clone())).collect();
        self.restore(fwd, doc.rev());
        self.refresh(doc);
        true
    }

    fn snapshot(&self) -> Vec<(String, usize, EditSnap)> {
        self.items
            .iter()
            .flat_map(|p| {
                p.edits.iter().enumerate().map(|(i, e)| {
                    (
                        p.id.clone(),
                        i,
                        EditSnap { state: e.state.clone(), text: e.edit.text.clone(), original_text: e.original_text.clone() },
                    )
                })
            })
            .collect()
    }

    fn restore(&mut self, snaps: impl IntoIterator<Item = (String, usize, EditSnap)>, rev: u64) {
        for (id, i, s) in snaps {
            // Those changed by undo or redo are shown again
            self.closed.remove(&id);
            if let Some(e) = self.items.iter_mut().find(|p| p.id == id).and_then(|p| p.edits.get_mut(i)) {
                e.set_state(s.state, rev);
                e.edit.text = s.text;
                e.original_text = s.original_text;
            }
        }
    }

    /// Remembers the changes that changed in transaction `seq`, before and after.
    fn record(&mut self, seq: Option<u64>, before: Vec<(String, usize, EditSnap)>) {
        let Some(seq) = seq else { return };
        let after = self.snapshot();
        let changes: Vec<_> = before
            .into_iter()
            .zip(after)
            .filter(|((_, _, b), (_, _, a))| a != b)
            .map(|((id, i, b), (_, _, a))| (id, i, b, a))
            .collect();
        if changes.is_empty() {
            return;
        }
        self.marks.retain(|m| m.seq != seq);
        self.marks.push(Mark { seq, changes });
        if self.marks.len() > MARKS_LIMIT {
            self.marks.remove(0);
        }
    }

    /// Marks all pending changes as stale (when the whole document was replaced).
    pub fn expire_all(&mut self) {
        for e in self.items.iter_mut().flat_map(|p| &mut p.edits) {
            if e.state == EditState::Pending {
                e.state = EditState::Stale;
            }
        }
        self.marks.clear();
    }

    /// Call after the document changed. Marks pending changes whose target changed or disappeared as stale.
    /// True if a state changed.
    pub fn refresh(&mut self, doc: &Document) -> bool {
        let mut changed = false;
        for p in &mut self.items {
            for e in &mut p.edits {
                if e.state != EditState::Pending {
                    continue;
                }
                if e.edit.kind == EditKind::Title {
                    // The title was set again after the proposal. While it follows the file name, a change of
                    // name does not make it stale
                    if !doc.meta.title_from_file && doc.meta.title != e.base_text {
                        e.state = EditState::Stale;
                        changed = true;
                    }
                    continue;
                }
                if e.edit.kind == EditKind::PageBreak {
                    // The paragraph is gone or has become the first of the document, or it is already as
                    // wanted
                    let at = e.edit.target.as_ref().and_then(|t| doc.index_of(t)).filter(|i| *i > 0 && doc.page_break_owner(*i) == *i);
                    if at.is_none_or(|i| doc.page_break_at(i) == e.edit.page_break) {
                        e.state = EditState::Stale;
                        changed = true;
                    }
                    continue;
                }
                let block = e.edit.target.as_ref().and_then(|t| doc.block(t));
                let gone = block.is_none();
                // If the text is the same as when proposed, it is not stale even if there were changes in
                // between (such as one reverted by undo)
                let moved = e.edit.kind != EditKind::InsertAfter
                    && block.is_some_and(|b| b.source() != e.base_text || !same_kind(b.kind(), e.base_kind));
                if gone || moved {
                    e.state = EditState::Stale;
                    changed = true;
                }
            }
        }
        changed
    }

    /// Accepts changes of a proposal and returns the transaction that puts them into the document (all
    /// pending ones of the set if `which` is `None`). After applying the transaction, call
    /// [`ProposalQueue::mark_accepted`].
    pub fn accept_tx(
        &self,
        doc: &Document,
        id: &str,
        which: Option<usize>,
    ) -> Result<(Transaction, Vec<usize>), ModelError> {
        self.plan(doc, id, which).map(|(tx, done, _)| (tx, done))
    }

    /// Among what changes approved earlier (including `made` in the same transaction) added after `target`,
    /// the last block that comes before the `i`-th change of proposal `id`. What was already in the document
    /// when the AI that made the proposal read it does not count (the AI chose the place knowing it).
    fn added_before(&self, doc: &Document, id: &str, i: usize, target: &BlockId, made: &[(usize, BlockId)]) -> Option<BlockId> {
        let at = self.items.iter().position(|p| p.id == id)?;
        let base = self.items[at].base_rev;
        // What is added after a cell goes after the table, so the place is the same whichever cell of the
        // table is pointed to
        let at_target = doc.index_of(target)?;
        let table = table_range(doc.blocks(), at_target);
        let from = table.as_ref().map_or(at_target, |r| r.end - 1);
        let same = |t: &BlockId| t == target || table.as_ref().is_some_and(|r| doc.index_of(t).is_some_and(|n| r.contains(&n)));
        // Whether it was in the revision read by the AI that made the proposal (it came in more times than it
        // went out)
        let seen = |revs: &[u64]| revs.iter().filter(|r| **r <= base).count() % 2 == 1;
        let all = self.items.iter().enumerate().flat_map(|(p, x)| x.edits.iter().enumerate().map(move |(e, x)| (p, e, x)));
        all.filter_map(|(p, e, x)| {
            // Paragraphs added by a replacement with several lines continue the target itself. They always
            // come before additions
            let rank = (x.edit.kind == EditKind::InsertAfter).then_some((p, e));
            if rank.is_some_and(|r| r >= (at, i)) || !x.edit.target.as_ref().is_some_and(same) {
                return None;
            }
            let last = match made.iter().find(|m| p == at && m.0 == e) {
                Some(m) => &m.1,
                None => &x.added.as_ref().filter(|a| x.state == EditState::Accepted && !seen(&a.1))?.0,
            };
            doc.index_of(last).filter(|n| *n > from).map(|n| ((rank, n), last))
        })
        .max_by_key(|a| a.0)
        .map(|a| a.1.clone())
    }

    /// The transaction of the changes to approve, the numbers of the changes, and the last block of each
    /// change that added something after a block.
    #[allow(clippy::type_complexity)]
    fn plan(&self, doc: &Document, id: &str, which: Option<usize>) -> Result<(Transaction, Vec<usize>, Vec<(usize, BlockId)>), ModelError> {
        let p = self
            .get(id)
            .ok_or_else(|| ModelError::Invalid(format!("提案 {id} がない")))?;
        let mut tx = Transaction::new(Origin::Ai {
            client: p.client.clone(),
            request_id: p.id.clone(),
        });
        let todo = |i: usize, e: &ProposedEdit| which.is_none_or(|w| w == i) && e.state == EditState::Pending;
        let mut done: Vec<usize> = p.edits.iter().enumerate().filter(|(i, e)| todo(*i, e)).map(|(i, _)| i).collect();
        // Do deletions last (so that the same set may contain a change that adds after a deleted paragraph)
        done.sort_by_key(|&i| (p.edits[i].edit.kind == EditKind::Delete, i));
        // Build the next Ops while applying the changes one by one to a copy (since an earlier change alters
        // the neighboring blocks)
        let mut scratch = doc.clone();
        let mut added = Vec::new();
        for &i in &done {
            let e = &p.edits[i].edit;
            let tail = e.target.as_ref().filter(|_| e.kind == EditKind::InsertAfter).and_then(|t| self.added_before(&scratch, id, i, t, &added));
            let ops = ops_for_edit(&mut scratch, e, tail.as_ref())?;
            added.extend(last_inserted(&ops).map(|last| (i, last)));
            tx.ops.extend(ops.iter().cloned());
            scratch.apply(Transaction { ops, ..Transaction::new(Origin::System) })?;
        }
        done.sort_unstable();
        Ok((tx, done, added))
    }

    /// Replaces the text of a pending change with what a person edited (it is accepted after this). The text
    /// by the AI is kept.
    pub fn amend(&mut self, id: &str, which: usize, text: &str) -> bool {
        let Some(e) = self
            .items
            .iter_mut()
            .find(|p| p.id == id)
            .and_then(|p| p.edits.get_mut(which))
        else {
            return false;
        };
        if e.state != EditState::Pending || matches!(e.edit.kind, EditKind::Delete | EditKind::PageBreak) {
            return false;
        }
        if e.original_text.is_none() {
            e.original_text = Some(std::mem::take(&mut e.edit.text));
        }
        e.edit.text = text.replace("\r\n", "\n");
        true
    }

    /// Rolls back changes that were accepted into the document (if `id` is `None`, all changes of the AI
    /// except those closed from the list). Rolling back is also one transaction, and can be undone with Undo.
    pub fn revert(
        &mut self,
        session: &mut Session,
        id: Option<&str>,
        now_ms: u64,
    ) -> Result<(), pw_model::RevertError> {
        let before = self.snapshot();
        let closed = &self.closed;
        session.revert_where(
            |o| matches!(o, Origin::Ai { request_id, .. } if id.map_or_else(|| !closed.contains(request_id), |id| id == request_id)),
            now_ms,
        )?;
        // Mark as reverted only the changes accepted in transactions that were actually reverted (those
        // dropped from the undo history were not)
        let mut back: Vec<(String, usize)> = Vec::new();
        for m in self.marks.iter().filter(|m| session.last_reverts().contains(&m.seq)) {
            let accepted = m.changes.iter().filter(|(_, _, _, after)| after.state == EditState::Accepted);
            back.extend(accepted.map(|(id, i, _, _)| (id.clone(), *i)));
        }
        for (id, i) in back {
            if let Some(e) = self.items.iter_mut().find(|p| p.id == id).and_then(|p| p.edits.get_mut(i))
                && e.state == EditState::Accepted
            {
                e.set_state(EditState::Reverted, session.doc().rev());
            }
        }
        self.record(session.last_seq(), before);
        self.refresh(session.doc());
        Ok(())
    }

    pub fn mark_accepted(&mut self, id: &str, edits: &[usize]) {
        self.set_state(id, edits, EditState::Accepted);
    }

    /// Rejects changes (all pending ones of the set if `which` is `None`).
    pub fn reject(&mut self, id: &str, which: Option<usize>, comment: Option<String>) {
        if let Some(p) = self.items.iter_mut().find(|p| p.id == id) {
            for (i, e) in p.edits.iter_mut().enumerate() {
                if which.is_none_or(|w| w == i) && e.state == EditState::Pending {
                    e.state = EditState::Rejected;
                }
            }
            if comment.is_some() {
                p.comment = comment;
            }
        }
    }

    fn set_state(&mut self, id: &str, edits: &[usize], s: EditState) {
        if let Some(p) = self.items.iter_mut().find(|p| p.id == id) {
            for &i in edits {
                if let Some(e) = p.edits.get_mut(i) {
                    e.state = s.clone();
                }
            }
        }
    }

    /// Whether a person must confirm even with automatic approval (the deleted characters exceed the
    /// thresholds for share of the document or character count). `recent` is the number of characters deleted
    /// by automatic approval a short while ago.
    fn needs_confirmation(&self, doc: &Document, id: &str, guard: DeleteGuard, recent: usize) -> bool {
        let n = self.get(id).map_or(0, deleted_chars);
        if n == 0 {
            return false;
        }
        let total = doc.blocks().iter().map(|b| b.len()).sum::<usize>() + recent;
        let deleted = n + recent;
        deleted > guard.chars || (total > 0 && deleted as f32 / total as f32 > guard.ratio)
    }
}

/// Number of characters a proposal deletes.
fn deleted_chars(p: &Proposal) -> usize {
    p.edits
        .iter()
        .map(|e| match e.edit.kind {
            EditKind::Delete => text::grapheme_len(&e.base_text),
            EditKind::Replace => {
                let (_, first, _) = split_replace(e.base_kind, &e.edit.text);
                text::grapheme_len(&e.base_text).saturating_sub(text::grapheme_len(first))
            }
            EditKind::InsertAfter | EditKind::Title | EditKind::PageBreak => 0,
        })
        .sum()
}

/// Splits the text of a replace into the 1st line that goes into the target block (kind and text) and the
/// remaining lines added after it as new blocks. The kind of the 1st line is decided by its line mark, just
/// like the rest (in line with the tool description, and with read_range returning headings with `# `). If
/// the target (kind `base`) is a table cell, marks are not read, and the text becomes characters and
/// paragraphs in the cell. If it is a picture, the text becomes its description.
pub fn split_replace(base: BlockKind, text: &str) -> (BlockKind, &str, std::str::Split<'_, char>) {
    let mut lines = text.split('\n');
    let line = lines.next().unwrap_or("");
    let (kind, first) = if base.cell().is_some() || base == BlockKind::Picture { (base, line) } else { parse_line(line) };
    (kind, first, lines)
}

/// Takes the kind of block and the text from the line mark (`# heading`, `- item`, `1. item`).
///
/// A `\` at the start of a line keeps the following characters from being read as a mark (for paragraphs
/// whose text starts with the same characters as a mark; `format_line` adds it). Only when what follows `\`
/// reads as a mark (or as the same escaping `\`) does it count as an escape; then `\` is removed and the line
/// becomes a paragraph. Any other `\` stays as a character (so that a `\` written by an AI unaware of the
/// escape does not lose characters).
pub fn parse_line(line: &str) -> (BlockKind, &str) {
    if let Some(rest) = line.strip_prefix('\\')
        && needs_escape(rest)
    {
        return (BlockKind::Paragraph, rest);
    }
    parse_marks(line)
}

/// Whether the text of a paragraph, written as one line, would be read as something else (a heading or list
/// item) or as an escaping `\`.
pub fn needs_escape(text: &str) -> bool {
    parse_marks(text).0 != BlockKind::Paragraph || table_rule(text).is_some() || text.strip_prefix('\\').is_some_and(needs_escape)
}

/// Turns a block into one line shown to the AI (line mark + text). `parse_line` gives back the same kind and
/// text. When the text of a paragraph starts with the same characters as a mark, `\` is put in front, so that
/// it can be told from headings and list items.
pub fn format_line(kind: BlockKind, text: &str) -> String {
    match kind {
        BlockKind::Paragraph if needs_escape(text) => format!("\\{text}"),
        BlockKind::Paragraph => text.to_string(),
        BlockKind::Cell(_) | BlockKind::Picture | BlockKind::Toc(_) => text.to_string(),
        BlockKind::Heading(l) => format!("{} {text}", "#".repeat(l as usize)),
        BlockKind::ListItem { ordered, depth } => {
            format!("{}{}{text}", "  ".repeat(depth as usize), if ordered { "1. " } else { "- " })
        }
    }
}

/// Turns a sequence of lines into Ops that insert paragraph, heading, list and table blocks after `after`.
fn insert_lines(doc: &mut Document, mut after: BlockId, lines: &[&str], ops: &mut Vec<Op>) {
    let mut rest = lines;
    while let Some((line, tail)) = rest.split_first() {
        let table = if doc.mode == Mode::Yokogaki { read_table(rest) } else { None };
        let blocks = match table {
            Some((rows, header, used)) => {
                rest = &rest[used..];
                // Avoid clashing table numbers with tables not yet inserted in the same transaction too
                let pending = ops.iter().filter_map(|o| match o {
                    Op::InsertBlock { block, .. } => block.kind().cell().map(|c| c.table + 1),
                    _ => None,
                });
                let number = pending.max().unwrap_or(1).max(doc.next_table());
                let cols = rows.iter().map(Vec::len).max().unwrap_or(1);
                table_blocks(doc, number, &rows, cols, header)
                    .into_iter()
                    .map(|b| {
                        let (t, marks) = read_source(b.text());
                        Block::new(b.id.clone(), b.attrs.clone(), &t).with_marks(marks)
                    })
                    .collect()
            }
            None => {
                rest = tail;
                let (kind, t) = parse_line(line);
                let (t, marks) = read_source(t);
                vec![doc.new_block(BlockAttrs::new(kind), &t).with_marks(marks)]
            }
        };
        for block in blocks {
            let id = block.id.clone();
            ops.push(Op::InsertBlock { after: Some(after), block });
            after = id;
        }
    }
}

/// Upper limit on the size of a table the AI inserts (the same as pasting from the UI).
const TABLE_MAX: (usize, usize) = (1000, 20);

/// Reads a GFM table starting at the first line (rows, whether the 1st row is a heading, number of lines
/// used). If the separator line (`|---|---|`) is the 2nd line, the 1st row is a heading; if it is the 1st
/// line, the table has no heading. Without a separator line, or if too large, it is not made into a table.
pub fn read_table(lines: &[&str]) -> Option<(Vec<Vec<String>>, bool, usize)> {
    let row = |l: &str| l.trim().starts_with('|').then(|| table_cells(l));
    let header = table_rule(lines.first()?).is_none();
    let head = if header { Some(row(lines[0])?) } else { None };
    let cols = table_rule(lines.get(usize::from(header))?)?;
    if head.as_ref().is_some_and(|h| h.len() != cols) {
        return None;
    }
    let start = usize::from(header) + 1;
    let mut rows: Vec<Vec<String>> = head.into_iter().collect();
    rows.extend(lines[start..].iter().map_while(|l| row(l)));
    if rows.is_empty() || rows.len() > TABLE_MAX.0 || rows.iter().any(|r| r.len() > TABLE_MAX.1) {
        return None;
    }
    let used = start + rows.len() - usize::from(header);
    Some((rows, header, used))
}

/// The number of columns, if the line is a table separator.
fn table_rule(line: &str) -> Option<usize> {
    let line = line.trim();
    if !line.starts_with('|') {
        return None;
    }
    let cells = table_cells(line);
    let rule = |c: &String| {
        let c = c.trim_start_matches(':');
        let c = c.strip_suffix(':').unwrap_or(c);
        !c.is_empty() && c.chars().all(|c| c == '-')
    };
    cells.iter().all(rule).then_some(cells.len())
}

/// Splits one table line into cells. `\|` is the character `|`, `<br>` separates paragraphs within a cell.
fn table_cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut out = vec![String::new()];
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                chars.next();
                out.last_mut().expect("1 つ以上").push('|');
            }
            // There is no cell after the | at the end of a line
            '|' if chars.peek().is_some() => out.push(String::new()),
            '|' => {}
            c => out.last_mut().expect("1 つ以上").push(c),
        }
    }
    out.iter().map(|c| c.replace("<br/>", "<br>").split("<br>").map(str::trim).collect::<Vec<_>>().join("\n")).collect()
}

/// Reads only the line mark (does not look at the escaping `\`).
fn parse_marks(line: &str) -> (BlockKind, &str) {
    let hashes = line.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
        return (BlockKind::Heading(hashes as u8), line[hashes + 1..].trim_start());
    }
    let indent = line.chars().take_while(|&c| c == ' ').count();
    let depth = (indent / 2).min(7) as u8;
    let rest = &line[indent..];
    if let Some(t) = rest.strip_prefix("- ").or_else(|| rest.strip_prefix("・")) {
        return (
            BlockKind::ListItem {
                ordered: false,
                depth,
            },
            t,
        );
    }
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && rest[digits..].starts_with(". ") {
        return (
            BlockKind::ListItem {
                ordered: true,
                depth,
            },
            &rest[digits + 2..],
        );
    }
    (BlockKind::Paragraph, line)
}

/// Whether all the math and footnotes written there can be read.
pub(crate) fn check_formulas(text: &str) -> Result<(), ProposeError> {
    // A footnote with a line break inside is refused too, as unreadable
    if pw_model::has_bad_footnote(text) || text.split('\n').any(pw_model::has_bad_footnote) {
        return Err(ProposeError::BadFootnote);
    }
    for line in text.split('\n') {
        for m in read_source(line).1 {
            if let MarkKind::Math { latex, .. } = &m.kind
                && let Err(e) = suushiki::parse(latex)
            {
                return Err(ProposeError::BadFormula(latex.clone(), format!("{:?} at byte {}", e.kind, e.at)));
            }
        }
    }
    Ok(())
}

/// Ops that replace the text of a block with `new`. Keeps the equal parts at the start and end and replaces
/// only the middle (preserves the marks of the equal parts). `content` is the math and furigana to apply to
/// `new`.
fn replace_text_ops(doc: &Document, id: &BlockId, new: &str, content: &[ContentMark], ops: &mut Vec<Op>) -> Result<(), ModelError> {
    let b = doc.block(id).ok_or_else(|| ModelError::NoBlock(id.clone()))?;
    let old_content: Vec<ContentMark> = b.marks().iter().filter(|m| m.kind.is_content()).cloned().collect();
    // Math is represented by the same character (U+FFFC), so compare its contents too
    let units = |s: &str, marks: &[ContentMark]| -> Vec<(String, Option<MarkKind>)> {
        text::graphemes(s)
            .into_iter()
            .enumerate()
            .map(|(i, g)| (g.to_string(), marks.iter().find(|m| m.kind.is_object() && m.range.contains(&i)).map(|m| m.kind.clone())))
            .collect()
    };
    let (old, new_units) = (units(b.text(), &old_content), units(new, content));
    let pre = old.iter().zip(&new_units).take_while(|(a, b)| a == b).count();
    let max_suf = old.len().min(new_units.len()) - pre;
    let suf = old.iter().rev().zip(new_units.iter().rev()).take(max_suf).take_while(|(a, b)| a == b).count();
    let start = ops.len();
    if old.len() - suf > pre {
        ops.push(doc.delete_text_op(id, pre..old.len() - suf)?);
    }
    let ins: String = new_units[pre..new_units.len() - suf].iter().map(|x| x.0.as_str()).collect();
    if !ins.is_empty() {
        // Inserted characters do not take over the marks of the preceding character (excluding links). Text
        // by the AI goes in as plain characters
        let n = text::grapheme_len(&ins);
        ops.push(Op::InsertText { block: id.clone(), at: pre, text: ins, marks: MarkSet::from_marks(content.iter().cloned()).slice(pre..pre + n) });
    }
    if old_content.is_empty() && content.is_empty() {
        return Ok(());
    }
    // Fix differences in the furigana of the characters that stay
    let mut now = b.clone();
    if ops.len() > start {
        let mut scratch = doc.clone();
        let mut tx = Transaction::new(Origin::System);
        tx.ops = ops[start..].to_vec();
        scratch.apply(tx)?;
        now = scratch.block(id).ok_or_else(|| ModelError::NoBlock(id.clone()))?.clone();
    }
    let want = MarkSet::from_marks(content.iter().cloned());
    let mut kinds: Vec<MarkKind> = now.marks().iter().chain(want.iter()).map(|m| m.kind.clone()).filter(MarkKind::is_content).collect();
    kinds.sort();
    kinds.dedup();
    for kind in kinds {
        let (before, after) = (now.marks().ranges_of(&kind), want.ranges_of(&kind));
        if before != after {
            ops.push(Op::SetMarks { block: id.clone(), kind, before, after });
        }
    }
    Ok(())
}

/// Whether the kind of the paragraph is the same. A table cell counts as the same if only its numbers changed
/// because rows or columns were added.
fn same_kind(a: BlockKind, b: BlockKind) -> bool {
    a == b || (a.cell().is_some() && b.cell().is_some())
}

/// Turns one change into Ops. `doc` is a copy with the earlier changes of the set already applied. `tail` is
/// the last block already added after the target.
fn ops_for_edit(doc: &mut Document, e: &Edit, tail: Option<&BlockId>) -> Result<Vec<Op>, ModelError> {
    let mut out = Vec::new();
    let ops = &mut out;
    if e.kind == EditKind::Title {
        // A title edited by a person is normalized to one line here too
        let title = clean_title(&e.text).ok_or_else(|| ModelError::Invalid("題名が空か、長すぎる".into()))?;
        ops.push(doc.set_title_op(&title));
        return Ok(out);
    }
    let target = e.target.as_ref().ok_or_else(|| ModelError::Invalid("対象のブロックがない".into()))?;
    let b = doc
        .block(target)
        .ok_or_else(|| ModelError::NoBlock(target.clone()))?
        .clone();
    if e.kind == EditKind::PageBreak {
        ops.extend(doc.set_page_break_op(target, e.page_break)?);
        return Ok(out);
    }
    if b.kind().toc().is_some() && e.kind != EditKind::InsertAfter {
        return Err(ModelError::Invalid("AI は目次を変えられない".into()));
    }
    // Pictures only accept rewriting of the description
    if let Some(p) = b.picture().filter(|_| e.kind != EditKind::InsertAfter) {
        if e.kind == EditKind::Delete {
            return Err(ModelError::Invalid("AI は画像を消せない".into()));
        }
        let picture = Some(p.with_alt(&e.text));
        ops.push(doc.set_attrs_op(target, BlockAttrs { picture, ..b.attrs.clone() })?);
        return Ok(out);
    }
    match e.kind {
        EditKind::Title | EditKind::PageBreak => {}
        EditKind::Delete => {
            // For the first paragraph of a cell, delete only its contents to keep the shape of the table
            let i = doc.index_of(target).expect("上で確かめた");
            let first = b.kind().cell().is_some_and(|c| {
                let prev = i.checked_sub(1).and_then(|j| doc.blocks()[j].kind().cell());
                prev.is_none_or(|p| !p.same_cell(c))
            });
            if !first {
                ops.push(doc.delete_block_op(target)?);
                doc.keep_page_breaks(ops)?;
            } else if !b.is_empty() {
                ops.push(doc.delete_text_op(target, 0..b.len())?);
            }
        }
        EditKind::Replace => {
            let (kind, first, lines) = split_replace(b.attrs.kind, &e.text);
            if kind != b.attrs.kind {
                ops.push(doc.set_attrs_op(target, BlockAttrs { kind, ..b.attrs.clone() })?);
            }
            let (first, content) = read_source(first);
            replace_text_ops(doc, target, &first, &content, ops)?;
            let mut after = target.clone();
            if let BlockKind::Cell(_) = kind {
                // A new paragraph in the cell
                for line in lines {
                    let (t, marks) = read_source(line);
                    let nb = doc.new_block(BlockAttrs::new(kind), &t).with_marks(marks);
                    let id = nb.id.clone();
                    ops.push(Op::InsertBlock { after: Some(after), block: nb });
                    after = id;
                }
            } else {
                insert_lines(doc, after, &lines.collect::<Vec<_>>(), ops);
            }
        }
        EditKind::InsertAfter => {
            // If something was added earlier after the same target, go after that. Do not insert after a
            // table cell; insert after its table
            let at = tail.unwrap_or(target);
            let i = doc.index_of(at).expect("上で確かめた");
            let last = table_range(doc.blocks(), i).map_or(i, |r| r.end - 1);
            let after = doc.blocks()[last].id.clone();
            insert_lines(doc, after, &e.text.split('\n').collect::<Vec<_>>(), ops);
            if let Some(Op::InsertBlock { block, .. }) = ops.first_mut().filter(|_| e.page_break) {
                block.attrs.break_before = true;
            }
        }
    }
    Ok(out)
}

fn last_inserted(ops: &[Op]) -> Option<BlockId> {
    ops.iter().rev().find_map(|o| match o {
        Op::InsertBlock { block, .. } => Some(block.id.clone()),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_model::IdGen;

    fn doc(paras: &[&str]) -> Document {
        let mut d = Document::with_id_gen(IdGen::fixed(1));
        let first = d.blocks()[0].id.clone();
        let mut ops = vec![d.insert_text_op(&first, 0, paras[0], &[])];
        let mut after = first;
        for p in &paras[1..] {
            let b = d.new_block(BlockAttrs::new(BlockKind::Paragraph), p);
            let id = b.id.clone();
            ops.push(Op::InsertBlock {
                after: Some(after),
                block: b,
            });
            after = id;
        }
        d.apply(Transaction {
            ops,
            ..Transaction::user()
        })
        .unwrap();
        d
    }

    fn id(d: &Document, i: usize) -> BlockId {
        d.blocks()[i].id.clone()
    }

    fn edit(target: BlockId, kind: EditKind, text: &str) -> Edit {
        Edit::block(target, kind, text)
    }

    /// Page break proposals: adding, removing, handing over from a paragraph that goes away, and forms that
    /// are refused.
    #[test]
    fn page_break_proposals() {
        let mut s = Session::new(doc(&["一", "二", "三"]));
        let ids: Vec<BlockId> = s.doc().blocks().iter().map(|b| b.id.clone()).collect();
        let mut q = ProposalQueue::new();
        let go = |q: &mut ProposalQueue, s: &mut Session, p: AiPolicy, e: Vec<Edit>| {
            let rev = s.doc().rev();
            q.propose(s, p, DeleteGuard { ratio: 1.0, chars: 100 }, "c#1", rev, e, "", "", 0)
        };
        let breaks = |s: &Session| (0..s.doc().blocks().len()).filter(|i| s.doc().page_break_at(*i)).collect::<Vec<_>>();
        let (auto, wait) = (AiPolicy::Auto, AiPolicy::Approval);
        let first = Err(ProposeError::FirstBlock(ids[0].clone()));
        assert_eq!(go(&mut q, &mut s, auto, vec![Edit::page_break(ids[0].clone(), true)]), first);
        assert_eq!(go(&mut q, &mut s, auto, vec![Edit::page_break(ids[1].clone(), false)]), Err(ProposeError::PageBreakIsSo(ids[1].clone(), false)));
        assert_eq!(go(&mut q, &mut s, auto, vec![edit(ids[1].clone(), EditKind::Replace, "<page-break>二")]), Err(ProposeError::PageBreakTag));
        // Can be proposed together with a rewrite of the text
        let both = vec![edit(ids[1].clone(), EditKind::Replace, "弐"), Edit::page_break(ids[1].clone(), true)];
        let id = go(&mut q, &mut s, wait, both).unwrap().id().to_string();
        assert!(!q.amend(&id, 1, "x"), "直して承認はできない");
        q.accept(&mut s, &id, Some(1), 0).unwrap();
        assert_eq!(breaks(&s), [1]);
        assert_eq!(q.get(&id).unwrap().edits[0].state, EditState::Pending, "字の提案は古くならない");
        s.undo().unwrap();
        assert_eq!(breaks(&s), [] as [usize; 0]);
        // If a person did the same thing first, it is no longer needed
        let id = go(&mut q, &mut s, wait, vec![Edit::page_break(ids[2].clone(), true)]).unwrap().id().to_string();
        let op = s.doc().set_page_break_op(&ids[2], true).unwrap().unwrap();
        s.commit(Transaction { ops: vec![op], ..Transaction::user() }, Coalesce::Never, 0).unwrap();
        q.refresh(s.doc());
        assert_eq!(q.get(&id).unwrap().status(), ProposalStatus::Stale);
        // The page break of a deleted paragraph goes to the next, and a replacement does not change it
        go(&mut q, &mut s, auto, vec![Edit { page_break: true, ..edit(ids[2].clone(), EditKind::InsertAfter, "四\n五") }]).unwrap();
        assert_eq!(breaks(&s), [2, 3]);
        go(&mut q, &mut s, auto, vec![edit(ids[2].clone(), EditKind::Replace, "参")]).unwrap();
        assert_eq!(breaks(&s), [2, 3]);
        go(&mut q, &mut s, auto, vec![edit(ids[2].clone(), EditKind::Delete, "")]).unwrap();
        assert_eq!(breaks(&s), [2]);
        let last = s.doc().blocks()[2].id.clone();
        go(&mut q, &mut s, auto, vec![Edit::page_break(last, false)]).unwrap();
        assert_eq!(breaks(&s), [] as [usize; 0]);
    }

    /// A title proposal: accepting applies it, and undoing goes back to pending. It goes stale if a person
    /// sets the title again.
    #[test]
    fn title_proposal_follows_policy_and_undo() {
        let mut s = Session::new(doc(&["本文"]));
        s.doc_for_ops().meta.title_from_file = true;
        let mut q = ProposalQueue::new();
        let go = |q: &mut ProposalQueue, s: &mut Session, p: AiPolicy, t: &str| {
            let rev = s.doc().rev();
            q.propose(s, p, DeleteGuard::default(), "c#1", rev, vec![Edit::title(t)], "", "", 0)
        };
        assert_eq!(go(&mut q, &mut s, AiPolicy::ReadOnly, "題"), Err(ProposeError::ReadOnly));
        assert_eq!(go(&mut q, &mut s, AiPolicy::Approval, " \n "), Err(ProposeError::BadTitle));
        assert_eq!(go(&mut q, &mut s, AiPolicy::Approval, &"長".repeat(201)), Err(ProposeError::BadTitle));
        let id = go(&mut q, &mut s, AiPolicy::Approval, " 春の\n記録 ").unwrap().id().to_string();
        assert_eq!(s.doc().meta.title, "");
        // While it follows the file name, a change of name by saving does not make it stale
        s.doc_for_ops().meta.title = "保存先".into();
        q.refresh(s.doc());
        assert_eq!(q.pending_count(), 1);
        q.accept(&mut s, &id, None, 0).unwrap();
        assert_eq!(s.doc().meta.title, "春の 記録");
        let r = s.undo().unwrap();
        q.undone(r.seq, s.doc());
        assert_eq!((s.doc().meta.title.as_str(), q.pending_count()), ("保存先", 1));
        s.doc_for_ops().meta.title = "人の題名".into();
        s.doc_for_ops().meta.title_from_file = false;
        q.refresh(s.doc());
        assert_eq!(q.get(&id).unwrap().status(), ProposalStatus::Stale);
        // With automatic approval it goes in at once
        assert!(matches!(go(&mut q, &mut s, AiPolicy::Auto, "自動"), Ok(Submitted::Applied(_))));
        assert_eq!(s.doc().meta.title, "自動");
    }

    #[test]
    fn submit_accept_replace_keeps_unchanged_marks() {
        let mut d = doc(&["今日は晴れです。", "二段落目"]);
        let a = id(&d, 0);
        // Make 「今日」 bold
        let op = d.set_mark_op(&a, 0..2, MarkKind::Bold, true).unwrap();
        d.apply(Transaction { ops: vec![op], ..Transaction::user() }).unwrap();
        let rev = d.rev();
        let mut q = ProposalQueue::new();
        let pid = q
            .submit(&d, AiPolicy::Approval, "claude#1", rev, vec![edit(a.clone(), EditKind::Replace, "今日は雨です。")], "天気", "事実に合わせる")
            .unwrap();
        assert_eq!(q.get(&pid).unwrap().status(), ProposalStatus::Pending);
        let (tx, done) = q.accept_tx(&d, &pid, None).unwrap();
        assert!(matches!(tx.origin, Origin::Ai { .. }));
        d.apply(tx).unwrap();
        q.mark_accepted(&pid, &done);
        assert_eq!(d.blocks()[0].text(), "今日は雨です。");
        assert_eq!(d.blocks()[0].marks().ranges_of(&MarkKind::Bold), vec![0..2]);
        assert_eq!(q.get(&pid).unwrap().status(), ProposalStatus::Accepted);
    }

    #[test]
    fn paragraph_that_looks_like_a_mark_is_escaped_and_read_back() {
        // A paragraph starting with the same characters as a mark can be told from a heading or list item in
        // the form given by read_range (format_line), and parse_line restores it
        let para = BlockKind::Paragraph;
        let cases = [
            "# 番号は 3 けた",
            "###### 深い",
            "- 引き算の印",
            "・りんご",
            "1. から始まる文",
            "  - 字下げした印",
            "\\# すでに打ち消しの形",
            "\\\\# 二重",
            "\\",
            "\\ふつうの字",
            "#ハッシュタグ",
            "1.5 倍",
            "普通の段落",
            "",
        ];
        for t in cases {
            let line = format_line(para, t);
            assert_eq!(parse_line(&line), (para, t), "{t:?} → {line:?}");
        }
        assert_eq!(format_line(para, "# 番号"), "\\# 番号");
        assert_eq!(format_line(para, "・りんご"), "\\・りんご");
        // Not added to paragraphs without mark characters (the form shown to the AI does not change)
        assert_eq!(format_line(para, "#ハッシュタグ"), "#ハッシュタグ");
        assert_eq!(format_line(para, "\\ふつうの字"), "\\ふつうの字");
        // Headings and list items keep their marks. Even if the text starts with mark characters, it comes
        // back as the text of the heading
        for kind in [
            BlockKind::Heading(1),
            BlockKind::Heading(3),
            BlockKind::ListItem { ordered: false, depth: 0 },
            BlockKind::ListItem { ordered: true, depth: 2 },
        ] {
            for t in ["見出し", "# 字", "- 字", "\\# 字"] {
                let line = format_line(kind, t);
                assert_eq!(parse_line(&line), (kind, t), "{kind:?} {t:?} → {line:?}");
            }
        }
        // A "\" written by an AI unaware of the escape stays as a character
        assert_eq!(parse_line("\\n は改行"), (para, "\\n は改行"));
    }

    #[test]
    fn escaped_replace_keeps_the_paragraph() {
        // When a paragraph whose text starts with "# " is edited and returned in the form given by read_range
        // (\# …), it stays a paragraph
        let mut d = doc(&["# 通しの確認", "本文"]);
        let (a, b) = (id(&d, 0), id(&d, 1));
        let mut q = ProposalQueue::new();
        let shown = format_line(BlockKind::Paragraph, d.blocks()[0].text());
        assert_eq!(shown, "\\# 通しの確認");
        let edits = vec![
            edit(a.clone(), EditKind::Replace, &format!("{shown}（再）")),
            edit(b.clone(), EditKind::InsertAfter, "\\- 印ではない\n- 箇条"),
        ];
        let pid = q.submit(&d, AiPolicy::Approval, "c", d.rev(), edits, "", "").unwrap();
        let mut sess = pw_model::Session::new(d);
        let (tx, done) = q.accept_tx(sess.doc_for_ops(), &pid, None).unwrap();
        sess.commit(tx, Coalesce::Never, 0).unwrap();
        q.mark_accepted(&pid, &done);
        d = sess.doc().clone();
        let got: Vec<(BlockKind, String)> = d.blocks().iter().map(|b| (b.kind(), b.text().to_string())).collect();
        assert_eq!(
            got,
            vec![
                (BlockKind::Paragraph, "# 通しの確認（再）".to_string()),
                (BlockKind::Paragraph, "本文".to_string()),
                (BlockKind::Paragraph, "- 印ではない".to_string()),
                (BlockKind::ListItem { ordered: false, depth: 0 }, "箇条".to_string()),
            ]
        );
    }

    #[test]
    fn replace_first_line_marks_set_the_kind() {
        // read_range returns headings with "# ". Editing and returning them in that form does not put "# "
        // into the text
        let mut d = doc(&["", "古い見出し", "箇条"]);
        let (a, b, c) = (id(&d, 0), id(&d, 1), id(&d, 2));
        let op = d.set_attrs_op(&b, BlockAttrs::new(BlockKind::Heading(2))).unwrap();
        d.apply(Transaction { ops: vec![op], ..Transaction::user() }).unwrap();
        let mut q = ProposalQueue::new();
        let edits = vec![
            edit(a.clone(), EditKind::Replace, "# 通しの確認\n本文"),
            edit(b.clone(), EditKind::Replace, "## 新しい見出し"),
            edit(c.clone(), EditKind::Replace, "普通の段落"),
        ];
        let pid = q.submit(&d, AiPolicy::Approval, "c", d.rev(), edits, "", "").unwrap();
        assert_eq!(q.get(&pid).unwrap().edits[0].base_kind, BlockKind::Paragraph);
        assert_eq!(q.get(&pid).unwrap().edits[1].base_kind, BlockKind::Heading(2));
        let mut sess = pw_model::Session::new(d);
        let (tx, done) = q.accept_tx(sess.doc_for_ops(), &pid, None).unwrap();
        sess.commit(tx, Coalesce::Never, 0).unwrap();
        q.mark_accepted(&pid, &done);
        let d = sess.doc();
        let got: Vec<(BlockKind, String)> = d.blocks().iter().map(|b| (b.kind(), b.text().to_string())).collect();
        assert_eq!(
            got,
            vec![
                (BlockKind::Heading(1), "通しの確認".to_string()),
                (BlockKind::Paragraph, "本文".to_string()),
                (BlockKind::Heading(2), "新しい見出し".to_string()),
                (BlockKind::Paragraph, "普通の段落".to_string()),
            ]
        );
        // The change of kind is in the same transaction and is reverted together
        sess.undo().unwrap();
        let d = sess.doc();
        let kinds: Vec<BlockKind> = d.blocks().iter().map(|b| b.kind()).collect();
        assert_eq!(kinds, vec![BlockKind::Paragraph, BlockKind::Heading(2), BlockKind::Paragraph]);
        assert_eq!(d.plain_text(), "\n古い見出し\n箇条");
    }

    fn state(q: &ProposalQueue, id: &str, i: usize) -> EditState {
        q.get(id).unwrap().edits[i].state.clone()
    }

    fn ask(q: &mut ProposalQueue, s: &mut Session, edits: Vec<Edit>) -> String {
        let rev = s.doc().rev();
        q.propose(s, AiPolicy::Approval, DeleteGuard::default(), "c", rev, edits, "", "", 0).unwrap().id().to_string()
    }

    /// Changes that add after the same paragraph end up in the order of the proposal, whatever the order in
    /// which they are approved one at a time. The same as approving them together.
    #[test]
    fn insertions_keep_their_order_one_by_one() {
        let orders = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
        for (replace, want) in [(false, "一\nあ\nい\nう\n二"), (true, "壱\n続き\nあ\nう\n二")] {
            for order in orders {
                for split in [false, true] {
                    let mut s = Session::new(doc(&["一", "二"]));
                    let a = id(s.doc(), 0);
                    let mid = if replace { edit(a.clone(), EditKind::Replace, "壱\n続き") } else { edit(a.clone(), EditKind::InsertAfter, "い") };
                    let edits = vec![edit(a.clone(), EditKind::InsertAfter, "あ"), mid, edit(a.clone(), EditKind::InsertAfter, "う")];
                    let mut q = ProposalQueue::new();
                    // Within one proposal, and across separate proposals
                    let at: Vec<(String, usize)> = if split {
                        edits.into_iter().map(|e| (ask(&mut q, &mut s, vec![e]), 0)).collect()
                    } else {
                        let p = ask(&mut q, &mut s, edits);
                        (0..3).map(|i| (p.clone(), i)).collect()
                    };
                    for i in order {
                        q.accept(&mut s, &at[i].0, Some(at[i].1), 0).unwrap();
                    }
                    assert_eq!(s.doc().plain_text(), want, "{order:?} {split}");
                    // The same after undo and redo
                    for _ in 0..3 {
                        let r = s.undo().unwrap();
                        q.undone(r.seq, s.doc());
                    }
                    assert_eq!(s.doc().plain_text(), "一\n二");
                    for i in order {
                        q.accept(&mut s, &at[i].0, Some(at[i].1), 0).unwrap();
                    }
                    assert_eq!(s.doc().plain_text(), want, "{order:?} {split}");
                }
            }
        }
        // A proposal made knowing what was already added goes right after the paragraph it points to
        let mut s = Session::new(doc(&["一", "二"]));
        let a = id(s.doc(), 0);
        let mut q = ProposalQueue::new();
        for t in ["後", "先"] {
            let p = ask(&mut q, &mut s, vec![edit(a.clone(), EditKind::InsertAfter, t)]);
            q.accept(&mut s, &p, None, 0).unwrap();
        }
        assert_eq!(s.doc().plain_text(), "一\n先\n後\n二");
    }

    /// Tries every combination of additions and replacements, orders of approval, points where the rest is
    /// approved together, and undos on the way. The result is always in the order of the proposal.
    #[test]
    fn insertions_keep_their_order_in_every_way_to_accept() {
        fn orders(n: usize) -> Vec<Vec<usize>> {
            if n == 0 {
                return vec![vec![]];
            }
            let less = orders(n - 1);
            less.iter().flat_map(|o| (0..n).map(move |at| { let mut o = o.clone(); o.insert(at, n - 1); o })).collect()
        }
        // Which change is a replacement (4 for none), whether they are in one proposal, and whether they
        // point to table cells
        for (replace, split, cell) in (0..5).flat_map(|r| [(r, false, false), (r, true, false), (4, false, true), (4, true, true)]) {
            let new = || {
                let mut s = Session::new(doc(&["一", "二"]));
                let a = id(s.doc(), 0);
                let mut targets = vec![a.clone(); 4];
                if cell {
                    let mut q = ProposalQueue::new();
                    let p = ask(&mut q, &mut s, vec![edit(a, EditKind::InsertAfter, "|い|ろ|\n|---|---|\n|は|に|")]);
                    q.accept(&mut s, &p, None, 0).unwrap();
                    targets = [2, 1, 4, 3].map(|i| id(s.doc(), i)).to_vec();
                }
                let mut q = ProposalQueue::new();
                let edits: Vec<Edit> = (0..4)
                    .map(|i| match i {
                        _ if i == replace => edit(targets[i].clone(), EditKind::Replace, "壱\n続き\n終わり"),
                        1 => edit(targets[i].clone(), EditKind::InsertAfter, "1a\n1b"),
                        _ => edit(targets[i].clone(), EditKind::InsertAfter, &i.to_string()),
                    })
                    .collect();
                let at: Vec<(String, usize)> = if split {
                    edits.into_iter().map(|e| (ask(&mut q, &mut s, vec![e]), 0)).collect()
                } else {
                    let p = ask(&mut q, &mut s, edits);
                    (0..4).map(|i| (p.clone(), i)).collect()
                };
                (s, q, at)
            };
            let first = if replace < 4 { "壱\n続き\n終わり" } else { "一" };
            let added: Vec<&str> = (0..4).filter(|i| *i != replace).map(|i| ["0", "1a\n1b", "2", "3"][i]).collect();
            let want = format!("{first}\n{}{}\n二", if cell { "い\nろ\nは\nに\n" } else { "" }, added.join("\n"));
            for order in orders(4) {
                // Approve `one` changes one at a time, then the rest together. At the `undo`-th change, undo
                // that one and redo it
                for (one, undo) in (0..=4).flat_map(|one| (0..=one).map(move |u| (one, u))) {
                    let (mut s, mut q, at) = new();
                    let back = |s: &mut Session, q: &mut ProposalQueue| {
                        let r = s.undo().unwrap();
                        q.undone(r.seq, s.doc());
                    };
                    for (n, &i) in order[..one].iter().enumerate() {
                        q.accept(&mut s, &at[i].0, Some(at[i].1), 0).unwrap();
                        if n + 1 == undo {
                            back(&mut s, &mut q);
                            if n % 2 == 0 {
                                let r = s.redo().unwrap();
                                q.redone(r.seq, s.doc());
                            } else if n > 0 {
                                // Undo two, then approve them again in the reverse order
                                back(&mut s, &mut q);
                                for i in [i, order[n - 1]] {
                                    q.accept(&mut s, &at[i].0, Some(at[i].1), 0).unwrap();
                                }
                            }
                        }
                    }
                    for (p, _) in &at {
                        q.accept(&mut s, p, None, 0).unwrap();
                    }
                    assert_eq!(s.doc().plain_text(), want, "{replace} {split} {cell} {order:?} {one} {undo}");
                }
            }
        }
    }

    fn step(s: &mut Session, q: &mut ProposalQueue, back: bool) {
        if back {
            let r = s.undo().unwrap();
            q.undone(r.seq, s.doc());
        } else {
            let r = s.redo().unwrap();
            q.redone(r.seq, s.doc());
        }
    }

    /// Proposals made while an approval is undone (or reverted) go after what was not in the document then.
    /// Proposals made after seeing it go right after the paragraph they point to.
    #[test]
    fn insertions_proposed_while_undone_keep_their_order() {
        let add = |q: &mut ProposalQueue, s: &mut Session, t: &str| {
            let a = id(s.doc(), 0);
            ask(q, s, vec![edit(a, EditKind::InsertAfter, t)])
        };
        for first in [[0, 1], [1, 0]] {
            for second in [[0, 1], [1, 0]] {
                // How many to undo, whether the two proposals are made during separate undos, whether they
                // are made after redoing and seeing the text, and whether `revert` takes the blocks out
                for (undo, apart, seen, revert) in [(0, false, false, false), (1, false, false, false), (2, false, false, false), (2, true, false, false), (2, false, true, false), (1, false, false, true), (1, true, false, true)] {
                    let mut s = Session::new(doc(&["一", "二"]));
                    let mut q = ProposalQueue::new();
                    let old = [add(&mut q, &mut s, "0\n0b"), add(&mut q, &mut s, "1")];
                    for i in first {
                        q.accept(&mut s, &old[i], None, 0).unwrap();
                    }
                    let out = |s: &mut Session, q: &mut ProposalQueue| match revert {
                        true => q.revert(s, None, 0).unwrap(),
                        false => (0..undo).for_each(|_| step(s, q, true)),
                    };
                    let again = |s: &mut Session, q: &mut ProposalQueue| (0..undo).for_each(|_| step(s, q, revert));
                    out(&mut s, &mut q);
                    if seen {
                        again(&mut s, &mut q);
                    }
                    let a = add(&mut q, &mut s, "2");
                    if apart {
                        again(&mut s, &mut q);
                        out(&mut s, &mut q);
                    }
                    let new = [a, add(&mut q, &mut s, "3")];
                    if !seen {
                        again(&mut s, &mut q);
                    }
                    for i in second {
                        q.accept(&mut s, &new[i], None, 0).unwrap();
                    }
                    let want = match (undo, first[1]) {
                        (0, _) => "一\n2\n3\n0\n0b\n1\n二",
                        _ if seen => "一\n2\n3\n0\n0b\n1\n二",
                        // The two proposals have seen 1, which was approved first
                        (1, 0) if !revert => "一\n0\n0b\n2\n3\n1\n二",
                        _ => "一\n0\n0b\n1\n2\n3\n二",
                    };
                    let case = format!("{first:?} {second:?} {undo} {apart} {seen} {revert}");
                    assert_eq!(s.doc().plain_text(), want, "{case}");
                    (0..2).for_each(|_| step(&mut s, &mut q, true));
                    (0..2).for_each(|_| step(&mut s, &mut q, false));
                    assert_eq!(s.doc().plain_text(), want, "{case}");
                }
            }
        }
    }

    /// Even if the same paragraph is replaced with several lines twice, an addition proposed earlier goes
    /// after all the paragraphs that were added.
    #[test]
    fn insertions_go_after_every_replacement() {
        for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            // The addition is approved before, between or after the two replacements. `undo` is how many of
            // the steps so far are undone and redone
            for (early, mid) in (0..=3).flat_map(|e| (e..=3).map(move |m| (e, m))) {
                for undo in 0..=2 {
                    let mut s = Session::new(doc(&["一", "二"]));
                    let a = id(s.doc(), 0);
                    let mut q = ProposalQueue::new();
                    let adds: Vec<String> = (0..3).map(|i| ask(&mut q, &mut s, vec![edit(a.clone(), EditKind::InsertAfter, &i.to_string())])).collect();
                    let go = |s: &mut Session, q: &mut ProposalQueue, n: std::ops::Range<usize>| order[n].iter().for_each(|i| q.accept(s, &adds[*i], None, 0).unwrap());
                    go(&mut s, &mut q, 0..early);
                    for (n, text) in ["壱\n続き", "弐\n次\n次の次"].into_iter().enumerate() {
                        let p = ask(&mut q, &mut s, vec![edit(a.clone(), EditKind::Replace, text)]);
                        q.accept(&mut s, &p, None, 0).unwrap();
                        if n == 0 {
                            go(&mut s, &mut q, early..mid);
                        }
                    }
                    (0..undo).for_each(|_| step(&mut s, &mut q, true));
                    (0..undo).for_each(|_| step(&mut s, &mut q, false));
                    go(&mut s, &mut q, mid..3);
                    assert_eq!(s.doc().plain_text(), "弐\n次\n次の次\n続き\n0\n1\n2\n二", "{order:?} {early} {mid} {undo}");
                }
            }
        }
    }

    /// An approval that does not change the text does not break the record of the one before it. After undo,
    /// the text and the state agree.
    #[test]
    fn accepting_no_change_leaves_the_record() {
        let mut s = Session::new(doc(&["一", "二"]));
        let (a, b) = (id(s.doc(), 0), id(s.doc(), 1));
        let mut q = ProposalQueue::new();
        let p = ask(&mut q, &mut s, vec![edit(a, EditKind::Replace, "壱"), edit(b, EditKind::Replace, "弐")]);
        q.accept(&mut s, &p, Some(0), 0).unwrap();
        q.accept_amended(&mut s, &p, 1, "二", 0).unwrap();
        assert_eq!(s.doc().plain_text(), "壱\n二");
        let r = s.undo().unwrap();
        q.undone(r.seq, s.doc());
        assert_eq!(s.doc().plain_text(), "一\n二");
        assert_eq!((state(&q, &p, 0), state(&q, &p, 1)), (EditState::Pending, EditState::Accepted));
        let r = s.redo().unwrap();
        q.redone(r.seq, s.doc());
        assert_eq!((s.doc().plain_text().as_str(), state(&q, &p, 0)), ("壱\n二", EditState::Accepted));
    }

    /// Even if there are characters that cannot be in the text, the positions of the formulas and footnotes
    /// after them are right.
    #[test]
    fn control_characters_do_not_move_what_follows() {
        let mut s = Session::new(doc(&["一", "二"]));
        let a = id(s.doc(), 0);
        let mut q = ProposalQueue::new();
        let p = ask(&mut q, &mut s, vec![edit(a.clone(), EditKind::Replace, "\u{1}あ\u{2}$x$う"), edit(a, EditKind::InsertAfter, "え\u{3}$y$お")]);
        q.accept(&mut s, &p, None, 0).unwrap();
        let got: Vec<String> = s.doc().blocks().iter().map(|b| b.source()).collect();
        assert_eq!(got, ["あ$x$う", "え$y$お", "二"]);
    }

    #[test]
    fn undo_and_redo_move_proposal_states_with_the_text() {
        // The states are restored along with the text
        let d = doc(&["今日は晴れです。", "二"]);
        let (a, b) = (id(&d, 0), id(&d, 1));
        let mut s = Session::new(d);
        let mut q = ProposalQueue::new();
        let rev = s.doc().rev();
        let p = q
            .propose(
                &mut s,
                AiPolicy::Approval,
                DeleteGuard::default(),
                "c",
                rev,
                vec![edit(a, EditKind::Replace, "今日は雨です。"), edit(b, EditKind::Replace, "弐")],
                "",
                "",
                0,
            )
            .unwrap();
        let pid = p.id().to_string();
        // Accept only the 1st → undo goes back to pending → redo makes it accepted
        q.accept(&mut s, &pid, Some(0), 10).unwrap();
        assert_eq!(state(&q, &pid, 0), EditState::Accepted);
        let r = s.undo().unwrap();
        assert!(q.undone(r.seq, s.doc()));
        assert_eq!(s.doc().plain_text(), "今日は晴れです。\n二");
        assert_eq!(state(&q, &pid, 0), EditState::Pending);
        assert_eq!(state(&q, &pid, 1), EditState::Pending);
        assert_eq!(q.get(&pid).unwrap().status(), ProposalStatus::Pending);
        let r = s.redo().unwrap();
        assert!(q.redone(r.seq, s.doc()));
        assert_eq!(state(&q, &pid, 0), EditState::Accepted);
        // Revert → undo goes back to accepted → redo makes it reverted
        q.revert(&mut s, Some(&pid), 20).unwrap();
        assert_eq!(state(&q, &pid, 0), EditState::Reverted);
        let r = s.undo().unwrap();
        q.undone(r.seq, s.doc());
        assert_eq!(s.doc().plain_text(), "今日は雨です。\n二");
        assert_eq!(state(&q, &pid, 0), EditState::Accepted);
        let r = s.redo().unwrap();
        q.redone(r.seq, s.doc());
        assert_eq!(state(&q, &pid, 0), EditState::Reverted);
        // A change that went back to pending can be accepted again
        let r = s.undo().unwrap();
        q.undone(r.seq, s.doc());
        let r = s.undo().unwrap();
        q.undone(r.seq, s.doc());
        assert_eq!(state(&q, &pid, 0), EditState::Pending);
        q.accept(&mut s, &pid, None, 30).unwrap();
        assert_eq!(s.doc().plain_text(), "今日は雨です。\n弐");
        assert_eq!(q.get(&pid).unwrap().status(), ProposalStatus::Accepted);
        // Undoing human input does not change the state of proposals
        let second = id(s.doc(), 1);
        let op = s.doc_for_ops().insert_text_op(&second, 1, "つ", &[]);
        s.commit(Transaction { ops: vec![op], ..Transaction::user() }, Coalesce::Never, 40).unwrap();
        let r = s.undo().unwrap();
        assert!(!q.undone(r.seq, s.doc()));
        assert_eq!(q.get(&pid).unwrap().status(), ProposalStatus::Accepted);
    }

    #[test]
    fn undo_amended_accept_restores_the_ai_text() {
        let d = doc(&["一"]);
        let a = id(&d, 0);
        let mut s = Session::new(d);
        let mut q = ProposalQueue::new();
        let rev = s.doc().rev();
        let pid = q
            .propose(&mut s, AiPolicy::Approval, DeleteGuard::default(), "c", rev, vec![edit(a, EditKind::Replace, "壱")], "", "", 0)
            .unwrap()
            .id()
            .to_string();
        q.accept_amended(&mut s, &pid, 0, "いち", 10).unwrap();
        assert_eq!(s.doc().plain_text(), "いち");
        let r = s.undo().unwrap();
        q.undone(r.seq, s.doc());
        let e = &q.get(&pid).unwrap().edits[0];
        assert_eq!((e.state.clone(), e.edit.text.as_str(), e.original_text.clone()), (EditState::Pending, "壱", None));
        let r = s.redo().unwrap();
        q.redone(r.seq, s.doc());
        let e = &q.get(&pid).unwrap().edits[0];
        assert_eq!((e.state.clone(), e.edit.text.as_str()), (EditState::Accepted, "いち"));
        assert_eq!(e.original_text.as_deref(), Some("壱"));
    }

    #[test]
    fn undo_auto_applied_proposal_makes_it_pending() {
        let d = doc(&["一"]);
        let a = id(&d, 0);
        let mut s = Session::new(d);
        let mut q = ProposalQueue::new();
        let rev = s.doc().rev();
        let r = q
            .propose(&mut s, AiPolicy::Auto, DeleteGuard::default(), "c", rev, vec![edit(a, EditKind::Replace, "壱")], "", "", 0)
            .unwrap();
        assert!(matches!(r, Submitted::Applied(_)));
        let u = s.undo().unwrap();
        q.undone(u.seq, s.doc());
        assert_eq!(q.get(r.id()).unwrap().status(), ProposalStatus::Pending);
        assert_eq!(q.pending_count(), 1);
    }

    #[test]
    fn insert_after_parses_headings_and_lists() {
        let mut d = doc(&["本文"]);
        let a = id(&d, 0);
        let mut q = ProposalQueue::new();
        let pid = q
            .submit(&d, AiPolicy::Approval, "c", d.rev(), vec![edit(a, EditKind::InsertAfter, "## 見出し\n- 項目\n1. 番号\n段落")], "", "")
            .unwrap();
        let (tx, done) = q.accept_tx(&d, &pid, None).unwrap();
        d.apply(tx).unwrap();
        q.mark_accepted(&pid, &done);
        let kinds: Vec<BlockKind> = d.blocks().iter().map(|b| b.kind()).collect();
        assert_eq!(
            kinds,
            vec![
                BlockKind::Paragraph,
                BlockKind::Heading(2),
                BlockKind::ListItem { ordered: false, depth: 0 },
                BlockKind::ListItem { ordered: true, depth: 0 },
                BlockKind::Paragraph
            ]
        );
        assert_eq!(d.plain_text(), "本文\n見出し\n項目\n番号\n段落");
    }

    #[test]
    fn rejects_stale_protected_and_readonly() {
        let mut d = doc(&["一", "二"]);
        let (a, b) = (id(&d, 0), id(&d, 1));
        let rev = d.rev();
        let mut q = ProposalQueue::new();
        assert_eq!(
            q.submit(&d, AiPolicy::ReadOnly, "c", rev, vec![edit(a.clone(), EditKind::Delete, "")], "", ""),
            Err(ProposeError::ReadOnly)
        );
        // A proposal with an old rev is refused after a person edited the 1st paragraph
        let op = d.insert_text_op(&a, 1, "つ", &[]);
        d.apply(Transaction { ops: vec![op], ..Transaction::user() }).unwrap();
        assert_eq!(
            q.submit(&d, AiPolicy::Approval, "c", rev, vec![edit(a.clone(), EditKind::Replace, "壱")], "", ""),
            Err(ProposeError::Changed(a.clone()))
        );
        // The 2nd paragraph has not changed, so it is taken
        assert!(q.submit(&d, AiPolicy::Approval, "c", rev, vec![edit(b.clone(), EditKind::Replace, "弐")], "", "").is_ok());
        // A protected block
        let mut attrs = d.block(&b).unwrap().attrs.clone();
        attrs.protected = true;
        let op = d.set_attrs_op(&b, attrs).unwrap();
        d.apply(Transaction { ops: vec![op], ..Transaction::user() }).unwrap();
        assert_eq!(
            q.submit(&d, AiPolicy::Auto, "c", d.rev(), vec![edit(b.clone(), EditKind::Delete, "")], "", ""),
            Err(ProposeError::Protected(b))
        );
    }

    #[test]
    fn refresh_marks_stale_after_human_edit() {
        let mut d = doc(&["一", "二"]);
        let a = id(&d, 0);
        let mut q = ProposalQueue::new();
        let pid = q
            .submit(&d, AiPolicy::Approval, "c", d.rev(), vec![edit(a.clone(), EditKind::Replace, "壱")], "", "")
            .unwrap();
        assert!(!q.refresh(&d));
        let op = d.insert_text_op(&a, 1, "つ", &[]);
        d.apply(Transaction { ops: vec![op], ..Transaction::user() }).unwrap();
        assert!(q.refresh(&d));
        assert_eq!(q.get(&pid).unwrap().status(), ProposalStatus::Stale);
        // Accepting a stale change does nothing
        let (tx, done) = q.accept_tx(&d, &pid, None).unwrap();
        assert!(tx.ops.is_empty() && done.is_empty());
    }

    #[test]
    fn partial_accept_and_reject() {
        let mut d = doc(&["一", "二", "三"]);
        let (a, b) = (id(&d, 0), id(&d, 1));
        let mut q = ProposalQueue::new();
        let pid = q
            .submit(
                &d,
                AiPolicy::Approval,
                "c",
                d.rev(),
                vec![edit(a, EditKind::Replace, "壱"), edit(b, EditKind::Delete, "")],
                "",
                "",
            )
            .unwrap();
        let (tx, done) = q.accept_tx(&d, &pid, Some(0)).unwrap();
        d.apply(tx).unwrap();
        q.mark_accepted(&pid, &done);
        q.reject(&pid, None, Some("消さないで".into()));
        let p = q.get(&pid).unwrap();
        assert_eq!(p.status(), ProposalStatus::Partial);
        assert_eq!(p.comment.as_deref(), Some("消さないで"));
        assert_eq!(d.plain_text(), "壱\n二\n三");
    }

    #[test]
    fn auto_policy_applies_and_undo_restores() {
        let d = doc(&["今日は晴れです。", "二"]);
        let a = id(&d, 0);
        let mut s = Session::new(d);
        let mut q = ProposalQueue::new();
        let rev = s.doc().rev();
        let r = q
            .propose(&mut s, AiPolicy::Auto, DeleteGuard::default(), "c", rev, vec![edit(a.clone(), EditKind::Replace, "今日は雨です。")], "", "", 0)
            .unwrap();
        assert!(matches!(r, Submitted::Applied(_)));
        assert_eq!(s.doc().blocks()[0].text(), "今日は雨です。");
        s.undo().unwrap();
        assert_eq!(s.doc().blocks()[0].text(), "今日は晴れです。");
        // Approval mode does not change the document
        let rev = s.doc().rev();
        let r = q
            .propose(&mut s, AiPolicy::Approval, DeleteGuard::default(), "c", rev, vec![edit(a, EditKind::Replace, "明日")], "", "", 0)
            .unwrap();
        assert!(matches!(r, Submitted::Pending(_)));
        assert_eq!(s.doc().blocks()[0].text(), "今日は晴れです。");
        q.accept(&mut s, r.id(), None, 10).unwrap();
        assert_eq!(s.doc().blocks()[0].text(), "明日");
        assert_eq!(q.get(r.id()).unwrap().status(), ProposalStatus::Accepted);
    }

    /// If the title changed later, report it instead of reverting.
    #[test]
    fn title_changed_later_is_not_reverted() {
        let mut s = Session::new(doc(&["一"]));
        let mut q = ProposalQueue::new();
        let rev = s.doc().rev();
        let p = q.propose(&mut s, AiPolicy::Auto, DeleteGuard::default(), "c", rev, vec![Edit::title("春")], "", "", 0).unwrap();
        s.doc_for_ops().meta.title = "夏".into();
        assert_eq!(q.revert(&mut s, Some(p.id()), 1), Err(pw_model::RevertError::Title));
        assert_eq!(q.get(p.id()).unwrap().status(), ProposalStatus::Accepted);
        s.doc_for_ops().meta.title = "春".into();
        q.revert(&mut s, Some(p.id()), 1).unwrap();
        assert_ne!(s.doc().meta.title, "春");
    }

    /// Furigana whose base characters include math also survives rewriting by the AI.
    #[test]
    fn formula_inside_a_reading_survives_a_rewrite() {
        let mut s = Session::new(doc(&["元"]));
        let mut q = ProposalQueue::new();
        for t in ["<ruby>式$x$<rt>しき</rt></ruby>です", "<ruby>式$x$<rt>しき</rt></ruby>でした"] {
            let (rev, a) = (s.doc().rev(), id(s.doc(), 0));
            q.propose(&mut s, AiPolicy::Auto, DeleteGuard::default(), "c", rev, vec![edit(a, EditKind::Replace, t)], "", "", 0).unwrap();
            assert_eq!(s.doc().blocks()[0].source(), t);
        }
    }

    #[test]
    fn revert_accepted_proposal() {
        let d = doc(&["一", "二"]);
        let (a, b) = (id(&d, 0), id(&d, 1));
        let mut s = Session::new(d);
        let mut q = ProposalQueue::new();
        let rev = s.doc().rev();
        let p1 = q
            .propose(&mut s, AiPolicy::Auto, DeleteGuard::default(), "c", rev, vec![edit(a, EditKind::Replace, "壱")], "", "", 0)
            .unwrap();
        let rev = s.doc().rev();
        let p2 = q
            .propose(&mut s, AiPolicy::Auto, DeleteGuard::default(), "c", rev, vec![edit(b, EditKind::Replace, "弐")], "", "", 0)
            .unwrap();
        assert_eq!(s.doc().plain_text(), "壱\n弐");
        q.revert(&mut s, Some(p1.id()), 10).unwrap();
        assert_eq!(s.doc().plain_text(), "一\n弐");
        assert_eq!(q.get(p1.id()).unwrap().status(), ProposalStatus::Reverted);
        assert_eq!(q.get(p2.id()).unwrap().status(), ProposalStatus::Accepted);
        q.revert(&mut s, None, 20).unwrap();
        assert_eq!(s.doc().plain_text(), "一\n二");
    }

    /// Pictures only accept rewriting of the description. Rewriting around them leaves the picture and its
    /// width.
    #[test]
    fn pictures_take_only_descriptions() {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let image = pw_model::ImageData::new("a.png", "image/png", vec![1], Some((4, 3)));
        let blocks = vec![
            m.new_block(BlockAttrs::new(BlockKind::Paragraph), "前"),
            m.new_block(BlockAttrs::picture(Picture { decorative: true, ..Picture::new(image, 450) }), ""),
        ];
        let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        let (a, p) = (id(&d, 0), id(&d, 1));
        let mut s = Session::new(d);
        let mut q = ProposalQueue::new();
        let mut go = |s: &mut Session, policy, e| {
            let rev = s.doc().rev();
            q.propose(s, policy, DeleteGuard::default(), "c", rev, vec![e], "", "", 0).map(|r| r.id().to_string())
        };
        let e = go(&mut s, AiPolicy::Auto, edit(p.clone(), EditKind::Delete, "")).unwrap_err();
        assert_eq!(e, ProposeError::Picture(p.clone()));
        go(&mut s, AiPolicy::Auto, edit(p.clone(), EditKind::Replace, "# 窓の絵\n$x")).unwrap();
        let now = |s: &Session| s.doc().block(&p).unwrap().picture().unwrap().clone();
        assert_eq!((now(&s).alt.as_str(), now(&s).decorative, now(&s).width), ("# 窓の絵 $x", false, 450));
        go(&mut s, AiPolicy::Auto, edit(a, EditKind::Replace, "まえ\n次")).unwrap();
        go(&mut s, AiPolicy::Auto, edit(p.clone(), EditKind::InsertAfter, "後ろ")).unwrap();
        let shown: Vec<_> = s.doc().blocks().iter().map(|b| b.source().to_string()).collect();
        assert_eq!(shown, ["まえ", "次", "# 窓の絵 $x", "後ろ"]);
        q.revert(&mut s, None, 1).unwrap();
        assert_eq!((now(&s).alt.as_str(), now(&s).decorative), ("", true));
    }

    #[test]
    fn amend_then_accept() {
        let d = doc(&["今日は晴れです。"]);
        let a = id(&d, 0);
        let mut s = Session::new(d);
        let mut q = ProposalQueue::new();
        let rev = s.doc().rev();
        let r = q
            .propose(&mut s, AiPolicy::Approval, DeleteGuard::default(), "c", rev, vec![edit(a, EditKind::Replace, "今日は雨です。")], "", "", 0)
            .unwrap();
        assert!(q.amend(r.id(), 0, "今日は小雨です。"));
        q.accept(&mut s, r.id(), Some(0), 0).unwrap();
        assert_eq!(s.doc().blocks()[0].text(), "今日は小雨です。");
        let e = &q.get(r.id()).unwrap().edits[0];
        assert_eq!(e.original_text.as_deref(), Some("今日は雨です。"));
        // It cannot be edited after it was accepted
        assert!(!q.amend(r.id(), 0, "x"));
    }

    #[test]
    fn large_delete_needs_confirmation() {
        let d = doc(&["あいうえお", "かきくけこ", "さしすせそ"]);
        let mut q = ProposalQueue::new();
        let small = q
            .submit(&d, AiPolicy::Auto, "c", d.rev(), vec![edit(id(&d, 0), EditKind::Replace, "あいうえ")], "", "")
            .unwrap();
        assert!(!q.needs_confirmation(&d, &small, DeleteGuard::default(), 0));
        let big = q
            .submit(&d, AiPolicy::Auto, "c", d.rev(), vec![edit(id(&d, 1), EditKind::Delete, "")], "", "")
            .unwrap();
        assert!(q.needs_confirmation(&d, &big, DeleteGuard::default(), 0));
    }

    /// In a long document, asks if more than 2,000 characters would be lost even if the share is small.
    /// Characters lost by replacement count too, and what was deleted within 5 minutes is added up.
    #[test]
    fn many_deleted_letters_need_confirmation() {
        let long = |n: usize| "字".repeat(n);
        let texts = [long(2001), long(2000), long(1500), long(1500), long(20_000)];
        let run = |edits: &[(usize, EditKind, usize, u64)]| {
            let d = doc(&texts.iter().map(String::as_str).collect::<Vec<_>>());
            let ids: Vec<_> = (0..5).map(|i| id(&d, i)).collect();
            let mut s = Session::new(d);
            let mut q = ProposalQueue::new();
            let mut one = |&(i, kind, keep, at): &(usize, EditKind, usize, u64)| {
                let rev = s.doc().rev();
                let e = vec![edit(ids[i].clone(), kind, &long(keep))];
                let r = q.propose(&mut s, AiPolicy::Auto, DeleteGuard::default(), "c", rev, e, "", "", at).unwrap();
                matches!(r, Submitted::NeedsConfirmation(_))
            };
            edits.iter().map(&mut one).collect::<Vec<_>>()
        };
        use EditKind::{Delete, Replace};
        assert_eq!(run(&[(0, Delete, 0, 0)]), [true]);
        assert_eq!(run(&[(1, Delete, 0, 0)]), [false]);
        assert_eq!(run(&[(4, Replace, 17_999, 0)]), [true]);
        assert_eq!(run(&[(4, Replace, 18_000, 0)]), [false]);
        assert_eq!(run(&[(2, Delete, 0, 0), (3, Delete, 0, 299_000)]), [false, true]);
        assert_eq!(run(&[(2, Delete, 0, 0), (3, Delete, 0, 300_000)]), [false, false]);
    }

    #[test]
    fn formulas_and_readings_go_through_the_ai() {
        let mut d = doc(&["図書館の式"]);
        let a = id(&d, 0);
        let run = |d: &mut Document, text: &str| {
            let mut tx = Transaction::user();
            tx.ops = ops_for_edit(d, &edit(a.clone(), EditKind::Replace, text), None)?;
            d.apply(tx)
        };
        for text in [
            "<ruby>図書館<rt>としょかん</rt></ruby>の式 $x^2$ と $y$",
            "<ruby>図書館<rt>ライブラリー</rt></ruby>の式 $y$",
            "<ruby>図<rt>と</rt>書<rt>しょ</rt>館<rt>かん</rt></ruby>の式 $y$ と $y$",
            "図書館の式 $y$ と $z$",
            "$z$",
            "",
            "図書館の式",
        ] {
            let before = d.blocks()[0].source();
            let applied = run(&mut d, text).unwrap();
            assert_eq!(d.blocks()[0].source(), text);
            d.check_invariants().unwrap();
            // Undo reverts it, and it can be applied again
            let mut undo = Transaction::user();
            undo.ops = applied.inverse;
            d.apply(undo).unwrap();
            assert_eq!(d.blocks()[0].source(), before);
            d.apply(applied.tx).unwrap();
            assert_eq!(d.blocks()[0].source(), text);
        }
        let mut q = ProposalQueue::new();
        let e = q.submit(&d, AiPolicy::Approval, "AI", d.rev(), vec![edit(a.clone(), EditKind::Replace, r"$\frac{a}$")], "", "").unwrap_err();
        assert!(matches!(e, ProposeError::BadFormula(..)), "{e}");
    }

    #[test]
    fn tables_from_text() {
        let mut d = Document::with_id_gen(IdGen::fixed(1));
        let a = d.blocks()[0].id.clone();
        let mut q = ProposalQueue::default();
        let go = |q: &mut ProposalQueue, d: &mut Document, edits: Vec<Edit>| {
            let id = q.submit(d, AiPolicy::Approval, "c", d.rev(), edits, "", "").unwrap();
            let (tx, _) = q.accept_tx(d, &id, None).unwrap();
            d.apply(tx).unwrap();
        };
        let text = "前\n| 月 | 数 |\n|---|--:|\n| 4 月<br>（春） | a\\|b |\n| 5 月 |\n間\n|---|\n| 見出しなし |\n後";
        // Two changes in one proposal do not clash in table numbers
        go(&mut q, &mut d, vec![
            edit(a.clone(), EditKind::InsertAfter, text),
            edit(a.clone(), EditKind::InsertAfter, "|---|\n| 先 |"),
        ]);
        let show = |d: &Document| -> Vec<String> {
            let cell = |b: &pw_model::Block| match b.kind().cell() {
                Some(c) => format!("{}{}:{},{}={}", c.table, if c.header { "#" } else { "" }, c.row, c.col, b.text()),
                None => b.text().to_string(),
            };
            d.blocks()[1..].iter().map(cell).collect()
        };
        assert_eq!(
            show(&d),
            ["前", "1#:0,0=月", "1#:0,1=数", "1:1,0=4 月", "1:1,0=（春）", "1:1,1=a|b", "1:2,0=5 月", "1:2,1=",
             "間", "2:0,0=見出しなし", "後", "3:0,0=先"]
        );
        // Replacing a cell does not read marks, deleting keeps the shape, and adding after it goes after the
        // table
        let id = |i: usize| d.blocks()[i].id.clone();
        let (head, first, second) = (id(2), id(4), id(5));
        go(&mut q, &mut d, vec![
            edit(head.clone(), EditKind::Replace, "# 月\n二段目"),
            edit(first, EditKind::Delete, ""),
            edit(second, EditKind::Delete, ""),
            edit(head, EditKind::InsertAfter, "表の後"),
        ]);
        assert_eq!(
            show(&d)[1..],
            ["1#:0,0=# 月", "1#:0,0=二段目", "1#:0,1=数", "1:1,0=", "1:1,1=a|b", "1:2,0=5 月", "1:2,1=", "表の後",
             "間", "2:0,0=見出しなし", "後", "3:0,0=先"]
        );
        // A paragraph with the same form as a separator line reads back as it is
        assert_eq!(parse_line(&format_line(BlockKind::Paragraph, "|---|")), (BlockKind::Paragraph, "|---|"));
        assert_eq!(read_table(&["| 表ではない |", "次"]), None);
    }

    /// The sequence of texts.
    fn texts(d: &Document) -> Vec<String> {
        d.blocks().iter().map(|b| b.text().to_string()).collect()
    }

    /// A proposal that includes deleting paragraphs can be accepted as a whole too.
    #[test]
    fn a_set_with_deletions_is_accepted_at_once() {
        // Deleting two adjacent paragraphs
        let mut s = Session::new(doc(&["甲", "乙", "丙", "丁"]));
        let mut q = ProposalQueue::new();
        let ids: Vec<BlockId> = (0..4).map(|i| id(s.doc(), i)).collect();
        let rev = s.doc().rev();
        let edits = vec![edit(ids[1].clone(), EditKind::Delete, ""), edit(ids[2].clone(), EditKind::Delete, "")];
        let p = q.submit(s.doc(), AiPolicy::Approval, "c", rev, edits, "", "").unwrap();
        q.accept(&mut s, &p, None, 0).unwrap();
        assert_eq!(texts(s.doc()), ["甲", "丁"]);
        s.undo().unwrap();
        assert_eq!(texts(s.doc()), ["甲", "乙", "丙", "丁"]);

        // Reorganize two paragraphs (replace the 1st with several lines, delete the 2nd). The order in which
        // they are written does not matter
        for swap in [false, true] {
            let mut s = Session::new(doc(&["甲", "乙", "丙"]));
            let (a, b) = (id(s.doc(), 0), id(s.doc(), 1));
            let mut edits = vec![
                edit(a, EditKind::Replace, "甲1\n甲2"),
                edit(b.clone(), EditKind::Delete, ""),
                edit(b, EditKind::InsertAfter, "乙の後"),
            ];
            if swap {
                edits.swap(0, 1);
            }
            let rev = s.doc().rev();
            let p = q.submit(s.doc(), AiPolicy::Approval, "c", rev, edits, "", "").unwrap();
            q.accept(&mut s, &p, None, 0).unwrap();
            assert_eq!(texts(s.doc()), ["甲1", "甲2", "乙の後", "丙"]);
        }
    }

    /// Additions after the same paragraph are lined up in the order written. Paragraphs that grew out of a
    /// replacement go before them.
    #[test]
    fn insertions_after_one_block_keep_their_order() {
        let mut s = Session::new(doc(&["甲", "乙"]));
        let mut q = ProposalQueue::new();
        let a = id(s.doc(), 0);
        let rev = s.doc().rev();
        let edits = vec![
            edit(a.clone(), EditKind::InsertAfter, "1\n2"),
            edit(a.clone(), EditKind::InsertAfter, "3"),
            edit(a, EditKind::Replace, "甲\n甲の続き"),
        ];
        let p = q.submit(s.doc(), AiPolicy::Approval, "c", rev, edits, "", "").unwrap();
        q.accept(&mut s, &p, None, 0).unwrap();
        assert_eq!(texts(s.doc()), ["甲", "甲の続き", "1", "2", "3", "乙"]);
    }

    /// A proposal that claims to have read a rev newer than the current document read another document, so it
    /// is refused.
    #[test]
    fn a_revision_from_the_future_is_refused() {
        let s = Session::new(doc(&["甲"]));
        let mut q = ProposalQueue::new();
        let e = vec![edit(id(s.doc(), 0), EditKind::Replace, "乙")];
        let r = q.submit(s.doc(), AiPolicy::Approval, "c", s.doc().rev() + 1, e, "", "");
        assert!(matches!(r, Err(ProposeError::OtherDocument)), "{r:?}");
    }

    /// If a person changes the kind of a paragraph, a replacement based on the previous kind goes stale.
    #[test]
    fn changing_the_kind_makes_a_replacement_stale() {
        let mut s = Session::new(doc(&["甲"]));
        let mut q = ProposalQueue::new();
        let a = id(s.doc(), 0);
        let rev = s.doc().rev();
        let p = q.submit(s.doc(), AiPolicy::Approval, "c", rev, vec![edit(a.clone(), EditKind::Replace, "乙")], "", "").unwrap();
        let op = s.doc().set_attrs_op(&a, BlockAttrs::new(BlockKind::Heading(1))).unwrap();
        s.commit(Transaction { ops: vec![op], ..Transaction::user() }, Coalesce::Never, 0).unwrap();
        q.refresh(s.doc());
        assert_eq!(q.get(&p).unwrap().status(), ProposalStatus::Stale);
    }

    /// An acceptance dropped from the undo history cannot be reverted, so it is not marked as reverted.
    #[test]
    fn revert_marks_only_what_was_rolled_back() {
        let mut s = Session::new(doc(&["甲", "乙"]));
        let mut q = ProposalQueue::new();
        let go = |q: &mut ProposalQueue, s: &mut Session, i: usize| {
            let (rev, a) = (s.doc().rev(), id(s.doc(), i));
            let e = vec![edit(a, EditKind::InsertAfter, "足した")];
            q.propose(s, AiPolicy::Auto, DeleteGuard::default(), "c", rev, e, "", "", 0).unwrap().id().to_string()
        };
        let old = go(&mut q, &mut s, 0);
        for i in 0..1000 {
            let end = s.doc().blocks()[2].len();
            let op = s.doc().insert_text_op(&id(s.doc(), 2), end, "あ", &[]);
            s.commit(Transaction { ops: vec![op], ..Transaction::user() }, Coalesce::Never, i).unwrap();
        }
        let new = go(&mut q, &mut s, 2);
        q.revert(&mut s, None, 0).unwrap();
        assert_eq!(texts(s.doc())[1], "足した");
        assert_eq!(s.doc().blocks().len(), 3);
        assert_eq!(q.get(&new).unwrap().status(), ProposalStatus::Reverted);
        assert_eq!(q.get(&old).unwrap().status(), ProposalStatus::Accepted);
    }

    /// A large deletion sent in small pieces still asks for confirmation.
    #[test]
    fn split_deletions_add_up() {
        let paras: Vec<String> = (0..10).map(|i| format!("{i}番目の段落の文")).collect();
        let mut s = Session::new(doc(&paras.iter().map(String::as_str).collect::<Vec<_>>()));
        let mut q = ProposalQueue::new();
        let mut go = |now: u64| {
            let (rev, a) = (s.doc().rev(), id(s.doc(), 0));
            q.propose(&mut s, AiPolicy::Auto, DeleteGuard::default(), "c", rev, vec![edit(a, EditKind::Delete, "")], "", "", now).unwrap()
        };
        assert!(matches!(go(0), Submitted::Applied(_)));
        assert!(matches!(go(1000), Submitted::Applied(_)));
        assert!(matches!(go(2000), Submitted::Applied(_)));
        assert!(matches!(go(3000), Submitted::NeedsConfirmation(_)));
        // After some time, each one is counted separately again
        assert!(matches!(go(3_600_000), Submitted::Applied(_)));
    }
}
