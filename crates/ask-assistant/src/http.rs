//! HTTP calls. Uses WinHTTP of Windows; certificates and proxies follow the settings of Windows.
//!
//! It connects only to `https://` or to this PC (`http://127.0.0.1:port/`). Replies that point to another
//! place (redirects) are not followed (so that the login information is not handed to someone else).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Shared {
    stopped: AtomicBool,
    /// The handle of the connection in use (0 if none).
    request: Mutex<usize>,
}

/// The sign to stop partway. All copies point to the same one.
#[derive(Clone, Default)]
pub struct Cancel(Arc<Shared>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stops. Also cuts the connection that is waiting.
    pub fn stop(&self) {
        self.0.stopped.store(true, Ordering::SeqCst);
        self.close();
    }

    pub fn stopped(&self) -> bool {
        self.0.stopped.load(Ordering::SeqCst)
    }

    /// Waits. False if stopped partway.
    pub fn sleep(&self, time: Duration) -> bool {
        let end = Instant::now() + time;
        while !self.stopped() {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            std::thread::sleep(left.min(Duration::from_millis(50)));
        }
        false
    }

    fn close(&self) {
        let mut g = self.0.request.lock().unwrap_or_else(|e| e.into_inner());
        let h = std::mem::take(&mut *g);
        #[cfg(windows)]
        if h != 0 {
            // SAFETY: a handle that send opened and that is not closed yet. It was taken out and replaced
            // with 0, so it is closed only once
            let _ = unsafe { windows::Win32::Networking::WinHttp::WinHttpCloseHandle(h as *mut _) };
        }
        #[cfg(not(windows))]
        let _ = h;
    }
}

pub(crate) struct Request<'a> {
    /// The name of the app that asks (`User-Agent`).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub agent: &'a str,
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: &'a [u8],
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HttpError {
    Cancelled,
    Network(String),
}

/// Where to connect.
#[derive(Debug, PartialEq, Eq)]
struct Target<'a> {
    secure: bool,
    host: &'a str,
    port: u16,
    path: &'a str,
}

fn target(url: &str) -> Option<Target<'_>> {
    let (secure, rest) = match url.strip_prefix("https://") {
        Some(r) => (true, r),
        None => (false, url.strip_prefix("http://")?),
    };
    let at = rest.find('/')?;
    let (server, path) = rest.split_at(at);
    let (host, port) = match server.split_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (server, if secure { 443 } else { 80 }),
    };
    let named = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    let clean = path.bytes().all(|b| b.is_ascii_graphic());
    (named && clean && (secure || host == "127.0.0.1")).then_some(Target { secure, host, port, path })
}

/// Asks, and passes what arrives to `sink` (the status number and the body). Ends there if `sink` returns
/// false. Returns the status number.
pub(crate) fn send(r: &Request<'_>, cancel: &Cancel, sink: &mut dyn FnMut(u32, &[u8]) -> bool) -> Result<u32, HttpError> {
    let bad = |s: &str| HttpError::Network(s.to_string());
    let to = target(r.url).ok_or_else(|| bad("the address is not allowed"))?;
    if r.headers.iter().any(|(_, v)| v.chars().any(char::is_control)) {
        return Err(bad("a header has a control character"));
    }
    if cancel.stopped() {
        return Err(HttpError::Cancelled);
    }
    let out = talk(r, &to, cancel, sink);
    cancel.close();
    // A failure caused by cutting the connection is not called a network failure
    if cancel.stopped() { Err(HttpError::Cancelled) } else { out }
}

/// Receives the whole reply (up to `max` bytes).
pub(crate) fn fetch(r: &Request<'_>, max: usize, cancel: &Cancel) -> Result<(u32, Vec<u8>), HttpError> {
    let mut body = Vec::new();
    let status = send(r, cancel, &mut |_, b| {
        body.extend_from_slice(b);
        body.len() <= max
    })?;
    if body.len() > max { Err(HttpError::Network("the answer is too long".into())) } else { Ok((status, body)) }
}

#[cfg(windows)]
fn talk(r: &Request<'_>, to: &Target<'_>, cancel: &Cancel, sink: &mut dyn FnMut(u32, &[u8]) -> bool) -> Result<u32, HttpError> {
    use std::ffi::c_void;

    use windows::Win32::Networking::WinHttp::*;
    use windows::core::{Error, PCWSTR};

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a handle received from WinHTTP that has not been closed yet
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
    let net = |e: Error| HttpError::Network(e.message());
    let handle = |h: *mut c_void| if h.is_null() { Err(net(Error::from_thread())) } else { Ok(Handle(h)) };
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let (agent, host, path, method) = (wide(r.agent), wide(to.host), wide(to.path), wide(r.method));
    let headers: Vec<u16> = r.headers.iter().flat_map(|(k, v)| format!("{k}: {v}\r\n").encode_utf16().collect::<Vec<_>>()).collect();
    let len = u32::try_from(r.body.len()).map_err(|_| HttpError::Network("the request is too long".into()))?;
    let proxy = if to.secure { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY } else { WINHTTP_ACCESS_TYPE_NO_PROXY };

    // SAFETY: the strings end in NUL and live during the calls. Only synchronous calls are used. session and
    // connect are closed here; the handle of the request is left with cancel, and either the end or stop
    // closes it, only once (when it is closed, a waiting call returns with a failure)
    unsafe {
        let session = handle(WinHttpOpen(PCWSTR(agent.as_ptr()), proxy, PCWSTR::null(), PCWSTR::null(), 0))?;
        // Nothing may arrive while the AI is thinking, so wait 5 minutes for a reply
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 60_000, 300_000).map_err(net)?;
        let connect = handle(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), to.port, 0))?;
        let flags = if to.secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let request = {
            let mut g = cancel.0.request.lock().unwrap_or_else(|e| e.into_inner());
            if cancel.stopped() {
                return Err(HttpError::Cancelled);
            }
            let h = WinHttpOpenRequest(connect.0, PCWSTR(method.as_ptr()), PCWSTR(path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags);
            if h.is_null() {
                return Err(net(Error::from_thread()));
            }
            *g = h as usize;
            h
        };
        let off = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        WinHttpSetOption(Some(request), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off.to_ne_bytes())).map_err(net)?;
        let body = (len > 0).then(|| r.body.as_ptr().cast::<c_void>());
        WinHttpSendRequest(request, (!headers.is_empty()).then_some(&headers[..]), body, len, len, 0).map_err(net)?;
        WinHttpReceiveResponse(request, std::ptr::null_mut()).map_err(net)?;
        let (mut status, mut size) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(request, what, PCWSTR::null(), Some((&raw mut status).cast()), &mut size, std::ptr::null_mut()).map_err(net)?;
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            // Reads only what has arrived (does not wait until the buffer is full)
            let mut ready = 0u32;
            WinHttpQueryDataAvailable(request, &mut ready).map_err(net)?;
            if ready == 0 {
                return Ok(status);
            }
            let want = ready.min(buf.len() as u32);
            let mut n = 0u32;
            WinHttpReadData(request, buf.as_mut_ptr().cast(), want, &mut n).map_err(net)?;
            if n == 0 || !sink(status, &buf[..n as usize]) {
                return Ok(status);
            }
        }
    }
}

#[cfg(not(windows))]
fn talk(r: &Request<'_>, to: &Target<'_>, _: &Cancel, _: &mut dyn FnMut(u32, &[u8]) -> bool) -> Result<u32, HttpError> {
    let _ = (r.method, r.body, to);
    Err(HttpError::Network("not supported on this system yet".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_and_this_pc() {
        let t = |s| target(s).map(|t| (t.secure, t.host, t.port, t.path));
        assert_eq!(t("https://api.example.com/v1/x?a=b"), Some((true, "api.example.com", 443, "/v1/x?a=b")));
        assert_eq!(t("http://127.0.0.1:1234/v1"), Some((false, "127.0.0.1", 1234, "/v1")));
        for s in ["http://example.com/", "http://localhost:1/", "http://127.0.0.1.example.com/", "http://127.0.0.1@example.com/", "https://a@b/", "https://a", "file:///c", "https://a/b c", "https:///x"] {
            assert_eq!(t(s), None, "{s}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn stopping_ends_a_call_that_waits() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        let c = Cancel::new();
        let c2 = c.clone();
        let t = std::thread::spawn(move || {
            let held = l.accept().unwrap();
            std::thread::sleep(Duration::from_millis(200));
            c2.stop();
            std::thread::sleep(Duration::from_secs(3));
            drop(held);
        });
        let start = Instant::now();
        let r = send(&Request { agent: "test", method: "GET", url: &url, headers: &[], body: b"" }, &c, &mut |_, _| true);
        assert_eq!(r, Err(HttpError::Cancelled));
        assert!(start.elapsed() < Duration::from_secs(2), "すぐ戻らない: {:?}", start.elapsed());
        t.join().unwrap();
    }
}
