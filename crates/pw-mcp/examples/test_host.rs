//! Serves the sample document on the named pipe without a window (for checking with real MCP clients).
//!
//! `cargo run -p pw-mcp --example test_host -- <seconds>`. Writes the calls that arrive to standard output.
//! The permission is approval mode (proposals stay pending).

#[cfg(windows)]
fn main() {
    host::main();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("test_host: this OS is not supported yet");
}

#[cfg(windows)]
mod host {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use pw_core::{AiPolicy, DeleteGuard, Edit, Proposal, ProposalQueue, Submitted};
    use pw_mcp::{Bridge, DocEntry, Host, ListenState};
    use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mode, Session};

    struct H {
        session: Session,
        queue: ProposalQueue,
    }

    impl Host for H {
        fn documents(&self) -> Vec<DocEntry> {
            vec![DocEntry {
                id: "doc-1".into(),
                title: "確認用の見本".into(),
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
            c: &str,
            rev: u64,
            e: Vec<Edit>,
            s: &str,
            r: &str,
            _hold: bool,
        ) -> Result<Submitted, String> {
            self.queue
                .propose(
                    &mut self.session,
                    AiPolicy::Approval,
                    DeleteGuard::default(),
                    c,
                    rev,
                    e,
                    s,
                    r,
                    0,
                )
                .map_err(|e| e.to_string())
        }
        fn proposal(&self, id: &str) -> Option<Proposal> {
            self.queue.get(id).cloned()
        }
        fn record(&mut self, e: pw_mcp::LogEntry) {
            println!(
                "呼び出し: {} {} {} ok={} {:?}",
                e.client, e.tool, e.target, e.ok, e.result
            );
        }
    }

    pub fn main() {
        let secs: u64 = std::env::args()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(120);
        let mut maker = Document::with_id_gen(IdGen::new());
        let blocks = vec![
            maker.new_block(BlockAttrs::new(BlockKind::Heading(1)), "連筆の確認"),
            maker.new_block(
                BlockAttrs::new(BlockKind::Paragraph),
                "この文章は、実際の MCP クライアントからつなげるかを確かめるための見本です。",
            ),
            maker.new_block(
                BlockAttrs::new(BlockKind::Paragraph),
                "AIは本文をよんで、誤字を直す提案を出せます。",
            ),
        ];
        let doc = Document::from_blocks(blocks, IdGen::new()).expect("文書");
        let mut h = H {
            session: Session::new(doc),
            queue: ProposalQueue::new(),
        };
        let mut bridge = Bridge::new(Arc::new(|| {}));
        let (tx, rx) = std::sync::mpsc::channel();
        pw_mcp::start_pipe_server(&bridge, move |s| {
            let _ = tx.send(s);
        })
        .expect("待ち受け");
        match rx
            .recv_timeout(Duration::from_secs(5))
            .expect("待ち受けの結果")
        {
            ListenState::Listening(n) => println!("待ち受け中: {n}"),
            ListenState::Failed(e) => {
                eprintln!("待ち受けできません: {e}");
                std::process::exit(1);
            }
        }
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            bridge.process(&mut h);
            std::thread::sleep(Duration::from_millis(5));
        }
        for p in h.queue.proposals() {
            println!(
                "提案 {} [{}] {}: {:?}",
                p.id,
                p.client,
                p.summary,
                p.status()
            );
            for e in &p.edits {
                println!("  {:?} {} → {}", e.edit.kind, e.base_text, e.edit.text);
            }
        }
    }
}
