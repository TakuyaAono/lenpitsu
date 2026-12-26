//! Starts the relay `lenpitsu-mcp` as a child process and speaks MCP on standard input and output (connected
//! the way Claude Desktop does). This test listens on this user's pipe (a socket on Linux) in place of
//! Lenpitsu. If Lenpitsu is running, the pipe name is taken, so the test fails (it does not report success
//! without checking anything). To skip it without closing Lenpitsu, set `LENPITSU_SKIP_RELAY_TEST=1`.

use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use pw_core::{AiPolicy, DeleteGuard, Edit, Proposal, ProposalQueue, Submitted};
use pw_mcp::{Bridge, DocEntry, Host, ListenState};
use pw_mcp::location::{APP_EXE, RELAY_EXE};
use pw_model::{Document, IdGen, Mode, Session, Transaction};
use rmcp::ServiceExt;
use rmcp::model::CallToolRequestParams;

struct H {
    session: Session,
    queue: ProposalQueue,
}

impl Host for H {
    fn documents(&self) -> Vec<DocEntry> {
        vec![DocEntry { id: "doc-1".into(), title: "中継の確認".into(), title_from_file: false, path: None, mode: Mode::Yokogaki, policy: AiPolicy::Approval, request: None, readability: false, steps: Default::default() }]
    }
    fn document(&self, id: &str) -> Option<&Document> {
        (id == "doc-1").then(|| self.session.doc())
    }
    fn propose(&mut self, _d: &str, c: &str, rev: u64, e: Vec<Edit>, s: &str, r: &str, _hold: bool) -> Result<Submitted, String> {
        self.queue
            .propose(&mut self.session, AiPolicy::Approval, DeleteGuard::default(), c, rev, e, s, r, 0)
            .map_err(|e| e.to_string())
    }
    fn proposal(&self, id: &str) -> Option<Proposal> {
        self.queue.get(id).cloned()
    }
}

/// The environment variable that decides where the record of the location of Lenpitsu is kept.
const HOME: &str = if cfg!(windows) { "LOCALAPPDATA" } else { "HOME" };

/// The folder of Lenpitsu (a dummy Lenpitsu and the relay), and the extension folder with only the relay.
struct Place {
    root: PathBuf,
    ext: PathBuf,
}

impl Place {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("pw-relay-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (app, ext) = (root.join("app"), root.join("ext"));
        for d in [&app, &ext] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::copy(env!("CARGO_BIN_EXE_lenpitsu-mcp"), d.join(RELAY_EXE)).unwrap();
        }
        std::fs::write(app.join(APP_EXE), "").unwrap();
        let data = root.join(if cfg!(windows) { "PostWord" } else { ".local/share/lenpitsu" });
        pw_mcp::location::record(&data.join("app-path.txt"), &app.join(APP_EXE)).unwrap();
        Self { ext: ext.join(RELAY_EXE), root }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// When the relay of the extension is stopped, the relay that took over does not stay either.
#[test]
#[cfg(windows)]
fn the_relay_in_charge_ends_with_the_extension() {
    use std::io::{BufRead, Read, Write};
    let place = Place::new("kill");
    let mut child = std::process::Command::new(&place.ext)
        .env(HOME, &place.root)
        .env("POSTWORD_LOG_DIR", place.root.join("logs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Stop it with standard input left open
    let mut stdin = child.stdin.take().unwrap();
    let hello = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"kill","version":"1"}}}"#;
    writeln!(stdin, "{hello}").unwrap();
    let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert!(line.contains("lenpitsu"), "{line}");
    let started = std::fs::read_to_string(place.root.join("logs").join(pw_mcp::calllog::FILE)).unwrap();
    assert!(!started.contains(&format!("\"pid\":{},", child.id())), "答えたのは、任せた中継: {started}");
    child.kill().unwrap();
    child.wait().unwrap();
    // Reading ends once everything holding the output has ended
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(out.read_to_end(&mut Vec::new()).is_ok()));
    assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok(true));
}

#[test]
fn relay_carries_mcp_over_stdio() {
    let mut bridge = Bridge::new(Arc::new(|| {}));
    let (tx, rx) = mpsc::channel();
    pw_mcp::start_pipe_server(&bridge, move |s| {
        let _ = tx.send(s);
    })
    .unwrap();
    match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
        ListenState::Listening(_) => {}
        ListenState::Failed(e) => {
            let ok = std::env::var_os("LENPITSU_SKIP_RELAY_TEST").is_some_and(|v| v == "1");
            assert!(ok, "パイプで待ち受けられない: {e}。連筆を閉じるか、LENPITSU_SKIP_RELAY_TEST=1 を付ける");
            eprintln!("飛ばした: このユーザーのパイプで待ち受けられない（連筆が起動中かもしれない）: {e}");
            return;
        }
    }
    let place = Place::new("stdio");
    let (ext, data) = (place.ext.clone(), place.root.clone());
    // Have the relay write its log to a place for tests
    let log_dir = std::env::temp_dir().join(format!("pw-relay-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&log_dir);
    let child_log_dir = log_dir.clone();
    // Tells when the lists have been received (listed), and calls a tool after the connection on the Lenpitsu
    // side was checked (ack)
    let (listed_tx, listed_rx) = mpsc::channel::<()>();
    let (ack_tx, ack_rx) = mpsc::channel::<()>();
    let client = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            // The case where a relay placed alone in the extension folder hands over to the relay next to
            // Lenpitsu
            let mut child = tokio::process::Command::new(ext)
                .env(HOME, &data)
                .env("POSTWORD_LOG_DIR", &child_log_dir)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let out = child.stdout.take().unwrap();
            let inp = child.stdin.take().unwrap();
            let c = ().serve((out, inp)).await.unwrap();
            // The version given is the same number as Lenpitsu
            assert_eq!(c.peer_info().unwrap().server_info.as_ref().unwrap().version, env!("CARGO_PKG_VERSION"));
            // The relay answers the lists of tools and prompts
            let tools = c.list_all_tools().await.unwrap();
            // Read-only tools are marked as such (without the mark, some clients ask for approval on every
            // read, for example Codex)
            for t in &tools {
                let read_only = t.annotations.as_ref().and_then(|a| a.read_only_hint);
                assert_eq!(read_only, Some(!t.name.starts_with("propose_")), "{}", t.name);
                // Only tools that do not change the text until approval declare themselves non-destructive
                // (so that permission is not asked again and again)
                if t.name.starts_with("propose_") {
                    let destructive = t.annotations.as_ref().and_then(|a| a.destructive_hint);
                    assert_eq!(destructive == Some(false), t.name == "propose_corrections", "{}", t.name);
                }
            }
            let tools = tools.len();
            let prompts = c.list_all_prompts().await.unwrap().len();
            listed_tx.send(()).unwrap();
            ack_rx.recv_timeout(Duration::from_secs(10)).unwrap();
            let r = c
                .call_tool(CallToolRequestParams::new("list_documents".to_string()))
                .await
                .unwrap();
            let text: String = r.content.iter().filter_map(|c| c.as_text()).map(|t| t.text.clone()).collect();
            c.cancel().await.unwrap();
            // When the client closes, the relay ends too
            let st = tokio::time::timeout(Duration::from_secs(10), child.wait()).await;
            (text, st.map(|s| s.map(|s| s.success())), tools, prompts)
        })
    });
    let mut doc = Document::with_id_gen(IdGen::fixed(1));
    doc.apply(Transaction::user()).ok();
    let mut h = H { session: Session::new(doc), queue: ProposalQueue::new() };
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut before_call = None;
    while !client.is_finished() {
        assert!(Instant::now() < deadline, "時間切れ");
        if listed_rx.try_recv().is_ok() {
            // The relay connects before a tool is used (to show it on the screen of Lenpitsu)
            let name = |b: &Bridge| b.clients(Instant::now()).iter().find(|c| c.name == "rmcp").map(|c| (c.name.clone(), c.used.is_some()));
            while name(&bridge).is_none() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            before_call = name(&bridge);
            ack_tx.send(()).unwrap();
        }
        bridge.process(&mut h);
        std::thread::sleep(Duration::from_millis(2));
    }
    let (text, exited, tools, prompts) = client.join().unwrap();
    assert_eq!(tools, 9);
    assert_eq!(prompts, 4);
    assert_eq!(before_call, Some(("rmcp".to_string(), false)), "起動している連筆には、使う前につないでおく");
    // A relay running on this PC (Claude Desktop and so on) may connect, taking this for Lenpitsu
    let others = bridge.clients(Instant::now()).iter().filter(|c| c.name != "rmcp").count() as u64;
    assert_eq!(bridge.connections() - others, 1, "道具を呼んだときも、同じ接続を使う");
    let gone = Instant::now() + Duration::from_secs(5);
    while bridge.clients(Instant::now()).iter().any(|c| c.name == "rmcp") {
        assert!(Instant::now() < gone, "中継が終わっても、つながったまま");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(text.contains("中継の確認"), "{text}");
    assert!(matches!(exited, Ok(Ok(true))), "中継が終わらない: {exited:?}");

    // The log contains only the start and the calls (tool name and success), not the text (results, which
    // include document titles)
    let raw = std::fs::read_to_string(log_dir.join(pw_mcp::calllog::FILE)).unwrap();
    let lines: Vec<serde_json::Value> = raw.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 2, "{raw}");
    assert_eq!(lines[0]["event"], "start");
    assert_eq!(lines[1]["event"], "call");
    assert_eq!(lines[1]["tool"], "list_documents");
    assert_eq!(lines[1]["result"], "ok");
    assert_eq!(lines[1]["client"], "rmcp");
    assert!(!raw.contains("中継の確認"), "結果の中身がログに入った: {raw}");
    std::fs::remove_dir_all(&log_dir).unwrap();
}
