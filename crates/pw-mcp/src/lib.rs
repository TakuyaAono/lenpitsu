//! The built-in MCP server (rmcp) and the definitions of the tools. It listens only on a named pipe (same
//! user only) and on 127.0.0.1.
//!
//! - [`tools`] — what the tools do (can be tested apart from the connection). The side that holds the
//!   documents implements [`Host`]
//! - [`server`] — the rmcp server. Hands calls to the UI thread through [`Bridge`]
//! - [`start_pipe_server`] — starts listening on the named pipe on another thread
//!
//! Listening, the relay, the list of connected AI apps and the log of calls are in the separate crate
//! `mcp-desk`.

pub mod http;
pub mod location;
pub mod prompts;
pub mod server;
pub mod tools;

#[cfg(windows)]
pub use mcp_desk::pipe;
#[cfg(unix)]
pub use mcp_desk::socket;
pub use mcp_desk::{Client, HTTP_IDLE, UNNAMED, Wake, calllog};
pub use server::{Bridge, DocServer};
pub use tools::{DocEntry, FailReason, Host, LogEntry, LogResult, Proposed, Request};

/// The name of Lenpitsu in texts shown to the AI.
const TITLE: &str = "Lenpitsu";

/// The name and the locations of Lenpitsu (Lenpitsu and the relay use the same one). The names do not change,
/// so that relays and registrations of earlier versions keep working.
pub fn app() -> mcp_desk::App {
    mcp_desk::App {
        channel: if cfg!(windows) { "postword" } else { "lenpitsu" }.into(),
        location_file: location::default_file(),
        log_dir: log_dir(),
        after_lost_change: "Read the document again before you retry".into(),
        ..mcp_desk::App::new(TITLE, "lenpitsu", "lenpitsu-mcp")
    }
}

/// Where the log of the relay (`relay.log`) is: `POSTWORD_LOG_DIR` (for tests), or else `logs` in the place
/// for working files ([`pw_dirs::local`]).
fn log_dir() -> Option<std::path::PathBuf> {
    let set = std::env::var_os("POSTWORD_LOG_DIR").filter(|d| !d.is_empty());
    set.map(Into::into).or_else(|| pw_dirs::local().map(|d| d.join("logs")))
}

/// State of listening (shown on screen).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListenState {
    Listening(String),
    Failed(String),
}

impl From<mcp_desk::ListenState> for ListenState {
    fn from(s: mcp_desk::ListenState) -> Self {
        match s {
            mcp_desk::ListenState::Listening(at) => Self::Listening(at),
            mcp_desk::ListenState::InUse => Self::Failed(pw_i18n::tr("connect-pipe-in-use")),
            mcp_desk::ListenState::Failed(e) => Self::Failed(e.to_string()),
        }
    }
}

/// Starts listening on the named pipe of this user (a socket on Linux) in another thread. Makes a server from
/// `bridge` for each connection. The result (listening, or failed) is reported through `on_state`.
pub fn start_pipe_server(
    bridge: &Bridge,
    on_state: impl Fn(ListenState) + Send + 'static,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    start_pipe_server_named(bridge, None, on_state)
}

/// [`start_pipe_server`] with a name that can be specified (`None` means the name for this user; tests use
/// other names).
pub fn start_pipe_server_named(
    bridge: &Bridge,
    name: Option<String>,
    on_state: impl Fn(ListenState) + Send + 'static,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    let address = move || name.map_or_else(|| app().address(), Ok);
    bridge.desk.listen(address, DocServer::new, move |s| on_state(s.into()))
}
