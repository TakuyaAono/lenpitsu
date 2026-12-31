//! Waits for the browser login to come back to an address on this PC (127.0.0.1).

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use crate::{AskError, Cancel};

/// Where it comes back to.
pub(crate) const CALLBACK: &str = "/auth/callback";

/// The text shown to the browser that came back.
#[derive(Clone, Debug, Default)]
pub struct Page {
    /// The language tag.
    pub language: String,
    /// When it finished.
    pub done: String,
    /// When it did not finish.
    pub failed: String,
    /// When the current plan cannot use it, or the other side refused.
    pub plan: String,
}

/// A login in progress.
pub trait Waiting: Send {
    /// The address to open in the browser.
    fn url(&self) -> &str;

    /// Waits until it ends. If permission has to be asked for again, passes that new address to `moved` (the
    /// browser has been moved there).
    fn finish(self: Box<Self>, page: &Page, moved: &mut dyn FnMut(&str), cancel: &Cancel) -> Result<(), AskError>;
}

/// What was attached when it came back.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Back(Vec<(String, String)>);

impl Back {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty())
    }
}

/// Opens the port. If the port `first` is taken, a free one.
pub(crate) fn listen(first: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(("127.0.0.1", first)).or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
}

fn decode(s: &str) -> Option<String> {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        match b[i] {
            b'%' => {
                let hex = b.get(i + 1..i + 3).filter(|h| h.iter().all(u8::is_ascii_hexdigit))?;
                out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
                i += 3;
                continue;
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// Reads what came back from the first line of the request.
fn parse(line: &str, state: &str) -> Option<Back> {
    let mut words = line.split(' ');
    if words.next() != Some("GET") {
        return None;
    }
    let (path, query) = words.next()?.split_once('?')?;
    let pairs = query.split('&').map(|p| {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        Some((decode(k)?, decode(v)?))
    });
    let back = Back(pairs.collect::<Option<_>>()?);
    // If the state value differs, it is not the reply to this login
    (path == CALLBACK && back.get("state") == Some(state)).then_some(back)
}

fn first_line(s: &mut TcpStream) -> Option<String> {
    s.set_nonblocking(false).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
    let (end, mut got, mut buf) = (Instant::now() + Duration::from_secs(2), Vec::new(), [0u8; 4096]);
    loop {
        // Answers after reading to the end of the headers (if closed partway, the browser shows a failure)
        if got.windows(4).any(|w| w == b"\r\n\r\n") {
            let text = String::from_utf8(got).ok()?;
            return text.lines().next().map(str::to_string);
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() || got.len() > 64 * 1024 {
            return None;
        }
        s.set_read_timeout(Some(left)).ok()?;
        match s.read(&mut buf).ok()? {
            0 => return None,
            n => got.extend_from_slice(&buf[..n]),
        }
    }
}

/// The browser that came back.
pub(crate) struct Browser(TcpStream);

impl Browser {
    /// Shows whether it finished. If there is a name of an error, adds it so that it can be reported.
    pub fn show(mut self, app: &str, page: &Page, failed: Option<&AskError>) {
        let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
        let text = safe(&match failed {
            None => page.done.clone(),
            Some(AskError::Plan) => page.plan.clone(),
            Some(AskError::Refused(why)) => format!("{} ({why})", page.plan),
            Some(AskError::SignIn(why)) => format!("{} ({why})", page.failed),
            Some(_) => page.failed.clone(),
        });
        let body = format!(
            "<!DOCTYPE html><html lang=\"{}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{}</title>\
<style>body{{font-family:system-ui,sans-serif;max-width:32em;margin:20vh auto;padding:0 1em;line-height:1.7}}</style></head><body><p>{text}</p></body></html>",
            safe(&page.language),
            safe(app)
        );
        reply(&mut self.0, "200 OK", "", &body);
    }

    /// Moves to another address.
    pub fn go(mut self, url: &str) {
        reply(&mut self.0, "302 Found", &format!("Location: {url}\r\n"), "");
    }
}

fn reply(s: &mut TcpStream, status: &str, more: &str, body: &str) {
    let head = "Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nConnection: close";
    let _ = write!(s, "HTTP/1.1 {status}\r\n{more}{head}\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    let _ = s.flush();
}

/// Waits until it comes back. Other requests are refused, and it goes on waiting.
pub(crate) fn wait(l: &TcpListener, state: &str, cancel: &Cancel) -> Result<(Back, Browser), AskError> {
    let io = |e: std::io::Error| AskError::Other(e.to_string());
    l.set_nonblocking(true).map_err(io)?;
    loop {
        if cancel.stopped() {
            return Err(AskError::Cancelled);
        }
        match l.accept() {
            Ok((mut s, _)) => match first_line(&mut s).and_then(|l| parse(&l, state)) {
                Some(b) => return Ok((b, Browser(s))),
                None => reply(&mut s, "404 Not Found", "", ""),
            },
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                cancel.sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(io(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_answer_to_this_sign_in_is_read() {
        let b = parse("GET /auth/callback?code=a%2Bb+c&state=S&client_id=x HTTP/1.1", "S").unwrap();
        assert_eq!((b.get("code"), b.get("client_id"), b.get("scope")), (Some("a+b c"), Some("x"), None));
        for l in ["GET /auth/callback?code=a&state=T HTTP/1.1", "GET /auth/callback?code=a HTTP/1.1", "GET /callback?code=a&state=S HTTP/1.1", "POST /auth/callback?code=a&state=S HTTP/1.1", "GET /auth/callback?code=%zz&state=S HTTP/1.1", "GET /favicon.ico HTTP/1.1", ""] {
            assert_eq!(parse(l, "S"), None, "{l}");
        }
    }
}
