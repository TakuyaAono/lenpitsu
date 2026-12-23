//! Reading and writing the saved file (EPUB), and export to docx, Markdown and manuscript paper PDF.
//!
//! - [`flow`] — converts between the XHTML of the reflowable version (manuscript) and the document model
//! - [`epub`] — writes and reads the saved file (EPUB)
//! - [`layout`] — layout of the author's layout version. PDF is made from it too
//! - [`docx`], [`markdown`] — export to other formats

pub mod docx;
pub mod epub;
pub mod flow;
pub mod layout;
pub mod markdown;

pub use epub::{UNTITLED, AppManifest, LayoutCache, Loaded, SaveOptions, load, save, save_fixed, save_with};
pub use flow::ReadNotes;
