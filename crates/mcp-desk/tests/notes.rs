//! Runs the sample app (`examples/notes.rs`) and connects through the relay in place of an AI app.

use std::process::Stdio;
use std::time::Duration;

use mcp_desk::rmcp::ServiceExt;
use mcp_desk::rmcp::model::CallToolRequestParams;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

#[tokio::test]
async fn another_app_can_be_used_through_the_relay() {
    let test = std::env::current_exe().unwrap();
    // The place depends on the version of cargo, so look in the folders above one after another
    let name = format!("notes{}", std::env::consts::EXE_SUFFIX);
    let Some(exe) = test.ancestors().map(|d| d.join("examples").join(&name)).find(|p| p.is_file()) else {
        // `cargo test --test notes` alone does not build the sample
        eprintln!("見本がないので飛ばす");
        return;
    };
    let mut app = Command::new(&exe).stdout(Stdio::piped()).kill_on_drop(true).spawn().unwrap();
    let mut out = BufReader::new(app.stdout.take().unwrap()).lines();
    let ready = out.next_line().await.unwrap().unwrap();
    assert!(ready.starts_with("Listening"), "{ready}");
    let mut relay = Command::new(&exe).arg("relay").stdin(Stdio::piped()).stdout(Stdio::piped()).kill_on_drop(true).spawn().unwrap();
    let client = ().serve((relay.stdout.take().unwrap(), relay.stdin.take().unwrap())).await.unwrap();
    let mut names: Vec<_> = client.list_all_tools().await.unwrap().into_iter().map(|t| t.name.to_string()).collect();
    names.sort();
    assert_eq!(names, ["read_note", "write_note"]);
    let call = async |p: CallToolRequestParams| {
        let r = tokio::time::timeout(Duration::from_secs(20), client.call_tool(p)).await.expect("答えがない").unwrap();
        r.content[0].as_text().unwrap().text.clone()
    };
    let text = serde_json::json!({ "text": "卵を買う" }).as_object().unwrap().clone();
    assert_eq!(call(CallToolRequestParams::new("write_note").with_arguments(text)).await, "ok");
    assert_eq!(call(CallToolRequestParams::new("read_note")).await, "卵を買う");
}
