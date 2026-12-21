//! Builds the Claude Desktop extension (.mcpb). Double-clicking it connects Lenpitsu to Claude Desktop.
//!
//! `cargo run -p postword-mcp --example make_mcpb -- [relay exe] [output]`
//! (by default, builds `out/lenpitsu.mcpb` from `target/release/postword-mcp.exe`)
//!
//! The format is MCPB manifest 0.3 (<https://github.com/modelcontextprotocol/mcpb/blob/main/MANIFEST.md>,
//! checked 2026-12-21). Only the relay goes inside. The application itself is found through the location
//! record it writes (`pw_mcp::location`).

use std::io::Write;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut args = std::env::args().skip(1).map(PathBuf::from);
    let relay = args.next().unwrap_or_else(|| root.join("target/release/postword-mcp.exe"));
    let out = args.next().unwrap_or_else(|| root.join("out/lenpitsu.mcpb"));
    let exe = std::fs::read(&relay).map_err(|e| format!("{}: {e}", relay.display()))?;
    let manifest = serde_json::json!({
        "manifest_version": "0.3",
        "name": "lenpitsu",
        "display_name": "Lenpitsu (連筆)",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Read, write and proofread the document open in the Lenpitsu word processor",
        "long_description": "Connects Claude Desktop to Lenpitsu (連筆), a word processor on this PC. Start Lenpitsu once before using it, so that the extension knows where Lenpitsu is. Edits arrive as proposals that you accept or reject in Lenpitsu.",
        "author": { "name": "Lenpitsu project" },
        "license": "MIT",
        "server": {
            "type": "binary",
            "entry_point": "server/postword-mcp.exe",
            "mcp_config": { "command": "${__dirname}/server/postword-mcp.exe", "args": [] }
        },
        "compatibility": { "platforms": ["win32"] }
    });
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&out)?);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("manifest.json", opt)?;
    zip.write_all(serde_json::to_string_pretty(&manifest)?.as_bytes())?;
    zip.start_file("server/postword-mcp.exe", opt)?;
    zip.write_all(&exe)?;
    zip.finish()?;
    println!("{}（{:.1} MB）", out.display(), std::fs::metadata(&out)?.len() as f64 / 1e6);
    Ok(())
}
