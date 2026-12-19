//! Commands, proposal queue, AI permission checks and operation log.
//!
//! In M1 it holds only the list of commands ([`command`]). The proposal queue, permissions and operation log
//! will be implemented in M2.

pub mod command;

pub use command::{COMMANDS, CommandId, CommandInfo, Key, SearchHit, Shortcut, ids};
