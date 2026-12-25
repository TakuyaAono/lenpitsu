//! Commands, proposal queue, AI permission checks and operation log.
//!
//! - [`command`] — the list of commands (ribbon, shortcuts, command search)
//! - [`proposal`] — the queue of AI proposals, and permissions
//! - [`proofread`] — proofreading requested from Lenpitsu to an AI (makes the request, checks the answer and
//!   turns it into changes)

pub mod command;
pub mod proofread;
pub mod proposal;

pub use command::{COMMANDS, CommandId, CommandInfo, Key, SearchHit, Shortcut, ids};
pub use proposal::{
    AiPolicy, DeleteGuard, Edit, EditKind, EditState, Note, Proposal, ProposalQueue, ProposalStatus,
    ProposeError, ProposedEdit, Submitted,
};
