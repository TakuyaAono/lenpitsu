//! Listening over HTTP (Streamable HTTP), for MCP clients that connect by URL.
//!
//! - Listens only on `127.0.0.1` (other PCs cannot connect)
//! - Requests without a matching `Authorization: Bearer <token>` are refused with 401
//! - All requests with an `Origin` header (coming from a browser) are refused (against DNS rebinding).
//!   `Host` must be 127.0.0.1 or localhost too (the default of rmcp)

use std::convert::Infallible;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, RwLock};

use bytes::Bytes;
use http_body_util::{BodyExt, Full, combinators::BoxBody};
use hyper::body::Incoming;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio_util::sync::CancellationToken;

use crate::{Connection, Desk};

/// Path of MCP.
pub const PATH: &str = "/mcp";

/// A running HTTP listener. Dropping it stops it.
pub struct HttpServer {
    cancel: CancellationToken,
    /// The URL to give to the AI app.
    pub url: String,
    expected: Arc<RwLock<String>>,
}

impl HttpServer {
    /// Changes the token while listening (from the next request on, the previous token is refused).
    pub fn set_token(&self, token: &str) {
        *self.expected.write().unwrap_or_else(|e| e.into_inner()) = format!("Bearer {token}");
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Comparison whose time does not depend on the contents (so that the number of matching characters cannot be
/// guessed from the time when checking the token).
fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn reply(status: StatusCode, msg: &str) -> Response<BoxBody<Bytes, Infallible>> {
    let mut r = Response::new(Full::new(Bytes::from(msg.to_string())).boxed());
    *r.status_mut() = status;
    r.headers_mut().insert(
        hyper::header::CONTENT_TYPE,
        hyper::header::HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    if status == StatusCode::UNAUTHORIZED {
        r.headers_mut().insert(
            hyper::header::WWW_AUTHENTICATE,
            hyper::header::HeaderValue::from_static("Bearer"),
        );
    }
    r
}

/// Starts listening over HTTP (if `port` is 0, a free port). Returns its URL once it is listening.
///
/// A server is made with `make` for each connection. After stopping, call [`Desk::forget_http`].
pub fn start<R: Send + 'static, A: Send + 'static, S: rmcp::ServerHandler>(
    desk: &Desk<R, A>,
    port: u16,
    token: &str,
    make: impl Fn(Connection<R, A>) -> S + Send + Sync + 'static,
) -> std::io::Result<HttpServer> {
    let connections = desk.connections_maker(true);
    let cancel = CancellationToken::new();
    let std_listener = std::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
    std_listener.set_nonblocking(true)?;
    let addr = std_listener.local_addr()?;
    let url = format!("http://127.0.0.1:{}{PATH}", addr.port());
    let c = cancel.clone();
    let expected = Arc::new(RwLock::new(format!("Bearer {token}")));
    let shared = expected.clone();
    std::thread::Builder::new()
        .name("mcp-desk-http".into())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let Ok(listener) = tokio::net::TcpListener::from_std(std_listener) else {
                    return;
                };
                let mut config = StreamableHttpServerConfig::default().enforce_origin_validation();
                config.cancellation_token = c.child_token();
                let svc = StreamableHttpService::new(
                    move || Ok(make(connections())),
                    std::sync::Arc::new(LocalSessionManager::default()),
                    config,
                );
                loop {
                    let (stream, peer) = tokio::select! {
                        _ = c.cancelled() => break,
                        r = listener.accept() => match r {
                            Ok(x) => x,
                            Err(_) => {
                                // Do not use up the CPU even if it keeps failing
                                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                                continue;
                            }
                        },
                    };
                    if !peer.ip().is_loopback() {
                        continue;
                    }
                    let svc = svc.clone();
                    let expected = shared.clone();
                    let c = c.clone();
                    tokio::spawn(async move {
                        let service = hyper::service::service_fn(move |req: Request<Incoming>| {
                            let svc = svc.clone();
                            let ok = req
                                .headers()
                                .get(hyper::header::AUTHORIZATION)
                                .is_some_and(|v| same(v.as_bytes(), expected.read().unwrap_or_else(|e| e.into_inner()).as_bytes()));
                            let has_origin = req.headers().contains_key(hyper::header::ORIGIN);
                            let path_ok = req.uri().path() == PATH;
                            async move {
                                if !path_ok {
                                    return Ok::<_, Infallible>(reply(
                                        StatusCode::NOT_FOUND,
                                        "not found",
                                    ));
                                }
                                if has_origin {
                                    return Ok(reply(
                                        StatusCode::FORBIDDEN,
                                        "browser requests are not accepted",
                                    ));
                                }
                                if !ok {
                                    return Ok(reply(
                                        StatusCode::UNAUTHORIZED,
                                        "missing or wrong bearer token",
                                    ));
                                }
                                Ok(svc.handle(req).await)
                            }
                        });
                        let conn = hyper::server::conn::http1::Builder::new()
                            .serve_connection(TokioIo::new(stream), service);
                        tokio::select! {
                            _ = c.cancelled() => {}
                            _ = conn => {}
                        }
                    });
                }
            });
        })?;
    Ok(HttpServer { cancel, url, expected })
}

#[cfg(windows)]
pub mod token {
    //! Creates the token and keeps it in Windows Credential Manager (never written to the settings file).

    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::Security::Credentials::{
        CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredFree,
        CredReadW, CredWriteW,
    };
    use windows::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };
    use windows::core::{HSTRING, PWSTR};

    /// The name of the place in the Credential Manager, and the name shown in its user field.
    #[derive(Clone, Copy, Debug)]
    pub struct Vault {
        /// The name of the place (different for each app, such as `Notes/MCP-HTTP-Token`).
        pub target: &'static str,
        /// The name shown in the user field.
        pub user: &'static str,
    }

    /// A new token (32 bytes of cryptographic randomness in hexadecimal).
    pub fn generate() -> std::io::Result<String> {
        let mut b = [0u8; 32];
        unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
            .ok()
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        Ok(b.iter().map(|x| format!("{x:02x}")).collect())
    }

    impl Vault {
        /// The stored token.
        pub fn load(&self) -> Option<String> {
            unsafe {
                let mut p: *mut CREDENTIALW = std::ptr::null_mut();
                CredReadW(&HSTRING::from(self.target), CRED_TYPE_GENERIC, None, &mut p).ok()?;
                let c = &*p;
                let blob = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
                let s = String::from_utf8(blob.to_vec()).ok();
                CredFree(p as *const _);
                s
            }
        }

        /// Stores the token (replacing the previous one).
        pub fn store(&self, token: &str) -> std::io::Result<()> {
            let target = HSTRING::from(self.target);
            let user = HSTRING::from(self.user);
            let mut blob = token.as_bytes().to_vec();
            let cred = CREDENTIALW {
                Flags: CRED_FLAGS(0),
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(target.as_ptr() as *mut _),
                Comment: PWSTR::null(),
                LastWritten: FILETIME::default(),
                CredentialBlobSize: blob.len() as u32,
                CredentialBlob: blob.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                AttributeCount: 0,
                Attributes: std::ptr::null_mut(),
                TargetAlias: PWSTR::null(),
                UserName: PWSTR(user.as_ptr() as *mut _),
            };
            unsafe { CredWriteW(&cred, 0) }.map_err(|e| std::io::Error::other(e.to_string()))
        }

        /// The stored token. Creates and stores one if missing.
        pub fn load_or_create(&self) -> std::io::Result<String> {
            if let Some(t) = self.load() {
                return Ok(t);
            }
            let t = generate()?;
            self.store(&t)?;
            Ok(t)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_compare() {
        assert!(same(b"Bearer abc", b"Bearer abc"));
        assert!(!same(b"Bearer abd", b"Bearer abc"));
        assert!(!same(b"Bearer ab", b"Bearer abc"));
    }

    #[cfg(windows)]
    #[test]
    fn token_is_random_hex() {
        let a = token::generate().unwrap();
        let b = token::generate().unwrap();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
