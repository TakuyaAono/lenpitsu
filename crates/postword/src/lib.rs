//! The UI of Lenpitsu. The executable is `main.rs`; screenshots for checking the UI are in
//! `examples/shots.rs`.

pub mod ai;
pub mod app;
pub mod claude_link;
pub mod clients;
pub mod fetch;
mod folder;
pub mod font_catalog;
pub mod font_store;
pub mod lang;
#[cfg(not(windows))]
pub mod no_font;
pub mod print;
pub mod save_dialog;
pub mod proof_kinds;
pub mod settings;
pub mod update;

pub use app::{App, Export, sample_document, SettingsTab};
