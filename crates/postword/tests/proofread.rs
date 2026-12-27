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
use postword::proof_kinds::{Kind, Own};
use postword::settings::{Helper, Settings};
use postword::{App, SettingsTab};
use pw_core::proofread::{CHECKS, HOWS, LARGE_CHARS, Sample, Steps, guide};
use pw_core::{AiPolicy, CommandId, DeleteGuard, Edit, EditKind, ids};
use pw_i18n::tr;
use pw_mcp::ListenState;
use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Position, Selection};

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

    /// Whether there is a name or description that starts with that text.
    fn sees_part(&self, text: &str) -> bool {
        self.h.root().children_recursive().any(|n| {
            let n = n.accesskit_node();
            [n.label(), n.value(), n.description()].iter().flatten().any(|s| s.starts_with(text))
        })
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
        // The text for an extension of an earlier version is the longest
        let mut t = start(doc, lang, Status::ExtensionOld, None);
        t.run(ids::PROOFREAD);
        t.click("proof-open-claude");
        let doc = t.h.state().session().doc().clone();
        let long: Vec<usize> = (0..doc.blocks().len()).filter(|i| doc.blocks()[*i].len() > 4).collect();
        // Even when selected from the end to the start, or in the middle of paragraphs, the selected part is
        // pointed to by a number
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
        assert!(p.iter().all(|p| p.contains(&tr("proofread-steps")) && !p.contains('_')), "道具や項目の名前は見せない: {p:?}");
        assert!(p.iter().all(|p| p.contains(&tr("proofread-old"))));
        assert!(t.h.state().ai().readability);
        assert!(!p[0].contains("doc-1-s") && p[1].contains("doc-1-s1") && p[2].contains("doc-1-s2"), "{p:?}");
        assert!(!p[1].contains(&tr("proofread-wish")) && p[2].contains(&tr("proofread-wish")) && !p[2].contains("ですます"));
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
    assert!(t.prompts()[0].contains("doc-1-s1"));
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

/// If an app is connected to Lenpitsu in another place, gives a notice at startup.
#[test]
fn connections_to_another_folder_are_told() {
    for (state, told) in [(Status::Registered, false), (Status::Elsewhere("D:/old/lenpitsu-mcp.exe".into()), true)] {
        let mut t = start(postword::sample_document(), "ja", state, None);
        t.h.state_mut().tell_connections();
        t.h.run_steps(2);
        assert_eq!(t.sees_part("Claude Desktop は、別の場所の連筆につないであります。"), told);
    }
}

/// The notice does not disappear with time. It disappears when the update is done or it is closed.
#[test]
fn the_update_notice_stays_until_it_is_done_or_closed() {
    let state = Rc::new(RefCell::new(Status::ExtensionOld));
    let begin = || {
        let mut t = start(postword::sample_document(), "ja", Status::Registered, None);
        *state.borrow_mut() = Status::ExtensionOld;
        let now = state.clone();
        let read = move || {
            let of = |id: &str| if id == "claude-desktop" { now.borrow().clone() } else { Status::NotInstalled };
            def::load(None).0.into_iter().map(|d| (d.clone(), of(&d.id))).collect()
        };
        t.h.state_mut().set_clients(Panel::sample_from(read, None).0);
        t.h.state_mut().tell_connections();
        t.h.run_steps(2);
        t
    };
    let focus = |t: &mut Test, on: bool| {
        t.h.input_mut().focused = on;
        t.h.run_steps(2);
    };
    let notice = "client-extension-old-notice";
    let mut t = begin();
    // It stays even when another notice appears, and after 6 seconds
    t.h.state_mut().notify("保存しました");
    std::thread::sleep(std::time::Duration::from_millis(6100));
    t.h.run_steps(2);
    assert!(t.sees(notice));
    // "How to update" leads to the settings with the guidance open
    t.click("client-extension-how-to-update");
    assert!(t.dialog("settings-title") && t.sees_part("Claude Desktop を終了して"));
    t.h.key_press(Key::Escape);
    t.h.run_steps(3);
    assert!(t.sees(notice), "まだ更新していない");
    // Update in Claude Desktop and return to Lenpitsu
    focus(&mut t, false);
    *state.borrow_mut() = Status::Extension;
    focus(&mut t, true);
    assert!(!t.sees(notice));
    let mut t = begin();
    t.click("dialog-close");
    assert!(!t.sees(notice));
}

/// It can be asked with an extension of an earlier version too. The guidance for updating can be opened from
/// the card.
#[test]
fn an_old_extension_still_works() {
    let mut t = start(postword::sample_document(), "ja", Status::ExtensionOld, None);
    t.h.state_mut().tell_connections();
    t.h.run_steps(2);
    assert!(t.sees("client-extension-old-notice"));
    t.run(ids::PROOFREAD);
    t.click("proof-open-claude");
    assert!(t.sees("proof-old-extension") && t.h.state().ai().asked);
    t.click("client-extension-update");
    assert!(t.dialog("settings-title") && t.sees_part("Claude Desktop を終了して"));
    t.h.key_press(Key::Escape);
    t.h.run_steps(3);
    assert!(t.sees("proof-claude-send"), "頼んだ校正は、そのまま待つ");
    t.propose("claude-ai#1");
    assert!(!t.h.state().ai().asked);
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

/// The range is known before pressing, and if the selected part has no text, it does not silently become the
/// whole document.
#[test]
fn the_range_is_shown_before_asking() {
    let doc = common::paragraphs(&["あいうえおかきくけこ", ""]);
    let mut t = start(doc, "ja", Status::Registered, None);
    t.click("tab-review");
    let range = |s: &str| format!("範囲: {s}");
    assert!(t.h.query_by_label(&range("文書全体")).is_some());
    t.run(ids::PROOFREAD);
    t.click("proof-open-claude");
    assert!(t.sees_part("文書全体。") && !t.sees("proof-ask-all"));

    t.select((0, 2), (0, 5));
    assert!(t.h.query_by_label(&range("選んだ所 3 字")).is_some());
    t.run(ids::PROOFREAD);
    assert!(t.sees_part("選んだ所 3 字。") && t.sees("proof-ask-all"));
    // It can be dropped and the whole document asked about instead
    t.click("proof-ask-all");
    assert!(t.sees_part("文書全体。") && !t.sees("proof-ask-all"));
    let p = t.prompts();
    assert!(p.len() == 3 && p[1].contains("doc-1-s1") && !p[2].contains("doc-1-s"), "{p:?}");

    // A place without characters
    t.select((0, 10), (1, 0));
    let s = t.h.state().cmd_state(ids::PROOFREAD);
    assert_eq!((s.enabled, s.why), (false, Some("proof-selection-nothing")));
    assert!(t.h.state().cmd_state(ids::PROOFREAD_OPTIONS).enabled, "頼み方から文書全体は選べる");
    t.run(ids::PROOFREAD);
    assert_eq!(t.opened.borrow().len(), 3);
}

/// Opens the instructions window and chooses the preset `name`.
fn open_kind(t: &mut Test, name: &str) {
    if !t.dialog("proof-steps-title") {
        t.run(ids::PROOFREAD_OPTIONS);
        t.click("proof-steps-link");
    }
    t.h.get_by_role_and_label(Role::Tab, name).click_accesskit();
    t.h.run_steps(3);
}

fn chosen(t: &Test) -> String {
    t.h.query_all_by_role(Role::Tab).filter(|n| n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)).last().and_then(|n| n.accesskit_node().label()).unwrap_or_default()
}

fn name_box(t: &Test) -> String {
    t.h.get_by_role_and_label(Role::TextInput, &tr("proof-kind-name")).value().unwrap_or_default()
}

/// Replaces the contents of the name field.
fn write_name(t: &mut Test, name: &str) {
    t.h.get_by_role_and_label(Role::TextInput, &tr("proof-kind-name")).focus();
    t.h.run_steps(2);
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    t.h.run_steps(1);
    match name {
        "" => t.h.key_press(Key::Delete),
        _ => t.h.get_by_role_and_label(Role::TextInput, &tr("proof-kind-name")).type_text(name),
    }
    t.h.run_steps(3);
}

/// Adds text at the start of the field for what to look for.
fn write_check(t: &mut Test, text: &str) {
    t.h.get_by_role_and_label(Role::MultilineTextInput, &tr("proof-steps-checks")).focus();
    t.h.run_steps(2);
    t.h.key_press_modifiers(egui::Modifiers::CTRL, Key::Home);
    t.h.run_steps(1);
    t.h.get_by_role_and_label(Role::MultilineTextInput, &tr("proof-steps-checks")).type_text(text);
    t.h.run_steps(3);
}

fn save(t: &mut Test) {
    t.h.key_press_modifiers(egui::Modifiers::CTRL, Key::Enter);
    t.h.run_steps(3);
}

fn button_on(t: &Test, key: &str) -> bool {
    t.h.query_all_by_role_and_label(Role::Button, &tr(key)).last().is_some_and(|n| !n.accesskit_node().is_disabled())
}

/// See the instructions, make a copy and rewrite it, and use it for this document.
#[test]
fn a_copy_of_the_steps_can_be_edited_and_used() {
    let dir = folder("steps");
    let file = dir.join("settings.toml");
    let mut t = start(postword::sample_document(), "ja", Status::Registered, Some(&file));
    let raw = |t: &Test| guide(&t.h.state().ai().steps, false, false);
    let first = guide(&Steps::default(), false, false);
    t.run(ids::PROOFREAD_OPTIONS);
    t.click("proof-steps-link");
    assert!(t.dialog("proof-steps-title") && t.sees("proof-check-1") && t.sees("proof-fixed-1") && t.sees("proof-steps-translated"));
    assert!(t.sees("proof-kind-in-use") && t.sees("proof-kind-sample-note") && !t.sees("proof-kind-own") && !t.sees("proof-steps-edit"));
    assert!(!t.sees("proof-kind-use") && !t.sees("proof-kind-make-default"), "もうそうなっているものは出さない");
    // The text given to the AI is the same as the text in the answer of the tool
    t.click("proof-steps-raw");
    let shown = t.h.get_by_role_and_label(Role::MultilineTextInput, &tr("proof-steps-raw")).value();
    assert_eq!(shown.as_deref(), Some(first.as_str()));
    t.click("proof-steps-view");

    // Only looking does not change the preset in use. The arrows can choose too
    open_kind(&mut t, "手紙");
    assert!(t.sees("proof-check-8") && t.sees("proof-kind-use") && raw(&t) == first);
    t.h.get_by_role_and_label(Role::Tab, "手紙").focus();
    t.h.run_steps(2);
    t.h.key_press(Key::ArrowDown);
    t.h.run_steps(3);
    assert_eq!(chosen(&t), "小説");
    t.h.key_press(Key::ArrowUp);
    t.h.run_steps(3);
    assert_eq!(chosen(&t), "手紙");

    // Leaving without changes asks nothing and leaves nothing. After writing anything, even only the name, it
    // asks
    t.click("proof-kind-copy");
    assert_eq!(name_box(&t), "手紙の写し");
    t.h.key_press(Key::Escape);
    t.h.run_steps(3);
    assert!(t.dialog("proof-steps-title") && !t.sees("proof-kind-own"));
    t.click("proof-kind-copy");
    write_name(&mut t, "手紙");
    assert!(t.sees("proof-kind-name-used") && !button_on(&t, "proof-steps-save"));
    save(&mut t);
    assert!(t.dialog("proof-steps-edit-title"), "同じ名前では保存できない");
    write_name(&mut t, "");
    assert!(t.sees("proof-kind-name-empty") && !button_on(&t, "proof-steps-save"));
    t.h.key_press(Key::Escape);
    t.h.run_steps(3);
    assert!(t.sees("proof-steps-discard"));
    t.click("proof-steps-discard-no");
    assert!(t.dialog("proof-steps-edit-title") && !t.sees("proof-steps-discard"));

    // Only the written line is given in Japanese, and the other lines and the rules stay in English
    write_name(&mut t, "社内のお知らせ");
    write_check(&mut t, "敬語をそろえる\n");
    save(&mut t);
    assert!(t.dialog("proof-steps-title") && chosen(&t) == "社内のお知らせ" && t.sees("proof-steps-translated-edited"));
    assert!(raw(&t) == first && t.sees("proof-kind-own"), "書き換えただけでは使わない");
    t.click("proof-kind-use");
    assert!(t.sees("proof-kind-in-use"));
    let sent = raw(&t);
    assert!(sent.contains("敬語をそろえる") && !sent.contains(&tr("proof-check-1")), "{sent}");
    for c in CHECKS[..10].iter().chain(&HOWS[..3]) {
        assert!(sent.contains(c), "{c}");
    }

    // It appears in the field of how to proofread too, and the card gets the name
    t.h.key_press(Key::Escape);
    t.h.run_steps(3);
    assert_eq!(t.h.get_by_role_and_label(Role::ComboBox, &tr("proof-kind")).value().as_deref(), Some("社内のお知らせ"));
    t.click("proof-start");
    t.click("proof-open-claude");
    assert!(t.sees_part("文書全体。手順は「社内のお知らせ」。"));

    // It stays after a restart and after changing the language of the screen. Other documents keep the
    // default
    let doc = t.h.state().session().doc().clone();
    let mut u = start(doc, "en", Status::Registered, Some(&file));
    u.h.run_steps(2);
    assert_eq!(raw(&u), sent);
    let mut u = start(common::paragraphs(&["あ"]), "ja", Status::Registered, Some(&file));
    u.h.run_steps(2);
    assert_eq!(raw(&u), first);

    // It can be opened from the settings too. The first one in view is the preset used for this document
    t.h.state_mut().open_settings(SettingsTab::Proofread);
    t.h.run_steps(3);
    t.click("proof-steps-link");
    assert_eq!(chosen(&t), "社内のお知らせ");
}

/// Delete, restore the contents, and make it the default. "Undo" also restores the default and the records of
/// the documents.
#[test]
fn deleting_and_resetting_can_be_undone() {
    let dir = folder("undo");
    let file = dir.join("settings.toml");
    let mut t = start(postword::sample_document(), "ja", Status::Registered, Some(&file));
    let raw = |t: &Test| guide(&t.h.state().ai().steps, false, false);
    let first = guide(&Steps::default(), false, false);
    let kept = |file: &Path| Settings::load_from(file).proofread.kinds;
    for name in ["下読み", "社内"] {
        open_kind(&mut t, "標準");
        t.click("proof-kind-copy");
        write_name(&mut t, name);
        write_check(&mut t, "敬語をそろえる\n");
        save(&mut t);
    }
    open_kind(&mut t, "下読み");
    t.click("proof-kind-make-default");
    open_kind(&mut t, "社内");
    t.click("proof-kind-use");
    let (sent, all) = (raw(&t), kept(&file));
    assert!(sent.contains("敬語") && all.own.len() == 2 && all.documents.len() == 1);

    t.click("proof-kind-more");
    t.h.query_by_label("「標準」の内容に戻す").unwrap().click_accesskit();
    t.h.run_steps(4);
    assert!(raw(&t) == first && t.h.query_by_label("「標準」の内容に戻しました。").is_some());
    t.click("proof-steps-reset-undo");
    assert!(raw(&t) == sent && kept(&file) == all);

    // Deleting the preset in use makes the document follow the default. There is no next preset, so the one
    // before is shown
    t.click("proof-kind-more");
    t.click("proof-kind-delete");
    assert!(t.h.query_by_label("「社内」を消しました。").is_some() && chosen(&t) == "下読み");
    assert!(raw(&t) == sent && kept(&file).documents.is_empty(), "既定の「下読み」に従う");
    // "Undo" stays after other actions
    open_kind(&mut t, "小説");
    t.click("proof-steps-reset-undo");
    assert!(chosen(&t) == "社内" && kept(&file) == all);

    open_kind(&mut t, "下読み");
    t.click("proof-kind-more");
    t.click("proof-kind-delete");
    assert!(t.h.query_by_label("「下読み」を消しました。既定は「標準」になりました。").is_some() && chosen(&t) == "社内");
    // A preset that another window added in between is not lost by restoring
    let mut s = Settings::load_from(&file);
    let id = s.proofread.kinds.new_id();
    s.proofread.kinds.put(Own { id, name: "ほか".into(), base: Sample::Paper, steps: Sample::Paper.steps() });
    s.save_to(&file).unwrap();
    t.click("proof-steps-reset-undo");
    let now = kept(&file);
    assert_eq!((now.own.len(), now.usual, &now.documents), (3, all.usual, &all.documents));
    // After closing and opening again there is no "Undo", and the presets of other windows can be seen
    t.h.key_press(Key::Escape);
    t.h.run_steps(3);
    t.click("proof-steps-link");
    assert!(!t.sees("proof-steps-reset-undo") && t.h.query_by_role_and_label(Role::Tab, "ほか").is_some());
}

/// Presses "See more" until it turns into "Import". Returns the number of presses.
fn read_to_the_end(t: &mut Test) -> usize {
    let mut pushed = 0;
    while t.sees("proof-kind-import-more") {
        assert!(!t.sees("proof-kind-import-ok") && pushed < 20);
        t.click("proof-kind-import-more");
        t.h.run_steps(30);
        pushed += 1;
    }
    pushed
}

/// Export and import. Nothing goes in until it was shown to the end, and neither the preset in use nor the
/// default changes.
#[test]
fn steps_travel_in_a_file_and_are_shown_before_they_are_added() {
    let dir = folder("file");
    let (file, out) = (dir.join("settings.toml"), dir.join("商品案内.toml"));
    let mut t = start(postword::sample_document(), "ja", Status::Registered, Some(&file));
    open_kind(&mut t, "手紙");
    t.h.state_mut().export_proof_steps(&out);
    t.h.run_steps(3);
    assert!(t.h.query_by_label("「商品案内.toml」に書き出しました。").is_some());
    t.h.state_mut().export_proof_steps(&dir.join("ない/手紙.toml"));
    t.h.run_steps(3);
    assert!(t.sees("proof-kind-export-failed") && t.sees("proof-kind-export-again"));
    open_kind(&mut t, "標準");
    assert!(!t.sees("proof-kind-export-failed"));

    // It becomes the same preset on a screen in another language
    let mut u = start(postword::sample_document(), "en", Status::Registered, None);
    open_kind(&mut u, "Standard");
    u.h.state_mut().import_proof_steps(&out);
    u.h.run_steps(6);
    assert!(u.dialog("proof-kind-import-title") && name_box(&u) == "手紙" && u.sees("proof-check-8"));
    read_to_the_end(&mut u);
    u.click("proof-kind-import-ok");
    assert_eq!(chosen(&u), "手紙");
    let _ja = pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja"));

    // Long instructions cannot be imported without scrolling to the end. Invisible letters are dropped before
    // they are shown
    let checks: Vec<String> = (0..20).map(|i| format!("\"{i} 番目の\\u200b見る所{}\"", "。長い説明".repeat(30))).collect();
    std::fs::write(&out, format!("lenpitsu_proofreading = 1\nname = \"手紙\"\nchecks = [{}]\nhows = [\"直し方\"]", checks.join(","))).unwrap();
    t.h.state_mut().import_proof_steps(&out);
    t.h.run_steps(6);
    assert!(t.dialog("proof-kind-import-title") && name_box(&t) == "手紙 2" && t.sees("proof-kind-import-renamed"));
    assert!(t.sees("proof-kind-import-more") && !t.sees("proof-kind-import-ok") && t.sees_part("0 番目の見る所。"));
    assert!(read_to_the_end(&mut t) >= 2 && t.sees("proof-kind-import-ok"));
    assert!(Settings::load_from(&file).proofread.kinds.own.is_empty(), "押すまで入れない");
    t.click("proof-kind-import-ok");
    let kinds = Settings::load_from(&file).proofread.kinds;
    assert!(chosen(&t) == "手紙 2" && kinds.own.len() == 1 && kinds.documents.is_empty() && kinds.usual == Kind::default());
    assert!(t.h.query_by_label("「手紙 2」を読み込みました。").is_some());

    // Files that cannot be read
    for (text, want) in [("a = 1", "は、校正の手順のファイルではありません。"), ("lenpitsu_proofreading = 9", "は、もっと新しい連筆で書き出したものです。連筆を更新してから読み込んでください。")] {
        std::fs::write(&out, text).unwrap();
        t.h.state_mut().import_proof_steps(&out);
        t.h.run_steps(3);
        assert!(t.dialog("proof-steps-title") && t.sees_part(&format!("「商品案内.toml」{want}")), "{text}");
    }
    t.h.state_mut().import_proof_steps(&dir.join("x.toml"));
    t.h.run_steps(3);
    assert!(t.sees_part("「x.toml」を読めませんでした。"));

    // If it is full, refuses before opening
    let mut s = Settings::load_from(&file);
    while !s.proofread.kinds.full() {
        let o = Own { id: s.proofread.kinds.new_id(), name: String::new(), base: Sample::Paper, steps: Steps::default() };
        s.proofread.kinds.put(o);
    }
    s.save_to(&file).unwrap();
    let mut t = start(postword::sample_document(), "ja", Status::Registered, Some(&file));
    open_kind(&mut t, "手紙");
    for key in ["proof-kind-copy", "proof-kind-import"] {
        t.click(key);
        assert!(t.dialog("proof-steps-title") && t.sees_part("自分の型は 50 個までです。"), "{key}");
        open_kind(&mut t, "標準");
    }
}

/// Instructions rewritten in an earlier version stay the default, as "Rewritten instructions".
#[test]
fn steps_edited_in_an_earlier_version_stay_in_use() {
    let file = folder("old").join("settings.toml");
    std::fs::write(&file, "[proofread]\nset = 0\n[[proofread.sets]]\nchecks = [1, \"敬語をそろえる\"]\nhows = [1]\n").unwrap();
    let mut t = start(postword::sample_document(), "ja", Status::Registered, Some(&file));
    t.h.run_steps(2);
    let sent = guide(&t.h.state().ai().steps, false, false);
    assert!(sent.contains("敬語をそろえる"));
    open_kind(&mut t, "書き換えた手順");
    assert!(t.sees("proof-kind-in-use") && t.sees("proof-kind-default"));
    t.click("proof-steps-edit");
    assert_eq!(name_box(&t), "書き換えた手順");
    write_name(&mut t, "いつもの");
    save(&mut t);
    assert!(chosen(&t) == "いつもの" && guide(&t.h.state().ai().steps, false, false) == sent);
}

/// In a narrow window the list turns into a field to choose from, and in a low window the buttons and the
/// contents can be used.
#[test]
fn the_steps_window_fits_a_small_screen() {
    for (lang, scale) in [("ja", 1.0), ("en", 1.0), ("zh-Hans", 1.0), ("ja", 1.5), ("en", 1.5)] {
        let mut t = start(postword::sample_document(), lang, Status::Registered, None);
        t.h.set_size(egui::vec2(640.0 / scale, 400.0 / scale));
        t.h.run_steps(3);
        t.run(ids::PROOFREAD_OPTIONS);
        t.click("proof-steps-link");
        assert!(t.dialog("proof-steps-title") && t.h.query_by_role_and_label(Role::Tab, &tr("proof-kind-letter")).is_none());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0 / scale, 400.0 / scale));
        let seen = |t: &Test, role, key: &str| {
            let r = t.h.query_all_by_role_and_label(role, &tr(key)).last().unwrap_or_else(|| panic!("{key}")).rect();
            assert!(screen.contains_rect(r), "{lang} {scale} {key}: {r:?}");
        };
        seen(&t, Role::ComboBox, "proof-kind");
        seen(&t, Role::Button, "dialog-close");
        if scale == 1.0 {
            for key in ["proof-kind-copy", "proof-kind-more"] {
                seen(&t, Role::Button, key);
            }
        }
        t.click("proof-kind-more");
        seen(&t, Role::Button, "proof-kind-export");
    }
}

/// The selected range points to the same text after corrections are accepted. Footnote numbers are not in the
/// character count.
#[test]
fn the_selection_follows_accepted_corrections() {
    let doc = common::paragraphs(&["昨日は本屋へ行く事がにした。そのあと", "後ろ"]);
    let mut t = start(doc, "ja", Status::Registered, None);
    for backward in [false, true] {
        let (a, z) = ((0, 2), (0, 14));
        if backward { t.select(z, a) } else { t.select(a, z) };
        let fix = |t: &mut Test, to: &str| {
            let (session, ai) = t.h.state_mut().session_and_ai();
            let (id, rev) = (session.doc().blocks()[0].id.clone(), session.doc().rev());
            let r = ai.queue.propose(session, ai.policy, DeleteGuard::default(), "c", rev, vec![Edit::block(id, EditKind::Replace, to)], "", "", 0).unwrap();
            t.h.state_mut().ai_action(postword::ai::PanelAction::Accept(r.id().into(), None));
            t.h.run_steps(2);
        };
        fix(&mut t, "昨日は本屋へ行く事にした。そのあと");
        let ends = |t: &Test| {
            let s = t.h.state().canvas().selection().clone();
            (s.anchor.offset.min(s.focus.offset), s.anchor.offset.max(s.focus.offset), s.anchor.offset > s.focus.offset)
        };
        assert_eq!(ends(&t), (2, 13, backward));
        // Characters added at the end of the range are included
        fix(&mut t, "昨日は本屋へ行く事にした。！そのあと");
        assert_eq!(ends(&t), (2, 14, backward));
        // Undo and redo also keep it on the same text
        for (c, end) in [(ids::UNDO, 13), (ids::UNDO, 14), (ids::REDO, 13), (ids::REDO, 14)] {
            let ctx = t.h.ctx.clone();
            t.h.state_mut().run(c, &ctx);
            t.h.run_steps(2);
            assert_eq!(ends(&t), (2, end, backward));
        }
        fix(&mut t, "昨日は本屋へ行く事がにした。そのあと");
    }
}

/// The card waiting for sending disappears when corrections arrive from Claude Desktop, whatever name it
/// gives.
#[test]
fn the_card_goes_away_for_every_claude_name() {
    for client in ["claude-ai#1", "local-agent-mode-Lenpitsu#2"] {
        let mut t = start(postword::sample_document(), "ja", Status::Registered, None);
        t.run(ids::PROOFREAD);
        t.click("proof-open-claude");
        assert!(t.sees("proof-claude-send"), "{client}");
        t.propose(client);
        assert!(!t.sees("proof-claude-send"), "{client}");
    }
}

/// Even in a small window, the field reached with Tab is visible.
#[test]
fn a_field_reached_by_tab_is_shown() {
    let mut t = start(postword::sample_document(), "ja", Status::Registered, None);
    t.h.set_size(egui::vec2(700.0, 420.0));
    t.run(ids::PROOFREAD_OPTIONS);
    t.click("proof-steps-link");
    t.click("proof-kind-copy");
    let field = |t: &Test, key: &str| t.h.get_by_role_and_label(Role::MultilineTextInput, &tr(key)).rect();
    let before = field(&t, "proof-steps-how").top();
    for _ in ["見る所", "直し方"] {
        t.h.key_press(Key::Tab);
        t.h.run_steps(30);
    }
    let after = field(&t, "proof-steps-how").top();
    assert!(before > 330.0 && after < 330.0, "{before} {after}");
}

/// Divides a text of `chars` characters into paragraphs of ordinary length.
fn text(chars: usize) -> Vec<String> {
    (0..chars).step_by(500).map(|i| "あ".repeat(500.min(chars - i))).collect()
}

/// Two chapters with text, and a chapter with only a heading (`last`). `chars` is the total of the text to
/// proofread.
fn book(chars: usize, last: &str) -> Document {
    let heads = ["第一章 春", "第二章 夏", last];
    let taken = heads.iter().map(|h| h.chars().count()).sum::<usize>() + 200;
    let kinds = [BlockKind::Paragraph, BlockKind::Heading(1)];
    let (a, b) = ("あ".repeat(200), text(chars - taken));
    let mut lines = vec![(1, heads[0]), (0, &a), (1, heads[1])];
    lines.extend(b.iter().map(|s| (0, s.as_str())));
    lines.extend([(1, heads[2]), (0, "")]);
    let mut make = Document::with_id_gen(IdGen::fixed(3));
    let blocks = lines.iter().map(|(k, s)| make.new_block(BlockAttrs::new(kinds[*k]), s)).collect();
    Document::from_blocks(blocks, IdGen::fixed(4)).unwrap()
}

/// In a large document, asks whether only this chapter or the whole document.
#[test]
fn a_large_document_asks_what_to_proofread() {
    // One character below the limit it does not ask
    let mut t = start(book(LARGE_CHARS - 1, ""), "ja", Status::Registered, None);
    t.run(ids::PROOFREAD);
    assert!(t.dialog("proof-pick-title") && !t.dialog("proof-choose"));
    // It does not ask in a document without headings either
    let mut t = start(common::paragraphs(&text(LARGE_CHARS).iter().map(String::as_str).collect::<Vec<_>>()), "ja", Status::Registered, None);
    t.run(ids::PROOFREAD);
    assert!(t.dialog("proof-pick-title") && !t.dialog("proof-choose"));

    let mut t = start(book(LARGE_CHARS, "第三章 秋"), "ja", Status::Registered, None);
    t.click("tab-review");
    assert!(t.h.query_by_label("範囲: 押して選ぶ").is_some());
    // After cancelling, nothing remains
    t.run(ids::PROOFREAD);
    assert!(t.dialog("proof-choose") && !t.dialog("proof-pick-title"));
    t.h.key_press(Key::Escape);
    t.h.run_steps(4);
    assert!(!t.dialog("proof-choose") && !t.dialog("proof-pick-title") && t.opened.borrow().is_empty());
    // Enter chooses only this chapter
    t.select((1, 3), (1, 3));
    t.run(ids::PROOFREAD);
    assert!(t.sees_part("この章だけ、第一章 春、約 200 字") && t.sees_part("文書全体、約 20,000 字") && t.sees("proof-choose-chapter-note"));
    t.h.key_press(Key::Enter);
    t.h.run_steps(4);
    t.click("proof-open-claude");
    assert!(t.sees_part("「第一章 春」。") && t.prompts()[0].contains("doc-1-s1"), "{:?}", t.prompts());
    // When the whole document is asked for from the card, it does not ask again
    t.click("proof-ask-all");
    assert!(!t.dialog("proof-choose") && t.sees_part("文書全体。") && !t.prompts()[1].contains("doc-1-s"));
    // The down arrow goes to the whole document
    t.run(ids::PROOFREAD);
    t.h.key_press(Key::ArrowDown);
    t.h.run_steps(3);
    t.h.key_press(Key::Enter);
    t.h.run_steps(4);
    assert!(!t.dialog("proof-choose") && t.prompts().len() == 3 && !t.prompts()[2].contains("doc-1-s"), "{:?}", t.prompts());
    // If text is selected, it does not ask
    t.select((1, 0), (1, 5));
    t.run(ids::PROOFREAD);
    assert!(!t.dialog("proof-choose") && t.sees_part("選んだ所 5 字。"));
    // When started after deciding in "How to proofread", it does not ask either
    t.select((1, 0), (1, 0));
    t.click("cmd-review-proofread_options");
    t.click("proof-range-all");
    t.click("proof-start");
    assert!(!t.dialog("proof-choose") && t.prompts().len() == 5);
}

/// A chapter without text to proofread cannot be chosen, and it does not silently become the whole document.
#[test]
fn an_empty_chapter_cannot_be_chosen() {
    let mut t = start(book(LARGE_CHARS, ""), "ja", Status::Registered, None);
    let last = t.h.state().session().doc().blocks().len() - 1;
    t.select((last, 0), (last, 0));
    t.run(ids::PROOFREAD);
    assert!(t.sees_part("この章だけ、（題のない見出し）、0 字") && t.sees("proof-choose-chapter-empty"));
    t.h.key_press(Key::Enter);
    t.h.run_steps(4);
    t.click("proof-open-claude");
    assert!(t.sees_part("文書全体。"));
}
