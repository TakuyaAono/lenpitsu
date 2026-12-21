//! Registration with MCP clients (the buttons of the "Connecting AI" window). Saves the user from editing
//! settings files by hand (a mandatory requirement).
//!
//! - Claude Desktop: adds the Lenpitsu relay to `mcpServers` in the settings file
//!   `claude_desktop_config.json`. Other settings are kept. The contents before the first rewrite are copied
//!   to `.lenpitsu-backup`
//! - Claude Code: registers with `claude mcp add --scope user` (Claude Code itself rewrites its settings
//!   file)
//!
//! The registered name is [`SERVER_NAME`].

use pw_i18n::t;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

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
    /// The settings file cannot be read.
    Unreadable(String),
}

impl Status {
    pub fn label(&self) -> String {
        match self {
            Status::NotInstalled => t!("client-not-installed"),
            Status::NotRegistered => t!("client-not-registered"),
            Status::Registered => t!("client-registered"),
            Status::Elsewhere(p) => t!("client-elsewhere", path = p.as_str()),
            Status::Unreadable(e) => t!("client-unreadable", error = e.as_str()),
        }
    }
}

// ---------------------------------------------------------------------------
// Claude Desktop

/// Settings files of Claude Desktop. Returns every one found (the location differs between versions). If
/// there is none, returns one path to create in the data location of Claude Desktop. Empty if it is not
/// installed.
pub fn desktop_config_paths() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    desktop_config_paths_in(env("APPDATA").as_deref(), env("LOCALAPPDATA").as_deref())
}

fn desktop_config_paths_in(appdata: Option<&Path>, localappdata: Option<&Path>) -> Vec<PathBuf> {
    const FILE: &str = "claude_desktop_config.json";
    // Candidates for the data location (newest version first)
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(l) = localappdata {
        // Microsoft Store version (new): %LOCALAPPDATA%\Claude-Data\claude_<publisher>
        if let Ok(rd) = std::fs::read_dir(l.join("Claude-Data")) {
            let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            v.sort();
            dirs.extend(v);
        }
        // Microsoft Store version (old): %APPDATA%\Claude as redirected into the package
        if let Ok(rd) = std::fs::read_dir(l.join("Packages")) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().starts_with("Claude_") {
                    dirs.push(e.path().join("LocalCache").join("Roaming").join("Claude"));
                }
            }
        }
    }
    if let Some(a) = appdata {
        // Installer version: %APPDATA%\Claude
        dirs.push(a.join("Claude"));
    }
    let existing: Vec<PathBuf> = dirs.iter().map(|d| d.join(FILE)).filter(|p| p.is_file()).collect();
    if !existing.is_empty() {
        return existing;
    }
    // If there is no settings file yet, create it in the location that has other data
    dirs.into_iter()
        .find(|d| std::fs::read_dir(d).is_ok_and(|mut r| r.any(|e| e.is_ok_and(|e| !e.file_name().to_string_lossy().starts_with('.')))))
        .map(|d| vec![d.join(FILE)])
        .unwrap_or_default()
}

fn read_json(path: &Path) -> Result<Value, String> {
    match std::fs::read_to_string(path) {
        Ok(s) if s.trim().is_empty() => Ok(json!({})),
        Ok(s) => serde_json::from_str(s.trim_start_matches('\u{feff}')).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(e.to_string()),
    }
}

/// Whether `mcpServers` contains Lenpitsu.
fn status_of(config: &Value, command: &Path) -> Status {
    let Some(entry) = config.get("mcpServers").and_then(|m| m.get(SERVER_NAME)) else {
        return Status::NotRegistered;
    };
    match entry.get("command").and_then(Value::as_str) {
        Some(c) if Path::new(c) == command => Status::Registered,
        Some(c) => Status::Elsewhere(c.to_string()),
        None => Status::Elsewhere(t!("client-no-command")),
    }
}

/// State of the registration in the settings file.
pub fn json_status(path: &Path, command: &Path) -> Status {
    match read_json(path) {
        Ok(v) => status_of(&v, command),
        Err(e) => Status::Unreadable(e),
    }
}

/// Adds the Lenpitsu relay to the settings file (other settings are kept).
pub fn json_register(path: &Path, command: &Path) -> Result<(), String> {
    let mut v = read_json(path)?;
    let obj = v.as_object_mut().ok_or_else(|| t!("client-config-not-object"))?;
    let servers = obj.entry("mcpServers").or_insert_with(|| Value::Object(Map::new()));
    let servers = servers.as_object_mut().ok_or_else(|| t!("client-config-bad-servers"))?;
    servers.insert(
        SERVER_NAME.into(),
        json!({ "command": command.to_string_lossy(), "args": [] }),
    );
    write_json(path, &v)
}

/// Removes Lenpitsu from the settings file.
pub fn json_unregister(path: &Path) -> Result<(), String> {
    let mut v = read_json(path)?;
    let removed = v
        .get_mut("mcpServers")
        .and_then(Value::as_object_mut)
        .and_then(|m| m.remove(SERVER_NAME))
        .is_some();
    if removed { write_json(path, &v) } else { Ok(()) }
}

fn write_json(path: &Path, v: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // Keep the contents from before the first rewrite
    let backup = path.with_extension("json.lenpitsu-backup");
    if path.is_file() && !backup.exists() {
        std::fs::copy(path, &backup).map_err(|e| t!("client-backup-failed", error = e.to_string()))?;
    }
    let mut s = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    s.push('\n');
    crate::app::write_atomic(path, s.as_bytes()).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Claude Code

/// The Claude Code executable (`claude`).
pub fn claude_code_exe() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    if let Some(p) = home.as_ref().map(|h| h.join(".local").join("bin").join("claude.exe"))
        && p.is_file()
    {
        return Some(p);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|d| {
        ["claude.exe", "claude.cmd"].iter().map(|n| d.join(n)).find(|p| p.is_file())
    })
}

/// Per-user settings of Claude Code (`~/.claude.json`). Used only to read the state.
fn claude_code_config() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".claude.json"))
}

pub fn claude_code_status(command: &Path) -> Status {
    if claude_code_exe().is_none() {
        return Status::NotInstalled;
    }
    match claude_code_config() {
        Some(p) => json_status(&p, command),
        None => Status::NotRegistered,
    }
}

/// Runs `claude mcp ...` (without a console window).
fn run_claude(args: &[&str]) -> Result<String, String> {
    let exe = claude_code_exe().ok_or_else(|| t!("client-code-not-found"))?;
    let mut cmd = if exe.extension().is_some_and(|e| e == "cmd") {
        let mut c = std::process::Command::new("cmd");
        c.arg("/C").arg(&exe);
        c
    } else {
        std::process::Command::new(&exe)
    };
    cmd.args(args).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| t!("client-code-run-failed", error = e.to_string()))?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if out.status.success() { Ok(text) } else { Err(text.trim().to_string()) }
}

/// Registers with Claude Code (per user; works in whatever folder Claude Code is opened).
pub fn claude_code_register(command: &Path) -> Result<(), String> {
    // If there is an earlier registration (such as a relay in another place), remove it before adding
    let _ = run_claude(&["mcp", "remove", "--scope", "user", SERVER_NAME]);
    let c = command.to_string_lossy();
    run_claude(&["mcp", "add", "--scope", "user", SERVER_NAME, "--", &c]).map(|_| ())
}

pub fn claude_code_unregister() -> Result<(), String> {
    run_claude(&["mcp", "remove", "--scope", "user", SERVER_NAME]).map(|_| ())
}

// ---------------------------------------------------------------------------

/// The relay of this Lenpitsu (`postword-mcp.exe` in the same folder as `lenpitsu.exe`).
pub fn relay_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    // When run from tests or examples, it is one level up (target\debug)
    [dir.join("postword-mcp.exe"), dir.parent()?.join("postword-mcp.exe")]
        .into_iter()
        .find(|p| p.is_file())
        .or_else(|| Some(dir.join("postword-mcp.exe")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pw-clients-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn register_keeps_other_settings_and_backs_up() {
        let d = tmp("reg");
        let f = d.join("claude_desktop_config.json");
        std::fs::write(&f, r#"{"preferences":{"a":1},"mcpServers":{"other":{"command":"x.exe"}}}"#).unwrap();
        let cmd = PathBuf::from(r"C:\Program Files\Lenpitsu\postword-mcp.exe");
        assert_eq!(json_status(&f, &cmd), Status::NotRegistered);
        json_register(&f, &cmd).unwrap();
        assert_eq!(json_status(&f, &cmd), Status::Registered);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v["preferences"]["a"], 1);
        assert_eq!(v["mcpServers"]["other"]["command"], "x.exe");
        // Do not change the order of the entries
        let s = std::fs::read_to_string(&f).unwrap();
        assert!(s.find("preferences").unwrap() < s.find("mcpServers").unwrap());
        // Backup of the original contents
        let backup = std::fs::read_to_string(d.join("claude_desktop_config.json.lenpitsu-backup")).unwrap();
        assert!(!backup.contains(SERVER_NAME));
        // A relay in another place
        assert!(matches!(json_status(&f, Path::new(r"D:\old\postword-mcp.exe")), Status::Elsewhere(_)));
        json_unregister(&f).unwrap();
        assert_eq!(json_status(&f, &cmd), Status::NotRegistered);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["other"]["command"], "x.exe");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn broken_config_is_not_overwritten() {
        let d = tmp("broken");
        let f = d.join("claude_desktop_config.json");
        std::fs::write(&f, "{ これは JSON ではない").unwrap();
        assert!(json_register(&f, Path::new("x")).is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "{ これは JSON ではない");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn finds_store_and_installer_configs() {
        let d = tmp("find");
        let (app, local) = (d.join("Roaming"), d.join("Local"));
        // Nothing installed
        assert!(desktop_config_paths_in(Some(&app), Some(&local)).is_empty());
        // New Store version: there is data but no settings file yet → create it there
        let data = local.join("Claude-Data").join("claude_abc");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Preferences"), "{}").unwrap();
        assert_eq!(desktop_config_paths_in(Some(&app), Some(&local)), [data.join("claude_desktop_config.json")]);
        // If the installer version has a settings file, return it too
        std::fs::create_dir_all(app.join("Claude")).unwrap();
        std::fs::write(app.join("Claude").join("claude_desktop_config.json"), "{}").unwrap();
        assert_eq!(desktop_config_paths_in(Some(&app), Some(&local)), [app.join("Claude").join("claude_desktop_config.json")]);
        std::fs::write(data.join("claude_desktop_config.json"), "{}").unwrap();
        assert_eq!(desktop_config_paths_in(Some(&app), Some(&local)).len(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }
}

// ---------------------------------------------------------------------------
// UI

/// The list of clients and the registration buttons (upper part of the "Connecting AI" window).
#[derive(Default)]
pub struct Panel {
    loaded: bool,
    relay: Option<PathBuf>,
    desktop: Vec<(PathBuf, Status)>,
    code: Option<Status>,
    /// Registering with Claude Code takes seconds, so it runs on another thread.
    busy: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    message: Option<(String, bool)>,
}

impl Panel {
    /// Reads the state again.
    pub fn refresh(&mut self) {
        self.relay = relay_path();
        let relay = self.relay.clone().unwrap_or_default();
        self.desktop = desktop_config_paths().into_iter().map(|p| {
            let s = json_status(&p, &relay);
            (p, s)
        }).collect();
        self.code = Some(claude_code_status(&relay));
        self.loaded = true;
    }

    fn desktop_status(&self) -> Status {
        if self.desktop.is_empty() {
            return Status::NotInstalled;
        }
        // If even one is not registered, show it as not registered
        self.desktop
            .iter()
            .map(|(_, s)| s.clone())
            .find(|s| *s != Status::Registered)
            .unwrap_or(Status::Registered)
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        use egui::RichText;
        use pw_ui::theme;
        if !self.loaded {
            self.refresh();
        }
        if let Some(rx) = &self.busy {
            match rx.try_recv() {
                Ok(r) => {
                    self.busy = None;
                    self.message = Some(match r {
                        Ok(()) => (t!("client-code-changed"), false),
                        Err(e) => (t!("client-code-change-failed", error = e.as_str()), true),
                    });
                    self.refresh();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)),
                Err(_) => self.busy = None,
            }
        }
        let Some(relay) = self.relay.clone() else {
            ui.colored_label(theme::DELETE_RED, t!("client-relay-missing"));
            return;
        };
        ui.label(RichText::new(t!("client-intro")).strong());

        // Claude Desktop
        let ds = self.desktop_status();
        let mut act: Option<&str> = None;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Claude Desktop").strong());
                ui.label(RichText::new(ds.label()).color(theme::INK_SOFT));
            });
            ui.horizontal(|ui| {
                let can = ds != Status::NotInstalled;
                if ds != Status::Registered && ui.add_enabled(can, egui::Button::new(t!("client-connect", client = "Claude Desktop"))).clicked() {
                    act = Some("desktop-add");
                }
                if matches!(ds, Status::Registered | Status::Elsewhere(_)) && ui.button(t!("client-disconnect", client = "Claude Desktop")).clicked() {
                    act = Some("desktop-remove");
                }
            });
            if ds == Status::Registered {
                ui.label(
                    RichText::new(t!("client-desktop-restart"))
                        .size(12.0)
                        .color(theme::INK_SOFT),
                );
            }
        });

        // Claude Code
        let cs = self.code.clone().unwrap_or(Status::NotInstalled);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Claude Code").strong());
                ui.label(RichText::new(if self.busy.is_some() { t!("client-changing") } else { cs.label() }).color(theme::INK_SOFT));
            });
            ui.add_enabled_ui(self.busy.is_none(), |ui| {
                ui.horizontal(|ui| {
                    if cs != Status::Registered && ui.add_enabled(cs != Status::NotInstalled, egui::Button::new(t!("client-connect", client = "Claude Code"))).clicked() {
                        act = Some("code-add");
                    }
                    if matches!(cs, Status::Registered | Status::Elsewhere(_)) && ui.button(t!("client-disconnect", client = "Claude Code")).clicked() {
                        act = Some("code-remove");
                    }
                });
            });
        });

        match act {
            Some("desktop-add") | Some("desktop-remove") => {
                let add = act == Some("desktop-add");
                let mut errs = Vec::new();
                for (p, _) in &self.desktop {
                    let r = if add { json_register(p, &relay) } else { json_unregister(p) };
                    if let Err(e) = r {
                        errs.push(format!("{}: {e}", p.display()));
                    }
                }
                self.message = Some(if errs.is_empty() {
                    let key = if add { "client-desktop-connected" } else { "client-desktop-disconnected" };
                    (pw_i18n::tr(key), false)
                } else {
                    (t!("client-desktop-change-failed", error = errs.join(" / ")), true)
                });
                self.refresh();
            }
            Some(a @ ("code-add" | "code-remove")) => {
                let add = a == "code-add";
                let (tx, rx) = std::sync::mpsc::channel();
                let relay = relay.clone();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let r = if add { claude_code_register(&relay) } else { claude_code_unregister() };
                    let _ = tx.send(r);
                    ctx.request_repaint();
                });
                self.busy = Some(rx);
            }
            _ => {}
        }
        if let Some((m, err)) = &self.message {
            let c = if *err { theme::DELETE_RED } else { theme::INK };
            ui.label(RichText::new(m).size(12.0).color(c));
        }
    }
}
