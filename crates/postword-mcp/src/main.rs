//! The relay of Lenpitsu (`lenpitsu-mcp.exe`), started by MCP clients of the stdio kind (such as Claude
//! Desktop).
//!
//! `mcp_desk::relay` does the work, and `pw_mcp::app` holds the name and the locations of Lenpitsu. The
//! window of Lenpitsu does not open just because a client started; when the AI calls a tool, it connects to
//! the running Lenpitsu (and starts it if it is not running).

fn main() -> std::process::ExitCode {
    mcp_desk::relay::main(pw_mcp::app(), pw_mcp::DocServer::detached, env!("LENPITSU_VERSION"))
}
