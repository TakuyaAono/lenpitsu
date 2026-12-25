//! Built-in MCP server (rmcp) and tool definitions. Listens only on a named pipe (same user only) and
//! 127.0.0.1.
//!
//! - [`tools`] — what the tools do (can be tested apart from connections). The side that holds the documents
//!   implements [`Host`]
//! - [`server`] — the rmcp server. Passes calls to the UI thread through [`Bridge`]
//! - `pipe` — name and access rights of the named pipe (Windows)
//! - `socket` — the Unix domain socket used in its place (Linux)
//! - [`forward`] — server of the stdio relay. [`calllog`] — log of the tool calls of the relay (never records
//!   document text)
//! - [`start_pipe_server`] — starts listening on the named pipe in another thread

pub mod calllog;
pub mod forward;
pub mod http;
pub mod location;
#[cfg(windows)]
pub mod pipe;
pub mod prompts;
pub mod server;
#[cfg(unix)]
pub mod socket;
pub mod tools;

pub use server::{Bridge, Call, Client, DocServer, HTTP_IDLE, Wake};
pub use tools::{DocEntry, FailReason, Host, LogEntry, LogResult, Proposed, Request};

/// The name used in the log for an AI app that gave no name.
pub const UNNAMED: &str = "unknown client";

/// State of listening (shown on screen).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListenState {
    Listening(String),
    Failed(String),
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
    let maker = bridge.server_maker();
    std::thread::Builder::new()
        .name("lenpitsu-mcp".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => return on_state(ListenState::Failed(e.to_string())),
            };
            rt.block_on(async move {
                #[cfg(windows)]
                let run = async {
                    let name = match name {
                        Some(n) => n,
                        None => pipe::pipe_name()?,
                    };
                    let mut sec = pipe::OwnerOnly::new()?;
                    let mut server = pipe::create_server(&name, true, &mut sec)?;
                    on_state(ListenState::Listening(name.clone()));
                    let mut failures = 0;
                    loop {
                        let r = server.connect().await;
                        // Create the next listener first, then hand over the connected one. One failure does
                        // not end it
                        let next = loop {
                            match pipe::create_server(&name, false, &mut sec) {
                                Ok(s) => break s,
                                Err(e) if failures >= 10 => return Err(e),
                                Err(_) => {
                                    failures += 1;
                                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                                }
                            }
                        };
                        let connected = std::mem::replace(&mut server, next);
                        match r {
                            Ok(()) => failures = 0,
                            Err(e) if failures >= 10 => return Err(e),
                            Err(_) => {
                                failures += 1;
                                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                                continue;
                            }
                        }
                        let svc = maker();
                        tokio::spawn(async move {
                            let _ = svc.serve_io(connected).await;
                        });
                    }
                    #[allow(unreachable_code)]
                    Ok::<(), std::io::Error>(())
                };
                #[cfg(unix)]
                let run = async {
                    let path = match name {
                        Some(n) => n.into(),
                        None => socket::socket_path()?,
                    };
                    let server = socket::Server::bind(&path)?;
                    on_state(ListenState::Listening(path.display().to_string()));
                    let mut failures = 0;
                    loop {
                        match server.accept().await {
                            Ok(s) => {
                                failures = 0;
                                let svc = maker();
                                tokio::spawn(async move {
                                    let _ = svc.serve_io(s).await;
                                });
                            }
                            Err(e) if failures >= 10 => return Err(e),
                            // One failure does not end it
                            Err(_) => {
                                failures += 1;
                                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                            }
                        }
                    }
                    #[allow(unreachable_code)]
                    Ok::<(), std::io::Error>(())
                };
                if let Err(e) = run.await {
                    // On Windows, ERROR_ACCESS_DENIED: another Lenpitsu (or another process) has a pipe of
                    // the same name
                    let in_use = if cfg!(windows) { e.raw_os_error() == Some(5) } else { e.kind() == std::io::ErrorKind::AddrInUse };
                    let msg = if in_use {
                        pw_i18n::tr("connect-pipe-in-use")
                    } else {
                        e.to_string()
                    };
                    on_state(ListenState::Failed(msg));
                }
            });
        })
}
