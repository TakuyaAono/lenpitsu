//! A sample app that holds a single note. Shows that an app other than Lenpitsu can connect to AI in the same
//! way.
//!
//! `cargo run -p mcp-desk --example notes` … the app (instead of a screen, prints the calls that arrive)
//! `cargo run -p mcp-desk --example notes -- relay` … the relay (register this in the AI app; normally it is
//! a separate executable)
//!
//! If the app is not running, the relay looks for an executable named `mcp-desk-notes` and starts it. With
//! this sample, start the app first.

use std::sync::Arc;
use std::time::Duration;

use mcp_desk::rmcp::handler::server::router::tool::ToolRouter;
use mcp_desk::rmcp::handler::server::wrapper::Parameters;
use mcp_desk::rmcp::service::{NotificationContext, RequestContext};
use mcp_desk::rmcp::{self, RoleServer, ServerHandler, tool, tool_handler, tool_router};
use mcp_desk::{App, Connection, Desk};

/// A call sent to the UI thread.
enum Request {
    Read,
    Write(String),
}

type Link = Connection<Request, String>;

#[derive(Clone)]
struct Server {
    link: Link,
    tool_router: ToolRouter<Self>,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct WriteNote {
    /// The new text of the note.
    text: String,
}

#[tool_router]
impl Server {
    fn new(link: Link) -> Self {
        Self { link, tool_router: Self::tool_router() }
    }

    async fn ask(&self, ctx: &RequestContext<RoleServer>, request: Request) -> Result<String, String> {
        self.link.call(ctx, request).await.map_err(|e| e.to_string())
    }

    #[tool(description = "Read the note.", annotations(read_only_hint = true))]
    async fn read_note(&self, ctx: RequestContext<RoleServer>) -> Result<String, String> {
        self.ask(&ctx, Request::Read).await
    }

    #[tool(description = "Replace the text of the note.", annotations(read_only_hint = false))]
    async fn write_note(&self, ctx: RequestContext<RoleServer>, Parameters(p): Parameters<WriteNote>) -> Result<String, String> {
        self.ask(&ctx, Request::Write(p.text)).await
    }
}

#[tool_handler(router = self.tool_router, name = "notes", instructions = "Notes keeps one note.")]
impl ServerHandler for Server {
    async fn on_initialized(&self, ctx: NotificationContext<RoleServer>) {
        if let Some(i) = ctx.peer.peer_info() {
            self.link.greeted(&i.client_info.name);
        }
    }
}

fn main() -> std::process::ExitCode {
    // Both the app and the relay use the same one
    let app = App::new("Notes", "mcp-desk-notes", "mcp-desk-notes-mcp");
    if std::env::args().any(|a| a == "relay") {
        return mcp_desk::relay::main(app, || Server::new(Connection::detached("Notes")), "0.1.0");
    }
    let mut desk: Desk<Request, String> = Desk::new("Notes", Arc::new(|| { /* ask the screen to redraw */ }));
    desk.listen(move || app.address(), Server::new, |state| println!("{state:?}")).expect("スレッドを作れない");
    let mut note = String::from("牛乳を買う");
    loop {
        // Stands for what the UI thread does once per frame
        desk.process(|call| {
            println!("{} から呼ばれた", call.client);
            match call.request {
                Request::Read => note.clone(),
                Request::Write(text) => {
                    note = text;
                    println!("メモ: {note}");
                    "ok".into()
                }
            }
        });
        std::thread::sleep(Duration::from_millis(16));
    }
}
