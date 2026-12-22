//! egui parts for the application frame (ribbon, panels, dialogs).
//!
//! - [`ribbon`] — the ribbon (tab names and layout follow Word; icons, colors and command names are our own.
//!   One-line view, command search)
//! - [`theme`] — colors
//! - [`dialog`] — frame of dialogs (title, body, row of buttons at the bottom; shown at the center with
//!   everything behind dimmed)
//! - [`widgets`] — parts used in dialogs (buttons, rows, choices with pictures, notices, tables and so on)
//! - [`fonts`] — loads the Japanese fonts of the running system (the product bundles no fonts)

pub mod dialog;
pub mod fonts;
pub mod icons;
pub mod ribbon;
pub mod theme;
pub mod widgets;

pub use ribbon::{CmdState, Ribbon};
