//! Turns a running desktop app into an MCP server that AI apps can use.
//!
//! AI apps (Claude Desktop, Codex and others) start MCP servers themselves and talk over standard input and
//! output. A desktop app, on the other hand, wants the AI to use the one window that its user already has
//! open. This crate connects the two.
//!
//! ```text
//! AI app ─stdio─ relay ([`relay`]) ─pipe / socket─ app ([`Desk`]) ─ UI thread
//! ```
//!
//! - In the app: hold a [`Desk`], listen with [`Desk::listen`], and call [`Desk::process`] on the UI thread
//! - In the relay: a small executable that only calls [`relay::main`]. The window of the app does not open
//!   until the AI uses a tool
//! - Write the tools as an ordinary `rmcp` server (`#[tool_router]`), and call [`Connection::call`] in them
//!   to hand the call to the UI thread
//!
//! Only processes of the same user can connect, and other PCs cannot. The log of calls keeps neither
//! arguments nor results.
//!
//! See `examples/notes.rs` for the whole program.

pub mod calllog;
mod desk;
pub mod forward;
pub mod http;
mod listen;
mod location;
#[cfg(windows)]
pub mod pipe;
pub mod relay;
#[cfg(unix)]
pub mod socket;

use std::path::PathBuf;

pub use desk::{Call, CallError, Client, Connection, Desk, HTTP_IDLE, UNNAMED, Wake};
pub use listen::ListenState;
pub use rmcp;

/// The name and the locations of the app. Use the same one in both the app and the relay.
#[derive(Clone, Debug)]
pub struct App {
    /// The name of the app in texts shown to the AI.
    pub title: String,
    /// The start of the name of the pipe (Windows), and the name of the folder for the socket (Linux). It
    /// must not collide with other apps. If it changes, relays of earlier versions can no longer connect.
    pub channel: String,
    /// The name of the executable of the app (without `.exe`). Put it in the same folder as the relay.
    pub exe: String,
    /// The name of the executable of the relay (without `.exe`).
    pub relay: String,
    /// The file where the app writes its own location ([`App::record_location`]). Used when the relay does
    /// not find the app next to itself.
    pub location_file: Option<PathBuf>,
    /// The folder for the log of calls. Without it, nothing is logged.
    pub log_dir: Option<PathBuf>,
    /// What to advise the AI when the connection was cut after a change was sent and it is unknown whether it
    /// arrived (one English sentence).
    pub after_lost_change: String,
}

impl App {
    /// `title` is the name of the product, and `exe` and `relay` are the names of the executables (without
    /// `.exe`). `channel` becomes the same as `exe`.
    pub fn new(title: impl Into<String>, exe: impl Into<String>, relay: impl Into<String>) -> Self {
        let exe = exe.into();
        Self {
            title: title.into(),
            channel: exe.clone(),
            exe,
            relay: relay.into(),
            location_file: None,
            log_dir: None,
            after_lost_change: "Check whether the change was made before you retry".into(),
        }
    }

    /// The name of the pipe for this user (on Linux, the location of the socket; call it inside tokio).
    pub fn address(&self) -> std::io::Result<String> {
        #[cfg(windows)]
        return pipe::pipe_name(&self.channel);
        #[cfg(unix)]
        return Ok(socket::socket_path(&self.channel)?.to_string_lossy().into_owned());
    }
}
