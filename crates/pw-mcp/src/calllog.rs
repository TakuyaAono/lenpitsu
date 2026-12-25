//! Log of the tool calls of the relay (`lenpitsu-mcp.exe`).
//!
//! Some MCP clients do not log tool calls from a chat (Claude Desktop does not record the traffic of its 2nd
//! connection). So that calls can be checked whatever route they came by, the relay itself records when, from
//! which client and which tool was called, and how it went.
//!
//! Conditions:
//!
//! 1. The log stays on the PC. It is only written to a file, never sent anywhere
//! 2. The text of documents is not recorded. Arguments and results of tools are never written (only the tool
//!    name and success). When a tool returns a failure, its message (which may quote the text) is not written
//!    either, only "tool_error"
//! 3. The size is limited by rotation. When a file exceeds [`MAX_BYTES`], `relay.log` moves to `relay.1.log`
//!    (and the previous `relay.1.log` to `relay.2.log`, and so on), and only [`KEEP`] old ones are kept
//!
//! The location is `%LOCALAPPDATA%\PostWord\logs\relay.log`, and `~/.local/share/lenpitsu/logs/relay.log` on
//! Linux (can be replaced with the environment variable `POSTWORD_LOG_DIR`, for tests). One line is one JSON
//! record. Times are UTC (easy to compare with `mcp-server-*.log` of Claude Desktop).
//!
//! Several relays write to the same file (Claude Desktop starts two, and Claude Code one). Each line is
//! written in a single append, so lines do not mix. If two relays rotate at the same time, an old file may
//! disappear one step early, but the limit is kept. If rotation fails (for example because another program
//! holds the file), writing stops at twice the limit. Failure to write the log never affects the relay.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

/// Name of the current file.
pub const FILE: &str = "relay.log";
/// Limit per file (1 MiB).
pub const MAX_BYTES: u64 = 1024 * 1024;
/// Number of old files to keep.
pub const KEEP: usize = 3;

/// Result of calling a tool. Holds no message that may contain document text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome<'a> {
    /// Lenpitsu answered.
    Ok,
    /// Lenpitsu returned a failure (no permission, no document and so on). The content is not written.
    ToolError,
    /// Could not connect to Lenpitsu. `detail` is a message made by the relay or the OS (without document
    /// text).
    Connect { detail: &'a str },
    /// The exchange with Lenpitsu could not be started.
    Handshake,
    /// There was no answer from Lenpitsu.
    NoResponse,
    /// The client canceled.
    Cancelled,
}

/// Log of the relay.
#[derive(Clone, Debug)]
pub struct CallLog {
    dir: PathBuf,
    max_bytes: u64,
    keep: usize,
    pid: u32,
}

impl CallLog {
    /// A log written to `dir` (limit [`MAX_BYTES`], keeping [`KEEP`] files).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self::with_limits(dir, MAX_BYTES, KEEP)
    }

    /// Specifies the limits (for tests).
    pub fn with_limits(dir: impl Into<PathBuf>, max_bytes: u64, keep: usize) -> Self {
        Self {
            dir: dir.into(),
            max_bytes: max_bytes.max(1),
            keep,
            pid: std::process::id(),
        }
    }

    /// The default location: `POSTWORD_LOG_DIR`, or else `logs` in the place for working files
    /// ([`pw_dirs::local`]).
    pub fn default_dir() -> Option<PathBuf> {
        if let Some(d) = std::env::var_os("POSTWORD_LOG_DIR").filter(|d| !d.is_empty()) {
            return Some(PathBuf::from(d));
        }
        pw_dirs::local().map(|d| d.join("logs"))
    }

    /// The log at the default location. `None` if the location is unknown (no log is written).
    pub fn open_default() -> Option<Self> {
        Self::default_dir().map(Self::new)
    }

    /// Location.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The relay started.
    pub fn started(&self, version: &str) {
        self.write("start", [("version", json!(clean(version)))]);
    }

    /// Lenpitsu was not running, so it was started.
    pub fn launched_app(&self) {
        self.write("launch_app", []);
    }

    /// The connection to Lenpitsu was lost, so it was connected again.
    pub fn reconnected(&self) {
        self.write("reconnect", []);
    }

    /// A tool was called. Arguments and result are not written.
    pub fn call(&self, client: &str, tool: &str, outcome: Outcome<'_>, elapsed: Duration) {
        let (result, detail) = match outcome {
            Outcome::Ok => ("ok", None),
            Outcome::ToolError => ("tool_error", None),
            Outcome::Connect { detail } => ("connect_failed", Some(clean(detail))),
            Outcome::Handshake => ("handshake_failed", None),
            Outcome::NoResponse => ("no_response", None),
            Outcome::Cancelled => ("cancelled", None),
        };
        let mut fields = vec![
            ("client", json!(clean(client))),
            ("tool", json!(tool_name(tool))),
            ("result", json!(result)),
            ("ms", json!(elapsed.as_millis() as u64)),
        ];
        if let Some(d) = detail {
            fields.push(("detail", json!(d)));
        }
        self.write("call", fields);
    }

    fn write(&self, event: &str, fields: impl IntoIterator<Item = (&'static str, Value)>) {
        let mut m = Map::new();
        m.insert("time".into(), json!(utc_now()));
        m.insert("pid".into(), json!(self.pid));
        m.insert("event".into(), json!(event));
        for (k, v) in fields {
            m.insert(k.into(), v);
        }
        let mut line = Value::Object(m).to_string();
        line.push('\n');
        // Do not stop the relay even if writing fails
        let _ = self.append(line.as_bytes());
    }

    fn append(&self, line: &[u8]) -> std::io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(FILE);
        let len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if len > 0 && len + line.len() as u64 > self.max_bytes {
            self.rotate();
        }
        // If it keeps growing because rotation fails, stop writing (to keep the limit)
        let len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if len >= self.max_bytes.saturating_mul(2) {
            return Ok(());
        }
        // Append one line in a single write (so that it does not mix with lines of other relays)
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)?
            .write_all(line)
    }

    /// `relay.log` → `relay.1.log` → … → `relay.<keep>.log`. Anything older is deleted.
    fn rotate(&self) {
        let path = self.dir.join(FILE);
        if self.keep == 0 {
            let _ = fs::remove_file(&path);
            return;
        }
        let _ = fs::remove_file(self.rotated(self.keep));
        for i in (1..self.keep).rev() {
            let from = self.rotated(i);
            if from.exists() {
                let _ = fs::rename(&from, self.rotated(i + 1));
            }
        }
        let _ = fs::rename(&path, self.rotated(1));
    }

    fn rotated(&self, i: usize) -> PathBuf {
        self.dir.join(format!("relay.{i}.log"))
    }
}

/// Fits a client name and the like in one line (removes control characters and limits it to 64 characters).
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(64).collect()
}

/// Tool name. Not written unless it has the form of a tool name (alphanumerics, `_`, `-` and `.`, up to 64
/// characters).
fn tool_name(s: &str) -> &str {
    let ok = !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    if ok { s } else { "(not a tool name)" }
}

/// The current time (UTC, to milliseconds). Example: `2026-12-20T04:17:03.120Z`.
fn utc_now() -> String {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format_utc(d)
}

fn format_utc(since_epoch: Duration) -> String {
    let secs = since_epoch.as_secs();
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        since_epoch.subsec_millis()
    )
}

/// Turns days since 1970-01-01 into year, month and day (method by H. Hinnant).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pw-calllog-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn lines(dir: &Path, file: &str) -> Vec<Value> {
        fs::read_to_string(dir.join(file))
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn utc_format() {
        assert_eq!(format_utc(Duration::ZERO), "1970-01-01T00:00:00.000Z");
        // 2026-12-20T04:17:03.120Z
        assert_eq!(
            format_utc(Duration::from_millis(1_797_740_223_120)),
            "2026-12-20T04:17:03.120Z"
        );
        // Leap day
        assert_eq!(
            format_utc(Duration::from_secs(951_782_400)),
            "2000-02-29T00:00:00.000Z"
        );
    }

    #[test]
    fn writes_one_json_line_per_event_without_arguments() {
        let dir = temp_dir("events");
        let log = CallLog::new(&dir);
        log.started("0.1.0");
        log.call(
            "claude-ai",
            "list_documents",
            Outcome::Ok,
            Duration::from_millis(12),
        );
        log.call(
            "Claude Code",
            "propose_edit",
            Outcome::ToolError,
            Duration::from_millis(3),
        );
        log.call(
            "x",
            "read_range",
            Outcome::Connect {
                detail: "cannot connect to Lenpitsu: timed out",
            },
            Duration::ZERO,
        );
        log.launched_app();
        log.reconnected();
        let v = lines(&dir, FILE);
        assert_eq!(v.len(), 6);
        assert_eq!(v[0]["event"], "start");
        assert_eq!(v[1]["event"], "call");
        assert_eq!(v[1]["client"], "claude-ai");
        assert_eq!(v[1]["tool"], "list_documents");
        assert_eq!(v[1]["result"], "ok");
        assert_eq!(v[1]["ms"], 12);
        assert_eq!(v[2]["result"], "tool_error");
        assert!(v[2].get("detail").is_none(), "ツールの失敗の文は書かない");
        assert_eq!(v[3]["result"], "connect_failed");
        assert_eq!(v[4]["event"], "launch_app");
        assert_eq!(v[5]["event"], "reconnect");
        for l in &v {
            assert_eq!(l["pid"], std::process::id());
            assert!(l["time"].as_str().unwrap().ends_with('Z'));
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn strange_names_are_not_written_as_is() {
        let dir = temp_dir("names");
        let log = CallLog::new(&dir);
        let long = "あ".repeat(100);
        log.call(
            &format!("a\nb{long}"),
            "本文がここに入っていたら",
            Outcome::Ok,
            Duration::ZERO,
        );
        let v = lines(&dir, FILE);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0]["tool"], "(not a tool name)");
        let client = v[0]["client"].as_str().unwrap();
        assert!(!client.contains('\n'));
        assert_eq!(client.chars().count(), 64);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rotates_and_keeps_only_a_few_old_files() {
        let dir = temp_dir("rotate");
        let log = CallLog::with_limits(&dir, 1000, 3);
        for i in 0..400 {
            log.call(
                "claude-ai",
                "list_documents",
                Outcome::Ok,
                Duration::from_millis(i),
            );
        }
        let mut names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            ["relay.1.log", "relay.2.log", "relay.3.log", "relay.log"]
        );
        for n in &names {
            let len = fs::metadata(dir.join(n)).unwrap().len();
            assert!(len <= 1000, "{n} が上限を超えた: {len}");
        }
        // The newest call is at the end of the current file
        let last = lines(&dir, FILE).pop().unwrap();
        assert_eq!(last["ms"], 399);
        // Old files are 1, 2, 3 from the newest
        let first_of = |f: &str| lines(&dir, f)[0]["ms"].as_u64().unwrap();
        assert!(first_of("relay.1.log") > first_of("relay.2.log"));
        assert!(first_of("relay.2.log") > first_of("relay.3.log"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keep_zero_leaves_only_the_current_file() {
        let dir = temp_dir("keep0");
        let log = CallLog::with_limits(&dir, 500, 0);
        for i in 0..100 {
            log.call("c", "search", Outcome::Ok, Duration::from_millis(i));
        }
        let names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["relay.log"]);
        assert!(fs::metadata(dir.join(FILE)).unwrap().len() <= 500);
        fs::remove_dir_all(&dir).unwrap();
    }
}
