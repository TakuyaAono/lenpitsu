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
use rmcp::service::{Peer, RequestContext, RunningService, ServiceError};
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

/// The connection to Lenpitsu.
#[derive(Default)]
struct Conn {
    running: Option<RunningService<RoleClient, Upstream>>,
    /// The number of this connection.
    number: u64,
}

/// Server of the relay.
#[derive(Clone)]
pub struct Forwarder {
    local: DocServer,
    connect: Connect,
    conn: Arc<Mutex<Conn>>,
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
    /// The client canceled.
    Cancelled,
}

impl Failure {
    fn message(&self) -> &str {
        match self {
            Failure::Connect(m) | Failure::Handshake(m) | Failure::NoResponse(m) => m,
            Failure::Refused(e) => &e.message,
            Failure::Cancelled => "the call was cancelled",
        }
    }
}

impl Forwarder {
    pub fn new(connect: Connect) -> Self {
        Self {
            local: DocServer::detached(),
            connect,
            conn: Arc::default(),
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
            .running
            .as_ref()
            .is_some_and(|c| !c.is_closed())
    }

    /// The connection to Lenpitsu and its serial number. Connects if not connected.
    /// The lock is held only while connecting (other calls can be sent while waiting for an answer).
    async fn peer(&self, client_name: &str) -> Result<(Peer<RoleClient>, u64), Failure> {
        let mut conn = self.conn.lock().await;
        if let Some(c) = conn.running.as_ref().filter(|c| !c.is_closed()) {
            return Ok((c.peer().clone(), conn.number));
        }
        let io = (self.connect)()
            .await
            .map_err(|e| Failure::Connect(format!("cannot connect to Lenpitsu: {e}")))?;
        let info = ClientConfig::new(
            ClientCapabilities::default(),
            Implementation::new(client_name.to_string(), "relay"),
        );
        let c = Upstream { info }
            .serve(io)
            .await
            .map_err(|e| Failure::Handshake(format!("cannot talk to Lenpitsu: {e}")))?;
        let peer = c.peer().clone();
        conn.running = Some(c);
        conn.number += 1;
        Ok((peer, conn.number))
    }

    /// Drops a lost connection. Does nothing if another call has already connected again.
    async fn forget(&self, number: u64) {
        let mut conn = self.conn.lock().await;
        if conn.number == number {
            conn.running = None;
        }
    }

    async fn forward(
        &self,
        client_name: String,
        req: CallToolRequestParams,
    ) -> Result<CallToolResult, Failure> {
        // If the 1st try was disconnected (Lenpitsu had exited), connect again and retry once
        for attempt in 0..2 {
            let (peer, number) = self.peer(&client_name).await?;
            match peer.call_tool(req.clone()).await {
                Ok(r) => return Ok(r),
                Err(ServiceError::McpError(e)) => return Err(Failure::Refused(e)),
                // Writes may have reached Lenpitsu, so do not resend them (the same proposal would go in
                // twice)
                Err(e) if attempt == 0 && writes(&req.name) => {
                    self.forget(number).await;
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
                    self.forget(number).await;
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
        let result = tokio::select! {
            r = self.forward(name.clone(), req) => r,
            // When the wait is given up, the cancellation of the call already sent reaches Lenpitsu too (this
            // is how `call_tool` of rmcp works)
            _ = context.ct.cancelled() => Err(Failure::Cancelled),
        };
        if let Some(log) = &self.log {
            // Arguments and result (which may contain document text) are not passed
            let outcome = match &result {
                Ok(r) if r.is_error == Some(true) => Outcome::ToolError,
                Ok(_) => Outcome::Ok,
                Err(Failure::Connect(m)) => Outcome::Connect { detail: m },
                Err(Failure::Handshake(_)) => Outcome::Handshake,
                Err(Failure::NoResponse(_)) => Outcome::NoResponse,
                Err(Failure::Refused(_)) => Outcome::ToolError,
                Err(Failure::Cancelled) => Outcome::Cancelled,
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

    /// A peer that does not answer writes at once, and does not run them if canceled meanwhile (the same as
    /// Lenpitsu).
    #[derive(Clone, Default)]
    struct Slow {
        done: Arc<std::sync::Mutex<Vec<String>>>,
        cancelled: Arc<AtomicUsize>,
    }
    impl ServerHandler for Slow {
        fn get_info(&self) -> ServerConfig {
            ServerConfig::new(rmcp::model::ServerCapabilities::builder().enable_tools().build())
        }
        async fn call_tool(&self, r: CallToolRequestParams, c: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
            if writes(&r.name) {
                tokio::select! {
                    _ = c.ct.cancelled() => {
                        self.cancelled.fetch_add(1, Ordering::SeqCst);
                        return Err(ErrorData::internal_error("cancelled", None));
                    }
                    _ = tokio::time::sleep(std::time::Duration::from_millis(1500)) => {}
                }
            }
            self.done.lock().unwrap().push(r.name.to_string());
            Ok(CallToolResult::success(vec![ContentBlock::text("ok")]).into())
        }
    }

    /// The cancellation of a call reaches Lenpitsu too, and the call is not run later. Other calls proceed
    /// while one is waiting.
    #[tokio::test]
    async fn cancelled_calls_are_not_run_later() {
        use std::time::Duration;
        let slow = Slow::default();
        let s = slow.clone();
        let connect: Connect = Arc::new(move || {
            let s = s.clone();
            Box::pin(async move {
                let (a, b) = tokio::io::duplex(1 << 16);
                tokio::spawn(async move {
                    if let Ok(s) = s.serve(a).await {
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
        // When the wait is given up, the client sends a cancellation
        let call = client.call_tool(CallToolRequestParams::new("propose_edit"));
        assert!(tokio::time::timeout(Duration::from_millis(300), call).await.is_err());
        let t = Instant::now();
        client.call_tool(CallToolRequestParams::new("read_range")).await.unwrap();
        assert!(t.elapsed() < Duration::from_millis(900), "前の呼び出しを待った: {:?}", t.elapsed());
        tokio::time::sleep(Duration::from_millis(1800)).await;
        assert_eq!(*slow.done.lock().unwrap(), ["read_range"]);
        assert_eq!(slow.cancelled.load(Ordering::SeqCst), 1);
    }

    /// The other end that cuts the connection on receiving (when Lenpitsu exits midway).
    #[derive(Clone, Default)]
    struct Dying {
        got: Arc<std::sync::Mutex<Vec<String>>>,
        cut: Arc<tokio::sync::Notify>,
    }
    impl ServerHandler for Dying {
        fn get_info(&self) -> ServerConfig {
            ServerConfig::new(rmcp::model::ServerCapabilities::builder().enable_tools().build())
        }
        async fn call_tool(&self, r: CallToolRequestParams, _: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
            self.got.lock().unwrap().push(r.name.to_string());
            self.cut.notify_one();
            std::future::pending().await
        }
    }

    /// If the connection is cut after sending, a change is not sent again (the same proposal would go in
    /// twice). A call that only reads is sent again just once.
    #[tokio::test]
    async fn a_change_is_never_sent_twice() {
        let dying = Dying::default();
        let d = dying.clone();
        let connect: Connect = Arc::new(move || {
            let d = d.clone();
            Box::pin(async move {
                let (a, b) = tokio::io::duplex(1 << 16);
                tokio::spawn(async move {
                    let cut = d.cut.clone();
                    if let Ok(s) = d.serve(a).await {
                        cut.notified().await;
                        let _ = s.cancel().await;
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
        for (tool, times, says) in [("propose_edit", 1, "Read the document again"), ("propose_title", 1, "Read the document again"), ("read_range", 2, "no answer")] {
            let call = client.call_tool(CallToolRequestParams::new(tool));
            let r = tokio::time::timeout(std::time::Duration::from_secs(10), call).await.expect("答えが返らない").unwrap();
            assert_eq!(r.is_error, Some(true));
            let text = r.content[0].as_text().unwrap().text.clone();
            assert!(text.contains(says), "{tool}: {text}");
            assert_eq!(std::mem::take(&mut *dying.got.lock().unwrap()), vec![tool; times]);
        }
    }
}
