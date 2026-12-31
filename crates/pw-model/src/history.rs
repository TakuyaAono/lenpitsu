//! Undo and redo history.
//!
//! Goes back by transaction. Continuous human input is grouped into one transaction (when it comes within
//! 500ms of the previous input, inserts one string at the following position, and is not separated by a space
//! or punctuation).

use crate::doc::{Applied, Document, ModelError};
use crate::op::{Op, Origin, Selection, Transaction};

/// Interval for grouping continuous input (milliseconds).
pub const COALESCE_MS: u64 = 500;

/// How transactions are grouped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coalesce {
    /// Not grouped.
    Never,
    /// Character input (grouped with the previous input if the conditions are met).
    Typing,
    /// Typing in overwrite (deletes the characters after and inserts. Continued typing is grouped).
    Overwrite,
    /// Deleting characters backward (groups repeated Backspace).
    Backspace,
}

#[derive(Clone, Debug)]
struct Entry {
    ops: Vec<Op>,
    inverse: Vec<Op>,
    origin: Origin,
    selection_before: Option<Selection>,
    selection_after: Option<Selection>,
    coalesce: Coalesce,
    /// Time of the last grouping (milliseconds).
    at_ms: u64,
    /// Serial number of the transaction.
    seq: u64,
    /// Serial numbers of the transactions this one reverted ([`Session::revert_where`]).
    reverts: Vec<u64>,
}

/// Why [`Session::revert_where`] could not revert.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevertError {
    /// There is no transaction to revert (not in the history, or already reverted).
    Nothing,
    /// A person or something else changed the same block afterwards.
    Conflict(Vec<crate::BlockId>),
    /// The title was changed afterwards.
    Title,
    /// The inverse Ops could not be applied (the order of paragraphs had changed, for example).
    Model(ModelError),
}

impl std::fmt::Display for RevertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RevertError::Nothing => write!(f, "戻せる変更がありません"),
            RevertError::Conflict(ids) => {
                let ids: Vec<&str> = ids.iter().map(|i| i.as_str()).collect();
                write!(f, "後から直した段落があるので戻せません（{}）", ids.join("、"))
            }
            RevertError::Title => write!(f, "後から題名が変わっているので戻せません"),
            RevertError::Model(e) => write!(f, "戻せません: {e}"),
        }
    }
}

/// Result of an undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restored {
    /// The selection to set after going back.
    pub selection: Option<Selection>,
    pub rev: u64,
    /// Serial number of the undone (or redone) transaction ([`Session::last_seq`]).
    pub seq: u64,
}

/// A document together with its history. All edits go through [`Session::commit`].
#[derive(Clone, Debug)]
pub struct Session {
    doc: Document,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    limit: usize,
    next_seq: u64,
}

impl Session {
    pub fn new(doc: Document) -> Self {
        Self {
            doc,
            undo: Vec::new(),
            redo: Vec::new(),
            limit: 1000,
            next_seq: 0,
        }
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }

    /// Replaces the whole document and starts a new undo record. Transaction numbers continue from before (so
    /// as not to be mixed up with information attached to earlier transactions).
    pub fn replace(&mut self, doc: Document) {
        *self = Self { limit: self.limit, next_seq: self.next_seq, ..Self::new(doc) };
    }

    /// Borrows the document for making Ops (`*_op`, `new_block`). Applying Ops directly would break the
    /// history, so always change it with `commit`.
    pub fn doc_for_ops(&mut self) -> &mut Document {
        &mut self.doc
    }

    /// Serial number of the newest transaction (the next to be undone). Used to find information tied to a
    /// transaction (such as the acceptance of a proposal) on undo and redo ([`Restored::seq`]).
    pub fn last_seq(&self) -> Option<u64> {
        self.undo.last().map(|e| e.seq)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Applies a transaction and adds it to the history. `now_ms` is the time used for deciding on grouping.
    pub fn commit(
        &mut self,
        tx: Transaction,
        coalesce: Coalesce,
        now_ms: u64,
    ) -> Result<Applied, ModelError> {
        if tx.ops.is_empty() {
            return Ok(Applied {
                tx,
                inverse: Vec::new(),
                rev: self.doc.rev(),
            });
        }
        let applied = self.doc.apply(tx)?;
        self.redo.clear();
        let tx = &applied.tx;
        if let Some(last) = self.undo.last_mut()
            && can_coalesce(last, tx, coalesce, now_ms)
        {
            last.ops.extend(tx.ops.iter().cloned());
            let mut inv = applied.inverse.clone();
            inv.append(&mut last.inverse);
            last.inverse = inv;
            last.selection_after = tx.selection_after.clone();
            last.at_ms = now_ms;
        } else {
            self.next_seq += 1;
            self.undo.push(Entry {
                ops: tx.ops.clone(),
                inverse: applied.inverse.clone(),
                origin: tx.origin.clone(),
                selection_before: tx.selection_before.clone(),
                selection_after: tx.selection_after.clone(),
                coalesce,
                at_ms: now_ms,
                seq: self.next_seq,
                reverts: Vec::new(),
            });
            if self.undo.len() > self.limit {
                self.undo.remove(0);
            }
        }
        Ok(applied)
    }

    /// Undoes the last transaction.
    pub fn undo(&mut self) -> Option<Restored> {
        let e = self.undo.pop()?;
        let tx = Transaction {
            origin: e.origin.clone(),
            ops: e.inverse.clone(),
            selection_before: e.selection_after.clone(),
            selection_after: e.selection_before.clone(),
        };
        match self.doc.apply(tx) {
            Ok(a) => {
                let sel = e.selection_before.clone();
                let seq = e.seq;
                self.redo.push(e);
                Some(Restored {
                    selection: sel,
                    rev: a.rev,
                    seq,
                })
            }
            Err(_) => {
                // Should not happen, but if it does, drop the history to protect the document
                self.undo.clear();
                self.redo.clear();
                None
            }
        }
    }

    /// Undoes the last transaction as if it had not happened (it is not left for redo either). Used to gather
    /// the changes tried in a row into one undo.
    pub fn take_back(&mut self) -> Option<Restored> {
        let r = self.undo()?;
        self.redo.pop();
        Some(r)
    }

    /// Redoes an undone transaction.
    pub fn redo(&mut self) -> Option<Restored> {
        let mut e = self.redo.pop()?;
        let tx = Transaction {
            origin: e.origin.clone(),
            ops: e.ops.clone(),
            selection_before: e.selection_before.clone(),
            selection_after: e.selection_after.clone(),
        };
        match self.doc.apply(tx) {
            Ok(a) => {
                let sel = e.selection_after.clone();
                // Input after a redo is not grouped
                e.coalesce = Coalesce::Never;
                let seq = e.seq;
                self.undo.push(e);
                Some(Restored {
                    selection: sel,
                    rev: a.rev,
                    seq,
                })
            }
            Err(_) => {
                self.undo.clear();
                self.redo.clear();
                None
            }
        }
    }

    /// Reverts, with inverse Ops, only the transactions whose origin matches `pick` (for example, the
    /// acceptance of a certain AI proposal). The revert itself is one transaction too (originating from a
    /// person) and can be undone.
    ///
    /// If another transaction changed the same block afterwards, nothing is reverted and
    /// [`RevertError::Conflict`] is returned.
    pub fn revert_where(
        &mut self,
        pick: impl Fn(&Origin) -> bool,
        now_ms: u64,
    ) -> Result<Applied, RevertError> {
        // Leave out transactions already reverted (those whose reverting transaction is still in the history)
        let reverted: std::collections::HashSet<u64> =
            self.undo.iter().flat_map(|e| e.reverts.iter().copied()).collect();
        let picked: Vec<usize> = (0..self.undo.len())
            .filter(|&i| pick(&self.undo[i].origin) && !reverted.contains(&self.undo[i].seq))
            .collect();
        if picked.is_empty() {
            return Err(RevertError::Nothing);
        }
        // The title can be reverted only while it is still as the last transaction to revert set it
        let titles = picked.iter().rev().flat_map(|&i| self.undo[i].ops.iter().rev());
        let title = titles.filter_map(|o| if let Op::SetTitle { after, .. } = o { Some(after) } else { None }).next();
        if title.is_some_and(|t| *t != self.doc.meta.title_state()) {
            return Err(RevertError::Title);
        }
        let picked_seq: Vec<u64> = picked.iter().map(|&i| self.undo[i].seq).collect();
        let mut conflicts: Vec<crate::BlockId> = Vec::new();
        for &i in &picked {
            let mine: std::collections::HashSet<&crate::BlockId> = self.undo[i].ops.iter().filter_map(Op::block_id).collect();
            for later in &self.undo[i + 1..] {
                // Transactions being reverted do not conflict with one another, nor does a reverted
                // transaction with the one that reverted it
                if picked_seq.contains(&later.seq)
                    || reverted.contains(&later.seq)
                    || later.reverts.iter().any(|s| reverted.contains(s))
                {
                    continue;
                }
                for op in &later.ops {
                    let Some(b) = op.block_id() else { continue };
                    if mine.contains(b) && !conflicts.contains(b) {
                        conflicts.push(b.clone());
                    }
                }
            }
        }
        if !conflicts.is_empty() {
            return Err(RevertError::Conflict(conflicts));
        }
        let mut ops = Vec::new();
        for &i in picked.iter().rev() {
            ops.extend(self.undo[i].inverse.iter().cloned());
        }
        self.break_coalescing();
        let tx = Transaction {
            origin: Origin::User,
            ops,
            selection_before: None,
            selection_after: None,
        };
        let applied = self.commit(tx, Coalesce::Never, now_ms).map_err(RevertError::Model)?;
        if let Some(last) = self.undo.last_mut() {
            last.reverts = picked_seq;
        }
        Ok(applied)
    }

    /// If the last transaction was [`Session::revert_where`], the serial numbers of the transactions it
    /// reverted.
    pub fn last_reverts(&self) -> &[u64] {
        self.undo.last().map_or(&[], |e| &e.reverts)
    }

    /// Ends the grouping (when the caret was moved and so on).
    pub fn break_coalescing(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.coalesce = Coalesce::Never;
        }
    }
}

fn can_coalesce(last: &Entry, tx: &Transaction, c: Coalesce, now_ms: u64) -> bool {
    if c == Coalesce::Never
        || last.coalesce != c
        || last.origin != Origin::User
        || tx.origin != Origin::User
        || now_ms.saturating_sub(last.at_ms) > COALESCE_MS
        || tx.ops.len() != 1 && c != Coalesce::Overwrite
    {
        return false;
    }
    match (c, last.ops.last(), &tx.ops[tx.ops.len() - 1]) {
        (
            Coalesce::Typing | Coalesce::Overwrite,
            Some(Op::InsertText {
                block: b0,
                at: a0,
                text: t0,
                ..
            }),
            Op::InsertText {
                block: b1, at: a1, ..
            },
        ) => {
            b0 == b1
                && *a1 == a0 + crate::text::grapheme_len(t0)
                && !t0.chars().last().is_some_and(is_break_char)
        }
        (
            Coalesce::Backspace,
            Some(Op::DeleteText {
                block: b0,
                range: r0,
                ..
            }),
            Op::DeleteText {
                block: b1,
                range: r1,
                ..
            },
        ) => b0 == b1 && r1.end == r0.start,
        _ => false,
    }
}

/// Characters that separate groups of input (spaces and punctuation).
fn is_break_char(c: char) -> bool {
    c.is_whitespace() || matches!(c, '、' | '。' | '，' | '．' | ',' | '.' | '!' | '?' | '！' | '？')
}
