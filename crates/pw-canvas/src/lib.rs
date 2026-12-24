//! The editing canvas for the text (layout with parley, glyph drawing with swash, caret, selection, receiving
//! the IME).
//!
//! - [`edit`] — editing on a selection (independent of the UI)
//! - [`find`] — finding and replacing (independent of the UI)
//! - [`table`] — editing tables, and reading pasted text as a table (independent of the UI)
//! - [`picture`] — editing picture paragraphs (independent of the UI)
//! - [`Canvas`] — the canvas widget (horizontal writing. Vertical manuscript paper will be added later with
//!   `genko-grid`)
//! - [`ImeBridge`] — connection with TSF of Windows (`tsf-ime`)

mod atlas;
mod canvas;
pub mod edit;
pub mod find;
#[cfg(windows)]
mod ime;
pub mod picture;
pub mod table;

pub use canvas::{
    Canvas, CanvasFonts, CanvasOutput, Composition, MathView, OpenObject, Pasted, Reveal, Suggestion, SuggestionAction,
    keep_underlines,
};
#[cfg(windows)]
pub use ime::{ImeBridge, grapheme_to_utf16, utf16_to_grapheme};
