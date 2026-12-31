//! Listening over HTTP (`mcp_desk::http` does the work). For MCP clients that connect by URL. Only on
//! 127.0.0.1, and a token is needed.

use crate::{Bridge, DocServer, ListenState};

pub use mcp_desk::http::{HttpServer, PATH};

/// The default port.
pub const DEFAULT_PORT: u16 = 47_321;

/// Starts listening over HTTP (if `port` is 0, a free port).
pub fn start(bridge: &Bridge, port: u16, token: String) -> std::io::Result<HttpServer> {
    mcp_desk::http::start(&bridge.desk, port, &token, DocServer::new)
}

/// Starts listening and returns the result as [`ListenState`] (for showing on screen).
pub fn start_with_state(bridge: &Bridge, port: u16, token: String) -> (Option<HttpServer>, ListenState) {
    match start(bridge, port, token) {
        Ok(s) => {
            let st = ListenState::Listening(s.url.clone());
            (Some(s), st)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            (None, ListenState::Failed(pw_i18n::t!("connect-port-in-use", port = port)))
        }
        Err(e) => (None, ListenState::Failed(e.to_string())),
    }
}

#[cfg(windows)]
pub mod token {
    //! Keeps the token in the Credential Manager of Windows (not in the settings file).

    use mcp_desk::http::token::Vault;

    pub use mcp_desk::http::token::generate;

    /// The name does not change, so that a token stored by an earlier version can still be used.
    const VAULT: Vault = Vault { target: "Lenpitsu/MCP-HTTP-Token", user: "lenpitsu" };

    /// Stores the token (replacing the previous one).
    pub fn store(token: &str) -> std::io::Result<()> {
        VAULT.store(token)
    }

    /// The stored token. Creates and stores one if missing.
    pub fn load_or_create() -> std::io::Result<String> {
        VAULT.load_or_create()
    }
}
