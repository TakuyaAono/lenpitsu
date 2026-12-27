//! The notice of a new version. Connects neither to the real GitHub nor to a real browser.
#![cfg(windows)]

mod common;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use egui::{Event, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::clients::{Panel, Status, def};
use postword::fetch::FetchError;
use postword::settings::Settings;
use postword::update::{DAY, GUARD_MARK, LIST};
use postword::{App, SettingsTab};
use pw_core::ids;
use pw_i18n::{t, tr};
use pw_model::{Document, Position, Selection};

const NOW: &str = "2026.12.27.04";
const NEW: &str = "2026.12.28.01";
type Reply = Arc<Mutex<Result<Vec<u8>, FetchError>>>;

thread_local! {
    /// The time that was moved forward (separate for each test thread).
    static CLOCK: AtomicU64 = const { AtomicU64::new(1_798_300_000) };
}

fn pass(secs: u64) {
    CLOCK.with(|c| c.fetch_add(secs, Ordering::Relaxed));
}

fn list(versions: &[(&str, bool)]) -> Vec<u8> {
    let one = |(v, guard): &(&str, bool)| {
        let body = if *guard { format!("説明 https://example.com/\n{GUARD_MARK}\n") } else { "説明".into() };
        serde_json::json!({ "tag_name": format!("v{v}"), "draft": false, "prerelease": true, "html_url": "https://example.com/", "body": body,
            "assets": [{ "name": format!("Lenpitsu-{v}-windows-x64.zip"), "browser_download_url": "https://example.com/x.zip" }] })
    };
    serde_json::Value::from(versions.iter().map(one).collect::<Vec<_>>()).to_string().into_bytes()
}

struct Test {
    h: Harness<'static, App>,
    asked: Arc<Mutex<Vec<String>>>,
    opened: Rc<RefCell<Vec<String>>>,
    reply: Reply,
}

struct Start {
    doc: Document,
    settings: Option<PathBuf>,
    reply: Result<Vec<u8>, FetchError>,
    claude: Status,
    size: (f32, f32),
}

impl Default for Start {
    fn default() -> Self {
        Self { doc: long(), settings: None, reply: Ok(list(&[(NEW, false)])), claude: Status::Registered, size: (1280.0, 800.0) }
    }
}

fn long() -> Document {
    let mut d = Document::new();
    let id = d.blocks()[0].id.clone();
    let text = |i| format!("{i} 段落目の文。");
    let blocks: Vec<_> = (0..80).map(|i| d.new_block(pw_model::BlockAttrs::new(pw_model::BlockKind::Paragraph), &text(i))).collect();
    let mut after = Some(id);
    for b in blocks {
        let op = pw_model::Op::InsertBlock { after, block: b.clone() };
        d.apply(pw_model::Transaction { ops: vec![op], ..pw_model::Transaction::user() }).unwrap();
        after = Some(b.id);
    }
    d
}

/// Up to startup (no notice yet).
fn window(s: Start) -> Test {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let (asked, opened, reply) = (Arc::new(Mutex::new(Vec::new())), Rc::new(RefCell::new(Vec::new())), Arc::new(Mutex::new(s.reply)));
    tsf_ime::testing::focus_default_document().unwrap();
    let mut app = App::new(s.doc, Some(tsf_ime::testing::hidden_window()));
    app.set_autosave_root(None);
    app.set_settings_path(s.settings);
    let claude = s.claude;
    let state = move |id: &str| if id == "claude-desktop" { claude.clone() } else { Status::NotInstalled };
    app.set_clients(Panel::sample_from(move || def::load(None).0.into_iter().map(|d| (d.clone(), state(&d.id))).collect(), None).0);
    let (a, r, o) = (asked.clone(), reply.clone(), opened.clone());
    let get = move |url: &str, sink: &mut dyn FnMut(&[u8]) -> bool| {
        a.lock().unwrap().push(url.to_string());
        let r = r.lock().unwrap().clone()?;
        if r.chunks(1000).all(sink) { Ok(()) } else { Err(FetchError::Stopped) }
    };
    let open = move |url: &str| {
        o.borrow_mut().push(url.to_string());
        Ok(())
    };
    app.set_updates(Arc::new(get), Box::new(open));
    app.set_update_clock(NOW, || CLOCK.with(|c| c.load(Ordering::Relaxed)));
    Test { h: common::show(app, s.size, 0.25, 3), asked, opened, reply }
}

fn start(s: Start) -> Test {
    let mut t = window(s);
    t.h.state_mut().tell_updates();
    t.wait();
    t
}

impl Test {
    /// Goes on until the work in the background has finished.
    fn wait(&mut self) {
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.h.run_steps(1);
        }
    }

    fn sees_text(&self, text: &str) -> bool {
        self.h.root().children_recursive().any(|n| {
            let n = n.accesskit_node();
            [n.label(), n.value()].iter().flatten().any(|s| s.contains(text))
        })
    }

    fn sees(&self, key: &str) -> bool {
        self.sees_text(&tr(key))
    }

    fn plain(&self) -> bool {
        self.sees_text(&t!("update-notice", version = NEW))
    }

    fn guard(&self) -> bool {
        self.sees_text(&t!("update-notice-protects", version = NEW))
    }

    fn click(&mut self, key: &str) {
        self.h.query_all_by_label(&tr(key)).last().unwrap_or_else(|| panic!("{key} がない")).click_accesskit();
        self.h.run_steps(4);
    }

    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

fn settings_file(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lenpitsu-update-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("settings.toml")
}

/// Checks once after startup and tells. A closed version is not shown again. The next day it checks again.
#[test]
fn a_new_version_is_told_once() {
    let file = settings_file("once");
    let begin = || start(Start { settings: Some(file.clone()), ..Start::default() });
    let mut t = begin();
    assert!(t.plain() && !t.guard());
    assert_eq!(*t.asked.lock().unwrap(), [LIST]);
    // If the app ended without closing it, it is shown again without going online
    pass(60);
    let mut u = begin();
    assert!(u.plain() && u.asked() == 0);
    u.click("dialog-close");
    assert!(!u.plain());
    pass(DAY);
    let u = begin();
    assert!(!u.plain() && u.asked() == 1);
    // If an even newer version comes out, it is told
    pass(DAY);
    let u = start(Start { settings: Some(file.clone()), reply: Ok(list(&[(NEW, false), ("2026.12.29.01", false)])), ..Start::default() });
    assert!(u.sees_text(&t!("update-notice", version = "2026.12.29.01")));
    // The download page is made from the number, not taken from an address in the reply
    t.click("update-open");
    assert!(t.sees("update-opened") && !t.plain());
    t.click("update-open-again");
    let page = format!("https://github.com/TakuyaAono/lenpitsu/releases/tag/v{NEW}");
    assert_eq!(*t.opened.borrow(), [page.clone(), page]);
}

/// A version with a fix that protects documents is told once a day until the update.
#[test]
fn a_guarding_version_is_told_every_day() {
    let file = settings_file("guard");
    let begin = || start(Start { settings: Some(file.clone()), reply: Ok(list(&[(NEW, false), ("2026.12.27.05", true)])), ..Start::default() });
    let mut t = begin();
    assert!(t.guard() && !t.plain());
    t.click("dialog-close");
    pass(DAY - 60);
    assert!(!begin().guard());
    pass(60);
    assert!(begin().guard());
    // Not shown after the update
    let mut t = window(Start { settings: Some(file.clone()), ..Start::default() });
    t.h.state_mut().set_update_clock(NEW, || 1_798_300_000 + 2 * DAY);
    t.h.state_mut().tell_updates();
    t.h.run_steps(1);
    assert!(!t.guard() && !t.plain());
}

/// If it is turned off, starting does not go online. "Check now" checks just once.
#[test]
fn nothing_is_sent_when_turned_off() {
    let file = settings_file("off");
    let mut t = start(Start { settings: Some(file.clone()), ..Start::default() });
    t.h.state_mut().open_settings(SettingsTab::Update);
    t.h.run_steps(4);
    t.click("update-auto");
    assert!(!Settings::load_from(&file).updates.auto);
    pass(DAY * 3);
    let mut t = start(Start { settings: Some(file.clone()), reply: Ok(list(&[(NOW, false)])), ..Start::default() });
    assert_eq!(t.asked(), 0);
    // The version found before is still there, so remove it before checking
    let mut s = Settings::load_from(&file);
    s.updates.found = Default::default();
    s.updates.checked = None;
    s.save_to(&file).unwrap();
    t.h.state_mut().set_settings_path(Some(file.clone()));
    t.h.state_mut().open_settings(SettingsTab::Update);
    t.h.run_steps(4);
    assert!(t.sees("update-never"));
    t.click("update-check");
    t.wait();
    assert!(t.asked() == 1 && t.sees_text("新しい版はありません。"));
    assert!(Settings::load_from(&file).updates.checked.is_some() && !Settings::load_from(&file).updates.auto);
}

/// If the check at startup fails, nothing is shown. The reason is shown only for "Check now".
#[test]
fn failures_at_start_are_silent() {
    let broken = [Err(FetchError::Network("x".into())), Err(FetchError::Status(403)), Err(FetchError::Status(429)), Ok(b"<html>".to_vec()), Ok(vec![b' '; 3 << 20])];
    for r in broken {
        let busy = matches!(r, Err(FetchError::Status(_)));
        let mut t = start(Start { reply: r, ..Start::default() });
        assert!(t.asked() == 1 && !t.plain() && t.h.state().message().is_none());
        t.h.event(Event::Text("書ける".into()));
        t.h.run_steps(2);
        assert!(t.h.state().session().doc().plain_text().contains("書ける"));
        t.h.state_mut().open_settings(SettingsTab::Update);
        t.h.run_steps(4);
        assert!(t.sees("update-never"));
        t.click("update-check");
        t.wait();
        assert!(t.sees(if busy { "update-busy" } else { "update-failed" }));
        // Once there is a connection, it is found
        *t.reply.lock().unwrap() = Ok(list(&[(NEW, true)]));
        t.click("update-check");
        t.wait();
        assert!(t.sees_text(&t!("update-found-protects", version = NEW)));
        t.click("update-open");
        assert_eq!(t.opened.borrow().len(), 1);
    }
}

/// At most two are shown at a time. A version that protects documents comes first, and an ordinary version
/// comes above the update of the extension.
#[test]
fn at_most_two_notices_in_order() {
    let old = "client-extension-old-notice";
    let mut t = window(Start { claude: Status::ExtensionOld, ..Start::default() });
    t.h.state_mut().tell_connections();
    t.h.run_steps(2);
    assert!(t.sees(old));
    t.h.state_mut().tell_updates();
    t.wait();
    let top = |t: &Test, text: &str| t.h.query_all_by_label(text).next().unwrap().rect().top();
    assert!(top(&t, &t!("update-notice", version = NEW)) < top(&t, &tr(old)));
    let mut t = window(Start { claude: Status::Elsewhere("D:/old/lenpitsu-mcp.exe".into()), ..Start::default() });
    t.h.state_mut().tell_connections();
    t.h.state_mut().tell_updates();
    t.wait();
    let elsewhere = "は、別の場所の連筆につないであります。";
    assert!(t.sees_text(elsewhere) && t.plain());
    t.h.query_all_by_label(&tr("dialog-close")).next().unwrap().click_accesskit();
    t.h.run_steps(4);
    assert!(!t.sees_text(elsewhere) && t.plain());
}

/// The line being written does not move when a notice appears or goes away. The keyboard focus does not move
/// either.
#[test]
fn the_line_being_written_does_not_move() {
    for (doc, at) in [(long(), 40), (long(), 80), (Document::new(), 0)] {
        let mut t = window(Start { doc, ..Start::default() });
        let id = t.h.state().session().doc().blocks()[at].id.clone();
        let d = t.h.state().session().doc().clone();
        t.h.state_mut().canvas_mut().set_selection(&d, Selection::caret(Position::new(id, 0)));
        t.h.run_steps(6);
        t.h.event(Event::Text("ここ".into()));
        t.h.run_steps(4);
        let place = |t: &Test| t.h.state().canvas().caret_rect().unwrap().top();
        let before = place(&t);
        t.h.state_mut().tell_updates();
        // It is not seen out of place even while the notice is appearing
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(3));
            t.h.run_steps(1);
            assert!((place(&t) - before).abs() < 1.0, "途中 {at}: {before} → {}", place(&t));
        }
        assert!(t.plain());
        assert!((place(&t) - before).abs() < 1.0, "{at}: {before} → {}", place(&t));
        t.h.event(Event::Text("続き".into()));
        t.h.run_steps(2);
        assert!(t.h.state().session().doc().plain_text().contains("ここ続き"));
        t.click("dialog-close");
        assert!((place(&t) - before).abs() < 1.0, "閉じたとき {at}: {before} → {}", place(&t));
    }
}

/// Not shown during a composition or while a window is open, but afterwards.
#[test]
fn it_waits_for_composition_and_dialogs() {
    let mut t = window(Start::default());
    t.h.state_mut().canvas_mut().focus();
    t.h.run_steps(2);
    let c = t.h.state().ime().unwrap().tsf().compose_for_test("へんかん").unwrap();
    t.h.run_steps(1);
    t.h.state_mut().tell_updates();
    t.wait();
    assert!(!t.plain() && t.asked() == 1);
    t.h.state().ime().unwrap().tsf().complete_composition().unwrap();
    drop(c);
    t.h.run_steps(3);
    assert!(t.plain() && t.h.state().session().doc().plain_text().contains("へんかん"));

    let mut t = window(Start::default());
    t.h.state_mut().open_settings(SettingsTab::Language);
    t.h.state_mut().tell_updates();
    t.wait();
    assert!(!t.plain());
    t.h.key_press(Key::Escape);
    t.h.run_steps(4);
    assert!(t.plain());
}

/// The item in Settings can be opened from "About Lenpitsu". The notice is also shown in the page view.
#[test]
fn it_is_reached_from_about_and_shown_over_pages() {
    let mut t = start(Start::default());
    let ctx = t.h.ctx.clone();
    t.h.state_mut().run(ids::VIEW_PAGE, &ctx);
    t.h.run_steps(4);
    assert!(t.plain());
    t.h.state_mut().open_about();
    t.h.run_steps(4);
    t.click("about-check-update");
    assert!(t.sees("update-no-auto-install") && t.sees_text(&t!("update-found", version = NEW)));
}
