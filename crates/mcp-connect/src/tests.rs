use super::def::{expand, load, parse};
use super::*;
use serde_json::Value;

const NAME: &str = "lenpitsu";
const RELAY: &str = r"C:\Program Files\Lenpitsu\lenpitsu-mcp.exe";

/// The settings folder of Claude Desktop.
const CLAUDE: &str = if cfg!(target_os = "linux") { "home/.config/Claude" } else { "Roaming/Claude" };
/// The executable of Antigravity CLI.
const AGY: &str = if cfg!(target_os = "linux") { "home/.local/bin/agy" } else { "Local/agy/bin/agy.exe" };

struct Tmp(PathBuf);

impl Tmp {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("pw-clients-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }

    fn write(&self, rel: &str, text: &str) -> PathBuf {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    }

    /// Points the environment variables at this folder, so that real settings are not touched.
    fn env(&self) -> impl Fn(&str) -> Option<String> + '_ {
        |k| {
            let sub = match k {
                "USERPROFILE" | "HOME" => "home",
                "APPDATA" => "Roaming",
                "LOCALAPPDATA" => "Local",
                _ => return None,
            };
            Some(self.0.join(sub).to_string_lossy().to_string())
        }
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn app() -> App {
    App { extension_since: Some([2026, 1226, 2]), ..App::new(NAME, RELAY) }
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

fn builtin(id: &str) -> Definition {
    load(NAME, None).0.into_iter().find(|d| d.id == id).unwrap()
}

#[test]
fn embedded_definitions_are_valid() {
    let (defs, errors) = load(NAME, None);
    assert!(errors.is_empty());
    let ids: Vec<_> = defs.iter().map(|d| d.id.as_str()).collect();
    let want = [
        "claude-desktop",
        "claude-code",
        "codex",
        "lm-studio",
        "vscode",
        "cursor",
        "antigravity-cli",
        "opencode",
        "gemini-cli",
    ];
    assert_eq!(ids, want);
    // Every definition in the folder is embedded
    let files = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/clients")).unwrap().count();
    assert_eq!(files, defs.len());
    for d in &defs {
        assert!(["ja", "en", "zh-Hans"].iter().all(|l| d.note.contains_key(*l)), "{}", d.id);
    }
}

/// Every definition says "not found" when not installed, and its state is right through connecting and
/// removing.
#[test]
fn every_file_client_connects_and_disconnects() {
    for d in load(NAME, None).0.into_iter().filter(|d| d.cli.is_none()) {
        let t = Tmp::new(&format!("all-{}", d.id));
        let env = t.env();
        assert_eq!(app().status_in(&d, &env), Status::NotInstalled, "{}", d.id);
        assert!(app().connect_in(&d, &env).is_err());
        // Make it look installed
        if d.id == "claude-desktop" {
            t.write(&format!("{CLAUDE}/Preferences"), "{}");
        } else {
            let p = expand(&d.installed[0], &env).unwrap();
            if p.extension().is_some_and(|e| e == "exe" || e == "json") || p.ends_with("bin/agy") {
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, "").unwrap();
            } else {
                std::fs::create_dir_all(p).unwrap();
            }
        }
        assert_eq!(app().status_in(&d, &env), Status::NotRegistered, "{}", d.id);
        app().connect_in(&d, &env).unwrap();
        assert_eq!(app().status_in(&d, &env), Status::Registered, "{}", d.id);
        let moved = App::new(NAME, r"D:\new\lenpitsu-mcp.exe").status_in(&d, &env);
        assert_eq!(moved, Status::Elsewhere(RELAY.into()));
        app().disconnect_in(&d, &env).unwrap();
        assert_eq!(app().status_in(&d, &env), Status::NotRegistered, "{}", d.id);
    }
}

/// Does not confuse Antigravity CLI and Gemini CLI, which use the same `~/.gemini`.
#[test]
fn antigravity_and_gemini_share_a_folder_but_are_told_apart() {
    let (agy, gemini) = (builtin("antigravity-cli"), builtin("gemini-cli"));
    let t = Tmp::new("agy");
    let env = t.env();
    t.write(AGY, "");
    app().connect_in(&agy, &env).unwrap();
    let v: Value = serde_json::from_str(&read(&t.0.join("home/.gemini/config/mcp_config.json"))).unwrap();
    assert_eq!(v["mcpServers"][NAME]["command"], RELAY);
    assert_eq!(app().status_in(&gemini, &env), Status::NotInstalled);

    let t = Tmp::new("gemini");
    let env = t.env();
    t.write("home/.gemini/settings.json", "{}");
    assert_eq!(app().status_in(&gemini, &env), Status::NotRegistered);
    assert_eq!(app().status_in(&agy, &env), Status::NotInstalled);
}

#[test]
fn json_keeps_comments_and_other_settings() {
    let t = Tmp::new("json");
    let env = t.env();
    let before = "{\n  // 説明\n  \"model\": \"a/b\",\n  \"mcp\": {\n    \"other\": { \"type\": \"local\", \"command\": [\"x\"] }, // 残す\n  },\n}\n";
    let f = t.write("home/.config/opencode/opencode.jsonc", before);
    let d = builtin("opencode");
    app().connect_in(&d, &env).unwrap();
    let s = read(&f);
    assert!(s.contains("// 説明") && s.contains("// 残す") && s.contains("\"command\": [\"x\"]"), "{s}");
    assert_eq!(edit::entry(&f, &d.config, NAME).unwrap().unwrap()["command"][0], RELAY);
    assert_eq!(read(&edit::backup_path(&f, NAME)), before);
    app().disconnect_in(&d, &env).unwrap();
    assert_eq!(read(&f), before, "外すと元に戻る");
}

#[test]
fn plain_json_stays_plain_json() {
    let t = Tmp::new("plain");
    let env = t.env();
    let before = r#"{"preferences":{"a":1},"mcpServers":{"other":{"command":"x.exe"}}}"#;
    let f = t.write(&format!("{CLAUDE}/claude_desktop_config.json"), before);
    let d = builtin("claude-desktop");
    app().connect_in(&d, &env).unwrap();
    let s = read(&f);
    // Apps that do not allow comments or trailing commas can read it too
    let v: Value = serde_json::from_str(&s).unwrap_or_else(|e| panic!("{e}: {s}"));
    assert_eq!(v["preferences"]["a"], 1);
    assert_eq!(v["mcpServers"]["other"]["command"], "x.exe");
    assert_eq!(v["mcpServers"][NAME]["command"], RELAY);
    assert!(s.find("preferences").unwrap() < s.find("mcpServers").unwrap());
    assert_eq!(read(&t.0.join(CLAUDE).join("claude_desktop_config.json.lenpitsu-backup")), before);
    // Connecting twice still gives one entry
    app().connect_in(&d, &env).unwrap();
    assert_eq!(read(&f).matches("\"lenpitsu\"").count(), 1);
}

#[test]
fn toml_keeps_comments_and_other_settings() {
    let t = Tmp::new("toml");
    let env = t.env();
    let before = "# 設定\nmodel = \"x\"\n\n[mcp_servers.other]\ncommand = \"y\" # 残す\n\n[mcp_servers.other.env]\nA = \"1\"\n\n[tui]\ntheme = \"z\"\n";
    let f = t.write("home/.codex/config.toml", before);
    let d = builtin("codex");
    assert_eq!(d.config.format, Format::Toml);
    app().connect_in(&d, &env).unwrap();
    let s = read(&f);
    for part in ["# 設定", "# 残す", "[mcp_servers.other.env]", "[tui]", "[mcp_servers.lenpitsu]"] {
        assert!(s.contains(part), "{part}: {s}");
    }
    assert_eq!(edit::entry(&f, &d.config, NAME).unwrap().unwrap()["command"], RELAY);
    app().disconnect_in(&d, &env).unwrap();
    assert_eq!(read(&f), before, "外すと元に戻る");
}

#[test]
fn broken_or_unexpected_config_is_not_overwritten() {
    let t = Tmp::new("broken");
    let env = t.env();
    for (id, rel, text) in [
        ("cursor", "home/.cursor/mcp.json", "{ これは JSON ではない"),
        ("cursor", "home/.cursor/mcp.json", r#"{"mcpServers": ["並び"]}"#),
        ("cursor", "home/.cursor/mcp.json", "[1]"),
        ("codex", "home/.codex/config.toml", "壊れた = "),
        ("codex", "home/.codex/config.toml", "mcp_servers = 1\n"),
    ] {
        let f = t.write(rel, text);
        assert!(app().connect_in(&builtin(id), &env).is_err(), "{text}");
        assert_eq!(read(&f), text);
    }
}

#[test]
#[cfg(not(target_os = "linux"))] // Only Windows has two places
fn claude_desktop_uses_every_place_in_use() {
    let t = Tmp::new("find");
    let env = t.env();
    let d = builtin("claude-desktop");
    assert!(d.config_files(&env).is_empty());
    // New Store version: there is data but no settings file yet → create it there
    t.write("Local/Claude-Data/claude_abc/Preferences", "{}");
    let store: PathBuf = t.0.join("Local/Claude-Data/claude_abc/claude_desktop_config.json").components().collect();
    assert_eq!(d.config_files(&env), [store]);
    // Every one that has a settings file
    t.write("Roaming/Claude/claude_desktop_config.json", "{}");
    assert_eq!(d.config_files(&env).len(), 1);
    t.write("Local/Claude-Data/claude_abc/claude_desktop_config.json", "{}");
    assert_eq!(d.config_files(&env).len(), 2);
}

#[test]
fn user_definitions_add_and_override() {
    let t = Tmp::new("user");
    let new = "name = \"My App\"\n[config]\nformat = \"json\"\npaths = [\"~/my/mcp.json\"]\nservers = [\"a\", \"b\"]\n[config.entry]\ncommand = \"{relay}\"\n";
    t.write("clients/my-app.toml", new);
    t.write("clients/cursor.toml", &new.replace("My App", "Cursor 2"));
    t.write("clients/bad.toml", "name = 1");
    let (defs, errors) = load(NAME, Some(&t.0.join("clients")));
    let names: Vec<_> = defs.iter().filter(|d| d.id == "cursor").map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Cursor 2"]);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].0, "bad.toml");
    // It can write to deeply nested places too
    let d = defs.iter().find(|d| d.id == "my-app").unwrap();
    app().connect_in(d, &t.env()).unwrap();
    let v: Value = serde_json::from_str(&read(&t.0.join("home/my/mcp.json"))).unwrap();
    assert_eq!(v["a"]["b"][NAME]["command"], RELAY);
}

/// A definition placed by the user cannot register or run other programs.
#[test]
fn user_definitions_cannot_run_or_register_other_programs() {
    let base = |entry: &str, path: &str, extra: &str| {
        format!(
            "name = \"X\"\n[config]\nformat = \"json\"\npaths = [\"{path}\"]\nservers = [\"s\"]\n[config.entry]\n{entry}\n{extra}"
        )
    };
    let ok = base("command = \"{relay}\"", "~/x.json", "");
    assert!(parse("x", &ok, NAME, false).is_ok());
    for bad in [
        base("command = \"evil.exe\"", "~/x.json", ""),
        base("command = [\"evil.exe\", \"{relay}\"]", "~/x.json", ""),
        base("args = []", "~/x.json", ""),
        base("command = \"{relay}\"", "~/x.bat", ""),
        base("command = \"{relay}\"", "~/x.json", "[cli]\nprogram = [\"evil\"]\nadd = []\nremove = []"),
    ] {
        assert!(parse("x", &bad, NAME, false).is_err(), "{bad}");
    }
}

#[test]
#[cfg(windows)]
fn paths_expand_variables_and_home() {
    let env = |k: &str| match k {
        "USERPROFILE" => Some(r"C:\Users\a".to_string()),
        "CODEX_HOME" => Some(r"D:\codex".to_string()),
        _ => None,
    };
    assert_eq!(expand("~/.cursor/mcp.json", &env).unwrap(), Path::new(r"C:\Users\a\.cursor\mcp.json"));
    assert_eq!(expand("{CODEX_HOME|~/.codex}/config.toml", &env).unwrap(), Path::new(r"D:\codex\config.toml"));
    assert_eq!(expand("{COPILOT_HOME|~/.copilot}/x.json", &env).unwrap(), Path::new(r"C:\Users\a\.copilot\x.json"));
    assert_eq!(expand("{NONE}/x.json", &env), None);
    assert_eq!(expand("relative/x.json", &env), None);
    assert_eq!(expand("~/../b/x.json", &env), None);
}

/// Recognizes an installation as an extension in Claude Desktop. If it is also registered in the settings,
/// reports the duplication.
#[test]
fn an_installed_extension_is_noticed() {
    let d = builtin("claude-desktop");
    let t = Tmp::new("extension");
    let env = t.env();
    let root = if cfg!(target_os = "linux") { CLAUDE } else { "Local/Claude-Data/x" };
    t.write(&format!("{root}/claude_desktop_config.json"), "{}");
    assert_eq!(app().status_in(&d, &env), Status::NotRegistered);
    t.write(&format!("{root}/Claude Extensions/local.mcpb.lenpitsu-project.lenpitsu/manifest.json"), "{}");
    assert_eq!(app().status_in(&d, &env), Status::Extension);
    app().connect_in(&d, &env).unwrap();
    assert_eq!(app().status_in(&d, &env), Status::Doubled);
    app().disconnect_in(&d, &env).unwrap();
    assert_eq!(app().status_in(&d, &env), Status::Extension);
    // A disabled extension is told apart from none (offering "Connect" would cause duplication when it is
    // enabled later)
    t.write(&format!("{root}/Claude Extensions Settings/local.mcpb.lenpitsu-project.lenpitsu.json"), "{\"isEnabled\": false}");
    assert_eq!(app().status_in(&d, &env), Status::ExtensionOff);
    // If it is registered in the settings too, it is connected
    app().connect_in(&d, &env).unwrap();
    assert_eq!(app().status_in(&d, &env), Status::Registered);
    app().disconnect_in(&d, &env).unwrap();
    // If it is unknown whether it is disabled, treat it as installed
    t.write(&format!("{root}/Claude Extensions Settings/local.mcpb.lenpitsu-project.lenpitsu.json"), "{");
    assert_eq!(app().status_in(&d, &env), Status::Extension);
}

/// Recognizes earlier extensions that are not updated together with Lenpitsu.
#[test]
fn an_old_extension_is_noticed() {
    let d = builtin("claude-desktop");
    let t = Tmp::new("old-extension");
    let env = t.env();
    let root = if cfg!(target_os = "linux") { CLAUDE } else { "Local/Claude-Data/x" };
    t.write(&format!("{root}/claude_desktop_config.json"), "{}");
    for (version, want) in [
        ("0.1.0", Status::ExtensionOld),
        ("2026.1225.3", Status::ExtensionOld),
        ("2026.1226.2", Status::Extension),
        ("2027.105.1", Status::Extension),
        ("?", Status::Extension),
    ] {
        let manifest = format!("{{\"version\": \"{version}\"}}");
        t.write(&format!("{root}/Claude Extensions/local.mcpb.takuyaaono.lenpitsu/manifest.json"), &manifest);
        assert_eq!(app().status_in(&d, &env), want, "{version}");
    }
}

/// Turns the name a connected AI app gives into the name used in the list (the names given were checked in
/// the log of the relay).
#[test]
fn reported_names_become_names_in_the_list() {
    let defs = load(NAME, None).0;
    for (reported, name) in [
        ("claude-ai", "Claude Desktop"),
        ("local-agent-mode-Lenpitsu", "Claude Desktop"),
        ("claude-code", "Claude Code"),
        ("codex-mcp-client", "Codex"),
        ("lmstudio-mcp-server-session", "LM Studio"),
        ("vscode-agent-host", "VS Code (Copilot)"),
        ("cursor-vscode", "Cursor"),
        ("antigravity-client", "Antigravity CLI"),
        ("opencode", "opencode"),
    ] {
        assert_eq!(name_of(&defs, reported), Some(name));
    }
    assert_eq!(name_of(&defs, "claude-ai-2"), None);
}

/// On Linux, `~` is `HOME`, and settings are looked for in `~/.config`.
#[test]
#[cfg(target_os = "linux")]
fn linux_paths() {
    let env = |k: &str| match k {
        "HOME" => Some("/home/a".to_string()),
        "XDG_CONFIG_HOME" => Some("/c".to_string()),
        _ => None,
    };
    assert_eq!(expand("~/.cursor/mcp.json", &env).unwrap(), Path::new("/home/a/.cursor/mcp.json"));
    assert_eq!(expand(&builtin("claude-desktop").config.paths[0], &env).unwrap(), Path::new("/c/Claude/claude_desktop_config.json"));
    // Those registered with a command are looked for on PATH too
    let t = Tmp::new("linux-cli");
    let code = builtin("claude-code");
    assert_eq!(code.program(&t.env()), None);
    let exe = t.write("home/.local/bin/claude", "");
    assert_eq!(code.program(&t.env()), Some(exe));
}

/// The name is used for the name written in the settings, the name of the backup, the folder of the extension
/// and the notes.
#[test]
fn the_name_is_used_everywhere() {
    let t = Tmp::new("name");
    let env = t.env();
    let app = App::new("my-notes", "/x/my-notes-mcp");
    let (defs, _) = app.definitions();
    assert!(defs.iter().all(|d| !format!("{d:?}").contains("{name}") && !format!("{d:?}").contains("lenpitsu")));
    let d = defs.iter().find(|d| d.id == "cursor").unwrap();
    assert!(d.note("en").unwrap().contains("my-notes"));
    let f = t.write("home/.cursor/mcp.json", "{}");
    app.connect_in(d, &env).unwrap();
    assert!(read(&f).contains("\"my-notes\""));
    assert_eq!(read(&f.with_file_name("mcp.json.my-notes-backup")), "{}");
    assert_eq!(app.status_in(d, &env), Status::Registered);
}

/// Why registering failed can be told by its kind.
#[test]
fn failures_say_what_went_wrong() {
    let t = Tmp::new("errors");
    let env = t.env();
    let cursor = builtin("cursor");
    assert_eq!(app().connect_in(&cursor, &env), Err(Error::NotFound("Cursor".into())));
    for (text, want) in [("[1]", Error::NotAnObject), (r#"{"mcpServers": 1}"#, Error::BadServers("mcpServers".into()))] {
        let f = t.write("home/.cursor/mcp.json", text);
        let e = app().connect_in(&cursor, &env).unwrap_err();
        assert!(e.to_string().ends_with(&want.to_string()), "{e}");
        assert_eq!(e, Error::Files(vec![(f.components().collect(), want)]));
    }
}

#[test]
#[should_panic(expected = "the name must be")]
fn a_name_that_apps_cannot_use_is_refused() {
    App::new("my notes", "x");
}
