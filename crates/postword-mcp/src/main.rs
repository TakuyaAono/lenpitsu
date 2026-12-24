//! Relay started by stdio MCP clients (Claude Desktop and others).
//!
//! Speaks MCP on standard input and output, and answers the list of tools, the prompts and the server
//! information itself. Only when the AI calls a tool does it connect to the named pipe of the running
//! Lenpitsu (`\\.\pipe\postword-<SID of the user>`) and send the call (`pw_mcp::forward`), so that a client
//! merely starting up does not open a Lenpitsu window. If Lenpitsu is already running, it connects before a
//! tool is used (to show the connected AI apps on the screen of Lenpitsu. Checked every 5 seconds). If
//! Lenpitsu is not running when a tool is called, it starts `lenpitsu.exe` in the same folder (or, failing
//! that, at the location Lenpitsu recorded; `pw_mcp::location`) and then connects. It does not connect if the
//! other end is not a process of the same user (a guard against someone taking over the name).
//!
//! Standard output carries the MCP traffic, so notices go to standard error.
//!
//! The names of the tools called and whether they succeeded are also kept in
//! `%LOCALAPPDATA%\PostWord\logs\relay.log` (`pw_mcp::calllog`; only on this PC, never the text of documents,
//! rotated at 1 MiB with up to 3 old files).

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("lenpitsu-mcp: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    match rt.block_on(relay::run()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lenpitsu-mcp: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("lenpitsu-mcp: this OS is not supported yet");
    std::process::exit(1);
}

#[cfg(windows)]
mod relay {
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use rmcp::ServiceExt;
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};

    /// ERROR_FILE_NOT_FOUND (no pipe = Lenpitsu is not running).
    const NOT_FOUND: i32 = 2;
    /// ERROR_PIPE_BUSY (all instances are in use; one frees up after a short wait).
    const BUSY: i32 = 231;
    /// How long to wait for a free pipe instance.
    const BUSY_WAIT: Duration = Duration::from_secs(10);
    /// How long to wait for Lenpitsu to start.
    const START_WAIT: Duration = Duration::from_secs(30);

    pub async fn run() -> io::Result<()> {
        let log = pw_mcp::calllog::CallLog::open_default().map(Arc::new);
        if let Some(log) = &log {
            log.started(env!("CARGO_PKG_VERSION"));
        }
        let name = pw_mcp::pipe::pipe_name()?;
        let launch_log = log.clone();
        let attach_name = name.clone();
        let attach: pw_mcp::forward::Attach = Arc::new(move || {
            let r = match ClientOptions::new().open(&attach_name) {
                Ok(p) => same_user(p).map(Some),
                // Not running, or the pipe is busy. Looks again next time
                Err(e) if matches!(e.raw_os_error(), Some(NOT_FOUND | BUSY)) => Ok(None),
                Err(e) => Err(e),
            };
            Box::pin(async move { r })
        });
        let connect: pw_mcp::forward::Connect = Arc::new(move || {
            let name = name.clone();
            let log = launch_log.clone();
            Box::pin(async move {
                same_user(connect(&name, log.as_deref()).await?)
            })
        });
        let mut forwarder = pw_mcp::forward::Forwarder::new(connect);
        if let Some(log) = log {
            forwarder = forwarder.with_log(log);
        }
        let keep = forwarder.clone();
        let server = forwarder
            .serve((tokio::io::stdin(), tokio::io::stdout()))
            .await
            .map_err(|e| io::Error::other(e.to_string()))?;
        // Runs until the client closes
        tokio::select! {
            r = server.waiting() => r.map(|_| ()).map_err(|e| io::Error::other(e.to_string())),
            _ = keep.keep_attached(attach) => Ok(()),
        }
    }

    /// If the other end is a Lenpitsu of the same user, returns that pipe.
    fn same_user(pipe: NamedPipeClient) -> io::Result<Box<dyn pw_mcp::forward::Io>> {
        let handle = windows::Win32::Foundation::HANDLE(pipe.as_raw_handle());
        if !pw_mcp::pipe::server_is_same_user(handle)? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the other end of the pipe is not Lenpitsu run by the same user; not connecting",
            ));
        }
        Ok(Box::new(pipe))
    }

    async fn connect(name: &str, log: Option<&pw_mcp::calllog::CallLog>) -> io::Result<NamedPipeClient> {
        let mut launched: Option<Instant> = None;
        let mut busy: Option<Instant> = None;
        loop {
            match ClientOptions::new().open(name) {
                Ok(p) => return Ok(p),
                Err(e) if e.raw_os_error() == Some(BUSY) => {
                    if busy.get_or_insert_with(Instant::now).elapsed() > BUSY_WAIT {
                        return Err(io::Error::new(io::ErrorKind::TimedOut, "Lenpitsu is running, but it is busy with other connections"));
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(e) if e.raw_os_error() == Some(NOT_FOUND) => {
                    match launched {
                        None => {
                            launch()?;
                            if let Some(log) = log {
                                log.launched_app();
                            }
                            launched = Some(Instant::now());
                        }
                        Some(t) if t.elapsed() > START_WAIT => {
                            return Err(io::Error::new(
                                io::ErrorKind::TimedOut,
                                "started Lenpitsu, but it did not start listening",
                            ));
                        }
                        Some(_) => {}
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Starts Lenpitsu. Lenpitsu should stay when the client ends this relay, so
    /// start it outside the job (the unit a client terminates as a whole) if possible.
    fn launch() -> io::Result<()> {
        use std::os::windows::process::CommandExt;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        let me = std::env::current_exe()?;
        let dir = me.parent().unwrap_or(std::path::Path::new("."));
        let exe = pw_mcp::location::find_app(dir, pw_mcp::location::default_file().as_deref()).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Lenpitsu is not running, and its location is unknown. Ask the user to start Lenpitsu once",
            )
        })?;
        eprintln!("lenpitsu-mcp: starting Lenpitsu");
        let mut cmd = std::process::Command::new(&exe);
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        match cmd
            .creation_flags(CREATE_BREAKAWAY_FROM_JOB | DETACHED_PROCESS)
            .spawn()
        {
            Ok(_) => Ok(()),
            // If leaving the job is not allowed, start it as is
            Err(_) => std::process::Command::new(&exe)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .creation_flags(DETACHED_PROCESS)
                .spawn()
                .map(|_| ()),
        }
    }
}
