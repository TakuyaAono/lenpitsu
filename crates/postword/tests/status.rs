//! The bar at the bottom: whether there are changes, insert and overwrite, CapsLock, AI connection, notices.

mod common;

use std::sync::mpsc;
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::App;
use pw_core::command::ids;
use pw_i18n::{t, tr};
use pw_model::{Document, Mode, Position, Selection};
use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};

type H = Harness<'static, App>;

fn sized(width: f32, lang: &str) -> H {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer(lang)));
    let mut doc = Document::new();
    // The font warning when saving is not checked here
    doc.embedding = pw_model::FontEmbedding::Never;
    let mut app = App::new(doc, None);
    app.set_autosave_root(None);
    common::show(app, (width, 700.0), 0.05, 3)
}

fn harness() -> H {
    sized(1280.0, "ja")
}

fn typed(h: &mut H, s: &str) {
    h.event(Event::Text(s.into()));
    h.run_steps(2);
}

fn key(h: &mut H, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.run_steps(2);
}

fn plain(h: &H) -> String {
    h.state().session().doc().plain_text()
}

fn shows(h: &H, s: &str) -> bool {
    h.query_all_by_label(s).any(|n| n.accesskit_node().raw_bounds().is_some())
}

fn button(h: &H, s: &str) -> bool {
    h.query_by_role_and_label(Role::Button, s).is_some()
}

fn press(h: &mut H, s: &str) {
    h.get_by_role_and_label(Role::Button, s).click();
    h.run_steps(3);
}

fn put(h: &mut H, offset: usize) {
    let doc = h.state().session().doc().clone();
    let p = Position::new(doc.blocks()[0].id.clone(), offset);
    h.state_mut().canvas_mut().set_selection(&doc, Selection::caret(p));
    h.run_steps(2);
}

#[test]
fn saved_or_not_in_four_states() {
    let dir = std::env::temp_dir().join(format!("pw-status-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness();
    assert!(button(&h, "まだ保存していない"));
    typed(&mut h, "本文");
    assert!(button(&h, "変更あり"), "新しい文書でも、書いたら変更あり");
    let path = dir.join("夏の図書室だより.epub");
    assert!(h.state_mut().save_as(&path, false));
    h.run_steps(2);
    assert!(shows(&h, "保存済み") && !button(&h, "保存済み"), "押せる形にしない");
    h.get_by_label("保存済み").hover();
    h.run_steps(20);
    assert!(shows(&h, "夏の図書室だより.epub に保存してあります。"));
    typed(&mut h, "と");
    // Pressing it saves
    press(&mut h, "変更あり");
    assert!(shows(&h, "保存済み"));
    let saved = pw_export::load(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved.doc.plain_text(), "本文と");
    // The text can still be written in after pressing it
    typed(&mut h, "本");
    assert_eq!(plain(&h), "本文と本");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A save that takes long starts after "Saving" is drawn.
#[test]
fn slow_saves_are_announced_first() {
    let dir = std::env::temp_dir().join(format!("pw-status-slow-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness();
    typed(&mut h, "本文");
    h.state_mut().set_last_save_secs(1.5);
    let path = dir.join("a.epub");
    h.state_mut().save_checked(path.clone(), true, None);
    assert!(!path.exists());
    h.run_steps(1);
    assert!(shows(&h, "保存しています") && !path.exists());
    h.run_steps(1);
    assert!(path.exists());
    assert!(shows(&h, "保存済み"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn insert_key_and_the_button_switch_overwriting() {
    let mut h = harness();
    typed(&mut h, "図鑑と冒険");
    put(&mut h, 3);
    assert!(button(&h, "挿入"));
    assert!(h.state().canvas().overwrite_box(h.state().session().doc()).is_none());
    key(&mut h, Modifiers::NONE, Key::Insert);
    assert!(button(&h, "上書き"));
    assert_eq!(h.state().message(), Some("上書きにしました。Insert キーで戻せます"));
    // The frame surrounds the character that will be replaced next
    let (r, w) = h.state().canvas().overwrite_box(h.state().session().doc()).unwrap();
    let caret = h.state().canvas().caret_rect().unwrap();
    assert!((r.left() - caret.left()).abs() < 1.0 && r.width() > 10.0 && w == 1.5, "{r:?} {caret:?}");
    typed(&mut h, "探");
    typed(&mut h, "検");
    assert_eq!(plain(&h), "図鑑と探検");
    assert!(h.state().canvas().overwrite_box(h.state().session().doc()).is_none(), "段落の終わりではいつものカーソル");
    typed(&mut h, "記");
    assert_eq!(plain(&h), "図鑑と探検記");
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(plain(&h), "図鑑と冒険");
    // Pasting, Enter, Backspace and Delete are the same as in insert
    put(&mut h, 1);
    h.event(Event::Paste("書".into()));
    h.run_steps(2);
    assert_eq!(plain(&h), "図書鑑と冒険");
    key(&mut h, Modifiers::NONE, Key::Backspace);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(plain(&h), "図\n鑑と冒険");
    key(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!(plain(&h), "図\nと冒険");
    // Only once even when held down. Does not switch together with modifier keys
    let ins = |h: &mut H, pressed, modifiers| {
        h.event(Event::Key { key: Key::Insert, physical_key: None, pressed, repeat: false, modifiers });
        h.run_steps(2);
        h.state().canvas().overwrite()
    };
    assert!(!ins(&mut h, true, Modifiers::NONE));
    assert!(!ins(&mut h, true, Modifiers::NONE), "押し続けている");
    ins(&mut h, false, Modifiers::NONE);
    assert!(ins(&mut h, true, Modifiers::NONE));
    ins(&mut h, false, Modifiers::NONE);
    for m in [Modifiers::SHIFT, Modifiers::COMMAND] {
        assert!(ins(&mut h, true, m), "{m:?}");
        ins(&mut h, false, m);
    }
    // Stays the same after opening another document
    h.state_mut().replace_document(Document::new(), None);
    h.run_steps(3);
    assert!(button(&h, "上書き"));
    key(&mut h, Modifiers::NONE, Key::Insert);
    assert!(button(&h, "挿入"));
    // The button in the bar shows no notice, and the text can be written in right away
    press(&mut h, "挿入");
    assert!(h.state().canvas().overwrite() && h.state().message().is_none());
    typed(&mut h, "あ");
    assert_eq!(plain(&h), "あ");
}

#[test]
fn overwriting_is_only_for_the_text() {
    let mut h = harness();
    typed(&mut h, "本文");
    put(&mut h, 0);
    key(&mut h, Modifiers::NONE, Key::Insert);
    // The "Find" box is always insert, and the key has no effect there
    key(&mut h, Modifiers::COMMAND, Key::F);
    h.run_steps(4);
    key(&mut h, Modifiers::NONE, Key::Insert);
    assert!(h.state().canvas().overwrite());
    key(&mut h, Modifiers::NONE, Key::Escape);
    // Hidden in "See as pages", where the key has no effect either
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::VIEW_PAGE, &ctx);
    h.run_steps(4);
    assert!(!button(&h, "上書き") && !button(&h, "挿入"));
    key(&mut h, Modifiers::NONE, Key::Insert);
    h.state_mut().run(ids::VIEW_EDIT, &ctx);
    h.run_steps(4);
    assert!(button(&h, "上書き"));
}

#[test]
fn overwriting_on_manuscript_paper() {
    let mut h = harness();
    typed(&mut h, "図鑑と冒険");
    let mut doc = h.state().session().doc().clone();
    doc.set_mode(Mode::Genko);
    h.state_mut().replace_document(doc, None);
    h.run_steps(4);
    put(&mut h, 3);
    key(&mut h, Modifiers::NONE, Key::Insert);
    let cell = |h: &H| h.state().canvas().overwrite_box(h.state().session().doc());
    let (r, w) = cell(&h).unwrap();
    assert!((r.width() - r.height()).abs() < 0.1 && w == 2.0, "マスを囲む: {r:?}");
    let caret = h.state().canvas().caret_rect().unwrap();
    assert!((r.top() - caret.center().y).abs() < 1.0 && (r.center().x - caret.center().x).abs() < 1.0);
    typed(&mut h, "探");
    assert_eq!(plain(&h), "図鑑と探険");
    typed(&mut h, "検");
    assert!(cell(&h).is_none());
}

#[test]
fn caps_lock_is_shown_only_while_on() {
    let mut h = harness();
    assert!(!shows(&h, "CapsLock"));
    h.state_mut().set_caps_lock(true);
    h.run_steps(1);
    assert!(shows(&h, "CapsLock") && !button(&h, "CapsLock"));
}

/// Place of an item in the bar (`None` if it is not shown).
fn place(h: &H, s: &str) -> Option<Rect> {
    h.query_all_by_label(s).map(|n| n.rect()).find(|r| r.top() > 660.0)
}

#[test]
fn narrow_windows_hide_the_least_important_first() {
    for lang in ["ja", "en", "zh-Hans"] {
        let mut hidden = Vec::new();
        for width in [1280.0, 760.0, 640.0, 560.0, 500.0, 460.0, 420.0, 380.0] {
            let mut h = sized(width, lang);
            h.state_mut().set_caps_lock(true);
            h.state_mut().set_overwrite(true);
            typed(&mut h, "本文");
            let always = [tr("status-overwrite"), tr("status-caps"), tr("status-ai-none"), tr("status-changed"), "100%".into()];
            let mut last = 0.0;
            for s in &always {
                let r = place(&h, s).unwrap_or_else(|| panic!("{lang} {width}: {s} がない"));
                if width >= 500.0 {
                    assert!(r.left() >= last && r.right() <= width, "{lang} {width}: {s} が重なる {r:?}");
                    last = r.right();
                }
            }
            let shown = [tr("status-mode-yokogaki"), t!("status-paragraphs", count = 1), t!("status-chars", count = 2)].map(|s| place(&h, &s).is_some());
            assert!(shown.is_sorted(), "向き、段落、字数の順に隠す: {lang} {width} {shown:?}");
            hidden.push(shown.iter().filter(|s| !**s).count());
            // If there is little room for a notice, it covers the left side
            h.state_mut().notify("知らせ");
            h.run_steps(1);
            let over = place(&h, &tr("status-overwrite")).is_none();
            let r = place(&h, "知らせ").unwrap();
            assert!(over == (width < 1000.0), "{lang} {width}");
            assert!(!over || r.left() < 20.0);
            assert!(r.right() <= place(&h, &tr("status-ai-none")).unwrap().left() + 0.5);
        }
        assert_eq!((hidden[0], hidden[7]), (0, 3), "{lang} {hidden:?}");
        assert!(hidden.is_sorted());
    }
}

/// Connects an AI app that gives the name `name`. Dropping what is returned cuts the connection. If `use_it`,
/// uses a tool once.
fn connect(h: &mut H, name: &str, use_it: bool) -> tokio::sync::oneshot::Sender<()> {
    let server = h.state().ai().server();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let (ready, is_ready) = mpsc::channel();
    let info = ClientConfig::new(ClientCapabilities::default(), Implementation::new(name.to_string(), "1"));
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let (a, b) = tokio::io::duplex(1 << 16);
            tokio::spawn(async move {
                let _ = server.serve_io(a).await;
            });
            let c = info.serve(b).await.unwrap();
            if use_it {
                c.call_tool(CallToolRequestParams::new("list_documents")).await.unwrap();
            }
            ready.send(()).unwrap();
            let _ = stopped.await;
            let _ = c.cancel().await;
        });
    });
    wait(h, |_| is_ready.try_recv().is_ok());
    stop
}

fn wait(h: &mut H, done: impl Fn(&H) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(h) {
        assert!(Instant::now() < deadline, "時間切れ");
        h.run_steps(1);
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(2);
}

#[test]
fn connected_ai_apps() {
    let mut h = harness();
    assert!(button(&h, "AI: つながっていません"));
    let hover = |h: &mut H, s: &str, tip: &str| {
        h.get_by_role_and_label(Role::Button, s).hover();
        h.run_steps(20);
        assert!(shows(h, tip), "{tip} が出ない");
        h.hover_at(egui::pos2(640.0, 300.0));
        h.run_steps(3);
    };
    // A name that is in the list is shown as in the list
    let one = connect(&mut h, "claude-ai", false);
    wait(&mut h, |h| button(h, "AI: Claude Desktop（承認制）"));
    hover(&mut h, "AI: Claude Desktop（承認制）", "Claude Desktop がつながっています。");
    // A second connection from the same app does not count
    let same = connect(&mut h, "local-agent-mode-Lenpitsu", false);
    h.run_steps(3);
    assert!(button(&h, "AI: Claude Desktop（承認制）"));
    let two = connect(&mut h, "知らない AI", true);
    wait(&mut h, |h| button(h, "AI: 2 つ（承認制）"));
    let used = h.state().ai().apps(Instant::now());
    assert_eq!(used.iter().map(|a| (a.0.as_str(), a.1.is_some())).collect::<Vec<_>>(), [("Claude Desktop", false), ("知らない AI", true)]);
    h.get_by_role_and_label(Role::Button, "AI: 2 つ（承認制）").hover();
    h.run_steps(20);
    let tip = "Claude Desktop と 知らない AI がつながっています。最後に使ったのは 知らない AI、";
    assert!(h.query_by_label_contains(tip).is_some());
    // Goes down when the connection is cut
    drop(same);
    drop(two);
    wait(&mut h, |h| button(h, "AI: Claude Desktop（承認制）"));
    drop(one);
    wait(&mut h, |h| button(h, "AI: つながっていません"));
    // Listening failed
    h.state().ai().set_listen_state(pw_mcp::ListenState::Failed("x".into()));
    h.run_steps(1);
    assert!(button(&h, "AI をつなげません"));
    // Pressing it opens "Connecting AI"
    press(&mut h, "AI をつなげません");
    assert!(shows(&h, &tr("connect-title")));
}

#[test]
fn waiting_proposals_open_the_list() {
    let mut h = harness();
    typed(&mut h, "本文");
    let id = h.state().session().doc().blocks()[0].id.clone();
    let rev = h.state().session().doc().rev();
    let (session, ai) = h.state_mut().session_and_ai();
    for i in 0..3 {
        let edit = pw_core::Edit::block(id.clone(), pw_core::EditKind::InsertAfter, format!("提案 {i}"));
        ai.queue.propose(session, ai.policy, pw_core::DeleteGuard::default(), "c#1", rev, vec![edit], "段落を足す", "", 0).unwrap();
    }
    h.run_steps(3);
    let list = |h: &H| h.query_all_by_label("段落を足す").count() == 3;
    assert!(!list(&h));
    press(&mut h, "承認待ち 3 件");
    assert!(list(&h));
    press(&mut h, "承認待ち 3 件");
    assert!(list(&h), "開いていれば、開いたまま");
    // While "Find" is shown, it is switched to the proposal list
    key(&mut h, Modifiers::COMMAND, Key::F);
    h.run_steps(3);
    assert!(!list(&h));
    press(&mut h, "承認待ち 3 件");
    assert!(list(&h));
}
