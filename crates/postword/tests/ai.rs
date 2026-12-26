//! End-to-end test of the AI features: a real MCP client (rmcp) reads the document of the application and
//! makes proposals, and a person accepts or rejects them in the proposal panel. An in-memory channel (duplex
//! of tokio) stands in for the named pipe.

mod common;

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::{App, sample_document};
use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};

fn harness() -> Harness<'static, App> {
    let mut a = App::new(sample_document(), None);
    a.set_autosave_root(None);
    common::show(a, (1280.0, 800.0), 0.25, 2)
}

fn call(name: &str, args: serde_json::Value) -> CallToolRequestParams {
    CallToolRequestParams::new(name.to_string()).with_arguments(args.as_object().unwrap().clone())
}

/// Runs a client on another thread. `script` is what the client does.
fn client<F, Fut, T>(h: &Harness<'static, App>, script: F) -> JoinHandle<T>
where
    F: FnOnce(rmcp::service::RunningService<rmcp::RoleClient, ClientConfig>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = T>,
    T: Send + 'static,
{
    client_as(h, "rmcp", script)
}

/// A client that gives the name `name`.
fn client_as<F, Fut, T>(h: &Harness<'static, App>, name: &str, script: F) -> JoinHandle<T>
where
    F: FnOnce(rmcp::service::RunningService<rmcp::RoleClient, ClientConfig>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = T>,
    T: Send + 'static,
{
    let server = h.state().ai().server();
    let info = ClientConfig::new(ClientCapabilities::default(), Implementation::new(name.to_string(), "1"));
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let (a, b) = tokio::io::duplex(1 << 16);
            tokio::spawn(async move {
                let _ = server.serve_io(a).await;
            });
            let c = info.serve(b).await.unwrap();
            script(c).await
        })
    })
}

/// Advances the UI until the client finishes.
fn pump<T>(h: &mut Harness<'static, App>, t: JoinHandle<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !t.is_finished() {
        assert!(Instant::now() < deadline, "時間切れ");
        h.run_steps(1);
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(2);
    t.join().unwrap()
}

fn text_of(r: &rmcp::model::CallToolResult) -> String {
    r.content.iter().filter_map(|c| c.as_text()).map(|t| t.text.clone()).collect()
}

/// The rev in the result of read_range.
fn rev_of(read: &str) -> u64 {
    read.split("rev ").nth(1).unwrap().split(',').next().unwrap().parse().unwrap()
}

/// Gets the ID of the block containing `needle` from the result of read_range.
fn id_of(read: &str, needle: &str) -> String {
    let line = read.lines().find(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle} がない: {read}"));
    line.trim_start_matches('[').split([']', ' ']).next().unwrap().to_string()
}

#[test]
fn proposal_is_shown_and_accepted_in_panel() {
    let mut h = harness();
    let before = h.state().session().doc().plain_text();
    let t = client(&h, |c| async move {
        let read = text_of(&c.call_tool(call("read_range", serde_json::json!({"doc_id": "doc-1"}))).await.unwrap());
        let rev = rev_of(&read);
        let id = id_of(&read, "連筆で書く");
        let r = c
            .call_tool(call(
                "propose_edit",
                serde_json::json!({"doc_id": "doc-1", "base_rev": rev, "summary": "見出しを短く", "reason": "簡潔にする",
                    "edits": [{"target_id": id, "op": "replace", "text": "連筆で書こう"}]}),
            ))
            .await
            .unwrap();
        let out = text_of(&r);
        c.cancel().await.unwrap();
        out
    });
    let out = pump(&mut h, t);
    assert!(out.contains("status: pending"), "{out}");
    // The text does not change until accepted. The proposal panel opens, and the bar at the bottom shows the
    // number waiting for approval
    assert_eq!(h.state().session().doc().plain_text(), before);
    h.get_by_label("承認待ち 1 件");
    h.get_by_label("見出しを短く");
    // The rejection reason box has a name for screen readers (it was missing when checked on a real PC)
    assert!(h.query_all_by_label("却下の理由").any(|n| n.accesskit_node().role() == egui::Role::TextInput));
    // Both the frame in the text and the proposal panel have "Accept". Press the one in the text here (the
    // panel is drawn first)
    let buttons: Vec<_> = h.query_all_by_label("承認").collect();
    assert_eq!(buttons.len(), 2);
    buttons.last().unwrap().click();
    h.run_steps(2);
    let after = h.state().session().doc().plain_text();
    assert!(after.contains("連筆で書こう"), "{after}");
    assert_eq!(h.state().ai().queue.pending_count(), 0);
    // Ctrl+Z reverts it. The proposal goes back to pending, and "Accept" appears again in the frame in the
    // text and in the panel
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(h.state().session().doc().plain_text(), before);
    assert_eq!(h.state().ai().queue.pending_count(), 1);
    assert_eq!(h.query_all_by_label("承認").count(), 2);
    // Redo with Ctrl+Y makes it accepted again
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
    h.run_steps(2);
    assert!(h.state().session().doc().plain_text().contains("連筆で書こう"));
    assert_eq!(h.state().ai().queue.pending_count(), 0);
}

/// Corrections that arrive together wait for approval even in a document with automatic approval, are listed
/// one by one with their reasons, and can be chosen one by one.
#[test]
fn corrections_in_one_call_are_accepted_one_by_one() {
    let mut h = harness();
    h.state_mut().ai_mut().policy = pw_core::AiPolicy::Auto;
    let ids: Vec<String> = h.state().session().doc().blocks().iter().filter(|b| b.len() > 4).take(2).map(|b| b.id.to_string()).collect();
    let before = h.state().session().doc().plain_text();
    let t = client(&h, |c| async move {
        let rev = rev_of(&text_of(&c.call_tool(call("read_range", serde_json::json!({"doc_id": "doc-1"}))).await.unwrap()));
        let fixes = serde_json::json!([{"target_id": ids[0], "text": "直し一", "reason": "誤字"}, {"target_id": ids[1], "text": "直し二", "reason": "脱字"}]);
        let r = c.call_tool(call("propose_corrections", serde_json::json!({"doc_id": "doc-1", "base_rev": rev, "corrections": fixes}))).await.unwrap();
        c.cancel().await.unwrap();
        text_of(&r)
    });
    let out = pump(&mut h, t);
    assert!(out.contains("status: pending"), "{out}");
    assert_eq!(h.state().session().doc().plain_text(), before);
    for reason in ["誤字", "脱字"] {
        h.get_by_label_contains(reason);
    }
    // Accept only the first one in the list
    h.query_all_by_label("承認").next().unwrap().click();
    h.run_steps(2);
    let after = h.state().session().doc().plain_text();
    assert!(after.contains("直し一") && !after.contains("直し二"), "{after}");
    assert_eq!(h.state().ai().queue.pending_count(), 1);
}

/// Points only the author can decide appear in the list together with the corrections. They stay until marked
/// as checked.
#[test]
fn questions_are_shown_until_checked() {
    let mut h = harness();
    let id = h.state().session().doc().blocks()[1].id.to_string();
    let t = client(&h, |c| async move {
        let rev = rev_of(&text_of(&c.call_tool(call("read_range", serde_json::json!({"doc_id": "doc-1"}))).await.unwrap()));
        let q = serde_json::json!([{"target_id": id, "text": "「初夏」と「冬」が合いません"}]);
        let r = c.call_tool(call("propose_corrections", serde_json::json!({"doc_id": "doc-1", "base_rev": rev, "questions": q}))).await.unwrap();
        c.cancel().await.unwrap();
        text_of(&r)
    });
    let out = pump(&mut h, t);
    assert!(out.contains("questions shown to the author: 1"), "{out}");
    h.run_steps(3);
    h.get_by_label("「初夏」と「冬」が合いません");
    assert!(h.query_by_label("承認").is_none() && h.query_by_label("承認待ち").is_none());
    assert!(h.state().ai().queue.wants_attention());
    assert_eq!(h.state().ai().queue.pending_count(), 0, "承認待ちには数えない");
    assert!(!h.state().needs_confirm());
    h.get_by_label("確かめた").click();
    h.run_steps(3);
    h.get_by_label("確かめました");
    assert!(!h.state().ai().queue.wants_attention());
}

#[test]
fn rejection_comment_reaches_client() {
    let mut h = harness();
    let t = client(&h, |c| async move {
        let read = text_of(&c.call_tool(call("read_range", serde_json::json!({"doc_id": "doc-1"}))).await.unwrap());
        let id = id_of(&read, "連筆で書く");
        let rev = rev_of(&read);
        let r = c
            .call_tool(call(
                "propose_edit",
                serde_json::json!({"doc_id": "doc-1", "base_rev": rev, "summary": "消す",
                    "edits": [{"target_id": id, "op": "delete"}]}),
            ))
            .await
            .unwrap();
        c.cancel().await.unwrap();
        text_of(&r)
    });
    let out = pump(&mut h, t);
    assert!(out.contains("status: pending"), "{out}");
    let pid = out.lines().next().unwrap().trim_start_matches("proposal_id: ").to_string();
    h.state_mut().ai_mut().comment = "見出しは残す".into();
    // Press "Reject" in the proposal panel (the frame in the text has one too; the panel comes first)
    h.query_all_by_label("却下").next().unwrap().click();
    h.run_steps(2);
    let t = client(&h, move |c| async move {
        let r = c.call_tool(call("get_proposal_status", serde_json::json!({"proposal_id": pid}))).await.unwrap();
        c.cancel().await.unwrap();
        text_of(&r)
    });
    let st = pump(&mut h, t);
    assert!(st.contains("status: rejected"), "{st}");
    assert!(st.contains("human comment: 見出しは残す"), "{st}");
}

#[test]
fn human_edit_makes_proposal_stale() {
    let mut h = harness();
    let t = client(&h, |c| async move {
        let read = text_of(&c.call_tool(call("read_range", serde_json::json!({"doc_id": "doc-1"}))).await.unwrap());
        let id = id_of(&read, "連筆で書く");
        let rev = rev_of(&read);
        let r = c
            .call_tool(call(
                "propose_edit",
                serde_json::json!({"doc_id": "doc-1", "base_rev": rev, "summary": "直す",
                    "edits": [{"target_id": id, "op": "replace", "text": "別の題"}]}),
            ))
            .await
            .unwrap();
        c.cancel().await.unwrap();
        text_of(&r)
    });
    let out = pump(&mut h, t);
    assert!(out.contains("status: pending"), "{out}");
    // A person adds to the heading (the first block, where the caret is)
    h.state_mut().canvas_mut().focus();
    h.run_steps(1);
    h.event(egui::Event::Text("！".into()));
    h.run_steps(2);
    assert_eq!(h.state().ai().queue.pending_count(), 0);
    let p = &h.state().ai().queue.proposals()[0];
    assert_eq!(p.status(), pw_core::ProposalStatus::Stale);
}

/// With "Read only", reading works, but changes to real paragraphs and to the title are both refused.
#[test]
fn read_only_policy_refuses() {
    let mut h = harness();
    h.state_mut().ai_mut().policy = pw_core::AiPolicy::ReadOnly;
    let before = h.state().session().doc().plain_text();
    let t = client(&h, |c| async move {
        let read = text_of(&c.call_tool(call("read_range", serde_json::json!({"doc_id": "doc-1"}))).await.unwrap());
        let edit = serde_json::json!({"doc_id": "doc-1", "base_rev": rev_of(&read), "summary": "x",
            "edits": [{"target_id": id_of(&read, "連筆で書く"), "op": "delete"}]});
        let title = serde_json::json!({"doc_id": "doc-1", "base_rev": rev_of(&read), "title": "題", "summary": "x"});
        let a = c.call_tool(call("propose_edit", edit)).await.unwrap();
        let b = c.call_tool(call("propose_title", title)).await.unwrap();
        c.cancel().await.unwrap();
        [a, b].map(|r| (r.is_error, text_of(&r)))
    });
    for (is_err, msg) in pump(&mut h, t) {
        assert_eq!(is_err, Some(true));
        assert!(msg.contains("read only") || msg.contains("read-only"), "{msg}");
    }
    assert!(h.state().ai().queue.proposals().is_empty());
    assert_eq!(h.state().session().doc().plain_text(), before);
}

/// Even with automatic approval, a change to the paragraph a person is typing in waits for approval. Other
/// paragraphs are changed at once.
#[test]
fn auto_approval_waits_for_the_paragraph_being_typed() {
    let mut h = harness();
    h.state_mut().ai_mut().policy = pw_core::AiPolicy::Auto;
    let ids: Vec<String> = h.state().session().doc().blocks().iter().map(|b| b.id.to_string()).collect();
    h.event(egui::Event::Text("あ".into()));
    h.run_steps(1);
    let t = client(&h, move |c| async move {
        let mut out = Vec::new();
        for id in &ids[..2] {
            let read = text_of(&c.call_tool(call("read_range", serde_json::json!({"doc_id": "doc-1"}))).await.unwrap());
            let edit = serde_json::json!({"doc_id": "doc-1", "base_rev": rev_of(&read), "summary": "x",
                "edits": [{"target_id": id, "op": "insert_after", "text": "足した文"}]});
            out.push(c.call_tool(call("propose_edit", edit)).await.unwrap().is_error);
        }
        c.cancel().await.unwrap();
        out
    });
    assert!(pump(&mut h, t).iter().all(|e| *e != Some(true)));
    let states: Vec<_> = h.state().ai().queue.proposals().iter().map(|p| p.status()).collect();
    assert_eq!(states, [pw_core::ProposalStatus::Pending, pw_core::ProposalStatus::Accepted]);
}

#[test]
fn amend_then_accept_in_panel() {
    let mut h = harness();
    let t = client(&h, |c| async move {
        let read = text_of(&c.call_tool(call("read_range", serde_json::json!({"doc_id": "doc-1"}))).await.unwrap());
        let id = id_of(&read, "連筆で書く");
        let rev = rev_of(&read);
        let r = c
            .call_tool(call(
                "propose_edit",
                serde_json::json!({"doc_id": "doc-1", "base_rev": rev, "summary": "題を変える",
                    "edits": [{"target_id": id, "op": "replace", "text": "連筆で書こう"}]}),
            ))
            .await
            .unwrap();
        c.cancel().await.unwrap();
        text_of(&r)
    });
    let out = pump(&mut h, t);
    let pid = out.lines().next().unwrap().trim_start_matches("proposal_id: ").to_string();
    h.get_by_label("直す").click();
    h.run_steps(2);
    // The edit box contains the text of the AI. A person edits it and accepts
    h.state_mut().ai_mut().editing.as_mut().unwrap().2 = "連筆で書いてみよう".into();
    h.get_by_label("直した文で承認").click();
    h.run_steps(2);
    let doc = h.state().session().doc().plain_text();
    assert!(doc.starts_with("連筆で書いてみよう\n"), "{doc}");
    let t = client(&h, move |c| async move {
        let r = c.call_tool(call("get_proposal_status", serde_json::json!({"proposal_id": pid}))).await.unwrap();
        c.cancel().await.unwrap();
        text_of(&r)
    });
    let st = pump(&mut h, t);
    assert!(st.contains("a human edited it before accepting") && st.contains("edit 1: 連筆で書いてみよう"), "{st}");
}

#[test]
fn proposal_waits_while_typing_in_that_paragraph() {
    let mut h = harness();
    // A person adds to the heading (the caret is in the first paragraph)
    h.state_mut().canvas_mut().focus();
    h.run_steps(1);
    h.event(egui::Event::Text("！".into()));
    h.run_steps(1);
    let t = client(&h, |c| async move {
        let read = text_of(&c.call_tool(call("read_range", serde_json::json!({"doc_id": "doc-1"}))).await.unwrap());
        let id = id_of(&read, "連筆で書く");
        let rev = rev_of(&read);
        let r = c
            .call_tool(call(
                "propose_edit",
                serde_json::json!({"doc_id": "doc-1", "base_rev": rev, "summary": "x",
                    "edits": [{"target_id": id, "op": "replace", "text": "別の題"}]}),
            ))
            .await
            .unwrap();
        c.cancel().await.unwrap();
        text_of(&r)
    });
    let out = pump(&mut h, t);
    assert!(out.contains("status: pending"), "{out}");
    // Something was just typed, so it is not shown in the text yet (the panel shows it)
    assert!(h.state().canvas().suggestions().is_empty());
    assert_eq!(h.state().ai().queue.pending_count(), 1);
}

#[test]
fn list_documents_shows_the_saved_path() {
    let mut h = harness();
    let list = |h: &mut Harness<'static, App>| {
        let t = client(h, |c| async move {
            let r = text_of(&c.call_tool(call("list_documents", serde_json::json!({}))).await.unwrap());
            c.cancel().await.unwrap();
            r
        });
        pump(h, t)
    };
    let first = list(&mut h);
    assert!(first.contains("path: (not saved)"), "{first}");
    // A document without a title is passed as having no title, not as the temporary "NewDocument" (text
    // passed to the AI is English)
    assert!(first.contains("title: (none)"), "{first}");
    let dir = std::env::temp_dir().join(format!("pw-ai-path-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("保存先.epub");
    h.state_mut().save_to(&path).unwrap();
    h.state_mut().open_path(&path);
    h.run_steps(2);
    let out = list(&mut h);
    assert!(out.contains(&format!("path: {}", path.display())), "{out}");
    assert!(out.contains("title: 保存先"), "保存した文書はファイル名が題名: {out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// When there are pending proposals, ask before letting go of the document even if the text has no unsaved
/// changes.
#[test]
fn pending_proposal_is_confirmed_before_leaving_document() {
    let mut h = harness();
    let before = h.state().session().doc().plain_text();
    let t = client(&h, |c| async move {
        let read = text_of(&c.call_tool(call("read_range", serde_json::json!({"doc_id": "doc-1"}))).await.unwrap());
        let rev = rev_of(&read);
        let id = id_of(&read, "連筆で書く");
        let r = c
            .call_tool(call(
                "propose_edit",
                serde_json::json!({"doc_id": "doc-1", "base_rev": rev, "summary": "見出しを短く",
                    "edits": [{"target_id": id, "op": "replace", "text": "連筆で書こう"}]}),
            ))
            .await
            .unwrap();
        let out = text_of(&r);
        c.cancel().await.unwrap();
        out
    });
    let out = pump(&mut h, t);
    assert!(out.contains("status: pending"), "{out}");
    assert!(!h.state().is_dirty());
    assert!(h.state().needs_confirm());
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::NEW, &ctx);
    h.run_steps(2);
    // The confirmation window appears. There are no changes to save, so there is no save button, and the
    // initial choice is "Cancel"
    h.get_by_label("新しく作ると、承認していない AI の提案は消えます。");
    assert_eq!(h.query_all_by_label("保存せずに新しく作る").count(), 0);
    assert!(h.get_by_label("やめる").accesskit_node().is_focused());
    h.get_by_label("やめる").click();
    h.run_steps(2);
    assert_eq!(h.state().ai().queue.pending_count(), 1);
    assert_eq!(h.state().session().doc().plain_text(), before);
    // Going on discards the proposals and gives a new document
    h.state_mut().run(pw_core::ids::NEW, &ctx);
    h.run_steps(2);
    h.query_all_by_label("提案を消して新しく作る").last().unwrap().click();
    h.run_steps(2);
    assert_eq!(h.state().ai().queue.pending_count(), 0);
    assert_eq!(h.state().session().doc().plain_text(), "");
    assert!(!h.state().needs_confirm());
}

/// The AI proposes a title. Once accepted it becomes the title, and for an unsaved document the initial file
/// name too. Ctrl+Z reverts it.
#[test]
fn title_proposal_becomes_the_first_file_name() {
    use postword::Export;
    let mut h = harness();
    let t = client(&h, |c| async move {
        let r = c
            .call_tool(call("propose_title", serde_json::json!({"doc_id": "doc-1", "title": "連筆の使い方: 入門", "reason": "内容から"})))
            .await
            .unwrap();
        c.cancel().await.unwrap();
        text_of(&r)
    });
    let out = pump(&mut h, t);
    assert!(out.contains("status: pending"), "{out}");
    h.get_by_label("#1 題名");
    assert_eq!(h.state().export_name(Export::Pdf), "NewDocument.pdf");
    // It does not appear in the text, so the only "Accept" is in the panel
    h.get_by_label("承認").click();
    h.run_steps(3);
    assert_eq!(h.state().session().doc().meta.title, "連筆の使い方: 入門");
    assert_eq!(h.state().export_name(Export::Pdf), "連筆の使い方： 入門.pdf");
    assert!(h.state().is_dirty());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(3);
    assert_eq!(h.state().session().doc().meta.title, "");
    assert_eq!(h.state().export_name(Export::Pdf), "NewDocument.pdf");
    assert_eq!(h.state().ai().queue.pending_count(), 1);
}

/// An accepted title does not change when saving under another name. Undoing it goes back to following the
/// current file name.
#[test]
fn accepted_title_survives_saving_and_undo_follows_the_file() {
    let dir = std::env::temp_dir().join(format!("pw-ai-title-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness();
    assert!(h.state_mut().save_as(&dir.join("甲.epub"), true));
    h.run_steps(2);
    let (session, ai) = h.state_mut().session_and_ai();
    let rev = session.doc().rev();
    let edit = vec![pw_core::Edit::title("春の記録")];
    ai.queue
        .propose(session, pw_core::AiPolicy::Auto, pw_core::DeleteGuard::default(), "c#1", rev, edit, "", "", 0)
        .unwrap();
    h.run_steps(2);
    assert!(h.state_mut().save_as(&dir.join("乙.epub"), true));
    assert_eq!(h.state().session().doc().meta.title, "春の記録");
    h.state_mut().canvas_mut().focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(3);
    assert_eq!(h.state().session().doc().meta.title, "乙", "取り消しても前のファイル名「甲」には戻さない");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The proposal card, the side-by-side window and the operation log show the same name as the list, not the
/// name the AI app gives (claude-ai and so on).
#[test]
fn proposals_and_the_log_use_the_names_in_the_list() {
    for (reported, name) in [("claude-ai", "Claude Desktop"), ("codex-mcp-client", "Codex"), ("知らない AI", "知らない AI")] {
        let mut h = harness();
        let t = client_as(&h, reported, |c| async move {
            let read = text_of(&c.call_tool(call("read_range", serde_json::json!({"doc_id": "doc-1"}))).await.unwrap());
            // "Side by side" appears only for a large rewrite
            let edit = serde_json::json!({"doc_id": "doc-1", "base_rev": rev_of(&read), "summary": "書き直す",
                "edits": [{"target_id": id_of(&read, "連筆で書く"), "op": "replace", "text": "まったく別の言い方に直した見出し"}]});
            c.call_tool(call("propose_edit", edit)).await.unwrap();
            c.cancel().await.unwrap();
        });
        pump(&mut h, t);
        h.get_by_label(name);
        h.query_all_by_label("並べて見る").next().unwrap().click();
        h.run_steps(2);
        assert!(h.query_by_label_contains(&format!("{name} の提案")).is_some(), "{name}");
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        let ctx = h.ctx.clone();
        h.state_mut().run(pw_core::ids::AI_LOG, &ctx);
        h.run_steps(3);
        // One on the card, and two lines in the log (reading, proposing)
        assert_eq!(h.query_all_by_label(name).count(), 3, "{name}");
    }
}

/// Window that compares a rewrite side by side: while open, no input reaches the text. Closing with Esc keeps
/// the proposal, and Enter accepts it.
#[test]
fn compare_window_accepts_from_the_keyboard() {
    let mut h = harness();
    let new = "まったく別の言い方に書き換えた提案です。";
    let (session, ai) = h.state_mut().session_and_ai();
    let (rev, id) = (session.doc().rev(), session.doc().blocks()[1].id.clone());
    let edit = vec![pw_core::Edit::block(id, pw_core::EditKind::Replace, new)];
    ai.queue
        .propose(session, ai.policy, pw_core::DeleteGuard::default(), "Claude Desktop#1", rev, edit, "書き直す", "読みやすく", 0)
        .unwrap();
    ai.arrived = true;
    h.run_steps(3);
    let before = h.state().session().doc().plain_text();
    let open = |h: &mut Harness<'static, App>| {
        h.get_by_label("並べて見る").click();
        h.run_steps(3);
        h.get_by_role_and_label(egui::accesskit::Role::Dialog, "書き換えを並べて見る");
    };
    open(&mut h);
    h.event(egui::Event::Text("漏れ".into()));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().ai().comparing.is_none());
    assert_eq!(h.state().ai().queue.pending_count(), 1);
    assert_eq!(h.state().session().doc().plain_text(), before);
    open(&mut h);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.state().ai().comparing.is_none());
    assert_eq!(h.state().session().doc().blocks()[1].text(), new);
}

/// A proposal for a paragraph with furigana shows no tags in the card, the panel or the side-by-side window,
/// but the form 「記録（きろく）」. In the accepted text, it goes in as furigana.
#[test]
fn readings_in_a_proposal_are_shown_without_tags() {
    let old = "今日の記録を机の上に置いて帰った。";
    let small = "今日の<ruby>記録<rt>きろく</rt></ruby>を机の上に置いて帰った。";
    let big = "<ruby>図書館<rt>としょかん</rt></ruby>では、静かに過ごしてください。\n<ruby>朝<rt>あさ</rt></ruby>は九時からです。";
    let cases = [(old, pw_core::EditKind::Replace, small), (small, pw_core::EditKind::Replace, "今日の<ruby>記録<rt>きろく</rt></ruby>を棚の上に置いて帰った。"), (small, pw_core::EditKind::Replace, big), (small, pw_core::EditKind::InsertAfter, big), (small, pw_core::EditKind::Delete, "")];
    for (from, kind, to) in cases {
        let (t, marks) = pw_model::read_source(from);
        let id = pw_model::BlockId::new("a").unwrap();
        let block = pw_model::Block::new(id.clone(), pw_model::BlockAttrs::new(pw_model::BlockKind::Paragraph), &t).with_marks(marks);
        let mut app = App::new(pw_model::Document::from_blocks(vec![block], pw_model::IdGen::fixed(1)).unwrap(), None);
        app.set_autosave_root(None);
        {
            let (session, ai) = app.session_and_ai();
            let edit = pw_core::Edit::block(id.clone(), kind, to);
            let rev = session.doc().rev();
            ai.queue.propose(session, ai.policy, pw_core::DeleteGuard::default(), "x", rev, vec![edit], "", "", 0).unwrap();
            ai.arrived = true;
        }
        let mut h = common::show(app, (1280.0, 800.0), 1.0 / 60.0, 4);
        let texts = |h: &Harness<'_, App>| -> Vec<String> {
            h.output().shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t.galley.text().to_string()) } else { None }).collect()
        };
        let check = |all: &[String], n: usize| {
            assert!(all.iter().all(|t| !t.contains("<r") && !t.contains("</r")), "{kind:?} {to}: {all:?}");
            assert_eq!(all.iter().filter(|t| t.contains("（きろく）") || t.contains("（としょかん）")).count(), n, "{kind:?} {to}: {all:?}");
        };
        // Lines in the text are drawn only on the characters that change
        if to.contains("棚") {
            assert_eq!(h.state().canvas().suggestions()[0].strike, vec![6..8]);
        }
        // For the deletion of a paragraph, the card only says that it is deleted
        check(&texts(&h), if kind == pw_core::EditKind::Delete { 1 } else { 2 });
        if to == big && kind == pw_core::EditKind::Replace {
            h.state_mut().ai_mut().comparing = Some(("pr_1".into(), 0));
            h.run_steps(3);
            check(&texts(&h), 4);
            h.state_mut().ai_mut().comparing = None;
        }
        if kind == pw_core::EditKind::Replace {
            h.state_mut().ai_action(postword::ai::PanelAction::Accept("pr_1".into(), None));
            assert_eq!(h.state().session().doc().blocks()[0].source(), to.split('\n').next().unwrap());
        }
    }
}

/// Even in a proposal of many lines, the underline of insertions is not painted over by the background of the
/// next line (both in the frame in the text and in the proposal panel).
#[test]
fn insertion_underlines_are_not_covered_by_the_next_row() {
    for kind in [pw_core::EditKind::InsertAfter, pw_core::EditKind::Replace] {
        let mut app = App::new(postword::sample_document(), None);
        {
            let (session, ai) = app.session_and_ai();
            let (id, rev) = (session.doc().blocks()[1].id.clone(), session.doc().rev());
            let edit = pw_core::Edit::block(id, kind, "月\t数\t備考\n4月分\t12.5\t確定\n5月分\t56.7\t仮、未確定\n6月分\t80.1\t仮");
            let guard = pw_core::DeleteGuard::default();
            ai.queue.propose(session, ai.policy, guard, "x", rev, vec![edit], "表", "", 0).unwrap();
            ai.arrived = true;
        }
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_context_setup(|ctx| {
                App::setup_context(ctx);
            })
            .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
        h.run_steps(4);
        let mut shown = 0;
        for s in &h.output().shapes {
            let egui::Shape::Text(t) = &s.shape else { continue };
            if !t.galley.text().contains("5月分") {
                continue;
            }
            shown += 1;
            let rows: Vec<_> = t.galley.rows.iter().filter(|r| !r.glyphs.is_empty()).collect();
            for w in rows.windows(2) {
                let font = |r: &egui::epaint::text::PlacedRow| r.glyphs[0].font_rect().translate(r.pos.to_vec2());
                // The line is 1 thick, centered on the bottom of the characters; the background of the next
                // line extends 1 above the top of its characters
                let (line, fill) = (font(w[0]).bottom() + 0.5, font(w[1]).top() - 1.0);
                assert!(fill >= line, "{kind:?}: 下線の下端 {line}、次の行の地の上端 {fill}");
            }
        }
        assert_eq!(shown, 2, "{kind:?}: 枠とパネルの 2 か所");
    }
}

/// Proofreading only part of a paragraph. The answer of no tool contains anything but the selected part and
/// the rest of that paragraph (for reference). After the answer, everything can be read again.
#[test]
fn a_selected_part_is_all_that_is_given() {
    use postword::clients::{Panel, Status, def};
    let doc = common::paragraphs(&["はじめの段落。", "手前の段落。", "ここは外。選んだ誤字です。ここも外。", "すぐ後の段落。", "おわりの段落。"]);
    let mut a = App::new(doc, None);
    a.set_autosave_root(None);
    a.set_settings_path(None);
    a.set_link_opener(Box::new(|_| Ok(())));
    let state = |id: &str| if id == "claude-desktop" { Status::Registered } else { Status::NotInstalled };
    a.set_clients(Panel::sample_from(move || def::load(None).0.into_iter().map(|d| (d.clone(), state(&d.id))).collect(), None).0);
    let mut h = common::show(a, (1280.0, 800.0), 0.25, 2);
    let doc = h.state().session().doc().clone();
    let at = |o| pw_model::Position::new(doc.blocks()[2].id.clone(), o);
    h.state_mut().canvas_mut().set_selection(&doc, pw_model::Selection { anchor: at(5), focus: at(13) });
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::PROOFREAD, &ctx);
    h.run_steps(4);
    h.get_by_label(&pw_i18n::tr("proof-open-claude")).click_accesskit();
    h.run_steps(4);

    let t = client(&h, |c| async move {
        let one = async |name: &str, args: serde_json::Value| {
            text_of(&c.call_tool(call(name, args)).await.unwrap())
        };
        let mut all = String::new();
        for (name, args) in [
            ("list_documents", serde_json::json!({})),
            ("get_outline", serde_json::json!({"doc_id": "doc-1"})),
            ("read_range", serde_json::json!({"doc_id": "doc-1", "proofreading": true})),
            ("search", serde_json::json!({"doc_id": "doc-1", "query": "段落"})),
            ("search", serde_json::json!({"doc_id": "doc-1-s1", "query": "段落"})),
        ] {
            all += &one(name, args).await;
        }
        let read = one("read_range", serde_json::json!({"doc_id": "doc-1-s1", "proofreading": true})).await;
        let (rev, id) = (rev_of(&read), id_of(&read, "選んだ誤字です。"));
        let fix = serde_json::json!({"doc_id": "doc-1-s1", "base_rev": rev, "summary": "校正",
            "corrections": [{"target_id": id, "text": "選んだ文字です。", "reason": "誤字"}]});
        let done = one("propose_corrections", fix).await;
        let after = one("read_range", serde_json::json!({"doc_id": "doc-1"})).await;
        c.cancel().await.unwrap();
        (all, read, done, after)
    });
    let (all, read, done, after) = pump(&mut h, t);
    for out in ["はじめの段落", "手前の段落", "すぐ後の段落", "おわりの段落"] {
        assert!(!all.contains(out) && !read.contains(out), "{out}: {all}\n{read}");
        assert!(after.contains(out), "{after}");
    }
    assert!(read.contains("do not correct it) ここは外。") && read.contains("do not correct it) ここも外。") && read.contains("proofreading_steps"), "{read}");
    assert!(done.contains("pending"), "{done}");
    // When accepted, only the selected part is corrected
    h.query_all_by_label("承認").last().unwrap().click_accesskit();
    h.run_steps(3);
    assert_eq!(h.state().session().doc().blocks()[2].text(), "ここは外。選んだ文字です。ここも外。");
}
