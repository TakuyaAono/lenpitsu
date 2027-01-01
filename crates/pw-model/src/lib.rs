//! Document model (sequence of blocks), operations (Op), transactions and undo. Human input and AI proposals
//! go through the same Ops.
//!
//! - All character positions are counted in grapheme clusters ([`text`])
//! - Changes are expressed as [`Op`], which always has an inverse. Several Ops are applied together as a
//!   [`Transaction`]
//! - [`Session`] holds the history. Continuous human input is grouped into one transaction

mod block;
mod doc;
mod history;
mod id;
mod marks;
mod op;
mod look;
mod page;
mod page_break;
mod picture;
mod source;
mod table;
mod toc;
pub mod text;

pub use block::{Block, BlockAttrs, BlockId, BlockKind, fits};
pub use doc::{Applied, Document, FontEmbedding, Metadata, Mode, ModelError, TitleState};
pub use history::{COALESCE_MS, Coalesce, Restored, RevertError, Session};
pub use id::IdGen;
pub use marks::{Mark, MarkKind, MarkSet, OBJECT};
pub use op::{Op, Origin, Position, Selection, Transaction};
pub use look::{Colors, Head, Look, Tone};
pub use page::{BaseFonts, BodyText, GridSetup, PAPERS, PageSetup};
pub use picture::{ImageData, Picture};
pub use source::{ShowNote, Source, has_bad_footnote, read_source, ruby_mark, shown_source};
pub use table::{Cell, Grid, GridCell, table_blocks, table_range};
pub use toc::{Toc, TocLine};
