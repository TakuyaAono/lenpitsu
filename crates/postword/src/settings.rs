//! Settings file `%APPDATA%\PostWord\settings.toml`. For now it holds only the language.
//!
//! If it cannot be read or is broken, the defaults are used (startup is not stopped). Unknown entries are
//! kept when saving again.

use std::path::{Path, PathBuf};

/// Settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// Tag of the UI language (`ja`, `en` and so on). `None` follows the display language of Windows.
    pub language: Option<String>,
}

impl Settings {
    /// The default location.
    pub fn path() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("PostWord").join("settings.toml"))
    }

    /// Reads from the default location.
    pub fn load() -> Self {
        Self::path().map(|p| Self::load_from(&p)).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        let Ok(table) = text.parse::<toml::Table>() else { return Self::default() };
        Self {
            language: table.get("language").and_then(|v| v.as_str()).map(str::to_string).filter(|s| !s.is_empty()),
        }
    }

    /// Writes to the default location.
    pub fn save(&self) -> std::io::Result<()> {
        let p = Self::path().ok_or_else(|| std::io::Error::other("APPDATA is not set"))?;
        self.save_to(&p)
    }

    /// Writes. Other entries in the file are kept.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        let mut table = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| t.parse::<toml::Table>().ok())
            .unwrap_or_default();
        match &self.language {
            Some(l) => {
                table.insert("language".into(), toml::Value::String(l.clone()));
            }
            None => {
                table.remove("language");
            }
        }
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let text = toml::to_string(&table).map_err(std::io::Error::other)?;
        crate::app::files::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_is_saved_and_other_items_are_kept() {
        let dir = std::env::temp_dir().join(format!("pw-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = dir.join("settings.toml");
        assert_eq!(Settings::load_from(&p), Settings::default());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&p, "theme = \"kinari\"\n").unwrap();
        Settings { language: Some("en".into()) }.save_to(&p).unwrap();
        assert_eq!(Settings::load_from(&p).language.as_deref(), Some("en"));
        assert!(std::fs::read_to_string(&p).unwrap().contains("theme = \"kinari\""));
        Settings { language: None }.save_to(&p).unwrap();
        assert_eq!(Settings::load_from(&p).language, None);
        // A broken file gives the defaults
        std::fs::write(&p, "language = [").unwrap();
        assert_eq!(Settings::load_from(&p), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
