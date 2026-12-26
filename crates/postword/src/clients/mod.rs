//! Registration with AI clients (the buttons of the "Connecting AI" window). Saves the user from editing
//! settings files by hand (a mandatory requirement).
//!
//! To avoid depending on a particular AI, the differences between clients are written in definition files
//! ([`def`]). A new client only needs one more definition file. For the format, see `docs/clients.md`.
//!
//! The registered name is [`SERVER_NAME`].

pub mod def;
mod edit;
mod panel;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use pw_i18n::t;
use pw_mcp::location::RELAY_EXE;

pub use def::Definition;
pub use panel::Panel;
pub(crate) use panel::step;

/// The name written in the settings of clients.
pub const SERVER_NAME: &str = "lenpitsu";

/// State of the registration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// The client was not found.
    NotInstalled,
    NotRegistered,
    /// Registered with this relay.
    Registered,
    /// Registered with a relay in another place (Lenpitsu was moved, a development build and so on).
    Elsewhere(String),
    /// Not registered in the settings file, but installed as an extension.
    Extension,
    /// Installed as an extension, but an earlier version that is not updated together with Lenpitsu. It
    /// works, but updating is recommended.
    ExtensionOld,
    /// Not registered in the settings file; the extension is installed but disabled.
    ExtensionOff,
    /// Both registered in the settings file and installed as an extension (the same tools appear twice).
    Doubled,
    /// The settings file cannot be read.
    Unreadable(String),
}

/// Turns the name an AI app gives into the name in the list. If it is not in the list, the name it gives as
/// is. If it gives none, says so.
pub fn display_name(reported: &str) -> String {
    if reported == pw_mcp::UNNAMED || reported.trim().is_empty() {
        return pw_i18n::t!("ai-app-unnamed");
    }
    static DEFS: std::sync::OnceLock<Vec<Definition>> = std::sync::OnceLock::new();
    let defs = DEFS.get_or_init(|| def::load(def::user_dir().as_deref()).0);
    name_in(defs, reported)
}

fn name_in(defs: &[Definition], reported: &str) -> String {
    let same = |pattern: &String| match pattern.strip_suffix('*') {
        Some(head) => reported.starts_with(head),
        None => pattern == reported,
    };
    defs.iter().find(|d| d.client_names.iter().any(same)).map_or(reported, |d| &d.name).to_string()
}

fn file_status(path: &Path, d: &Definition, relay: &Path) -> Status {
    match edit::entry(path, &d.config) {
        Err(e) => Status::Unreadable(e),
        Ok(None) => Status::NotRegistered,
        Ok(Some(entry)) => match edit::command_of(&entry) {
            Some(c) if Path::new(c) == relay => Status::Registered,
            Some(c) => Status::Elsewhere(c.to_string()),
            None => Status::Elsewhere(t!("client-no-command")),
        },
    }
}

/// State of the registration. With several settings files, if even one is not registered, returns that state.
pub fn status(d: &Definition, relay: &Path) -> Status {
    status_in(d, relay, &def::system_env)
}

fn status_in(d: &Definition, relay: &Path, env: def::Env<'_>) -> Status {
    if d.cli.is_some() && d.program(env).is_none() {
        return Status::NotInstalled;
    }
    let files = d.config_files(env);
    if files.is_empty() {
        return Status::NotInstalled;
    }
    let all: Vec<Status> = files.iter().map(|p| file_status(p, d, relay)).collect();
    if let Some(on) = d.extension_on(env) {
        if on && all.iter().any(|s| matches!(s, Status::Registered | Status::Elsewhere(_))) {
            return Status::Doubled;
        }
        if all.iter().all(|s| *s == Status::NotRegistered) {
            return match on {
                false => Status::ExtensionOff,
                true if d.extension_is_old(env) => Status::ExtensionOld,
                true => Status::Extension,
            };
        }
    }
    all.into_iter().find(|s| *s != Status::Registered).unwrap_or(Status::Registered)
}

/// Registers.
pub fn register(d: &Definition, relay: &Path) -> Result<(), String> {
    register_in(d, relay, &def::system_env)
}

fn register_in(d: &Definition, relay: &Path, env: def::Env<'_>) -> Result<(), String> {
    if let Some(cli) = &d.cli {
        if run(d, &cli.add, relay, env).is_ok() && status_in(d, relay, env) == Status::Registered {
            return Ok(());
        }
        // If an earlier registration (such as a relay in another place) prevents adding, remove it first and
        // then add
        let removed = run(d, &cli.remove, relay, env).is_ok();
        return run(d, &cli.add, relay, env).map_err(|e| if removed { t!("client-old-removed", error = e) } else { e });
    }
    each_file(d, env, |p| edit::add(p, &d.config, relay))
}

/// Removes the registration.
pub fn unregister(d: &Definition, relay: &Path) -> Result<(), String> {
    unregister_in(d, relay, &def::system_env)
}

fn unregister_in(d: &Definition, relay: &Path, env: def::Env<'_>) -> Result<(), String> {
    match &d.cli {
        Some(cli) => run(d, &cli.remove, relay, env),
        None => each_file(d, env, |p| edit::remove(p, &d.config)),
    }
}

fn each_file(d: &Definition, env: def::Env<'_>, f: impl Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    let files = d.config_files(env);
    if files.is_empty() {
        return Err(t!("client-not-found", client = d.name.as_str()));
    }
    let errs: Vec<String> = files.iter().filter_map(|p| f(p).err().map(|e| format!("{}: {e}", p.display()))).collect();
    if errs.is_empty() { Ok(()) } else { Err(errs.join(" / ")) }
}

/// Runs a command of the client (without a console window).
fn run(d: &Definition, args: &[String], relay: &Path, env: def::Env<'_>) -> Result<(), String> {
    let exe = d.program(env).ok_or_else(|| t!("client-not-found", client = d.name.as_str()))?;
    let mut cmd = if exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd")) {
        let mut c = std::process::Command::new("cmd");
        c.arg("/C").arg(&exe);
        c
    } else {
        std::process::Command::new(&exe)
    };
    let relay = relay.to_string_lossy();
    cmd.args(args.iter().map(|a| a.replace("{relay}", &relay).replace("{name}", SERVER_NAME)));
    cmd.stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| t!("client-run-failed", client = d.name.as_str(), error = e.to_string()))?;
    if out.status.success() {
        return Ok(());
    }
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Err(text.trim().to_string())
}

/// Passes the extension file to the client (the user decides whether to install it on the screen of the
/// client). If there is nothing to pass it to, opens the folder with the file selected. Other AI apps use the
/// `.mcpb` format too, so the file association is neither used nor changed.
fn open_extension(d: &Definition, file: &Path) -> Result<(), String> {
    std::fs::metadata(file).map_err(|e| e.to_string())?;
    let Some(exe) = d.extension_opener(&def::system_env) else {
        return crate::folder::show(file).map_err(|e| e.to_string());
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(file).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// The Lenpitsu extension file (next to `lenpitsu.exe` in the distribution).
const EXTENSION_FILE: &str = "lenpitsu.mcpb";

/// The extension file in the same folder as the running `lenpitsu.exe`.
fn extension_file() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name(EXTENSION_FILE)).filter(|p| p.is_file())
}

/// The relay of this Lenpitsu (`lenpitsu-mcp.exe` in the same folder as `lenpitsu.exe`).
pub fn relay_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    // When run from tests or examples, it is one level up (target\debug)
    [dir.join(RELAY_EXE), dir.parent()?.join(RELAY_EXE)]
        .into_iter()
        .find(|p| p.is_file())
        .or_else(|| Some(dir.join(RELAY_EXE)))
}
