//! Reading and writing the saved file (EPUB), and export to docx, Markdown and manuscript paper PDF.
//!
//! - [`flow`] — converts between the XHTML of the reflowable version (manuscript) and the document model
//! - [`epub`] — writes and reads the saved file (EPUB)
//! - [`layout`] — layout of the author's layout version. PDF is made from it too
//! - [`genko`] — layout of manuscript paper (the pages and the view for writing on the grid use the same one)
//! - [`fonts`] — finds the fonts used in the layout and on screen
//! - [`typeset`] — typesetting definitions for each language
//! - [`math`] — MathML and OMML for math
//! - [`docx`], [`markdown`] — export to other formats

pub mod docx;
pub mod embed;
pub mod epub;
pub mod flow;
pub mod fonts;
pub mod genko;
pub mod images;
pub mod layout;
mod look;
pub mod markdown;
pub mod math;
pub mod typeset;

pub use epub::{UNTITLED, AppManifest, LayoutCache, Loaded, SaveOptions, is_ours, load, new_uuid_urn, save, save_fixed, save_fixed_with, save_with};
pub use flow::{PackagePart, ReadNotes};
