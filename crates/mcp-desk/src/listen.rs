//! Listens for relays of the same user on a pipe (a socket on Linux).

use std::io;
use std::time::Duration;

use rmcp::ServerHandler;

use crate::{Connection, Desk};

/// The state of listening.
#[derive(Debug)]
pub enum ListenState {
    /// It is listening (the name of the pipe, or the location of the socket).
    Listening(String),
    /// Another window of the app (or another process) is using the same name.
    InUse,
    /// It cannot listen.
    Failed(io::Error),
}

/// How many failures in a row end the listening.
const TRIES: u32 = 10;
const PAUSE: Duration = Duration::from_millis(200);

impl<R: Send + 'static, A: Send + 'static> Desk<R, A> {
    /// Listens on `address` (normally [`crate::App::address`]; fails if it returns `None`) on another thread.
    /// Makes a server with `make` for each connection. Tells through `on_state` whether it is listening or
    /// failed.
    pub fn listen<S: ServerHandler>(
        &self,
        address: impl FnOnce() -> io::Result<String> + Send + 'static,
        make: impl Fn(Connection<R, A>) -> S + Send + 'static,
        on_state: impl Fn(ListenState) + Send + 'static,
    ) -> io::Result<std::thread::JoinHandle<()>> {
        let connections = self.connections_maker(false);
        std::thread::Builder::new().name("mcp-desk".into()).spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => return on_state(ListenState::Failed(e)),
            };
            let run = async {
                let address = address()?;
                accept(&address, || on_state(ListenState::Listening(address.clone())), |io| {
                    let c = connections();
                    let server = make(c.clone());
                    tokio::spawn(async move {
                        let _ = c.serve(server, io).await;
                    });
                })
                .await
            };
            if let Err(e) = rt.block_on(run) {
                // ERROR_ACCESS_DENIED on Windows: another process holds a pipe with the same name
                let in_use = if cfg!(windows) { e.raw_os_error() == Some(5) } else { e.kind() == io::ErrorKind::AddrInUse };
                on_state(if in_use { ListenState::InUse } else { ListenState::Failed(e) });
            }
        })
    }
}

/// Listens, and keeps passing what connected to `serve`. One failure does not end it. It returns only when it
/// fails.
#[cfg(windows)]
async fn accept(
    name: &str,
    ready: impl FnOnce(),
    serve: impl Fn(tokio::net::windows::named_pipe::NamedPipeServer),
) -> io::Result<()> {
    use crate::pipe;
    let mut sec = pipe::OwnerOnly::new()?;
    let mut server = pipe::create_server(name, true, &mut sec)?;
    ready();
    let mut failures = 0;
    loop {
        let r = server.connect().await;
        // Makes the next listening end first, and then passes on what connected
        let next = loop {
            match pipe::create_server(name, false, &mut sec) {
                Ok(s) => break s,
                Err(e) if failures >= TRIES => return Err(e),
                Err(_) => {
                    failures += 1;
                    tokio::time::sleep(PAUSE).await;
                }
            }
        };
        let connected = std::mem::replace(&mut server, next);
        match r {
            Ok(()) => {
                failures = 0;
                serve(connected);
            }
            Err(e) if failures >= TRIES => return Err(e),
            Err(_) => {
                failures += 1;
                tokio::time::sleep(PAUSE).await;
            }
        }
    }
}

/// Listens, and keeps passing what connected to `serve`. One failure does not end it. It returns only when it
/// fails.
#[cfg(unix)]
async fn accept(path: &str, ready: impl FnOnce(), serve: impl Fn(tokio::net::UnixStream)) -> io::Result<()> {
    let server = crate::socket::Server::bind(std::path::Path::new(path))?;
    ready();
    let mut failures = 0;
    loop {
        match server.accept().await {
            Ok(s) => {
                failures = 0;
                serve(s);
            }
            Err(e) if failures >= TRIES => return Err(e),
            Err(_) => {
                failures += 1;
                tokio::time::sleep(PAUSE).await;
            }
        }
    }
}
