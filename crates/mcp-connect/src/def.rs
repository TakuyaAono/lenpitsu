//! The definition file of a client (TOML). One for each client.
//!
//! Definitions added by the user are put on top of the embedded ones (`clients/*.toml`). With the same file
//! name, the added file wins.
//!
//! A definition only says "what to write, where in which settings file"; it is not code that runs.
//! Definitions added by the user cannot use commands (`[cli]`), and the command they register must be the MCP
//! server of the app (`{relay}`).

use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

/// Function that looks up environment variables (replaced in tests).
pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The environment variables of the running process.
pub fn system_env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// The definition of one AI app.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    /// File name (without extension).
    #[serde(skip)]
    pub id: String,
    /// Name shown on screen.
    pub name: String,
    /// Sort order (smaller is higher).
    #[serde(default = "default_order")]
    pub order: i32,
    /// The names it gives itself when it connects (`clientInfo.name` of MCP). A `*` at the end means anything
    /// after it.
    #[serde(default)]
    pub client_names: Vec<String>,
    /// If any one of these exists, the client counts as installed. If empty, judged by the location of the
    /// settings file.
    #[serde(default)]
    pub installed: Vec<String>,
    /// What to write, where in which settings file.
    pub config: Config,
    /// Commands to run instead of writing a settings file (embedded definitions only).
    pub cli: Option<Cli>,
    /// When the client can also take an extension besides the settings file, how to tell whether it is
    /// installed.
    pub extension: Option<Extension>,
    /// What differs on Linux.
    #[serde(default)]
    pub linux: Linux,
    /// The guidance on the training setting shown before connecting.
    pub training: Option<Training>,
    /// What to do to use it after connecting (language tag → text).
    #[serde(default)]
    pub note: std::collections::BTreeMap<String, String>,
}

/// Which company's guide to the settings to show (the app that uses this prepares the guide itself).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Training {
    Claude,
    ChatGpt,
}

fn default_order() -> i32 {
    1000
}

/// Where the settings file is, and what to write.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The form of the settings file.
    pub format: Format,
    /// Candidates for the location of the settings file.
    pub paths: Vec<String>,
    /// Which of the candidates to write to.
    #[serde(default)]
    pub pick: Pick,
    /// Sequence of keys that leads to the list of servers.
    pub servers: Vec<String>,
    /// The entry added to the list. `{relay}` in strings is replaced with the location of the relay.
    pub entry: toml::Table,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// JSON (may have comments and trailing commas).
    Json,
    /// TOML.
    Toml,
}

/// Which of the candidates to write to.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Pick {
    /// The first one found. If there is none, creates the first candidate.
    #[default]
    First,
    /// Every one found. If there is none, creates it in the first location that has other data.
    All,
}

/// The command of the AI app used for registering and removing.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cli {
    /// Candidates for the executable (a location, or a name to look up in PATH).
    pub program: Vec<String>,
    /// The arguments for registering.
    pub add: Vec<String>,
    /// The arguments for removing.
    pub remove: Vec<String>,
}

/// How to tell whether it is installed as an extension.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extension {
    /// Candidates for the folder that appears when it is installed.
    pub paths: Vec<String>,
    /// Name of the folder with the settings of each extension (`<name of the extension folder>.json`). It is
    /// next to the parent of the `paths` folder.
    pub settings: String,
    /// The key in those settings that tells whether it is enabled. Only false counts as not installed.
    pub enabled: String,
    /// Candidates for the executable that is given the extension file to install.
    #[serde(default)]
    pub open: Vec<String>,
}

/// Places used instead of the same entries of the main part when running on Linux. Entries not written
/// (empty) use those of the main part.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Linux {
    /// Instead of `installed`.
    pub installed: Vec<String>,
    /// Instead of `config.paths`.
    pub paths: Vec<String>,
    /// Instead of `cli.program`.
    pub program: Vec<String>,
    /// Instead of `extension.paths`.
    pub extension: Vec<String>,
}

/// Embedded definitions.
const EMBEDDED: &[(&str, &str)] = &[
    ("claude-desktop", include_str!("../clients/claude-desktop.toml")),
    ("claude-code", include_str!("../clients/claude-code.toml")),
    ("codex", include_str!("../clients/codex.toml")),
    ("lm-studio", include_str!("../clients/lm-studio.toml")),
    ("vscode", include_str!("../clients/vscode.toml")),
    ("cursor", include_str!("../clients/cursor.toml")),
    ("antigravity-cli", include_str!("../clients/antigravity-cli.toml")),
    ("opencode", include_str!("../clients/opencode.toml")),
    ("gemini-cli", include_str!("../clients/gemini-cli.toml")),
];

/// Reads the embedded definitions and those in `user_dir`. Files that could not be read are returned second,
/// as file name and reason.
pub(crate) fn load(name: &str, user_dir: Option<&Path>) -> (Vec<Definition>, Vec<(String, String)>) {
    let mut defs: Vec<Definition> = EMBEDDED
        .iter()
        .map(|(id, text)| parse(id, text, name, true).unwrap_or_else(|e| panic!("埋め込みの定義 {id}: {e}")))
        .collect();
    let mut errors = Vec::new();
    let mut files: Vec<PathBuf> = user_dir
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|rd| {
            rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("toml"))).collect()
        })
        .unwrap_or_default();
    files.sort();
    for p in files {
        let id = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| parse(&id, &t, name, false)) {
            Ok(d) => {
                defs.retain(|x| x.id != d.id);
                defs.push(d);
            }
            Err(e) => errors.push((p.file_name().unwrap_or_default().to_string_lossy().to_string(), e)),
        }
    }
    defs.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
    (defs, errors)
}

/// Reads a definition and checks it. `{name}` is replaced with `name` (only letters, digits, `-` and `_`).
/// Commands (`[cli]`) are not accepted unless `embedded`.
pub(crate) fn parse(id: &str, text: &str, name: &str, embedded: bool) -> Result<Definition, String> {
    let mut d: Definition = toml::from_str(&text.trim_start_matches('\u{feff}').replace("{name}", name)).map_err(|e| e.to_string())?;
    d.id = id.to_string();
    if cfg!(target_os = "linux") {
        d.use_linux();
    }
    if d.name.trim().is_empty() || d.config.paths.is_empty() || d.config.servers.is_empty() {
        return Err("name, config.paths and config.servers must not be empty".into());
    }
    if d.cli.is_some() && !embedded {
        return Err("[cli] is only allowed in the built-in definitions".into());
    }
    let command = d.config.entry.get("command");
    let first = command.and_then(|c| c.as_str().or_else(|| c.as_array()?.first()?.as_str()));
    if first != Some("{relay}") {
        return Err("config.entry.command must be \"{relay}\" or start with it".into());
    }
    let ext_ok = |p: &String| {
        let p = p.to_ascii_lowercase();
        match d.config.format {
            Format::Json => p.ends_with(".json") || p.ends_with(".jsonc"),
            Format::Toml => p.ends_with(".toml"),
        }
    };
    if !d.config.paths.iter().all(ext_ok) {
        return Err("config.paths must end in .json, .jsonc or .toml, matching config.format".into());
    }
    Ok(d)
}

/// What `~` points to.
fn user_home(env: Env<'_>) -> Option<String> {
    if cfg!(windows) { env("USERPROFILE") } else { env("HOME") }
}

/// Replaces `{variable}`, `{variable|fallback}` and a leading `~`. `None` if the variable is missing.
/// Also `None` if the result is not an absolute path or contains `..`.
pub(crate) fn expand(pattern: &str, env: Env<'_>) -> Option<PathBuf> {
    let home = |s: &str| -> Option<String> {
        match s.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => Some(user_home(env)? + rest),
            _ => Some(s.to_string()),
        }
    };
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let end = i + rest[i..].find('}')?;
        let (var, fallback) = match rest[i + 1..end].split_once('|') {
            Some((v, f)) => (v, Some(f)),
            None => (&rest[i + 1..end], None),
        };
        out.push_str(&match (env(var), fallback) {
            (Some(v), _) => v,
            (None, Some(f)) => home(f)?,
            (None, None) => return None,
        });
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    let p: PathBuf = PathBuf::from(home(&out)?).components().collect();
    (p.is_absolute() && !p.components().any(|c| c == Component::ParentDir)).then_some(p)
}

/// Expands folder names containing `*` to the folders that exist (not allowed in file names).
fn glob(p: &Path) -> Vec<PathBuf> {
    let mut found = vec![PathBuf::new()];
    for c in p.components() {
        let name = c.as_os_str().to_string_lossy();
        let Some((pre, post)) = name.split_once('*') else {
            found.iter_mut().for_each(|f| f.push(c));
            continue;
        };
        found = found
            .iter()
            .flat_map(|dir| {
                let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
                    .into_iter()
                    .flat_map(|rd| rd.flatten())
                    .map(|e| e.path())
                    .filter(|p| {
                        let n = p.file_name().unwrap_or_default().to_string_lossy().to_string();
                        p.is_dir() && n.len() >= pre.len() + post.len() && n.starts_with(pre) && n.ends_with(post)
                    })
                    .collect();
                v.sort();
                v
            })
            .collect();
    }
    found
}

impl Definition {
    /// Switches to the places in [`Linux`].
    fn use_linux(&mut self) {
        let l = std::mem::take(&mut self.linux);
        let put = |to: Option<&mut Vec<String>>, from: Vec<String>| {
            if let Some(to) = to.filter(|_| !from.is_empty()) {
                *to = from;
            }
        };
        put(Some(&mut self.installed), l.installed);
        put(Some(&mut self.config.paths), l.paths);
        put(self.cli.as_mut().map(|c| &mut c.program), l.program);
        put(self.extension.as_mut().map(|x| &mut x.paths), l.extension);
    }

    /// Settings files to write (or read). Empty if the client is not installed.
    pub fn config_files(&self, env: Env<'_>) -> Vec<PathBuf> {
        let all = |v: &[String]| -> Vec<PathBuf> {
            v.iter().filter_map(|p| expand(p, env)).flat_map(|p| glob(&p)).collect()
        };
        if !self.installed.is_empty() && !all(&self.installed).iter().any(|p| p.exists()) {
            return Vec::new();
        }
        let paths = all(&self.config.paths);
        let existing: Vec<PathBuf> = paths.iter().filter(|p| p.is_file()).cloned().collect();
        match self.config.pick {
            Pick::First => existing.into_iter().next().or_else(|| paths.into_iter().next()).into_iter().collect(),
            Pick::All if !existing.is_empty() => existing,
            Pick::All => paths.into_iter().find(|p| p.parent().is_some_and(has_data)).into_iter().collect(),
        }
    }

    /// The executable to give the extension file to.
    pub(crate) fn extension_opener(&self, env: Env<'_>) -> Option<PathBuf> {
        // The target of an "app execution alias" of Windows cannot be opened, so `is_file` does not find it
        let exists = |p: &PathBuf| std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir());
        self.extension.as_ref()?.open.iter().filter_map(|p| expand(p, env)).find(exists)
    }

    /// Whether there is an extension of a version before `since` (from the version in `manifest.json`; false
    /// if it cannot be read).
    pub(crate) fn extension_before(&self, since: [u64; 3], env: Env<'_>) -> bool {
        let Some(x) = &self.extension else { return false };
        let dirs = x.paths.iter().filter_map(|p| expand(p, env)).flat_map(|p| glob(&p));
        let version = |d: PathBuf| -> Option<[u64; 3]> {
            let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(d.join("manifest.json")).ok()?).ok()?;
            let n: Vec<u64> = v.get("version")?.as_str()?.split('.').map_while(|n| n.parse().ok()).collect();
            n.try_into().ok()
        };
        dirs.filter_map(version).any(|v| v < since)
    }

    /// Whether the extension is installed. `Some(false)` means installed but turned off. If unknown, it
    /// counts as not turned off.
    pub(crate) fn extension_on(&self, env: Env<'_>) -> Option<bool> {
        let x = self.extension.as_ref()?;
        let dirs = x.paths.iter().filter_map(|p| expand(p, env)).flat_map(|p| glob(&p)).filter(|p| p.is_dir());
        dirs.map(|d| {
            let settings = d.parent().and_then(Path::parent).zip(d.file_name()).map(|(root, name)| {
                root.join(&x.settings).join(format!("{}.json", name.to_string_lossy()))
            });
            let value: Option<serde_json::Value> =
                settings.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok());
            value.and_then(|v| v.get(&x.enabled)?.as_bool()) != Some(false)
        })
        .reduce(|a, b| a || b)
    }

    /// The executable of the command.
    pub(crate) fn program(&self, env: Env<'_>) -> Option<PathBuf> {
        let on_path = |n: &str| std::env::split_paths(&env("PATH")?).map(|d| d.join(n)).find(|p| p.is_file());
        self.cli.as_ref()?.program.iter().find_map(|p| {
            if p.contains(['/', '\\']) { expand(p, env).filter(|p| p.is_file()) } else { on_path(p) }
        })
    }

    /// The guidance text. English if there is none in the UI language.
    pub fn note(&self, lang: &str) -> Option<&str> {
        let base = lang.split('-').next().unwrap_or(lang);
        [lang, base, "en"].iter().find_map(|l| self.note.get(*l)).map(String::as_str)
    }
}

/// Whether the folder contains anything besides hidden files (that is, an app is using the location).
fn has_data(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut r| r.any(|e| e.is_ok_and(|e| !e.file_name().to_string_lossy().starts_with('.'))))
}
