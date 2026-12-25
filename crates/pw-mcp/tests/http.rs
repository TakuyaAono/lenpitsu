//! Listening over HTTP: refuses requests without a token and requests from browsers, and answers correct
//! requests with MCP.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pw_core::{AiPolicy, Edit, Proposal, Submitted};
use pw_mcp::{Bridge, DocEntry, Host};
use pw_model::{Document, Mode};

struct H(Document);

impl Host for H {
    fn documents(&self) -> Vec<DocEntry> {
        vec![DocEntry {
            id: "doc-1".into(),
            title: "HTTP の確認".into(),
            title_from_file: false,
            path: None,
            mode: Mode::Yokogaki,
            policy: AiPolicy::Approval,
            request: None, readability: false, steps: Default::default(),
        }]
    }
    fn document(&self, id: &str) -> Option<&Document> {
        (id == "doc-1").then_some(&self.0)
    }
    fn propose(
        &mut self,
        _: &str,
        _: &str,
        _: u64,
        _: Vec<Edit>,
        _: &str,
        _: &str,
        _hold: bool,
    ) -> Result<Submitted, String> {
        Err("使わない".into())
    }
    fn proposal(&self, _: &str) -> Option<Proposal> {
        None
    }
}

/// POSTs with raw HTTP/1.1 and returns (status code, body).
fn post(port: u16, headers: &[(&str, &str)], body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).to_string();
    let code = text
        .split(' ')
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    (code, text)
}

const INIT: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"http-test","version":"1.0"}}}"#;

#[test]
fn http_requires_token_and_rejects_browsers() {
    let mut bridge = Bridge::new(Arc::new(|| {}));
    let server = pw_mcp::http::start(&bridge, 0, "secret-token".into()).unwrap();
    let port: u16 = server
        .url
        .rsplit(':')
        .next()
        .unwrap()
        .trim_end_matches("/mcp")
        .parse()
        .unwrap();
    assert!(server.url.starts_with("http://127.0.0.1:"));

    let (code, _) = post(port, &[], INIT);
    assert_eq!(code, 401, "トークンなし");
    let (code, _) = post(port, &[("Authorization", "Bearer wrong")], INIT);
    assert_eq!(code, 401, "違うトークン");
    let (code, _) = post(
        port,
        &[
            ("Authorization", "Bearer secret-token"),
            ("Origin", "http://evil.example"),
        ],
        INIT,
    );
    assert_eq!(code, 403, "ブラウザからの要求");

    // A correct request is answered with initialize (tools that read documents are processed by the UI
    // thread)
    let t =
        std::thread::spawn(move || post(port, &[("Authorization", "Bearer secret-token")], INIT));
    let mut h = H(Document::new());
    let deadline = Instant::now() + Duration::from_secs(10);
    while !t.is_finished() {
        assert!(Instant::now() < deadline, "時間切れ");
        bridge.process(&mut h);
        std::thread::sleep(Duration::from_millis(2));
    }
    let (code, body) = t.join().unwrap();
    assert_eq!(code, 200, "{body}");
    assert!(body.contains("lenpitsu"), "{body}");
    drop(server);
}

#[test]
fn restart_with_new_token_rejects_old_one() {
    let mut bridge = Bridge::new(Arc::new(|| {}));
    let server = pw_mcp::http::start(&bridge, 0, "old-token".into()).unwrap();
    let port: u16 = server
        .url
        .rsplit(':')
        .next()
        .unwrap()
        .trim_end_matches("/mcp")
        .parse()
        .unwrap();
    drop(server);
    // Listen again on the same port (it must be usable even right after stopping)
    let mut server = None;
    for _ in 0..50 {
        match pw_mcp::http::start(&bridge, port, "new-token".into()) {
            Ok(s) => {
                server = Some(s);
                break;
            }
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    let server = server.expect("同じポートで待ち受け直せない");
    let (code, _) = post(port, &[("Authorization", "Bearer old-token")], INIT);
    assert_eq!(code, 401, "前のトークン");
    let t = std::thread::spawn(move || post(port, &[("Authorization", "Bearer new-token")], INIT));
    let mut h = H(Document::new());
    let deadline = Instant::now() + Duration::from_secs(10);
    while !t.is_finished() {
        assert!(Instant::now() < deadline, "時間切れ");
        bridge.process(&mut h);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(t.join().unwrap().0, 200);
    drop(server);
}
