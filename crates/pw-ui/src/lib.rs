//! egui parts for the application frame (ribbon, panels, dialogs).
//!
//! - [`ribbon`] — the ribbon (tab names and layout follow Word; icons, colors and command names are our own.
//!   One-line view, command search)
//! - [`theme`] — colors
//! - [`fonts`] — loads the Japanese fonts of the running system (the product bundles no fonts)

pub mod fonts;
pub mod ribbon;
pub mod theme;

pub use ribbon::{CmdState, Ribbon};
