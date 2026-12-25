//! Places for settings and working files.
//!
//! | | [`config`] (settings, language files, added fonts) | [`local`] (autosave, logs, record of the location of Lenpitsu) |
//! |---|---|---|
//! | Windows | `%APPDATA%\PostWord` | `%LOCALAPPDATA%\PostWord` |
//! | Linux | `$XDG_CONFIG_HOME/lenpitsu` (usually `~/.config/lenpitsu`) | `$XDG_DATA_HOME/lenpitsu` (usually `~/.local/share/lenpitsu`) |
//! | macOS (provisional while it is not supported) | `~/Library/Application Support/Lenpitsu` | the same |

use std::path::PathBuf;

/// Function that looks up environment variables (replaced in tests).
type Env<'a> = &'a dyn Fn(&str) -> Option<PathBuf>;

fn system(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The place for settings. `None` if it cannot be decided because there is no environment variable.
pub fn config() -> Option<PathBuf> {
    place(&system, "APPDATA", "XDG_CONFIG_HOME", ".config")
}

/// The place for working files that stay on this PC.
pub fn local() -> Option<PathBuf> {
    place(&system, "LOCALAPPDATA", "XDG_DATA_HOME", ".local/share")
}

/// [`local`] without looking at `XDG_DATA_HOME`. Used for files that both Lenpitsu and the relay use. AI apps
/// may pass only certain environment variables such as `HOME` to the relay, so for people who changed
/// `XDG_DATA_HOME` the two would look in different places.
pub fn local_shared() -> Option<PathBuf> {
    place(&|k| if k == "XDG_DATA_HOME" { None } else { system(k) }, "LOCALAPPDATA", "XDG_DATA_HOME", ".local/share")
}

fn place(env: Env<'_>, windows: &str, xdg: &str, home: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        return Some(env(windows)?.join("PostWord"));
    }
    if cfg!(target_os = "macos") {
        return Some(env("HOME")?.join("Library/Application Support/Lenpitsu"));
    }
    // A relative path in XDG_* is ignored (a rule of the XDG Base Directory)
    let base = env(xdg).filter(|p| p.is_absolute()).or_else(|| Some(env("HOME")?.join(home)))?;
    Some(base.join("lenpitsu"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn windows_places() {
        let env = |k: &str| (k == "APPDATA").then(|| PathBuf::from(r"C:\r"));
        assert_eq!(place(&env, "APPDATA", "XDG_CONFIG_HOME", ".config"), Some(PathBuf::from(r"C:\r\PostWord")));
        assert_eq!(place(&env, "LOCALAPPDATA", "XDG_DATA_HOME", ".local/share"), None);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn linux_places() {
        let at = |xdg: Option<&'static str>| {
            let env = move |k: &str| match k {
                "HOME" => Some(PathBuf::from("/home/a")),
                "XDG_CONFIG_HOME" => xdg.map(PathBuf::from),
                _ => None,
            };
            place(&env, "APPDATA", "XDG_CONFIG_HOME", ".config").unwrap()
        };
        assert_eq!(at(None), PathBuf::from("/home/a/.config/lenpitsu"));
        assert_eq!(at(Some("/c")), PathBuf::from("/c/lenpitsu"));
        assert_eq!(at(Some("c")), PathBuf::from("/home/a/.config/lenpitsu"), "相対パスは無視する");
        assert_eq!(place(&|_| None, "APPDATA", "XDG_CONFIG_HOME", ".config"), None);
    }
}
