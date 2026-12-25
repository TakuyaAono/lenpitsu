//! Connects with a real MCP client (rmcp) over a named pipe (a socket on Linux), and calls tools.

#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use pw_core::{AiPolicy, DeleteGuard, Edit, Proposal, ProposalQueue, Submitted};
use pw_mcp::{Bridge, DocEntry, Host, ListenState, LogEntry};
use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mode, Op, Session, Transaction};
use rmcp::ServiceExt;
use rmcp::model::CallToolRequestParams;
#[cfg(windows)]
use windows::Win32::Foundation::HANDLE;

struct AppHost {
    session: Session,
    queue: ProposalQueue,
    log: Vec<LogEntry>,
}

impl Host for AppHost {
    fn documents(&self) -> Vec<DocEntry> {
        vec![DocEntry {
            id: "doc-1".into(),
            title: "見本".into(),
            title_from_file: false,
            path: None,
            mode: Mode::Yokogaki,
            policy: AiPolicy::Approval,
            request: None, readability: false, steps: Default::default(),
        }]
    }
    fn document(&self, id: &str) -> Option<&Document> {
        (id == "doc-1").then(|| self.session.doc())
    }
    fn propose(
        &mut self,
        _d: &str,
        client: &str,
        base_rev: u64,
        edits: Vec<Edit>,
        summary: &str,
        reason: &str,
        _hold: bool,
    ) -> Result<Submitted, String> {
        self.queue
            .propose(
                &mut self.session,
                AiPolicy::Approval,
                DeleteGuard::default(),
                client,
                base_rev,
                edits,
                summary,
                reason,
                0,
            )
            .map_err(|e| e.to_string())
    }
    fn proposal(&self, id: &str) -> Option<Proposal> {
        self.queue.get(id).cloned()
    }
    fn record(&mut self, e: LogEntry) {
        self.log.push(e);
    }
}

fn host() -> AppHost {
    let mut d = Document::with_id_gen(IdGen::fixed(1));
    let first = d.blocks()[0].id.clone();
    let mut ops = vec![d.insert_text_op(&first, 0, "今日は晴れです。", &[])];
    let b = d.new_block(BlockAttrs::new(BlockKind::Paragraph), "二段落目");
    ops.push(Op::InsertBlock {
        after: Some(first),
        block: b,
    });
    d.apply(Transaction {
        ops,
        ..Transaction::user()
    })
    .unwrap();
    AppHost {
        session: Session::new(d),
        queue: ProposalQueue::new(),
        log: Vec::new(),
    }
}

fn text_of(r: &rmcp::model::CallToolResult) -> String {
    r.content
        .iter()
        .filter_map(|c| c.as_text())
        .map(|t| t.text.clone())
        .collect()
}

fn call(name: &str, args: serde_json::Value) -> CallToolRequestParams {
    CallToolRequestParams::new(name.to_string()).with_arguments(args.as_object().unwrap().clone())
}

#[test]
fn client_reads_and_proposes_over_named_pipe() {
    let name = if cfg!(windows) {
        format!(r"\\.\pipe\postword-test-{}", std::process::id())
    } else {
        std::env::temp_dir().join(format!("pw-mcp-test-{}.sock", std::process::id())).display().to_string()
    };
    let mut bridge = Bridge::new(Arc::new(|| {}));
    let (st_tx, st_rx) = mpsc::channel();
    pw_mcp::start_pipe_server_named(&bridge, Some(name.clone()), move |s| {
        let _ = st_tx.send(s);
    })
    .unwrap();
    assert!(matches!(
        st_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        ListenState::Listening(_)
    ));

    // Trying to listen once more with the same name fails (prevents the name from being taken over)
    let other = Bridge::new(Arc::new(|| {}));
    let (o_tx, o_rx) = mpsc::channel();
    pw_mcp::start_pipe_server_named(&other, Some(name.clone()), move |s| {
        let _ = o_tx.send(s);
    })
    .unwrap();
    assert!(matches!(
        o_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        ListenState::Failed(_)
    ));

    // The client runs in another thread (this thread, standing in for the UI thread, processes the Bridge)
    let client = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            #[cfg(windows)]
            let pipe = tokio::net::windows::named_pipe::ClientOptions::new()
                .open(&name)
                .unwrap();
            #[cfg(windows)]
            assert!(pw_mcp::pipe::server_is_same_user(HANDLE(pipe.as_raw_handle())).unwrap());
            #[cfg(unix)]
            let pipe = tokio::net::UnixStream::connect(&name).await.unwrap();
            #[cfg(unix)]
            assert!(pw_mcp::socket::is_same_user(&pipe).unwrap());
            let c = ().serve(pipe).await.unwrap();
            let tools = c.list_all_tools().await.unwrap();
            let mut names: Vec<String> = tools.iter().map(|t| t.name.to_string()).collect();
            names.sort();
            // Prompts (proofread and so on)
            let mut prompts: Vec<String> = c
                .list_all_prompts()
                .await
                .unwrap()
                .iter()
                .map(|p| p.name.to_string())
                .collect();
            prompts.sort();
            assert_eq!(
                prompts,
                ["continue_writing", "polish", "proofread", "summarize"]
            );
            let mut args = serde_json::Map::new();
            args.insert("range".into(), serde_json::json!("第1章"));
            let got = c
                .get_prompt(
                    rmcp::model::GetPromptRequestParams::new("proofread").with_arguments(args),
                )
                .await
                .unwrap();
            let msg = serde_json::to_string(&got.messages).unwrap();
            assert!(
                msg.contains("Proofread the range") && msg.contains("第1章"),
                "{msg}"
            );
            let outline = text_of(
                &c.call_tool(call("get_outline", serde_json::json!({"doc_id": "doc-1"})))
                    .await
                    .unwrap(),
            );
            let read = text_of(
                &c.call_tool(call("read_range", serde_json::json!({"doc_id": "doc-1"})))
                    .await
                    .unwrap(),
            );
            // Take the ID of the 1st paragraph from the result of read_range
            let id = read
                .lines()
                .find(|l| l.contains("今日は"))
                .unwrap()
                .split(']')
                .next()
                .unwrap()
                .trim_start_matches('[')
                .to_string();
            let prop = c
                .call_tool(call(
                    "propose_edit",
                    serde_json::json!({"doc_id": "doc-1", "base_rev": 1, "summary": "天気",
                        "edits": [{"target_id": id, "op": "replace", "text": "今日は雨です。"}]}),
                ))
                .await
                .unwrap();
            let bad = c
                .call_tool(call("get_outline", serde_json::json!({"doc_id": "nope"})))
                .await
                .unwrap();
            c.cancel().await.unwrap();
            (
                names,
                outline,
                read,
                text_of(&prop),
                bad.is_error,
                text_of(&bad),
            )
        })
    });
    let mut h = host();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !client.is_finished() {
        assert!(Instant::now() < deadline, "時間切れ");
        bridge.process(&mut h);
        std::thread::sleep(Duration::from_millis(2));
    }
    let (names, outline, read, prop, bad_is_error, bad) = client.join().unwrap();
    assert_eq!(
        names,
        [
            "get_layout_info",
            "get_outline",
            "get_proposal_status",
            "list_documents",
            "propose_corrections",
            "propose_edit",
            "propose_title",
            "read_range",
            "search"
        ]
    );
    assert!(outline.contains("rev 1"), "{outline}");
    assert!(read.contains("今日は晴れです。"), "{read}");
    assert!(
        prop.starts_with("proposal_id: pr_1\nstatus: pending"),
        "{prop}"
    );
    assert_eq!(bad_is_error, Some(true));
    assert!(bad.contains("nope"), "{bad}");
    // The document does not change until it is approved
    assert_eq!(h.session.doc().blocks()[0].text(), "今日は晴れです。");
    assert_eq!(h.queue.pending_count(), 1);
    // Activity log: the client name and connection number are recorded
    assert_eq!(h.log.len(), 4);
    assert!(h.log[0].client.ends_with("#1"), "{}", h.log[0].client);
}
