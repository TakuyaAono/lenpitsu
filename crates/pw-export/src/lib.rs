//! Reading and writing the saved file (EPUB), and export to docx, Markdown and manuscript paper PDF.
//!
//! - [`flow`] — converts between the XHTML of the reflowable version (manuscript) and the document model
//! - [`epub`] — writes and reads the saved file (EPUB)
//!
//! Export to docx, Markdown and PDF will be added in M3.

pub mod epub;
pub mod flow;
pub mod layout;

pub use epub::{AppManifest, LayoutCache, Loaded, SaveOptions, load, save, save_with};
pub use flow::ReadNotes;
