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
}

/// Result of an undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restored {
    /// The selection to set after going back.
    pub selection: Option<Selection>,
    pub rev: u64,
}

/// A document together with its history. All edits go through [`Session::commit`].
#[derive(Clone, Debug)]
pub struct Session {
    doc: Document,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    limit: usize,
}

impl Session {
    pub fn new(doc: Document) -> Self {
        Self {
            doc,
            undo: Vec::new(),
            redo: Vec::new(),
            limit: 1000,
        }
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }

    /// Borrows the document for making Ops (`*_op`, `new_block`). Applying Ops directly would break the
    /// history, so always change it with `commit`.
    pub fn doc_for_ops(&mut self) -> &mut Document {
        &mut self.doc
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
            self.undo.push(Entry {
                ops: tx.ops.clone(),
                inverse: applied.inverse.clone(),
                origin: tx.origin.clone(),
                selection_before: tx.selection_before.clone(),
                selection_after: tx.selection_after.clone(),
                coalesce,
                at_ms: now_ms,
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
                self.redo.push(e);
                Some(Restored {
                    selection: sel,
                    rev: a.rev,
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
                self.undo.push(e);
                Some(Restored {
                    selection: sel,
                    rev: a.rev,
                })
            }
            Err(_) => {
                self.undo.clear();
                self.redo.clear();
                None
            }
        }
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
        || tx.ops.len() != 1
    {
        return false;
    }
    match (c, last.ops.last(), &tx.ops[0]) {
        (
            Coalesce::Typing,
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
