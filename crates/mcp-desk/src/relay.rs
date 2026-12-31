//! The relay started by AI apps of the stdio kind (such as Claude Desktop).
//!
//! It speaks MCP over standard input and output, and answers the list of tools, the prompts and the server
//! information itself. Only when the AI calls a tool does it connect to the pipe of the running app (a socket
//! on Linux) and send the call ([`crate::forward`]). This keeps the window of the app from opening just
//! because the AI app started. If the app is already running, it connects before a tool is used (so that the
//! screen of the app can show the connected AI apps; it looks every 5 seconds). If the app is not running,
//! then when a tool is called it starts the executable at the location the app recorded, or the one in the
//! same folder, and connects.
//!
//! A relay in an extension of an AI app (.mcpb) stays old until it is installed again. The same goes for the
//! relay in the old folder after a new version of the app was extracted to another folder. So the relay next
//! to the app that was opened last is run as a child, and standard input and output are passed to it as they
//! are. If it is not found or cannot be started, this one works by itself.
//!
//! It does not connect if the process it reached does not belong to the same user (in case the name was taken
//! over).
//!
//! Standard output is used for MCP, so messages go to standard error.

use std::io;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rmcp::{ServerHandler, ServiceExt};

use self::os::{Channel, Trouble};
use crate::App;
use crate::calllog::CallLog;
use crate::forward::{Attach, Connect, Forwarder, Io};

/// The argument given to the relay that takes over, so that it does not hand over to yet another relay.
const DIRECT: &str = "--direct";

/// The contents of `main` of the relay. Runs until the AI app closes it.
///
/// `local` makes the server that answers the list of tools and so on (use [`crate::Connection::detached`]).
/// `version` is the version written to the log.
pub fn main<S: ServerHandler + Clone>(app: App, local: impl FnOnce() -> S, version: &str) -> ExitCode {
    if let Some(code) = hand_over(&app) {
        return code;
    }
    let name = app.relay.clone();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
    match rt.and_then(|rt| rt.block_on(run(app, local(), version))) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{name}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Hands over to the relay next to the app, and returns how it ended. `None` if it does not hand over.
fn hand_over(app: &App) -> Option<ExitCode> {
    if std::env::args_os().any(|a| a == DIRECT) {
        return None;
    }
    let relay = app.newer_relay(&std::env::current_exe().ok()?)?;
    match os::run_instead(&relay, DIRECT) {
        Ok(code) => Some(code),
        Err(e) => {
            eprintln!("{}: {}: {e}", app.relay, relay.display());
            None
        }
    }
}

/// How long to wait for a free pipe instance.
const BUSY_WAIT: Duration = Duration::from_secs(10);
/// How long to wait for the app to start.
const START_WAIT: Duration = Duration::from_secs(30);

/// Speaks MCP over standard input and output, and runs until the AI app closes it.
async fn run<S: ServerHandler + Clone>(app: App, local: S, version: &str) -> io::Result<()> {
    let log = app.log_dir.as_ref().map(|d| Arc::new(CallLog::new(d)));
    if let Some(log) = &log {
        log.started(version);
    }
    let address = app.address()?;
    let (at, title) = (address.clone(), app.title.clone());
    let attach: Attach = Arc::new(move || {
        let (at, title) = (at.clone(), title.clone());
        Box::pin(async move {
            match os::open(&at).await {
                Ok(p) => same_user(p, &title).map(Some),
                // Not running, or the pipe is busy. Looks again next time
                Err(e) if os::trouble(&e).is_some() => Ok(None),
                Err(e) => Err(e),
            }
        })
    });
    let (it, launch_log) = (Arc::new(app.clone()), log.clone());
    let connect: Connect = Arc::new(move || {
        let (it, address, log) = (it.clone(), address.clone(), launch_log.clone());
        Box::pin(async move { same_user(connect(&it, &address, log.as_deref()).await?, &it.title) })
    });
    let mut forwarder = Forwarder::new(app, local, connect);
    if let Some(log) = log {
        forwarder = forwarder.with_log(log);
    }
    let keep = forwarder.clone();
    let server = forwarder
        .serve((tokio::io::stdin(), tokio::io::stdout()))
        .await
        .map_err(|e| io::Error::other(e.to_string()))?;
    tokio::select! {
        r = server.waiting() => r.map(|_| ()).map_err(|e| io::Error::other(e.to_string())),
        _ = keep.keep_attached(attach) => Ok(()),
    }
}

/// Returns the end if what it connected to is the app of the same user.
fn same_user(pipe: Channel, title: &str) -> io::Result<Box<dyn Io>> {
    if !os::is_same_user(&pipe)? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("the other end of the pipe is not {title} run by the same user; not connecting"),
        ));
    }
    Ok(Box::new(pipe))
}

async fn connect(app: &App, address: &str, log: Option<&CallLog>) -> io::Result<Channel> {
    let mut launched: Option<Instant> = None;
    let mut busy: Option<Instant> = None;
    loop {
        let e = match os::open(address).await {
            Ok(p) => return Ok(p),
            Err(e) => e,
        };
        match os::trouble(&e) {
            Some(Trouble::Busy) => {
                if busy.get_or_insert_with(Instant::now).elapsed() > BUSY_WAIT {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, format!("{} is running, but it is busy with other connections", app.title)));
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Some(Trouble::NotRunning) => {
                match launched {
                    None => {
                        launch(app)?;
                        if let Some(log) = log {
                            log.launched_app();
                        }
                        launched = Some(Instant::now());
                    }
                    Some(t) if t.elapsed() > START_WAIT => {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            format!("started {}, but it did not start listening", app.title),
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

/// Starts the app. The app has to stay even if the client ends this relay, so
/// it is started outside the job (the unit that the AI app ends together) if possible.
fn launch(app: &App) -> io::Result<()> {
    let me = std::env::current_exe()?;
    let dir = me.parent().unwrap_or(Path::new("."));
    let exe = app.find_app(dir).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("{0} is not running, and its location is unknown. Ask the user to start {0} once", app.title),
        )
    })?;
    eprintln!("{}: starting {}", app.relay, app.title);
    os::start(&exe, &app.title)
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

    /// ERROR_FILE_NOT_FOUND (no pipe = the app is not running).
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
            // Lets the app started by the relay that took over stay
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

    pub async fn open(name: &str) -> io::Result<Channel> {
        ClientOptions::new().open(name)
    }

    pub fn is_same_user(pipe: &Channel) -> io::Result<bool> {
        crate::pipe::server_is_same_user(windows::Win32::Foundation::HANDLE(pipe.as_raw_handle()))
    }

    pub fn start(exe: &Path, _title: &str) -> io::Result<()> {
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
            // There is no socket, or it was left by an app that crashed
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => Some(Trouble::NotRunning),
            io::ErrorKind::WouldBlock => Some(Trouble::Busy),
            _ => None,
        }
    }

    /// Is replaced by `relay` (returns only on failure).
    pub fn run_instead(relay: &Path, arg: &str) -> io::Result<std::process::ExitCode> {
        Err(Command::new(relay).arg(arg).exec())
    }

    /// If none is free, it returns `WouldBlock` without waiting.
    pub async fn open(path: &str) -> io::Result<Channel> {
        UnixStream::connect(path).await
    }

    pub fn is_same_user(s: &Channel) -> io::Result<bool> {
        crate::socket::is_same_user(s)
    }

    /// The environment variables needed to run where there is a screen, and those that decide how the app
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

    /// AI apps may pass only fixed environment variables such as `HOME` to the relay, and then the app cannot
    /// open its window. Looks for the missing ones by going up through the processes that started the relay
    /// (those of the same user).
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

    pub fn start(exe: &Path, title: &str) -> io::Result<()> {
        let env = missing_env();
        let screen = |k: &str| std::env::var_os(k).is_some() || env.iter().any(|e| e.0 == k);
        if cfg!(target_os = "linux") && !screen("DISPLAY") && !screen("WAYLAND_DISPLAY") {
            return Err(io::Error::other(format!("{title} is not running, and there is no screen to open it on. Ask the user to start {title}")));
        }
        let mut child = Command::new(exe)
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Keeps the app from being ended too when the client ends the relays together
            .process_group(0)
            .spawn()?;
        // Waits in the background, so that an app that was closed first does not stay behind as a finished
        // process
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
