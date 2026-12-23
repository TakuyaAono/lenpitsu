//! For checking: starts the relay `lenpitsu-mcp.exe` as a child process (connected the way Claude Desktop
//! does), calls one tool and prints the result.
//!
//! ```text
//! cargo run -p postword-mcp --example call -- [--relay <path of the relay>] <tool name> [arguments as JSON]
//! ```
//!
//! Without a relay it uses `%LOCALAPPDATA%\PostWord\test-install\lenpitsu-mcp.exe`. The client name is
//! `lenpitsu-check`.

use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let relay = match args.iter().position(|a| a == "--relay") {
        Some(i) => {
            args.remove(i);
            args.remove(i)
        }
        None => {
            let base = std::env::var("LOCALAPPDATA")?;
            format!("{base}\\PostWord\\test-install\\lenpitsu-mcp.exe")
        }
    };
    let tool = args.first().cloned().ok_or("ツール名を指定してください")?;
    let arguments = match args.get(1) {
        Some(j) => Some(serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(j)?),
        None => None,
    };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async move {
        let mut child = tokio::process::Command::new(&relay)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let out = child.stdout.take().ok_or("標準出力がない")?;
        let inp = child.stdin.take().ok_or("標準入力がない")?;
        let info = ClientConfig::new(ClientCapabilities::default(), Implementation::new("lenpitsu-check", "0.1.0"));
        let c = info.serve((out, inp)).await?;
        let mut req = CallToolRequestParams::new(tool);
        if let Some(a) = arguments {
            req = req.with_arguments(a);
        }
        let r = c.call_tool(req).await?;
        if r.is_error == Some(true) {
            println!("[is_error]");
        }
        for block in &r.content {
            if let Some(t) = block.as_text() {
                println!("{}", t.text);
            }
        }
        if let Some(s) = &r.structured_content {
            println!("{s}");
        }
        c.cancel().await?;
        let _ = child.wait().await;
        Ok::<(), Box<dyn std::error::Error>>(())
    })
}
