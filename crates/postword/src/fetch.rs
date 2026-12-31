//! Fetches files from the internet (HTTPS only. Uses WinHTTP of Windows; certificates and proxies follow the
//! settings of Windows). Lenpitsu connects to the outside only when "Get" is pressed for a font, when it
//! checks for a new version ([`crate::update`]; it can be turned off in the settings), and when asking
//! ChatGPT to proofread (`ask-assistant`).

/// Why it could not be fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// Could not connect, or the connection was cut.
    Network(String),
    /// The response of the server is not 200.
    Status(u32),
    /// The caller stopped it.
    Stopped,
}

/// Passes the contents of `url` to `sink` piece by piece. Stops when `sink` returns false.
#[cfg(windows)]
pub fn get(url: &str, sink: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), FetchError> {
    use std::ffi::c_void;

    use windows::Win32::Networking::WinHttp::*;
    use windows::core::{PCWSTR, w};

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a handle received from WinHTTP that has not been closed yet
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
    let net = |e: windows::core::Error| FetchError::Network(e.message());
    let handle = |h: *mut c_void| if h.is_null() { Err(net(windows::core::Error::from_thread())) } else { Ok(Handle(h)) };
    let rest = url.strip_prefix("https://").ok_or_else(|| FetchError::Network(format!("not https: {url}")))?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host: Vec<u16> = host.encode_utf16().chain([0]).collect();
    let path: Vec<u16> = format!("/{path}").encode_utf16().chain([0]).collect();

    // SAFETY: the strings end with NUL and live during the call. Handles are closed in the reverse order of
    // creation. Only synchronous calls are used
    unsafe {
        let session = handle(WinHttpOpen(w!("lenpitsu"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000).map_err(net)?;
        let connect = handle(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = handle(WinHttpOpenRequest(
            connect.0,
            w!("GET"),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(net)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(net)?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(net)?;
        if status != 200 {
            return Err(FetchError::Status(status));
        }
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut n = 0u32;
            WinHttpReadData(request.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n).map_err(net)?;
            if n == 0 {
                return Ok(());
            }
            if !sink(&buf[..n as usize]) {
                return Err(FetchError::Stopped);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn get(_url: &str, _sink: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), FetchError> {
    Err(FetchError::Network("not supported".into()))
}
