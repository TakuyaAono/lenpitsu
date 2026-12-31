//! The editing canvas for the text (layout with parley, glyph drawing with swash, caret, selection, receiving
//! the IME).
//!
//! - [`edit`] — editing on a selection (independent of the UI)
//! - [`find`] — finding and replacing (independent of the UI)
//! - [`table`] — editing tables, and reading pasted text as a table (independent of the UI)
//! - [`picture`] — editing picture paragraphs (independent of the UI)
//! - [`Canvas`] — the canvas widget (horizontal writing, and the grid of manuscript paper)
//! - [`ImeBridge`] — connection with TSF of Windows (`tsf-ime`). On Linux and others, connection with the IME
//!   notices that arrive at winit

mod atlas;
mod canvas;
pub mod edit;
pub mod find;
#[cfg(windows)]
mod ime;
#[cfg(not(windows))]
mod ime_system;
#[cfg(test)]
mod page_break_tests;
#[cfg(test)]
mod toc_tests;
#[cfg(test)]
mod look_tests;
pub mod picture;
pub mod table;
pub mod toc;

pub use canvas::{ClipLink, 
    Canvas, CanvasFonts, CanvasOutput, Composition, MathView, OpenObject, Pasted, Reveal, Suggestion, SuggestionAction,
    keep_underlines,
};
#[cfg(windows)]
pub use ime::{ImeBridge, grapheme_to_utf16, utf16_to_grapheme};
#[cfg(not(windows))]
pub use ime_system::{ImeBridge, drop_control_commits};
