//! Server of the relay: answers MCP clients itself, and sends only tool calls to the running Lenpitsu.
//!
//! MCP clients (Claude Desktop, Claude Code and so on) start every registered server when they start and ask
//! for the list of tools. So that a Lenpitsu window does not open each time, the lists of tools and prompts
//! and the server information are answered here, and Lenpitsu is connected only when the AI actually calls a
//! tool (if it is not running, the connecting side starts it). If Lenpitsu exits, the next call connects
//! again.
//!
//! When a log ([`crate::calllog`]) is passed with [`Forwarder::with_log`], the names of called tools and
//! their success are recorded (never the document text).

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ClientCapabilities, ClientConfig,
    ContentBlock, GetPromptRequestParams, GetPromptResponse, Implementation, ListPromptsResult,
    ListToolsResult, PaginatedRequestParams, ServerConfig,
};
use rmcp::service::{RequestContext, RunningService, ServiceError};
use rmcp::{ClientHandler, ErrorData, RoleClient, RoleServer, ServerHandler, ServiceExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Mutex;

use crate::DocServer;
use crate::calllog::{CallLog, Outcome};

/// Input and output to Lenpitsu (named pipe and so on).
pub trait Io: AsyncRead + AsyncWrite + Send + Unpin + 'static {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin + 'static> Io for T {}

/// Connects to Lenpitsu (starts it and waits if it is not running).
pub type Connect = Arc<
    dyn Fn() -> Pin<Box<dyn Future<Output = std::io::Result<Box<dyn Io>>> + Send>> + Send + Sync,
>;

/// The client used to connect to Lenpitsu. It takes the name of the original client (shown in the activity
/// log of Lenpitsu).
#[derive(Clone)]
struct Upstream {
    info: ClientConfig,
}

impl ClientHandler for Upstream {
    fn get_info(&self) -> ClientConfig {
        self.info.clone()
    }
}

/// Server of the relay.
#[derive(Clone)]
pub struct Forwarder {
    local: DocServer,
    connect: Connect,
    conn: Arc<Mutex<Option<RunningService<RoleClient, Upstream>>>>,
    log: Option<Arc<CallLog>>,
}

/// Why a call could not be sent. The message is returned to the client (the log gets only the kind, and the
/// message too when the connection failed).
enum Failure {
    Connect(String),
    Handshake(String),
    NoResponse(String),
    /// Lenpitsu refused (wrong arguments and so on). The connection is not lost.
    Refused(ErrorData),
}

impl Failure {
    fn message(&self) -> &str {
        match self {
            Failure::Connect(m) | Failure::Handshake(m) | Failure::NoResponse(m) => m,
            Failure::Refused(e) => &e.message,
        }
    }
}

impl Forwarder {
    pub fn new(connect: Connect) -> Self {
        Self {
            local: DocServer::detached(),
            connect,
            conn: Arc::new(Mutex::new(None)),
            log: None,
        }
    }

    /// Records a tool call in `log`.
    pub fn with_log(mut self, log: Arc<CallLog>) -> Self {
        self.log = Some(log);
        self
    }

    /// Whether it is connected to Lenpitsu (for tests).
    pub async fn is_connected(&self) -> bool {
        self.conn
            .lock()
            .await
            .as_ref()
            .is_some_and(|c| !c.is_closed())
    }

    async fn forward(
        &self,
        client_name: String,
        req: CallToolRequestParams,
    ) -> Result<CallToolResult, Failure> {
        let mut guard = self.conn.lock().await;
        // If the 1st try was disconnected (Lenpitsu had exited), connect again and retry once
        for attempt in 0..2 {
            if guard.as_ref().is_none_or(|c| c.is_closed()) {
                let io = (self.connect)()
                    .await
                    .map_err(|e| Failure::Connect(format!("cannot connect to Lenpitsu: {e}")))?;
                let info = ClientConfig::new(
                    ClientCapabilities::default(),
                    Implementation::new(client_name.clone(), "relay"),
                );
                let c = Upstream { info }
                    .serve(io)
                    .await
                    .map_err(|e| Failure::Handshake(format!("cannot talk to Lenpitsu: {e}")))?;
                *guard = Some(c);
            }
            let c = guard.as_ref().expect("connected above");
            match c.call_tool(req.clone()).await {
                Ok(r) => return Ok(r),
                Err(ServiceError::McpError(e)) => return Err(Failure::Refused(e)),
                // Writes may have reached Lenpitsu, so do not resend them (the same proposal would go in
                // twice)
                Err(e) if attempt == 0 && writes(&req.name) => {
                    *guard = None;
                    return Err(Failure::NoResponse(format!(
                        "the connection to Lenpitsu was lost while sending the change, so it may or may not have been received ({e}). Read the document again before you retry"
                    )));
                }
                Err(e) if attempt == 0 => {
                    eprintln!(
                        "lenpitsu-mcp: the connection to Lenpitsu was lost; reconnecting ({e})"
                    );
                    if let Some(log) = &self.log {
                        log.reconnected();
                    }
                    *guard = None;
                }
                Err(e) => return Err(Failure::NoResponse(format!("no answer from Lenpitsu: {e}"))),
            }
        }
        Err(Failure::Connect("cannot connect to Lenpitsu".into()))
    }
}

/// Whether the tool may change the document.
fn writes(tool: &str) -> bool {
    tool.starts_with("propose_")
}

impl ServerHandler for Forwarder {
    fn get_info(&self) -> ServerConfig {
        self.local.get_info()
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        self.local.list_tools(request, context).await
    }

    async fn list_prompts(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        self.local.list_prompts(request, context).await
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        // Prompts are only instructions, so answer without connecting to Lenpitsu
        self.local.get_prompt(request, context).await
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = context
            .client_info()
            .map(|i| i.name)
            .unwrap_or_else(|| "unknown client".into());
        let mut req = request;
        req.meta = None;
        let tool = req.name.to_string();
        let started = Instant::now();
        let result = self.forward(name.clone(), req).await;
        if let Some(log) = &self.log {
            // Arguments and result (which may contain document text) are not passed
            let outcome = match &result {
                Ok(r) if r.is_error == Some(true) => Outcome::ToolError,
                Ok(_) => Outcome::Ok,
                Err(Failure::Connect(m)) => Outcome::Connect { detail: m },
                Err(Failure::Handshake(_)) => Outcome::Handshake,
                Err(Failure::NoResponse(_)) => Outcome::NoResponse,
                Err(Failure::Refused(_)) => Outcome::ToolError,
            };
            log.call(&name, &tool, outcome, started.elapsed());
        }
        Ok(match result {
            Ok(r) => r.into(),
            Err(Failure::Refused(e)) => return Err(e),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(e.message())]).into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A server that only returns argument errors.
    struct Refusing;
    impl ServerHandler for Refusing {
        fn get_info(&self) -> ServerConfig {
            ServerConfig::new(rmcp::model::ServerCapabilities::builder().enable_tools().build())
        }
        async fn call_tool(&self, _: CallToolRequestParams, _: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
            Err(ErrorData::invalid_params("edits is missing", None))
        }
    }

    /// Argument errors come back with their original message, and the connection is kept.
    #[tokio::test]
    async fn refusals_are_passed_through() {
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        let connect: Connect = Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {
                let (a, b) = tokio::io::duplex(1 << 16);
                tokio::spawn(async move {
                    if let Ok(s) = Refusing.serve(a).await {
                        let _ = s.waiting().await;
                    }
                });
                Ok(Box::new(b) as Box<dyn Io>)
            })
        });
        let (a, b) = tokio::io::duplex(1 << 16);
        tokio::spawn(async move {
            if let Ok(s) = Forwarder::new(connect).serve(a).await {
                let _ = s.waiting().await;
            }
        });
        let client = ().serve(b).await.unwrap();
        for _ in 0..2 {
            let e = client.call_tool(CallToolRequestParams::new("propose_edits")).await.unwrap_err();
            assert!(matches!(&e, ServiceError::McpError(d) if d.message == "edits is missing"), "{e:?}");
        }
        assert_eq!(count.load(Ordering::SeqCst), 1, "つなぎ直した");
    }
}
