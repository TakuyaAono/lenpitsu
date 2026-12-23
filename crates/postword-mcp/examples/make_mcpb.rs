//! Builds the Claude Desktop extension (.mcpb). For how to install it and what to watch for, see
//! `docs/clients.md`.
//!
//! `cargo run -p postword-mcp --example make_mcpb -- [relay exe] [output]`
//!
//! Without a relay, it makes a release build of the relay and then builds `out/lenpitsu.mcpb` (nothing needs
//! to be run first).
//!
//! The format is MCPB manifest 0.3 (<https://github.com/modelcontextprotocol/mcpb/blob/main/MANIFEST.md>,
//! checked 2026-12-21). Only the relay goes inside. The application itself is found through the location
//! record it writes (`pw_mcp::location`).

use std::io::Write;
use std::path::{Path, PathBuf};

/// Display name in Claude Desktop. It is also prefixed to tool names, where every character other than
/// alphanumerics, `_` and `-` becomes `_` (with "Lenpitsu (連筆)" the tool became
/// `Lenpitsu_______list_documents`), so use Latin letters only.
const DISPLAY_NAME: &str = "Lenpitsu";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("ワークスペース").to_path_buf();
    let mut args = std::env::args().skip(1).map(PathBuf::from);
    let relay = match args.next() {
        Some(p) => p,
        None => build_relay(&root)?,
    };
    let out = args.next().unwrap_or_else(|| root.join("out").join("lenpitsu.mcpb"));
    let exe = std::fs::read(&relay).map_err(|e| format!("{}: {e}", relay.display()))?;
    let manifest = serde_json::json!({
        "manifest_version": "0.3",
        "name": "lenpitsu",
        "display_name": DISPLAY_NAME,
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Read, write and proofread the document open in the Lenpitsu (連筆) word processor",
        "long_description": "Connects Claude Desktop to Lenpitsu (連筆), a word processor on this PC. Start Lenpitsu once before using it, so that the extension knows where Lenpitsu is. Edits arrive as proposals that you accept or reject in Lenpitsu.",
        "author": { "name": "Lenpitsu project" },
        "license": "MIT",
        "icon": "icon.png",
        "server": {
            "type": "binary",
            "entry_point": "server/lenpitsu-mcp.exe",
            "mcp_config": { "command": "${__dirname}/server/lenpitsu-mcp.exe", "args": [] }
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
    zip.start_file("icon.png", opt)?;
    zip.write_all(&std::fs::read(root.join("docs/screens/app-icon/lenpitsu-256.png"))?)?;
    zip.start_file("server/lenpitsu-mcp.exe", opt)?;
    zip.write_all(&exe)?;
    zip.finish()?;
    println!("{}（{:.1} MB）", out.display(), std::fs::metadata(&out)?.len() as f64 / 1e6);
    println!("Claude Desktop への入れ方: 設定の「拡張機能」の画面を開き、このファイルを窓へドラッグ＆ドロップする。");
    println!("  ダブルクリックでは入らないことがある（Claude Desktop が .mcpb の関連付けを登録していない版がある）。");
    println!("  連筆を一度も起動していなければ、先に起動しておく。「つなぐ」ボタンでの登録とは、どちらか一方にする。");
    Ok(())
}

/// Makes a release build of the relay and returns the location of the exe (quick if it is up to date).
fn build_relay(root: &Path) -> Result<PathBuf, String> {
    const HINT: &str = "先に `cargo build --release -p postword-mcp` が通ることを確かめてください";
    println!("中継をリリースビルドします（cargo build --release -p postword-mcp）");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = std::process::Command::new(cargo)
        .args(["build", "--release", "-p", "postword-mcp"])
        .current_dir(root)
        .status()
        .map_err(|e| format!("cargo を動かせません: {e}。{HINT}"))?;
    if !status.success() {
        return Err(format!("中継をビルドできませんでした。{HINT}"));
    }
    // Also follow environments that move the build directory (CARGO_TARGET_DIR)
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), |d| root.join(d));
    Ok(target.join("release").join("lenpitsu-mcp.exe"))
}
