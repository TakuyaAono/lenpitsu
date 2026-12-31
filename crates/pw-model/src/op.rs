//! Operations (Op) and transactions (Transaction).
//!
//! Every change to a document is expressed as Ops, and an Op always has an inverse. Human input and AI
//! proposals go through the same Ops. Splitting a paragraph is "DeleteText of the rest + InsertBlock of a new
//! block", and joining is "DeleteBlock of the following block + InsertText into the preceding one", so there
//! are no dedicated Ops for them.

use std::ops::Range;

use crate::block::{Block, BlockAttrs, BlockId};
use crate::marks::{Mark, MarkKind};

/// Operation. Character positions are counted in grapheme clusters.
///
/// Ops that delete hold what is deleted (string, marks, block): for making the inverse Op, and for checking
/// on applying that the document still has those contents (so that an old Op is not applied by mistake). When
/// making one, the `*_op` methods of [`Document`](crate::Document) fill in the contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Inserts `text` at `at` and applies `marks` (positions relative to `at`) to the inserted characters.
    InsertText {
        block: BlockId,
        at: usize,
        text: String,
        marks: Vec<Mark>,
    },
    /// Deletes `range`. `text` and `marks` (relative positions) are what is deleted.
    DeleteText {
        block: BlockId,
        range: Range<usize>,
        text: String,
        marks: Vec<Mark>,
    },
    /// Replaces the ranges of marks of the kind `kind` from `before` to `after` (the list of ranges for the
    /// whole block).
    SetMarks {
        block: BlockId,
        kind: MarkKind,
        before: Vec<Range<usize>>,
        after: Vec<Range<usize>>,
    },
    /// Inserts a block after `after` (at the start if `None`).
    InsertBlock { after: Option<BlockId>, block: Block },
    /// Deletes a block. `after` is the preceding block before the deletion, and `block` is what is deleted.
    DeleteBlock { after: Option<BlockId>, block: Block },
    /// Moves a block. `from_after` is the preceding block before the move, and `to_after` the preceding block
    /// after it (`to_after` is counted in the sequence without the moved block).
    MoveBlock {
        block: BlockId,
        from_after: Option<BlockId>,
        to_after: Option<BlockId>,
    },
    /// Changes attributes (kind, style, protection).
    SetAttrs {
        block: BlockId,
        before: BlockAttrs,
        after: BlockAttrs,
    },
    /// Changes the title.
    SetTitle { before: crate::TitleState, after: crate::TitleState },
    /// Changes the base fonts of the document.
    SetFonts { before: crate::BaseFonts, after: crate::BaseFonts },
    /// Changes the look of the document.
    SetLook { before: Option<crate::Look>, after: Option<crate::Look> },
    /// Changes the size of the body text and the line spacing.
    SetBodyText { before: Option<crate::BodyText>, after: Option<crate::BodyText> },
}

impl Op {
    /// The inverse Op.
    pub fn inverse(&self) -> Op {
        match self.clone() {
            Op::InsertText {
                block,
                at,
                text,
                marks,
            } => {
                let n = crate::text::grapheme_len(&text);
                Op::DeleteText {
                    block,
                    range: at..at + n,
                    text,
                    marks,
                }
            }
            Op::DeleteText {
                block,
                range,
                text,
                marks,
            } => Op::InsertText {
                block,
                at: range.start,
                text,
                marks,
            },
            Op::SetMarks {
                block,
                kind,
                before,
                after,
            } => Op::SetMarks {
                block,
                kind,
                before: after,
                after: before,
            },
            Op::InsertBlock { after, block } => Op::DeleteBlock { after, block },
            Op::DeleteBlock { after, block } => Op::InsertBlock { after, block },
            Op::MoveBlock {
                block,
                from_after,
                to_after,
            } => Op::MoveBlock {
                block,
                from_after: to_after,
                to_after: from_after,
            },
            Op::SetAttrs {
                block,
                before,
                after,
            } => Op::SetAttrs {
                block,
                before: after,
                after: before,
            },
            Op::SetTitle { before, after } => Op::SetTitle { before: after, after: before },
            Op::SetFonts { before, after } => Op::SetFonts { before: after, after: before },
            Op::SetLook { before, after } => Op::SetLook { before: after, after: before },
            Op::SetBodyText { before, after } => Op::SetBodyText { before: after, after: before },
        }
    }

    /// The main target block (a title change has none).
    pub fn block_id(&self) -> Option<&BlockId> {
        match self {
            Op::InsertText { block, .. }
            | Op::DeleteText { block, .. }
            | Op::SetMarks { block, .. }
            | Op::MoveBlock { block, .. }
            | Op::SetAttrs { block, .. } => Some(block),
            Op::InsertBlock { block, .. } | Op::DeleteBlock { block, .. } => Some(&block.id),
            Op::SetTitle { .. } | Op::SetFonts { .. } | Op::SetLook { .. } | Op::SetBodyText { .. } => None,
        }
    }
}

/// Origin of a change.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    /// Human input.
    User,
    /// An AI (MCP client) proposal that was accepted, or approved automatically.
    Ai { client: String, request_id: String },
    /// The application itself (such as corrections on reading).
    System,
}

/// A position in the document (a block, and a grapheme position in it).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Position {
    pub block: BlockId,
    pub offset: usize,
}

impl Position {
    pub fn new(block: BlockId, offset: usize) -> Self {
        Self { block, offset }
    }
}

/// Selection. `anchor` is where the selection started, and `focus` is the position of the caret. If they are
/// equal, nothing is selected.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Selection {
    pub anchor: Position,
    pub focus: Position,
}

impl Selection {
    pub fn caret(p: Position) -> Self {
        Self {
            anchor: p.clone(),
            focus: p,
        }
    }

    pub fn is_caret(&self) -> bool {
        self.anchor == self.focus
    }
}

/// Transaction. Groups several Ops, which are applied and undone together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transaction {
    pub origin: Origin,
    pub ops: Vec<Op>,
    /// Selection before applying (restored on undo).
    pub selection_before: Option<Selection>,
    /// Selection after applying (restored on redo).
    pub selection_after: Option<Selection>,
}

impl Transaction {
    pub fn new(origin: Origin) -> Self {
        Self {
            origin,
            ops: Vec::new(),
            selection_before: None,
            selection_after: None,
        }
    }

    pub fn user() -> Self {
        Self::new(Origin::User)
    }

    pub fn push(&mut self, op: Op) -> &mut Self {
        self.ops.push(op);
        self
    }

    pub fn with_selection(mut self, before: Option<Selection>, after: Option<Selection>) -> Self {
        self.selection_before = before;
        self.selection_after = after;
        self
    }
}
