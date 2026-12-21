//! Commands, proposal queue, AI permission checks and operation log.
//!
//! - [`command`] — the list of commands (ribbon, shortcuts, command search)
//! - [`proposal`] — the queue of AI proposals, and permissions

pub mod command;
pub mod proposal;

pub use command::{COMMANDS, CommandId, CommandInfo, Key, SearchHit, Shortcut, ids};
pub use proposal::{
    AiPolicy, DeleteGuard, Edit, EditKind, EditState, Proposal, ProposalQueue, ProposalStatus,
    ProposeError, ProposedEdit, Submitted,
};
