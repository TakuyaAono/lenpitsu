//! Registers your app's MCP server in the AI apps on this PC (Claude Desktop, Codex, Cursor and others).
//!
//! A part that keeps users from having to write settings files by hand. What differs between AI apps is
//! written in definition files ([`Definition`], TOML), and a new AI app is supported by adding one definition
//! file. Only your own entry is rewritten; other settings, comments and order stay, and the contents before
//! the first change are kept in `<settings file>.<name>-backup`.
//!
//! ```no_run
//! let app = mcp_connect::App::new("my-notes", r"C:\Program Files\MyNotes\my-notes-mcp.exe");
//! let (definitions, _errors) = app.definitions();
//! for d in &definitions {
//!     println!("{}: {:?}", d.name, app.status(d));
//! }
//! ```

mod def;
mod edit;
#[cfg(test)]
mod tests;

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub use def::{Cli, Config, Definition, Env, Extension, Format, Linux, Pick, Training, system_env};

/// The app to register.
#[derive(Clone, Debug)]
pub struct App {
    name: String,
    /// The executable of the MCP server that the AI app starts.
    pub relay: PathBuf,
    /// The folder where users can add definition files (`*.toml`). With the same file name, they win over the
    /// embedded definitions.
    pub definitions_dir: Option<PathBuf>,
    /// When the app is also distributed as an extension (.mcpb), extensions before this version count as
    /// [`Status::ExtensionOld`].
    pub extension_since: Option<[u64; 3]>,
}

/// State of the registration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// The AI app was not found.
    NotInstalled,
    NotRegistered,
    /// Registered with this MCP server.
    Registered,
    /// The same name is registered with another executable (the app was moved, a development build, and so
    /// on). The command written there; empty if none.
    Elsewhere(String),
    /// Not registered in the settings file, but installed as an extension.
    Extension,
    /// Installed as an extension, but a version before [`App::extension_since`].
    ExtensionOld,
    /// Not registered in the settings file; the extension is installed but disabled.
    ExtensionOff,
    /// Both registered in the settings file and installed as an extension (the same tools appear twice).
    Doubled,
    /// The settings file cannot be read.
    Unreadable(String),
}

/// Why registering or removing failed. Displayed in English. To show it in the words of the screen, choose a
/// text for each kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The AI app was not found (its name).
    NotFound(String),
    /// The settings file is not a JSON object.
    NotAnObject,
    /// The key where the list of servers should be has another form (the sequence of keys).
    BadServers(String),
    /// The backup before rewriting could not be made.
    Backup(String),
    /// The command of the AI app could not be run.
    Run { client: String, error: String },
    /// The command of the AI app failed (its output).
    Command(String),
    /// The new registration failed after the old one was removed. It is not registered now.
    OldRemoved(Box<Error>),
    /// A failure for each settings file.
    Files(Vec<(PathBuf, Error)>),
    /// A failure to read, write or interpret the settings file.
    File(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(client) => write!(f, "{client} was not found"),
            Self::NotAnObject => f.write_str("the settings file is not a JSON object"),
            Self::BadServers(key) => write!(f, "{key} has an unexpected shape"),
            Self::Backup(e) => write!(f, "could not make a backup: {e}"),
            Self::Run { client, error } => write!(f, "could not run {client}: {error}"),
            Self::Command(e) | Self::File(e) => f.write_str(e),
            Self::OldRemoved(e) => write!(f, "the old entry was removed, but the new one could not be added: {e}"),
            Self::Files(all) => {
                for (i, (path, e)) in all.iter().enumerate() {
                    write!(f, "{}{}: {e}", if i > 0 { " / " } else { "" }, path.display())?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for Error {}

impl App {
    /// `name` is the name written in the settings of the AI apps, and `relay` is the executable of the MCP
    /// server (absolute path).
    ///
    /// # Panics
    ///
    /// If `name` is empty or contains characters other than letters, digits, `-` and `_` (some AI apps cannot
    /// use them in the names of tools).
    pub fn new(name: impl Into<String>, relay: impl Into<PathBuf>) -> Self {
        let name = name.into();
        let ok = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        assert!(ok, "the name must be ASCII letters, digits, '-' or '_': {name:?}");
        Self { name, relay: relay.into(), definitions_dir: None, extension_since: None }
    }

    /// The name written in the settings of the AI apps.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the embedded definitions and those in [`App::definitions_dir`], in the order to show them.
    /// Files that could not be read come back second, with the file name and the reason.
    pub fn definitions(&self) -> (Vec<Definition>, Vec<(String, String)>) {
        def::load(&self.name, self.definitions_dir.as_deref())
    }

    /// State of the registration. With several settings files, if even one is not registered, returns that
    /// state.
    pub fn status(&self, d: &Definition) -> Status {
        self.status_in(d, &system_env)
    }

    /// Registers (replaces an earlier registration).
    pub fn connect(&self, d: &Definition) -> Result<(), Error> {
        self.connect_in(d, &system_env)
    }

    /// Removes the registration (does nothing if there is none).
    pub fn disconnect(&self, d: &Definition) -> Result<(), Error> {
        self.disconnect_in(d, &system_env)
    }

    /// Hands the extension file (.mcpb) to the AI app. The user decides on the screen of the AI app whether
    /// to install it. `false` if there is nothing to hand it to. Other AI apps use the `.mcpb` format too, so
    /// the file association is neither used nor changed.
    pub fn offer_extension(&self, d: &Definition, file: &Path) -> std::io::Result<bool> {
        std::fs::metadata(file)?;
        let Some(exe) = d.extension_opener(&system_env) else { return Ok(false) };
        let mut cmd = Command::new(exe);
        cmd.arg(file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd.spawn().map(|_| true)
    }

    fn file_status(&self, path: &Path, d: &Definition) -> Status {
        match edit::entry(path, &d.config, &self.name) {
            Err(e) => Status::Unreadable(e.to_string()),
            Ok(None) => Status::NotRegistered,
            Ok(Some(entry)) => match edit::command_of(&entry) {
                Some(c) if Path::new(c) == self.relay => Status::Registered,
                c => Status::Elsewhere(c.unwrap_or_default().to_string()),
            },
        }
    }

    fn status_in(&self, d: &Definition, env: Env<'_>) -> Status {
        if d.cli.is_some() && d.program(env).is_none() {
            return Status::NotInstalled;
        }
        let files = d.config_files(env);
        if files.is_empty() {
            return Status::NotInstalled;
        }
        let all: Vec<Status> = files.iter().map(|p| self.file_status(p, d)).collect();
        if let Some(on) = d.extension_on(env) {
            if on && all.iter().any(|s| matches!(s, Status::Registered | Status::Elsewhere(_))) {
                return Status::Doubled;
            }
            if all.iter().all(|s| *s == Status::NotRegistered) {
                return match on {
                    false => Status::ExtensionOff,
                    true if self.extension_since.is_some_and(|since| d.extension_before(since, env)) => Status::ExtensionOld,
                    true => Status::Extension,
                };
            }
        }
        all.into_iter().find(|s| *s != Status::Registered).unwrap_or(Status::Registered)
    }

    fn connect_in(&self, d: &Definition, env: Env<'_>) -> Result<(), Error> {
        if let Some(cli) = &d.cli {
            if self.run(d, &cli.add, env).is_ok() && self.status_in(d, env) == Status::Registered {
                return Ok(());
            }
            // If it cannot be added because of an earlier registration (such as an executable somewhere
            // else), removes that first and then adds it
            let removed = self.run(d, &cli.remove, env).is_ok();
            return self.run(d, &cli.add, env).map_err(|e| if removed { Error::OldRemoved(Box::new(e)) } else { e });
        }
        each_file(d, env, |p| edit::add(p, &d.config, &self.name, &self.relay))
    }

    fn disconnect_in(&self, d: &Definition, env: Env<'_>) -> Result<(), Error> {
        match &d.cli {
            Some(cli) => self.run(d, &cli.remove, env),
            None => each_file(d, env, |p| edit::remove(p, &d.config, &self.name)),
        }
    }

    /// Runs the command of the AI app (without showing a console window).
    fn run(&self, d: &Definition, args: &[String], env: Env<'_>) -> Result<(), Error> {
        let exe = d.program(env).ok_or_else(|| Error::NotFound(d.name.clone()))?;
        let mut cmd = if exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd")) {
            let mut c = Command::new("cmd");
            c.arg("/C").arg(&exe);
            c
        } else {
            Command::new(&exe)
        };
        let relay = self.relay.to_string_lossy();
        cmd.args(args.iter().map(|a| a.replace("{relay}", &relay)));
        cmd.stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = cmd.output().map_err(|e| Error::Run { client: d.name.clone(), error: e.to_string() })?;
        if out.status.success() {
            return Ok(());
        }
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        Err(Error::Command(text.trim().to_string()))
    }
}

fn each_file(d: &Definition, env: Env<'_>, f: impl Fn(&Path) -> Result<(), Error>) -> Result<(), Error> {
    let files = d.config_files(env);
    if files.is_empty() {
        return Err(Error::NotFound(d.name.clone()));
    }
    let errs: Vec<_> = files.into_iter().filter_map(|p| f(&p).err().map(|e| (p, e))).collect();
    if errs.is_empty() { Ok(()) } else { Err(Error::Files(errs)) }
}

/// Turns the name that an AI app gave itself (`clientInfo.name` of MCP) into the same name as in the list.
/// `None` if it is not in the list.
pub fn name_of<'a>(definitions: &'a [Definition], reported: &str) -> Option<&'a str> {
    let same = |pattern: &String| match pattern.strip_suffix('*') {
        Some(head) => reported.starts_with(head),
        None => pattern == reported,
    };
    definitions.iter().find(|d| d.client_names.iter().any(same)).map(|d| d.name.as_str())
}
