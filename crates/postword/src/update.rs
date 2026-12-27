//! Finds out from the list of versions on GitHub whether there is a new version (the screen is `update` in
//! [`crate::app`]).
//!
//! Only a request for the list is sent. From the reply, only the version number, whether it is a draft, the
//! names of the attached files and the mark in the description are used. The text in the reply is not shown
//! on the screen, and its addresses are not opened.

use serde_json::Value;

use crate::fetch::FetchError;

/// The list of versions. `/releases/latest` does not return pre-releases, so it is not used.
pub const LIST: &str = "https://api.github.com/repos/TakuyaAono/lenpitsu/releases?per_page=30";
/// The line written in the release notes of a version with a fix that protects documents (it cannot be seen
/// on the GitHub page).
pub const GUARD_MARK: &str = "<!-- lenpitsu: protects-documents -->";
/// The limit of the size of the reply.
const MAX_REPLY: usize = 2 * 1024 * 1024;
/// The time until the next check (seconds).
pub const DAY: u64 = 24 * 60 * 60;

/// A version number (year, month, day, and the number on that day).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u16; 4]);

impl Version {
    /// Reads only the form shown to people (`2026.12.28.01`).
    pub fn parse(s: &str) -> Option<Self> {
        let all: Vec<&str> = s.split('.').collect();
        let [y, m, d, n] = all[..] else { return None };
        if y.len() != 4 || [m, d, n].iter().any(|p| p.len() != 2) || !s.bytes().all(|b| b == b'.' || b.is_ascii_digit()) {
            return None;
        }
        let v = [y, m, d, n].map(|p| p.parse::<u16>().unwrap_or(0));
        ((1..=12).contains(&v[1]) && (1..=31).contains(&v[2]) && v[3] > 0).then_some(Self(v))
    }

    /// The version running now.
    pub fn current() -> Option<Self> {
        Self::parse(env!("LENPITSU_VERSION"))
    }

    /// The download page of this version.
    pub fn page(self) -> String {
        format!("https://github.com/TakuyaAono/lenpitsu/releases/tag/v{self}")
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [y, m, d, n] = self.0;
        write!(f, "{y}.{m:02}.{d:02}.{n:02}")
    }
}

/// The versions found in the list. They may be older than the current one (they are compared when used, so
/// that an earlier result may remain after an update).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The newest version.
    pub latest: Option<Version>,
    /// The newest version with a fix that protects documents.
    pub guard: Option<Version>,
}

/// The version to tell about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct News {
    pub version: Version,
    /// It has a fix that protects documents (including one that came in a version in between).
    pub guard: bool,
}

impl Found {
    /// The version to tell someone who uses the version `current`.
    pub fn news(self, current: Version) -> Option<News> {
        let version = self.latest.filter(|v| *v > current)?;
        Some(News { version, guard: self.guard.is_some_and(|g| g > current) })
    }
}

/// Whether the file is for this OS.
fn for_this_os(name: &str) -> bool {
    if cfg!(windows) { name.starts_with("Lenpitsu-") && name.ends_with(".zip") } else { false }
}

/// Reads the reply with the list of versions. `None` if it does not have the form of a list.
pub fn read(json: &[u8]) -> Option<Found> {
    let all: Value = serde_json::from_slice(json).ok()?;
    let mut found = Found::default();
    for r in all.as_array()? {
        let version = r["tag_name"].as_str().and_then(|t| t.strip_prefix('v')).and_then(Version::parse);
        let Some(version) = version else { continue };
        let files = r["assets"].as_array().into_iter().flatten();
        if r["draft"].as_bool() != Some(false) || !files.filter_map(|a| a["name"].as_str()).any(for_this_os) {
            continue;
        }
        found.latest = found.latest.max(Some(version));
        if r["body"].as_str().is_some_and(|b| b.lines().any(|l| l.trim() == GUARD_MARK)) {
            found.guard = found.guard.max(Some(version));
        }
    }
    Some(found)
}

/// Why the check failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failed {
    /// No connection, or the reply cannot be read.
    Network,
    /// GitHub does not accept it (such as the limit on the number of requests).
    Busy,
}

/// The work of going online (in the form of [`crate::fetch::get`]). Tests and screenshots replace it with one
/// that does not connect.
pub type Get = dyn Fn(&str, &mut dyn FnMut(&[u8]) -> bool) -> Result<(), FetchError> + Send + Sync;

/// Fetches the list and reads it.
pub fn check(get: &Get) -> Result<Found, Failed> {
    let mut reply = Vec::new();
    let r = get(LIST, &mut |part| {
        reply.extend_from_slice(part);
        reply.len() <= MAX_REPLY
    });
    match r {
        Ok(()) if reply.len() <= MAX_REPLY => read(&reply).ok_or(Failed::Network),
        Err(FetchError::Status(403 | 429)) => Err(Failed::Busy),
        _ => Err(Failed::Network),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn release(tag: &str, body: &str) -> Value {
        serde_json::json!({ "tag_name": tag, "draft": false, "prerelease": true, "body": body, "assets": [{ "name": format!("Lenpitsu-{}-windows-x64.zip", &tag[1..]) }] })
    }

    fn found(all: &[Value]) -> Found {
        read(Value::from(all.to_vec()).to_string().as_bytes()).unwrap()
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        let order = ["2026.12.27.02", "2026.12.27.03", "2026.12.27.10", "2026.12.28.01", "2027.01.05.01"];
        assert!(order.windows(2).all(|w| v(w[0]) < v(w[1])));
        assert_eq!(v("2027.01.05.01").to_string(), "2027.01.05.01");
        for bad in ["", "2026.12.27", "2026.12.27.3", "2026.13.01.01", "2026.12.27.00", "2026.12.27.01-rc", "+026.12.27.01", "2026.12.27.01.01"] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
        assert!(Version::current().is_some());
        assert_eq!(v("2026.12.28.01").page(), "https://github.com/TakuyaAono/lenpitsu/releases/tag/v2026.12.28.01");
    }

    #[test]
    fn the_newest_usable_version_is_found() {
        let mut draft = release("v2027.03.01.01", GUARD_MARK);
        draft["draft"] = true.into();
        let mut linux = release("v2027.02.01.01", GUARD_MARK);
        linux["assets"][0]["name"] = "Lenpitsu-2027.02.01.01-linux-x64.tar.gz".into();
        let all = [
            draft,
            linux,
            release("genko-grid-v0.1.0", ""),
            release("v2026.12.28.01", "説明"),
            serde_json::json!({ "tag_name": 5 }),
            Value::Null,
            release("v2027.01.05.01", "説明"),
        ];
        let f = found(&all);
        assert_eq!(f, Found { latest: Some(v("2027.01.05.01")), guard: None });
        assert_eq!(f.news(v("2027.01.05.01")), None);
        assert_eq!(f.news(v("2027.01.05.02")), None);
        assert_eq!(f.news(v("2026.12.27.04")), Some(News { version: v("2027.01.05.01"), guard: false }));
        assert_eq!(found(&[]), Found::default());
    }

    /// Someone who skips the marked version when updating is also told that there is a fix that protects
    /// documents.
    #[test]
    fn a_guard_in_between_counts() {
        let f = found(&[
            release("v2026.12.30.01", "ふつうの版"),
            release("v2026.12.29.01", &format!("直しました\r\n{GUARD_MARK}\r\n- ほか")),
            release("v2026.12.28.01", "文の中の <!-- lenpitsu: protects-documents --> は印ではない"),
        ]);
        let news = |s| f.news(v(s)).map(|n| n.guard);
        assert_eq!((news("2026.12.28.01"), news("2026.12.29.01"), news("2026.12.30.01")), (Some(true), Some(false), None));
    }

    /// Reads the real list on GitHub (not run normally).
    #[test]
    #[ignore = "インターネットにつなぐ"]
    fn the_real_list_can_be_read() {
        let f = check(&crate::fetch::get).unwrap();
        println!("{f:?}");
        assert!(f.latest.is_some());
    }

    #[test]
    fn failures_are_told_apart() {
        let say = |r: Result<&'static [u8], FetchError>| {
            check(&move |url, sink| {
                assert_eq!(url, "https://api.github.com/repos/TakuyaAono/lenpitsu/releases?per_page=30");
                assert!(!url.contains(env!("LENPITSU_VERSION")));
                match &r {
                    Ok(b) if sink(b) => Ok(()),
                    Ok(_) => Err(FetchError::Stopped),
                    Err(e) => Err(e.clone()),
                }
            })
        };
        assert_eq!(say(Ok(b"[]")), Ok(Found::default()));
        for bad in [&b"[{"[..], b"{\"message\":\"x\"}", b"", b"\xff\xfe"] {
            assert_eq!(say(Ok(bad)), Err(Failed::Network));
        }
        assert_eq!(say(Err(FetchError::Network("x".into()))), Err(Failed::Network));
        assert_eq!(say(Err(FetchError::Status(500))), Err(Failed::Network));
        assert_eq!(say(Err(FetchError::Status(403))), Err(Failed::Busy));
        assert_eq!(say(Err(FetchError::Status(429))), Err(Failed::Busy));
        assert_eq!(say(Ok(vec![b' '; MAX_REPLY + 1].leak())), Err(Failed::Network));
    }
}
