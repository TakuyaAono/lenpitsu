//! "Ask AI to proofread". Does not open the real Claude Desktop, and does not touch the real settings.

mod common;

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::claude_link::MAX_URL;
use postword::clients::{Panel, Status, def};
use postword::settings::{Helper, Settings};
use postword::{App, SettingsTab};
use pw_core::{AiPolicy, CommandId, DeleteGuard, Edit, EditKind, ids};
use pw_i18n::tr;
use pw_mcp::ListenState;
use pw_model::{Document, Position, Selection};

struct Test {
    h: Harness<'static, App>,
    opened: Rc<RefCell<Vec<String>>>,
    /// A PC that cannot open links.
    broken: Rc<Cell<bool>>,
}

/// `claude` is the state of Claude Desktop. Other AI apps are not found.
fn start(doc: Document, lang: &str, claude: Status, settings: Option<&Path>) -> Test {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer(lang)));
    let (opened, broken) = (Rc::new(RefCell::new(Vec::new())), Rc::new(Cell::new(false)));
    let mut app = App::new(doc, None);
    app.set_autosave_root(None);
    app.set_settings_path(settings.map(Path::to_path_buf));
    let state = move |id: &str| if id == "claude-desktop" { claude.clone() } else { Status::NotInstalled };
    let list = move || def::load(None).0.into_iter().map(|d| (d.clone(), state(&d.id))).collect();
    app.set_clients(Panel::sample_from(list, None).0);
    let (o, b) = (opened.clone(), broken.clone());
    app.set_link_opener(Box::new(move |url| {
        if b.get() {
            return Err(std::io::ErrorKind::NotFound.into());
        }
        o.borrow_mut().push(url.to_string());
        Ok(())
    }));
    Test { h: common::show(app, (1280.0, 800.0), 0.25, 2), opened, broken }
}

impl Test {
    fn run(&mut self, id: CommandId) {
        let ctx = self.h.ctx.clone();
        self.h.state_mut().run(id, &ctx);
        self.h.run_steps(4);
    }

    fn click(&mut self, key: &str) {
        self.h.query_all_by_label(&tr(key)).last().unwrap_or_else(|| panic!("{key} がない")).click_accesskit();
        self.h.run_steps(4);
    }

    /// Whether that text is in a name or description.
    fn sees(&self, key: &str) -> bool {
        let text = tr(key);
        let described = self.h.root().children_recursive().any(|n| n.accesskit_node().description().as_ref() == Some(&text));
        described || self.h.query_all_by_label(&text).next().is_some()
    }

    fn dialog(&self, key: &str) -> bool {
        self.h.query_all_by_role_and_label(Role::Dialog, &tr(key)).next().is_some()
    }

    fn select(&mut self, anchor: (usize, usize), focus: (usize, usize)) {
        let doc = self.h.state().session().doc().clone();
        let at = |(i, o): (usize, usize)| Position::new(doc.blocks()[i].id.clone(), o);
        self.h.state_mut().canvas_mut().set_selection(&doc, Selection { anchor: at(anchor), focus: at(focus) });
        self.h.run_steps(2);
    }

    /// The text of the opened link.
    fn prompts(&self) -> Vec<String> {
        self.opened.borrow().iter().map(|u| prompt(u)).collect()
    }

    fn propose(&mut self, client: &str) {
        let (session, ai) = self.h.state_mut().session_and_ai();
        let (id, rev) = (session.doc().blocks()[0].id.clone(), session.doc().rev());
        let edit = vec![Edit::block(id, EditKind::Replace, "# 直し")];
        ai.queue.propose(session, ai.policy, DeleteGuard::default(), client, rev, edit, "", "", 0).unwrap();
        ai.arrived = true;
        self.h.run_steps(3);
    }
}

/// An empty place.
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("lenpitsu-proofread-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Reads back the `q` of the link.
fn prompt(url: &str) -> String {
    let q = url.strip_prefix("claude://claude.ai/new?q=").unwrap();
    let mut out = Vec::new();
    let mut b = q.bytes();
    while let Some(c) = b.next() {
        if c == b'%' {
            let h = [b.next().unwrap(), b.next().unwrap()];
            out.push(u8::from_str_radix(std::str::from_utf8(&h).unwrap(), 16).unwrap());
        } else {
            out.push(c);
        }
    }
    String::from_utf8(out).unwrap()
}

/// At first the window for choosing appears, and nothing is given until "Open Claude Desktop" is pressed.
/// From the next time it opens right away.
#[test]
fn it_asks_once_and_then_starts_right_away() {
    let dir = folder("once");
    let file = dir.join("settings.toml");
    let mut t = start(postword::sample_document(), "ja", Status::Registered, Some(&file));
    t.run(ids::PROOFREAD);
    assert!(t.dialog("proof-pick-title") && t.sees("proof-sent-claude") && t.sees("proof-to-anthropic"));
    t.h.key_press(Key::Escape);
    t.h.run_steps(3);
    assert!(!t.dialog("proof-pick-title") && t.opened.borrow().is_empty());
    assert_eq!(Settings::load_from(&file).proofread, Default::default(), "やめたら覚えない");

    t.run(ids::PROOFREAD);
    t.click("proof-open-claude");
    assert!(!t.dialog("proof-pick-title") && t.sees("proof-claude-send"));
    assert_eq!(t.opened.borrow().len(), 1);
    assert_eq!(Settings::load_from(&file).proofread.agreed, [Helper::Claude]);

    // It is remembered after a restart
    let mut t = start(postword::sample_document(), "ja", Status::Extension, Some(&file));
    t.run(ids::PROOFREAD);
    assert_eq!((t.dialog("proof-pick-title"), t.opened.borrow().len()), (false, 1));
    t.click("proof-open-again");
    assert_eq!(t.opened.borrow()[0], t.opened.borrow()[1]);
    // The card does not disappear with a proposal of another AI, and disappears when a proposal of Claude
    // arrives
    t.propose("codex-mcp-client#1");
    assert!(t.sees("proof-claude-send"));
    t.propose("claude-ai#2");
    assert!(!t.sees("proof-claude-send"));
}

/// The request only points to the document and the range, and contains no document text. Even with a long
/// title, in any language, it fits within the limit of a link.
#[test]
fn the_link_has_a_request_and_no_text() {
    for lang in ["ja", "en", "zh-Hans"] {
        let mut doc = postword::sample_document();
        doc.meta.title = "とても長い題名👨‍👩‍👧".repeat(12);
        let mut t = start(doc, lang, Status::Registered, None);
        t.run(ids::PROOFREAD);
        t.click("proof-open-claude");
        let doc = t.h.state().session().doc().clone();
        let long: Vec<usize> = (0..doc.blocks().len()).filter(|i| doc.blocks()[*i].len() > 4).collect();
        // Even when selected from the end to the start, or in the middle of paragraphs, it points to whole
        // paragraphs
        t.select((long[2], 2), (long[1], 1));
        t.run(ids::PROOFREAD);
        // It is longest when readability is included and there is a message to the AI
        t.run(ids::PROOFREAD_OPTIONS);
        t.click("proof-what-style");
        t.h.get_by_role_and_label(Role::MultilineTextInput, &tr("proof-wish")).type_text(&"ですます ".repeat(200));
        t.h.run_steps(2);
        t.click("proof-start");
        let p = t.prompts();
        assert_eq!(p.len(), 3);
        assert!(p[0].contains("doc-1") && p[0].contains("Lenpitsu"), "{}", p[0]);
        // The steps and the points to look at are long, so they are read from the answer of a tool
        assert!(p.iter().all(|p| p.contains("list_documents") && p.contains("proofreading_steps")));
        assert!(t.h.state().ai().readability);
        for p in &p[1..] {
            let (a, z) = (p.find(doc.blocks()[long[1]].id.as_str()).unwrap(), p.find(doc.blocks()[long[2]].id.as_str()).unwrap());
            assert!(a < z, "{p}");
        }
        assert!(!p[1].contains("author_request") && p[2].contains("author_request") && !p[2].contains("ですます"));
        let request = t.h.state().ai().request.clone().unwrap();
        assert!(request.starts_with("ですます") && request.chars().count() <= 500);
        for url in t.opened.borrow().iter() {
            assert!(url.len() <= MAX_URL && url.is_ascii(), "{lang}: {}", url.len());
        }
        for b in long.iter().map(|i| doc.blocks()[*i].text()) {
            assert!(p.iter().all(|p| !p.contains(b)));
        }
        assert_eq!(t.h.state().session().doc().rev(), doc.rev());
    }
}

/// "Proofreading options": only the part under a heading can be asked about. The message to the AI is kept in
/// the settings per document, not in the document.
#[test]
fn options_choose_a_section_and_are_kept() {
    let dir = folder("options");
    let file = dir.join("settings.toml");
    let mut t = start(postword::sample_document(), "ja", Status::Registered, Some(&file));
    let doc = t.h.state().session().doc().clone();
    let i = doc.blocks().iter().rposition(|b| matches!(b.kind(), pw_model::BlockKind::Heading(_))).unwrap();
    t.select((i, 0), (i, 0));
    t.run(ids::PROOFREAD_OPTIONS);
    assert!(t.h.get_by_label(&tr("proof-range-selection")).accesskit_node().is_disabled());
    t.click("proof-range-section");
    t.h.get_by_role_and_label(Role::MultilineTextInput, &tr("proof-wish")).type_text("漢数字はそのまま");
    t.h.run_steps(2);
    t.click("proof-start");
    assert!(t.dialog("proof-pick-title") && t.opened.borrow().is_empty(), "同意の前には開かない");
    t.click("proof-open-claude");
    assert!(t.prompts()[0].contains(doc.blocks()[i].id.as_str()));
    let kept = Settings::load_from(&file).proofread;
    assert_eq!((kept.ai, kept.readability), (Some(Helper::Claude), false));
    assert_eq!(kept.requests.values().collect::<Vec<_>>(), ["漢数字はそのまま"]);
    assert!(kept.requests.contains_key(&t.h.state().session().doc().meta.identifier));
    let book = dir.join("a.epub");
    assert!(t.h.state_mut().save_as(&book, true));
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&book).unwrap()).unwrap();
    for n in 0..zip.len() {
        let (mut f, mut data) = (zip.by_index(n).unwrap(), Vec::new());
        std::io::Read::read_to_end(&mut f, &mut data).unwrap();
        assert!(!String::from_utf8_lossy(&data).contains("漢数字はそのまま"));
    }
}

/// If not connected, connects from the window for choosing. The guidance on the training setting comes before
/// registering, and with "Cancel" nothing is registered.
#[test]
fn connecting_shows_the_training_guide_first() {
    let mut t = start(postword::sample_document(), "ja", Status::NotRegistered, None);
    t.run(ids::PROOFREAD);
    let open = tr("proof-start");
    assert!(t.sees("proof-claude-unlinked") && t.h.get_by_label(&open).accesskit_node().is_disabled());
    t.click("client-connect");
    assert!(t.dialog("training-title") && t.sees("training-claude-2") && !t.sees("training-chatgpt-2"));
    t.h.key_press(Key::Escape);
    t.h.run_steps(3);
    assert!(!t.dialog("training-title") && t.dialog("proof-pick-title") && t.sees("proof-claude-unlinked"));
    t.click("client-connect");
    t.click("client-connect");
    assert!(!t.dialog("training-title") && t.sees("proof-sent-claude"), "つないだら、選んだ姿で戻る");
    t.click("proof-open-claude");
    assert_eq!(t.opened.borrow().len(), 1);
}

/// The same with "Connect" in the settings. The guidance can be opened any number of times from the link in
/// the settings.
#[test]
fn settings_show_the_guide_too() {
    let mut t = start(postword::sample_document(), "ja", Status::NotRegistered, None);
    t.h.state_mut().open_settings(SettingsTab::Connect);
    t.h.run_steps(3);
    let connect = format!("Claude Desktop: {}", tr("client-connect"));
    t.h.get_by_label(&connect).click_accesskit();
    t.h.run_steps(4);
    assert!(t.dialog("training-title"));
    t.click("confirm-cancel");
    assert!(!t.dialog("training-title") && t.h.query_by_label(&connect).is_some(), "登録しない");
    for tab in [SettingsTab::Connect, SettingsTab::Proofread] {
        t.h.state_mut().open_settings(tab);
        t.h.run_steps(3);
        t.click("training-title");
        assert!(t.dialog("training-title") && t.sees("training-claude-2"));
        t.h.get_by_role_and_label(Role::RadioButton, "ChatGPT").click_accesskit();
        t.h.run_steps(3);
        assert!(t.sees("training-chatgpt-2") && !t.sees("training-claude-2"));
        t.h.key_press(Key::Escape);
        t.h.run_steps(3);
        assert!(!t.dialog("training-title") && t.dialog("settings-title"));
    }
}

/// When it cannot be asked, gives the reason without opening anything.
#[test]
fn it_says_why_it_cannot_ask() {
    let mut t = start(postword::sample_document(), "ja", Status::NotInstalled, None);
    t.run(ids::PROOFREAD);
    assert!(t.sees("proof-claude-missing") && !t.sees("client-connect"));
    assert!(t.opened.borrow().is_empty());

    let t = start(Document::new(), "ja", Status::Registered, None);
    for id in [ids::PROOFREAD, ids::PROOFREAD_OPTIONS] {
        let s = t.h.state().cmd_state(id);
        assert_eq!((s.enabled, s.why), (false, Some("proof-nothing")));
    }

    // For a read-only document, the setting is not changed silently. The card asks whether to change it and
    // start
    let mut t = start(postword::sample_document(), "ja", Status::Registered, None);
    t.h.state_mut().ai_mut().policy = AiPolicy::ReadOnly;
    t.run(ids::PROOFREAD);
    assert!(t.sees("proof-read-only") && !t.dialog("proof-pick-title"));
    assert_eq!(t.h.state().ai().policy, AiPolicy::ReadOnly);
    t.click("proof-read-only-start");
    assert_eq!(t.h.state().ai().policy, AiPolicy::Approval);
    t.broken.set(true);
    t.click("proof-open-claude");
    assert!(t.sees("proof-claude-open-failed"));
    t.broken.set(false);
    t.click("proof-retry");
    assert!(t.sees("proof-claude-send") && t.opened.borrow().len() == 1);

    t.h.state().ai().set_listen_state(ListenState::Failed("使用中".into()));
    t.run(ids::PROOFREAD);
    assert!(t.sees("proof-err-listen") && t.opened.borrow().len() == 1);
    t.click("dialog-close");
    assert!(!t.sees("proof-err-listen"));
}
