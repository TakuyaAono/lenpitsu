//! The form of "Ask AI to proofread" in which Lenpitsu asks ChatGPT. The other side is a fake, and it
//! connects nowhere.

mod common;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::clients::{Panel, Status, built_in};
use postword::settings::{Helper, Settings};
use postword::{App, SettingsTab};
use ask_assistant::{AskError, Asker, Cancel, Model, Page, Question, SignIn, Waiting};
use pw_core::{AiPolicy, CommandId, DeleteGuard, Edit, EditKind, ids};
use pw_i18n::tr;
use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Document, IdGen, Transaction};

#[derive(Default)]
struct World {
    account: Option<String>,
    asked: Vec<Question>,
    models: Vec<Option<String>>,
    /// Returned from the start. When they run out, an answer that corrects every "誤り" to "直し".
    answers: VecDeque<Result<String, AskError>>,
    sign_in: VecDeque<AskError>,
    sign_ins: usize,
    /// While true, it keeps the caller waiting without an answer.
    hold: bool,
    cancelled: usize,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<World>>);

impl Fake {
    fn world<T>(&self, f: impl FnOnce(&mut World) -> T) -> T {
        f(&mut self.0.lock().unwrap())
    }
}

impl Asker for Fake {
    fn sends_to(&self) -> ask_assistant::SendsTo {
        ask_assistant::SendsTo::Service("OpenAI")
    }

    fn models(&self, _: &Cancel) -> Result<Vec<Model>, AskError> {
        Ok(vec![Model { id: "one".into(), name: "ひとつめ".into() }])
    }

    fn ask(&self, q: &Question, model: Option<&str>, cancel: &Cancel) -> Result<String, AskError> {
        self.world(|w| {
            w.asked.push(q.clone());
            w.models.push(model.map(str::to_string));
        });
        while self.world(|w| w.hold) {
            if !cancel.sleep(Duration::from_millis(2)) {
                self.world(|w| w.cancelled += 1);
                return Err(AskError::Cancelled);
            }
        }
        self.world(|w| w.answers.pop_front()).unwrap_or_else(|| Ok(answer(&q.user)))
    }
}

impl SignIn for Fake {
    fn account(&self) -> Option<String> {
        self.world(|w| w.account.clone())
    }

    fn sign_in(&self) -> Result<Box<dyn Waiting>, AskError> {
        self.world(|w| w.sign_ins += 1);
        Ok(Box::new(self.clone()))
    }

    fn sign_out(&self) -> std::io::Result<()> {
        self.world(|w| w.account = None);
        Ok(())
    }
}

impl Waiting for Fake {
    fn url(&self) -> &str {
        "https://example.test/login"
    }

    fn finish(self: Box<Self>, _: &Page, _: &mut dyn FnMut(&str), cancel: &Cancel) -> Result<(), AskError> {
        while self.world(|w| w.hold) {
            if !cancel.sleep(Duration::from_millis(2)) {
                return Err(AskError::Cancelled);
            }
        }
        self.world(|w| match w.sign_in.pop_front() {
            Some(e) => Err(e),
            None => {
                w.account = Some("a@example.test".into());
                Ok(())
            }
        })
    }
}

/// An answer that corrects every "誤り" in the numbered paragraphs.
fn answer(user: &str) -> String {
    let fixes: Vec<String> = user
        .lines()
        .filter_map(|l| l.strip_prefix('[')?.split_once("] "))
        .filter(|(_, t)| t.contains("誤り"))
        .map(|(n, _)| format!(r#"{{"paragraph":{n},"before":"誤り","after":"直し","reason":"誤字"}}"#))
        .collect();
    format!(r#"{{"fixes":[{}]}}"#, fixes.join(","))
}

fn doc(paras: &[&str]) -> Document {
    let make = |(i, s): (usize, &&str)| Block::new(BlockId::new(format!("p{i}")).unwrap(), BlockAttrs::new(BlockKind::Paragraph), s);
    let mut d = Document::from_blocks(paras.iter().enumerate().map(make).collect(), IdGen::fixed(1)).unwrap();
    d.meta.title = "秘密の題名".into();
    d
}

/// A document that is asked for in `n` parts. Each part has one "誤り".
fn long(n: usize) -> Document {
    let paras: Vec<String> = (0..n).map(|i| format!("{i}誤り{}", "あ".repeat(2900))).collect();
    doc(&paras.iter().map(String::as_str).collect::<Vec<_>>())
}

struct Test {
    h: Harness<'static, App>,
    ai: Fake,
}

/// `signed_in` is whether the login is done.
fn start(doc: Document, signed_in: bool, settings: Option<PathBuf>) -> Test {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let ai = Fake::default();
    if signed_in {
        ai.world(|w| w.account = Some("a@example.test".into()));
    }
    let mut app = App::new(doc, None);
    app.set_autosave_root(None);
    app.set_settings_path(settings);
    app.set_clients(Panel::sample_from(|| built_in().into_iter().map(|d| (d, Status::NotInstalled)).collect(), None).0);
    app.set_link_opener(Box::new(|_| panic!("Claude は開かない")));
    app.set_chatgpt(Arc::new(ai.clone()));
    Test { h: common::show(app, (1280.0, 800.0), 0.25, 2), ai }
}

impl Test {
    fn run(&mut self, id: CommandId) {
        let ctx = self.h.ctx.clone();
        self.h.state_mut().run(id, &ctx);
        self.h.run_steps(3);
    }

    fn click(&mut self, text: &str) {
        self.h.query_all_by_label(text).last().unwrap_or_else(|| panic!("{text} がない")).click_accesskit();
        self.h.run_steps(3);
    }

    fn press(&mut self, key: &str) {
        self.click(&tr(key));
    }

    fn sees(&self, text: &str) -> bool {
        self.h.query_all_by_label_contains(text).next().is_some()
    }

    fn wait(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(self) {
            assert!(Instant::now() < end, "時間切れ: {what}");
            self.h.run_steps(1);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.h.run_steps(2);
    }

    fn wait_for(&mut self, text: &str) {
        self.wait(text, |t| t.sees(text));
    }

    /// Chooses ChatGPT and starts the first proofreading.
    fn first(&mut self) {
        self.run(ids::PROOFREAD);
        self.click("ChatGPT（試験中）");
        self.press("proof-start");
    }

    fn asked(&self) -> usize {
        self.ai.world(|w| w.asked.len())
    }

    fn pending(&self) -> usize {
        self.h.state().ai().queue.pending_count()
    }

    fn text(&self) -> String {
        self.h.state().session().doc().plain_text()
    }
}

fn settings(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lenpitsu-proof-run-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("settings.toml")
}

/// Nothing is sent until the user has chosen, seen the guide and logged in. If stopped, nothing is
/// remembered; if the user goes on, the proofreading starts.
#[test]
fn nothing_is_sent_before_consent_and_sign_in() {
    let file = settings("consent");
    let mut t = start(doc(&["ここに誤りがある。"]), false, Some(file.clone()));
    t.run(ids::PROOFREAD);
    assert!(t.sees(&tr("proof-note-choose")));
    t.click("ChatGPT（試験中）");
    assert!(t.sees(&tr("proof-to-openai")) && t.sees(&tr("proof-not-sent-list")));
    t.press("proof-continue-chatgpt");
    assert!(t.sees(&tr("training-chatgpt-note")));
    t.press("confirm-cancel");
    assert_eq!((t.asked(), t.ai.world(|w| w.sign_ins)), (0, 0));
    assert_eq!(Settings::load_from(&file).proofread, Default::default());
    // The window for choosing is still there
    t.ai.world(|w| w.hold = true);
    t.press("proof-continue-chatgpt");
    t.press("training-sign-in");
    t.wait("ログインの始まり", |t| t.ai.world(|w| w.sign_ins) == 1);
    assert!(t.sees(&tr("proof-login-wait")));
    assert_eq!(t.asked(), 0);
    t.ai.world(|w| w.hold = false);
    t.wait("提案", |t| t.pending() == 1);
    assert!(t.sees("1 件") && t.text().contains("誤り"), "承認するまで本文は変わらない");
    assert_eq!(Settings::load_from(&file).proofread.agreed, [Helper::ChatGpt]);
    // The title and the file name are not sent
    let q = t.ai.world(|w| w.asked[0].clone());
    assert!(!q.user.contains("秘密") && !q.system.contains("秘密") && q.user.contains("ここに誤りがある"));
    // From the next time it starts without asking
    t.press("dialog-close");
    let mut t = start(doc(&["誤り"]), true, Some(file));
    t.run(ids::PROOFREAD);
    t.wait("提案", |t| t.pending() == 1);
}

/// Paragraphs with a proposal waiting for approval, and those that must not be rewritten, are not sent.
#[test]
fn some_paragraphs_are_not_sent() {
    let mut d = doc(&["一の誤り", "二の誤り", "三の誤り"]);
    let id = d.blocks()[2].id.clone();
    let op = d.set_attrs_op(&id, BlockAttrs { protected: true, ..d.blocks()[2].attrs.clone() }).unwrap();
    d.apply(Transaction { ops: vec![op], ..Transaction::user() }).unwrap();
    let mut t = start(d, true, None);
    let (session, ai) = t.h.state_mut().session_and_ai();
    let (id, rev) = (session.doc().blocks()[0].id.clone(), session.doc().rev());
    ai.queue.propose(session, ai.policy, DeleteGuard::default(), "c", rev, vec![Edit::block(id, EditKind::Replace, "別")], "", "", 0).unwrap();
    t.first();
    t.wait("提案", |t| t.pending() == 2);
    let q = t.ai.world(|w| w.asked[0].user.clone());
    assert!(q.contains("] 二の誤り") && !q.contains("] 一の") && !q.contains("三の"), "{q}");
}

/// In a document where changes go in directly, they go into the text at once. In a paragraph that a person
/// rewrote during the proofreading, the person's text stays.
#[test]
fn auto_documents_and_edits_while_waiting() {
    let mut t = start(doc(&["一の誤り", "二の誤り"]), true, None);
    t.h.state_mut().ai_mut().policy = AiPolicy::Auto;
    t.ai.world(|w| w.hold = true);
    t.first();
    t.wait("依頼", |t| t.asked() == 1);
    let (session, _) = t.h.state_mut().session_and_ai();
    let op = session.doc().insert_text_op(&session.doc().blocks()[1].id.clone(), 0, "人", &[]);
    session.commit(Transaction { ops: vec![op], ..Transaction::user() }, pw_model::Coalesce::Never, 0).unwrap();
    t.ai.world(|w| w.hold = false);
    t.wait("直し", |t| t.text().contains("一の直し"));
    assert!(t.text().contains("人二の誤り"));
    assert!(t.sees(&pw_i18n::t!("proof-changed", count = 1)));
}

/// Pressing again does not start another one. Stopping cuts the connection, and going on asks only for the
/// rest.
#[test]
fn stop_and_go_on() {
    let mut t = start(long(3), true, None);
    t.first();
    t.wait("提案", |t| t.pending() == 3);
    assert_eq!(t.asked(), 3);

    let mut t = start(long(3), true, None);
    t.ai.world(|w| w.hold = true);
    t.first();
    t.wait("依頼", |t| t.asked() == 1);
    assert!(t.sees("0 / 3"));
    t.run(ids::PROOFREAD);
    assert_eq!(t.asked(), 1);
    t.press("confirm-cancel");
    t.wait("中止", |t| t.ai.world(|w| w.cancelled) == 1);
    assert!(t.sees(&tr("proof-stopped")));
    t.ai.world(|w| w.hold = false);
    t.press("proof-resume");
    t.wait("提案", |t| t.pending() == 3);
    assert_eq!(t.asked(), 4);
}

/// An answer that cannot be read is asked for once more. If only some parts fail, the others are used, and
/// only the rest can be asked for.
#[test]
fn a_part_can_fail() {
    let bad = || Ok("すみません".to_string());
    let mut t = start(long(3), true, None);
    t.ai.world(|w| w.answers = [Ok(r#"{"fixes":[]}"#.into()), bad(), bad()].into());
    t.first();
    t.wait_for(&pw_i18n::t!("proof-partial", total = 3, failed = 1));
    assert_eq!((t.asked(), t.pending()), (4, 1));
    t.press("proof-rest");
    t.wait("提案", |t| t.pending() == 2);
    assert_eq!(t.asked(), 5);

    // If the very first cannot be read, the user is asked to choose a model
    let mut t = start(long(2), true, None);
    t.ai.world(|w| w.answers = [bad(), bad()].into());
    t.first();
    t.wait_for(&tr("proof-err-answer"));
    t.press("proof-choose-model");
    assert!(t.h.query_all_by_role_and_label(Role::Dialog, &tr("settings-title")).next().is_some());

    // A part with too long an answer is asked for in two halves
    let mut t = start(doc(&["一の誤り", "二の誤り"]), true, None);
    t.ai.world(|w| w.answers = [Err(AskError::TooLong)].into());
    t.first();
    t.wait("提案", |t| t.pending() == 2);
    assert_eq!(t.asked(), 3);
}

/// For each failure, shows what happened and what to do next. When it is fixed, goes on from the rest.
#[test]
fn failures_say_what_to_do() {
    for (e, title, button) in [
        (AskError::Limit, "proof-err-limit", "proof-usage"),
        (AskError::Plan, "proof-err-plan", "proof-other-ai"),
        (AskError::Scope, "proof-err-scope", "proof-allow"),
        (AskError::Session, "proof-err-session", "proof-login"),
        (AskError::Offline("x".into()), "proof-err-offline", "proof-retry"),
        (AskError::NoModel, "proof-err-no-model", "proof-retry"),
        (AskError::Other("x".into()), "proof-err-other", "proof-retry"),
    ] {
        let mut t = start(long(2), true, None);
        t.ai.world(|w| w.answers = [Ok(r#"{"fixes":[]}"#.into()), Err(e.clone())].into());
        t.first();
        t.wait_for(&tr(title));
        assert!(t.sees(&tr(button)), "{title}");
        match e {
            AskError::Limit => {}
            AskError::Plan => {
                t.press(button);
                assert!(t.sees(&tr("proof-pick-title")));
            }
            _ => {
                if matches!(e, AskError::Session | AskError::Scope) {
                    t.ai.world(|w| w.account = None);
                }
                t.press(button);
                t.wait("提案", |t| t.pending() == 1);
                assert_eq!(t.asked(), 3, "{title}");
            }
        }
    }
    // Declined the login
    let mut t = start(doc(&["誤り"]), false, None);
    t.ai.world(|w| w.sign_in = [AskError::Declined].into());
    t.run(ids::PROOFREAD);
    t.click("ChatGPT（試験中）");
    t.press("proof-continue-chatgpt");
    t.press("training-sign-in");
    t.wait_for(&tr("proof-err-declined"));
    t.press("proof-open-again");
    t.wait("提案", |t| t.pending() == 1);
}

/// However broken the answer is, and if it fails or is stopped partway, not a single letter of the document
/// changes until it is approved.
#[test]
fn nothing_changes_the_document_until_accepted() {
    let fixes = |s: &str| Ok(format!(r#"{{"fixes":[{s}]}}"#));
    let replies: Vec<Result<String, AskError>> = vec![
        fixes(r#"{"paragraph":1,"before":"誤り","after":"直し","reason":"x"}"#),
        fixes(r#"{"paragraph":1,"before":"一の誤り","after":"","reason":"x"}"#),
        fixes(r#"{"paragraph":99,"before":"誤り","after":"直し","reason":"x"},{"paragraph":-1,"before":"","after":"足す","reason":""}"#),
        fixes(r#"{"paragraph":2,"before":"ない文","after":"直し","reason":"x"}"#),
        fixes(r#"{"paragraph":1,"before":"誤り","after":"改\n行\u0000","reason":"x"},{"paragraph":1,"before":"の誤り","after":"重なる","reason":"x"}"#),
        Ok(r#"{"fixes":[{"paragraph":1,"before":"誤"#.into()),
        Ok(String::new()),
        Ok("[".repeat(20_000)),
        Err(AskError::Limit),
        Err(AskError::Session),
        Err(AskError::Offline("x".into())),
        Err(AskError::Other("x".into())),
    ];
    let paras = ["一の誤り", "二の誤り", "そのままの文"];
    for reply in replies {
        let mut t = start(doc(&paras), true, None);
        let before = format!("{:?}", t.h.state().session().doc());
        t.ai.world(|w| w.answers = [reply.clone(), reply.clone()].into());
        t.first();
        t.wait("終わり", |t| t.sees(&tr("proof-beta-card")));
        assert!(format!("{:?}", t.h.state().session().doc()) == before, "{reply:?}");
    }
    // While asking, and after stopping
    let mut t = start(long(2), true, None);
    let before = format!("{:?}", t.h.state().session().doc());
    t.ai.world(|w| w.hold = true);
    t.first();
    t.press("confirm-cancel");
    t.wait_for(&tr("proof-stopped"));
    assert!(format!("{:?}", t.h.state().session().doc()) == before);
    // When approved, only that correction goes in
    let mut t = start(doc(&paras), true, None);
    t.ai.world(|w| w.answers = [fixes(r#"{"paragraph":1,"before":"誤り","after":"直し","reason":"x"}"#)].into());
    t.first();
    t.wait("提案", |t| t.pending() == 1);
    t.run(ids::ACCEPT);
    assert_eq!(t.text(), "一の直し\n二の誤り\nそのままの文");
}

/// Closing the document stops it silently. If it was made read-only, the rest is not asked for.
#[test]
fn leaving_or_read_only_stops_it() {
    let mut t = start(long(2), true, None);
    t.ai.world(|w| w.hold = true);
    t.first();
    t.wait("依頼", |t| t.asked() == 1);
    t.h.state_mut().replace_document(doc(&["次の誤り"]), None);
    t.wait("中止", |t| t.ai.world(|w| w.cancelled) == 1);
    assert!(!t.sees(&tr("proof-running")));
    assert_eq!((t.asked(), t.pending()), (1, 0));

    let mut t = start(long(2), true, None);
    t.ai.world(|w| w.hold = true);
    t.first();
    t.wait("依頼", |t| t.asked() == 1);
    t.h.state_mut().ai_mut().policy = AiPolicy::ReadOnly;
    t.ai.world(|w| w.hold = false);
    t.wait_for(&tr("proof-stopped"));
    assert_eq!((t.asked(), t.pending()), (1, 0));
}

/// A very long document is asked about once before it is sent.
#[test]
fn a_very_long_document_is_confirmed() {
    let mut t = start(long(18), true, None);
    t.first();
    assert_eq!(t.asked(), 0);
    t.press("proof-long-start");
    t.wait("提案", |t| t.pending() > 0);
}

/// In a long document with chapters, choose only the chapter or the whole document. With only the chapter,
/// the other chapters are not sent. After choosing the whole document, it does not ask again even if it is
/// long.
#[test]
fn a_chapter_or_all_of_a_long_document() {
    let book = || {
        let mut d = long(18);
        let mut make = Document::with_id_gen(IdGen::fixed(9));
        let head = |make: &mut Document, s: &str| make.new_block(BlockAttrs::new(BlockKind::Heading(1)), s);
        let mut blocks = d.blocks().to_vec();
        blocks.insert(1, head(&mut make, "二章"));
        blocks.insert(0, head(&mut make, "一章"));
        d = Document::from_blocks(blocks, IdGen::fixed(1)).unwrap();
        d
    };
    let mut t = start(book(), true, None);
    t.run(ids::PROOFREAD);
    t.h.key_press(egui::Key::Enter);
    t.h.run_steps(4);
    t.click("ChatGPT（試験中）");
    t.press("proof-start");
    t.wait_for("「一章」を校正しました。");
    // One paragraph on each side is passed for reading only
    assert_eq!((t.asked(), t.pending()), (1, 1));
    assert!(t.ai.world(|w| w.asked.iter().all(|q| !q.user.contains("1誤り"))));

    let mut t = start(book(), true, None);
    t.ai.world(|w| w.hold = true);
    t.run(ids::PROOFREAD);
    t.h.key_press(egui::Key::ArrowDown);
    t.h.run_steps(3);
    t.h.key_press(egui::Key::Enter);
    t.h.run_steps(4);
    t.click("ChatGPT（試験中）");
    t.press("proof-start");
    t.wait("依頼", |t| t.asked() == 1);
    assert!(!t.sees(&tr("proof-long-note")));
    // If pressed while asking, the window for choosing is not shown, and the proofreading in progress is not
    // stopped
    t.run(ids::PROOFREAD);
    assert!(!t.sees(&tr("proof-choose")) && t.sees(&tr("proof-running")) && t.ai.world(|w| w.cancelled) == 0);
}

/// Login, model and logout in the settings.
#[test]
fn settings_sign_in_choose_a_model_and_sign_out() {
    let file = settings("model");
    let mut t = start(doc(&["誤り"]), false, Some(file.clone()));
    t.h.state_mut().open_settings(SettingsTab::Proofread);
    t.h.run_steps(3);
    t.press("proof-login");
    t.press("training-sign-in");
    t.wait_for("a@example.test");
    assert_eq!(t.asked(), 0);
    t.wait("モデル", |t| t.h.query_all_by_role(Role::ComboBox).next().is_some());
    t.h.run_steps(5);
    t.h.query_all_by_role(Role::ComboBox).last().unwrap().click_accesskit();
    t.h.run_steps(3);
    t.click("ひとつめ");
    assert_eq!(Settings::load_from(&file).proofread.model.as_deref(), Some("one"));
    t.press("proof-sign-out");
    assert!(t.sees(&tr("proof-signed-out")) && !t.sees("a@example.test"));
    assert!(t.h.root().children_recursive().all(|n| n.accesskit_node().label().is_none_or(|l| !l.contains("proof-"))), "文の抜けがない");
}
