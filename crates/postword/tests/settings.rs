//! The "Settings" window (not shown on screen). Does not touch the settings of this PC or of the AI apps.
//! Some tests switch the UI language, so they are in a file of their own and run one after another.

use std::sync::{Mutex, MutexGuard};

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::clients::{Panel, Status, def};
use postword::{App, SettingsTab};
use pw_core::ids;
use pw_model::Document;

static ONE: Mutex<()> = Mutex::new(());

fn harness() -> (MutexGuard<'static, ()>, Harness<'static, App>) {
    let guard = ONE.lock().unwrap_or_else(|e| e.into_inner());
    postword::lang::set("ja");
    let mut app = App::new(Document::new(), None);
    app.set_settings_path(None);
    app.set_autosave_root(None);
    let mut h = Harness::builder()
        .with_size(Vec2::new(1280.0, 800.0))
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    h.run_steps(2);
    (guard, h)
}

fn key(h: &mut Harness<'static, App>, k: Key) {
    h.key_press_modifiers(Modifiers::NONE, k);
    h.run_steps(2);
}

fn sample(changing: Option<&str>) -> (Panel, std::sync::mpsc::Sender<Result<(), String>>) {
    let state = |id: &str| match id {
        "claude-desktop" => Status::Registered,
        "claude-code" => Status::Elsewhere("D:\\old\\lenpitsu-mcp.exe".into()),
        "lm-studio" => Status::NotRegistered,
        _ => Status::NotInstalled,
    };
    Panel::sample(def::load(None).0.into_iter().map(|d| (d.clone(), state(&d.id))).collect(), changing)
}

/// The 3 ribbon buttons open their sections of the same window. While it is open nothing goes into the text,
/// and after closing typing continues.
#[test]
fn ribbon_buttons_open_their_page() {
    let (_g, mut h) = harness();
    let ctx = h.ctx.clone();
    for (id, page) in [(ids::AI_CONNECT, "AI のつなぎ方"), (ids::AI_LOG, "AI の操作の記録"), (ids::LANGUAGE, "画面の言語")] {
        h.state_mut().run(id, &ctx);
        // Switch to the sample before the real state is read
        h.state_mut().set_clients(sample(None).0);
        h.run_steps(3);
        h.get_by_role_and_label(Role::Dialog, "設定");
        let tab = h.query_all_by_role_and_label(Role::Tab, page).last().unwrap();
        assert_eq!(tab.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "{page}");
        h.event(Event::Text("漏れ".into()));
        h.run_steps(1);
        key(&mut h, Key::Escape);
        assert_eq!(h.query_all_by_label("設定").count(), 0);
        h.event(Event::Text("字".into()));
        h.run_steps(1);
    }
    assert_eq!(h.state().session().doc().plain_text(), "字字字");
}

/// The connected, removed, changing and failed states, and that screen readers can tell which app a button
/// belongs to.
#[test]
fn connection_states_are_shown_per_app() {
    let (_g, mut h) = harness();
    h.state_mut().open_settings(SettingsTab::Connect);
    let (panel, tx) = sample(Some("lm-studio"));
    h.state_mut().set_clients(panel);
    h.run_steps(3);
    h.get_by_label("設定を変えています…");
    let disabled = |h: &Harness<'static, App>, name: &str| h.get_by_label(name).accesskit_node().is_disabled();
    for name in ["Claude Desktop: 外す", "Claude Code: こちらにつなぎ直す", "Claude Code: 外す", "LM Studio: つなぐ"] {
        assert!(disabled(&h, name), "変更中は、ほかの操作を受けない: {name}");
    }
    tx.send(Err("書けません".into())).unwrap();
    h.run_steps(3);
    h.get_by_label("設定を変えられませんでした: 書けません");
    assert!(!disabled(&h, "LM Studio: つなぐ"));
    h.get_by_label_contains("この PC に見つからないもの: Codex、");
    // The section for setting up by hand is collapsed. It can be opened with the keyboard
    assert_eq!(h.query_all_by_label("設定をコピー").count(), 0);
    h.get_by_label("ほかのアプリに手で設定する").focus();
    h.run_steps(1);
    key(&mut h, Key::Enter);
    h.get_by_label("設定をコピー");
}

/// Choosing a language switches at once and is kept in the settings file.
#[test]
fn language_changes_at_once_and_is_saved() {
    let (_g, mut h) = harness();
    let dir = std::env::temp_dir().join(format!("lenpitsu-settings-{}", std::process::id()));
    let path = dir.join("settings.toml");
    h.state_mut().set_settings_path(Some(path.clone()));
    h.state_mut().open_settings(SettingsTab::Language);
    h.run_steps(3);
    let on = |h: &Harness<'static, App>, name: &str| {
        h.get_by_role_and_label(Role::RadioButton, name).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
    };
    assert!(on(&h, "Windows に合わせる"));
    h.get_by_role_and_label(Role::RadioButton, "English").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Dialog, "Settings");
    assert!(on(&h, "English") && !on(&h, "Match Windows"));
    assert_eq!(postword::settings::Settings::load_from(&path).language.as_deref(), Some("en"));
    // If it cannot be kept, say so in the window
    h.state_mut().set_settings_path(None);
    h.get_by_role_and_label(Role::RadioButton, "日本語").click();
    h.run_steps(4);
    h.get_by_label_contains("設定を保存できません");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Even when "Size" is typed one character at a time, the line spacing follows at the original ratio (it does
/// not stay shrunk at the "1" partway).
#[test]
fn typing_a_text_size_keeps_the_line_pitch_ratio() {
    let (_g, mut h) = harness();
    for (typed, size, pitch) in [("12", 120, 210), ("14", 140, 245), ("9", 90, 158), ("10", 100, 175)] {
        let ctx = h.ctx.clone();
        h.state_mut().set_body_text(pw_model::BodyText::default());
        h.state_mut().run(ids::PAPER, &ctx);
        h.run_steps(3);
        type_number(&mut h, "大きさ", typed);
        h.get_by_label("決定").click();
        h.run_steps(3);
        let t = h.state().format().body_text.unwrap_or_default();
        assert_eq!((t.size, t.pitch), (size, pitch), "{typed} と打ったとき");
    }
}

/// Presses a number box and types one character at a time.
fn type_number(h: &mut Harness<'static, App>, label: &str, text: &str) {
    let at = h.query_all_by_label(label).find(|n| n.accesskit_node().role() == egui::Role::SpinButton).unwrap().rect().center();
    h.hover_at(at);
    h.run_steps(1);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(2);
    for c in text.chars() {
        h.event(Event::Text(c.to_string()));
        h.run_steps(3);
    }
}
