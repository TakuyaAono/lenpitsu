//! Reading and writing settings files. Changes only the part added or removed; other settings, comments,
//! order and indentation are kept.

use std::path::{Path, PathBuf};

use jsonc_parser::ParseOptions;
use jsonc_parser::cst::{CstInputValue, CstObject, CstRootNode};
use pw_i18n::t;
use serde_json::Value;

use super::SERVER_NAME;
use super::def::{Config, Format};

/// The file as a string (empty if there is none), and whether it had a BOM.
fn read(path: &Path) -> Result<(String, bool), String> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(match s.strip_prefix('\u{feff}') {
            Some(rest) => (rest.to_string(), true),
            None => (s, false),
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((String::new(), false)),
        Err(e) => Err(e.to_string()),
    }
}

/// The Lenpitsu entry (`None` if there is none).
pub fn entry(path: &Path, config: &Config) -> Result<Option<Value>, String> {
    let (text, _) = read(path)?;
    let root: Value = match config.format {
        _ if text.trim().is_empty() => return Ok(None),
        Format::Json => {
            let root = CstRootNode::parse(&text, &ParseOptions::default()).map_err(|e| e.to_string())?;
            root.to_serde_value().unwrap_or(Value::Null)
        }
        Format::Toml => {
            let table = toml::from_str::<toml::Table>(&text).map_err(|e| e.to_string())?;
            serde_json::to_value(table).map_err(|e| e.to_string())?
        }
    };
    let servers = config.servers.iter().try_fold(&root, |v, k| v.get(k));
    Ok(servers.and_then(|s| s.get(SERVER_NAME)).cloned())
}

/// The command an entry starts (a string, or the first of a list).
pub fn command_of(entry: &Value) -> Option<&str> {
    let c = entry.get("command")?;
    c.as_str().or_else(|| c.as_array()?.first()?.as_str())
}

/// Adds Lenpitsu (replaces it if present).
pub fn add(path: &Path, config: &Config, relay: &Path) -> Result<(), String> {
    let (text, bom) = read(path)?;
    let relay = relay.to_string_lossy();
    let bad_servers = || t!("client-config-bad-servers", key = config.servers.join("."));
    let new = match config.format {
        Format::Json => {
            let root = CstRootNode::parse(&text, &ParseOptions::default()).map_err(|e| e.to_string())?;
            let mut obj: CstObject = root.object_value_or_create().ok_or_else(|| t!("client-config-not-object"))?;
            for k in &config.servers {
                obj = obj.object_value_or_create(k).ok_or_else(bad_servers)?;
            }
            let value = json_input(&toml::Value::Table(config.entry.clone()), &relay);
            match obj.get(SERVER_NAME) {
                Some(p) => p.set_value(value),
                None => {
                    obj.append(SERVER_NAME, value);
                }
            }
            let mut s = root.to_string();
            if text.trim().is_empty() && !s.ends_with('\n') {
                s.push('\n');
            }
            s
        }
        Format::Toml => {
            let mut doc = text.parse::<toml_edit::DocumentMut>().map_err(|e| e.to_string())?;
            let mut table: &mut dyn toml_edit::TableLike = doc.as_table_mut();
            for k in &config.servers {
                if !table.contains_key(k) {
                    // Do not write a line with only the heading [mcp_servers]
                    let mut t = toml_edit::Table::new();
                    t.set_implicit(true);
                    table.insert(k, toml_edit::Item::Table(t));
                }
                table = table.get_mut(k).and_then(|i| i.as_table_like_mut()).ok_or_else(bad_servers)?;
            }
            let mut entry = toml_edit::Table::new();
            for (k, v) in &config.entry {
                entry.insert(k, toml_edit::Item::Value(toml_input(v, &relay)));
            }
            table.insert(SERVER_NAME, toml_edit::Item::Table(entry));
            doc.to_string()
        }
    };
    write(path, &new, bom)
}

/// Removes Lenpitsu (does nothing if absent).
pub fn remove(path: &Path, config: &Config) -> Result<(), String> {
    if entry(path, config)?.is_none() {
        return Ok(());
    }
    let (text, bom) = read(path)?;
    let new = match config.format {
        Format::Json => {
            let root = CstRootNode::parse(&text, &ParseOptions::default()).map_err(|e| e.to_string())?;
            let servers = config.servers.iter().try_fold(root.object_value(), |o, k| Some(o?.object_value(k))).flatten();
            if let Some(p) = servers.and_then(|s| s.get(SERVER_NAME)) {
                p.remove();
            }
            root.to_string()
        }
        Format::Toml => {
            let mut doc = text.parse::<toml_edit::DocumentMut>().map_err(|e| e.to_string())?;
            let mut table: Option<&mut dyn toml_edit::TableLike> = Some(doc.as_table_mut());
            for k in &config.servers {
                table = table.and_then(|t| t.get_mut(k)).and_then(|i| i.as_table_like_mut());
            }
            if let Some(t) = table {
                t.remove(SERVER_NAME);
            }
            doc.to_string()
        }
    };
    write(path, &new, bom)
}

fn json_input(v: &toml::Value, relay: &str) -> CstInputValue {
    match v {
        toml::Value::String(s) => CstInputValue::String(s.replace("{relay}", relay)),
        toml::Value::Boolean(b) => CstInputValue::Bool(*b),
        toml::Value::Array(a) => CstInputValue::Array(a.iter().map(|v| json_input(v, relay)).collect()),
        toml::Value::Table(t) => CstInputValue::Object(t.iter().map(|(k, v)| (k.clone(), json_input(v, relay))).collect()),
        toml::Value::Datetime(d) => CstInputValue::String(d.to_string()),
        other => CstInputValue::Number(other.to_string()),
    }
}

fn toml_input(v: &toml::Value, relay: &str) -> toml_edit::Value {
    match v {
        toml::Value::String(s) => s.replace("{relay}", relay).into(),
        toml::Value::Integer(i) => (*i).into(),
        toml::Value::Float(f) => (*f).into(),
        toml::Value::Boolean(b) => (*b).into(),
        toml::Value::Datetime(d) => (*d).into(),
        toml::Value::Array(a) => toml_edit::Value::Array(a.iter().map(|v| toml_input(v, relay)).collect()),
        toml::Value::Table(t) => {
            let mut o = toml_edit::InlineTable::new();
            for (k, v) in t {
                o.insert(k, toml_input(v, relay));
            }
            toml_edit::Value::InlineTable(o)
        }
    }
}

/// Backup of the contents before the first rewrite.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut n = path.file_name().unwrap_or_default().to_os_string();
    n.push(".lenpitsu-backup");
    path.with_file_name(n)
}

fn write(path: &Path, text: &str, bom: bool) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let backup = backup_path(path);
    if path.is_file() && !backup.exists() {
        std::fs::copy(path, &backup).map_err(|e| t!("client-backup-failed", error = e.to_string()))?;
    }
    let text = if bom { format!("\u{feff}{text}") } else { text.to_string() };
    crate::app::write_atomic(path, text.as_bytes()).map_err(|e| e.to_string())
}
