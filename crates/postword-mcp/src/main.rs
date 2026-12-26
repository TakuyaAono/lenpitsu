//! Relay started by stdio MCP clients (Claude Desktop and others).
//!
//! Speaks MCP on standard input and output, and answers the list of tools, the prompts and the server
//! information itself. Only when the AI calls a tool does it connect to the named pipe of the running
//! Lenpitsu (`\\.\pipe\postword-<SID of the user>`; on Linux a socket, `pw_mcp::socket`) and send the call
//! (`pw_mcp::forward`), so that a client merely starting up does not open a Lenpitsu window. If Lenpitsu is
//! already running, it connects before a tool is used (to show the connected AI apps on the screen of
//! Lenpitsu. Checked every 5 seconds). If Lenpitsu is not running when a tool is called, it starts
//! `lenpitsu.exe` (`lenpitsu` on Linux) in the same folder (or, failing that, at the location Lenpitsu
//! recorded; `pw_mcp::location`) and then connects.
//!
//! A relay inside a Claude Desktop extension (.mcpb) stays old unless it is reinstalled. The same goes for
//! the relay in the earlier folder when a new Lenpitsu is extracted to another folder. So it runs the relay
//! next to the Lenpitsu opened last as a child and passes standard input and output straight through
//! ([`hand_over`]). If that is not found or cannot be started, it does the work itself.
//!
//! It does not connect if the other end is not a process of the same user (a guard against someone taking
//! over the name).
//!
//! Standard output carries the MCP traffic, so notices go to standard error.
//!
//! The names of the tools called and whether they succeeded are also kept in
//! `%LOCALAPPDATA%\PostWord\logs\relay.log` (`~/.local/share/lenpitsu/logs/relay.log` on Linux;
//! `pw_mcp::calllog`; only on this PC, never the text of documents, rotated at 1 MiB with up to 3 old files).

/// The argument given to the relay that takes over, so that it does not hand over to yet another relay.
const DIRECT: &str = "--direct";

/// Hands over to the relay next to Lenpitsu, and returns how it ended once it ends. `None` if it does not
/// hand over.
fn hand_over() -> Option<std::process::ExitCode> {
    if std::env::args_os().any(|a| a == DIRECT) {
        return None;
    }
    let me = std::env::current_exe().ok()?;
    let relay = pw_mcp::location::find_relay(&me, pw_mcp::location::default_file().as_deref())?;
    match os::run_instead(&relay, DIRECT) {
        Ok(code) => Some(code),
        Err(e) => {
            eprintln!("lenpitsu-mcp: {}: {e}", relay.display());
            None
        }
    }
}

fn main() -> std::process::ExitCode {
    if let Some(code) = hand_over() {
        return code;
    }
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

mod relay {
    use std::io;
    use std::path::Path;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use rmcp::ServiceExt;

    use super::os::{self, Channel, Trouble};

    /// How long to wait for a free pipe instance.
    const BUSY_WAIT: Duration = Duration::from_secs(10);
    /// How long to wait for Lenpitsu to start.
    const START_WAIT: Duration = Duration::from_secs(30);

    pub async fn run() -> io::Result<()> {
        let log = pw_mcp::calllog::CallLog::open_default().map(Arc::new);
        if let Some(log) = &log {
            log.started(env!("LENPITSU_VERSION"));
        }
        let name = os::address()?;
        let launch_log = log.clone();
        let attach_name = name.clone();
        let attach: pw_mcp::forward::Attach = Arc::new(move || {
            let name = attach_name.clone();
            Box::pin(async move {
                match os::open(&name).await {
                    Ok(p) => same_user(p).map(Some),
                    // Not running, or the pipe is busy. Looks again next time
                    Err(e) if os::trouble(&e).is_some() => Ok(None),
                    Err(e) => Err(e),
                }
            })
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
    fn same_user(pipe: Channel) -> io::Result<Box<dyn pw_mcp::forward::Io>> {
        if !os::is_same_user(&pipe)? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the other end of the pipe is not Lenpitsu run by the same user; not connecting",
            ));
        }
        Ok(Box::new(pipe))
    }

    async fn connect(name: &str, log: Option<&pw_mcp::calllog::CallLog>) -> io::Result<Channel> {
        let mut launched: Option<Instant> = None;
        let mut busy: Option<Instant> = None;
        loop {
            let e = match os::open(name).await {
                Ok(p) => return Ok(p),
                Err(e) => e,
            };
            match os::trouble(&e) {
                Some(Trouble::Busy) => {
                    if busy.get_or_insert_with(Instant::now).elapsed() > BUSY_WAIT {
                        return Err(io::Error::new(io::ErrorKind::TimedOut, "Lenpitsu is running, but it is busy with other connections"));
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Some(Trouble::NotRunning) => {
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
                None => return Err(e),
            }
        }
    }

    /// Starts Lenpitsu. Lenpitsu should stay when the client ends this relay, so
    /// start it outside the job (the unit a client terminates as a whole) if possible.
    fn launch() -> io::Result<()> {
        let me = std::env::current_exe()?;
        let dir = me.parent().unwrap_or(Path::new("."));
        let exe = pw_mcp::location::find_app(dir, pw_mcp::location::default_file().as_deref()).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Lenpitsu is not running, and its location is unknown. Ask the user to start Lenpitsu once",
            )
        })?;
        eprintln!("lenpitsu-mcp: starting Lenpitsu");
        os::start(&exe)
    }
}

/// Windows: a named pipe.
#[cfg(windows)]
mod os {
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Command, Stdio};

    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};

    /// ERROR_FILE_NOT_FOUND (no pipe = Lenpitsu is not running).
    const NOT_FOUND: i32 = 2;
    /// ERROR_PIPE_BUSY (all instances are in use; one frees up after a short wait).
    const BUSY: i32 = 231;

    pub type Channel = NamedPipeClient;

    pub enum Trouble {
        NotRunning,
        Busy,
    }

    pub fn trouble(e: &io::Error) -> Option<Trouble> {
        match e.raw_os_error() {
            Some(NOT_FOUND) => Some(Trouble::NotRunning),
            Some(BUSY) => Some(Trouble::Busy),
            _ => None,
        }
    }

    /// Runs `relay` as a child and waits until it ends.
    pub fn run_instead(relay: &Path, arg: &str) -> io::Result<std::process::ExitCode> {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // Made first. If it cannot be made, do not hand over
        let job = Job::new()?;
        let mut child = Command::new(relay).arg(arg).creation_flags(CREATE_NO_WINDOW).spawn()?;
        if let Err(e) = job.add(&child) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        let st = child.wait()?;
        Ok(if st.success() { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
    }

    /// A job so that when this relay is stopped, the relay that took over ends with it.
    struct Job(windows::core::Owned<windows::Win32::Foundation::HANDLE>);

    impl Job {
        fn new() -> io::Result<Self> {
            use windows::Win32::System::JobObjects::*;
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            // A Lenpitsu started by the relay that took over must be able to stay
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
            // SAFETY: only handles the job made here, and the structure passed lives during the call
            unsafe {
                let job = windows::core::Owned::new(CreateJobObjectW(None, None)?);
                SetInformationJobObject(*job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size_of_val(&info) as u32)?;
                Ok(Self(job))
            }
        }

        fn add(&self, child: &std::process::Child) -> io::Result<()> {
            use windows::Win32::{Foundation::HANDLE, System::JobObjects::AssignProcessToJobObject};
            // SAFETY: the handle of the child can be used while `child` holds it
            Ok(unsafe { AssignProcessToJobObject(*self.0, HANDLE(child.as_raw_handle())) }?)
        }
    }

    pub fn address() -> io::Result<String> {
        pw_mcp::pipe::pipe_name()
    }

    pub async fn open(name: &str) -> io::Result<Channel> {
        ClientOptions::new().open(name)
    }

    pub fn is_same_user(pipe: &Channel) -> io::Result<bool> {
        pw_mcp::pipe::server_is_same_user(windows::Win32::Foundation::HANDLE(pipe.as_raw_handle()))
    }

    pub fn start(exe: &Path) -> io::Result<()> {
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        let spawn = |flags| {
            Command::new(exe).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(flags).spawn().map(|_| ())
        };
        // If leaving the job is not allowed, start it as is
        spawn(CREATE_BREAKAWAY_FROM_JOB | DETACHED_PROCESS).or_else(|_| spawn(DETACHED_PROCESS))
    }
}

/// Linux and others: a Unix domain socket.
#[cfg(unix)]
mod os {
    use std::ffi::OsString;
    use std::io;
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::process::{Command, Stdio};

    use tokio::net::UnixStream;

    pub type Channel = UnixStream;

    pub enum Trouble {
        NotRunning,
        Busy,
    }

    pub fn trouble(e: &io::Error) -> Option<Trouble> {
        match e.kind() {
            // There is no socket, or it was left by a Lenpitsu that crashed
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => Some(Trouble::NotRunning),
            io::ErrorKind::WouldBlock => Some(Trouble::Busy),
            _ => None,
        }
    }

    /// Is replaced by `relay` (returns only on failure).
    pub fn run_instead(relay: &Path, arg: &str) -> io::Result<std::process::ExitCode> {
        Err(Command::new(relay).arg(arg).exec())
    }

    pub fn address() -> io::Result<String> {
        Ok(pw_mcp::socket::socket_path()?.to_string_lossy().into_owned())
    }

    /// If none is free, it returns `WouldBlock` without waiting.
    pub async fn open(path: &str) -> io::Result<Channel> {
        UnixStream::connect(path).await
    }

    pub fn is_same_user(s: &Channel) -> io::Result<bool> {
        pw_mcp::socket::is_same_user(s)
    }

    /// Environment variables needed to run where there is a screen, and those that decide how Lenpitsu
    /// behaves.
    fn is_needed(name: &str) -> bool {
        const NAMES: [&str; 11] =
            ["DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "XAUTHORITY", "DBUS_SESSION_BUS_ADDRESS", "XMODIFIERS", "LANG", "LANGUAGE", "DESKTOP_SESSION", "GTK_IM_MODULE", "QT_IM_MODULE"];
        NAMES.contains(&name) || name.starts_with("LC_") || name.starts_with("XDG_")
    }

    /// Takes the needed ones out of the contents of `/proc/<pid>/environ`.
    fn needed(environ: Vec<u8>) -> Vec<(OsString, OsString)> {
        environ
            .split(|b| *b == 0)
            .filter_map(|e| {
                let i = e.iter().position(|b| *b == b'=')?;
                let name = std::str::from_utf8(&e[..i]).ok().filter(|n| is_needed(n))?;
                Some((name.into(), OsString::from_vec(e[i + 1..].to_vec())))
            })
            .collect()
    }

    /// AI apps may pass only certain environment variables such as `HOME` to the relay, and then Lenpitsu
    /// could not open its window. Looks for the missing ones by going up through the processes that started
    /// the relay (those of the same user).
    fn missing_env() -> Vec<(OsString, OsString)> {
        let mut found: Vec<(OsString, OsString)> = Vec::new();
        let mut pid = std::os::unix::process::parent_id();
        while pid > 1 {
            // Those of other users cannot be read
            let Ok(environ) = std::fs::read(format!("/proc/{pid}/environ")) else { break };
            for (k, v) in needed(environ) {
                if std::env::var_os(&k).is_none() && found.iter().all(|f| f.0 != k) {
                    found.push((k, v));
                }
            }
            // "number (name) state parent-number …". The name may contain spaces and parentheses
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            pid = stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().nth(1)?.parse().ok()).unwrap_or(0);
        }
        found
    }

    pub fn start(exe: &Path) -> io::Result<()> {
        let env = missing_env();
        let screen = |k: &str| std::env::var_os(k).is_some() || env.iter().any(|e| e.0 == k);
        if cfg!(target_os = "linux") && !screen("DISPLAY") && !screen("WAYLAND_DISPLAY") {
            return Err(io::Error::other("Lenpitsu is not running, and there is no screen to open it on. Ask the user to start Lenpitsu"));
        }
        let mut child = Command::new(exe)
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // So that Lenpitsu is not taken along when the client ends the relay as a group
            .process_group(0)
            .spawn()?;
        // Waits in the background so that a Lenpitsu closed first does not stay as an ended process
        std::thread::spawn(move || child.wait());
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_the_needed_variables_are_taken() {
            let e = needed(b"DISPLAY=:0\0SECRET_TOKEN=x\0LC_ALL=ja_JP.UTF-8\0broken\0XDG_SESSION_TYPE=a=b\0".to_vec());
            let e: Vec<(&str, &str)> = e.iter().map(|(k, v)| (k.to_str().unwrap(), v.to_str().unwrap())).collect();
            assert_eq!(e, [("DISPLAY", ":0"), ("LC_ALL", "ja_JP.UTF-8"), ("XDG_SESSION_TYPE", "a=b")]);
        }
    }
}
