//! The "Settings" window (not shown on screen). Does not touch the settings of this PC or of the AI apps.
//! Some tests switch the UI language, so they are in a file of their own and run one after another.

mod common;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard};

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::clients::{Panel, Status, built_in};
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
    let h = common::show(app, (1280.0, 800.0), 0.25, 2);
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
    Panel::sample(built_in().into_iter().map(|d| (d.clone(), state(&d.id))).collect(), changing)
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

/// A sample that sets only the state of Claude Desktop. Reading again returns the current `state`.
fn desktop(state: &Rc<RefCell<Status>>, changing: bool) -> (Panel, std::sync::mpsc::Sender<Result<(), String>>) {
    let state = state.clone();
    let read = move || {
        let of = |id: &str| if id == "claude-desktop" { state.borrow().clone() } else { Status::NotRegistered };
        built_in().into_iter().map(|d| (d.clone(), of(&d.id))).collect()
    };
    Panel::sample_from(read, changing.then_some("claude-desktop"))
}

fn focus_window(h: &mut Harness<'static, App>, on: bool) {
    h.input_mut().focused = on;
    h.run_steps(2);
}

/// The extension instructions start collapsed and show contents that match the state. Not shown for apps
/// without `[extension]` in their definition.
#[test]
fn extension_guide_follows_the_state() {
    let (_g, mut h) = harness();
    let cases = [
        (Status::NotRegistered, Some(("拡張機能で入れる", "フォルダーを開いて、このファイルを見つけます。"))),
        (Status::Registered, Some(("拡張機能に替える", "先に「外す」を押してください。両方あると、同じ道具が 2 つずつ並びます。"))),
        (Status::Elsewhere("x".into()), Some(("拡張機能に替える", "先に「外す」を押してください。両方あると、同じ道具が 2 つずつ並びます。"))),
        (Status::Extension, Some(("入れ直す、外す", "Claude Desktop を終了します（通知領域のアイコンからも）。"))),
        (Status::ExtensionOld, Some(("更新のしかた", "Claude Desktop を終了して（通知領域のアイコンからも）、開き直します。"))),
        (Status::ExtensionOff, None),
        (Status::Doubled, None),
        (Status::Unreadable("x".into()), None),
    ];
    let names = ["拡張機能で入れる", "拡張機能に替える", "入れ直す、外す", "更新のしかた"];
    for (state, guide) in cases {
        h.state_mut().open_settings(SettingsTab::Connect);
        h.state_mut().set_clients(desktop(&Rc::new(RefCell::new(state.clone())), false).0);
        h.run_steps(3);
        let shown: Vec<_> =
            names.iter().filter(|n| h.query_all_by_label(&format!("Claude Desktop: {n}")).count() > 0).copied().collect();
        assert_eq!(shown, guide.iter().map(|g| g.0).collect::<Vec<_>>(), "{state:?}");
        assert_eq!(h.query_all_by_label("LM Studio: 拡張機能で入れる").count(), 0);
        if let Some((name, text)) = guide {
            assert_eq!(h.query_all_by_label(text).count(), 0, "初めは閉じている: {state:?}");
            h.get_by_label(&format!("Claude Desktop: {name}")).click();
            h.run_steps(3);
            h.get_by_label(text);
        }
        if state == Status::ExtensionOff {
            assert_eq!(h.query_all_by_label("Claude Desktop: つなぐ").count(), 0);
        }
    }
}

/// After "Remove", it stays open and switches to the installation steps. Returning to the Lenpitsu window
/// reads the state again; if installed, it closes and says so.
#[test]
fn extension_guide_after_disconnecting_and_installing() {
    let (_g, mut h) = harness();
    h.state_mut().open_settings(SettingsTab::Connect);
    let state = Rc::new(RefCell::new(Status::Registered));
    let (mut panel, tx) = desktop(&state, true);
    panel.open_guide("claude-desktop");
    h.state_mut().set_clients(panel);
    h.run_steps(3);
    let (step, done) = ("フォルダーを開いて、このファイルを見つけます。", "外しました。Claude Desktop を開き直すと反映されます");
    assert_eq!(h.query_all_by_label("Claude Desktop: 拡張機能に替える").count(), 0, "変更中は出さない");
    *state.borrow_mut() = Status::NotRegistered;
    tx.send(Ok(())).unwrap();
    h.run_steps(3);
    h.get_by_label(step);
    h.get_by_label(done);
    // If it is not installed yet, "Removed" and the steps stay after returning
    focus_window(&mut h, false);
    focus_window(&mut h, true);
    h.get_by_label(step);
    h.get_by_label(done);
    focus_window(&mut h, false);
    *state.borrow_mut() = Status::Extension;
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("拡張機能でつないであります").count(), 0);
    focus_window(&mut h, true);
    h.get_by_label("拡張機能でつないであります");
    h.get_by_label("Claude Desktop: 入れ直す、外す");
    assert_eq!(h.query_all_by_label("Claude Desktop を終了します（通知領域のアイコンからも）。").count(), 0, "閉じる");
}

/// For an extension of an earlier version, "Update" passes the new file and opens the guidance. Once it is
/// new, tells the user to open the app again.
#[test]
fn an_old_extension_can_be_updated() {
    let (_g, mut h) = harness();
    h.state_mut().open_settings(SettingsTab::Connect);
    let state = Rc::new(RefCell::new(Status::ExtensionOld));
    h.state_mut().set_clients(desktop(&state, false).0);
    h.run_steps(3);
    h.get_by_label("拡張機能が前の版です。このままでも使えますが、更新すると、次からは入れ直しが要りません。");
    h.get_by_label("Claude Desktop: 更新する").click();
    h.run_steps(3);
    let step = "「更新する」を押し、Claude Desktop に確認の画面が出たら、内容を見て更新します。";
    h.get_by_label(step);
    focus_window(&mut h, false);
    *state.borrow_mut() = Status::Extension;
    focus_window(&mut h, true);
    h.get_by_label("拡張機能でつないであります");
    h.get_by_label("更新しました。Claude Desktop を終了して（通知領域のアイコンからも）、開き直してください。");
    assert_eq!(h.query_all_by_label(step).count(), 0);
}

/// The steps are not shown when there is no extension file. If the folder cannot be opened, the reason is
/// shown.
#[test]
fn extension_file_problems_are_told() {
    let (_g, mut h) = harness();
    h.state_mut().open_settings(SettingsTab::Connect);
    let missing = "拡張機能のファイル（lenpitsu.mcpb）が見つかりません。連筆の zip を展開し直すか、「つなぐ」を使ってください。";
    let show = |h: &mut Harness<'static, App>, state: Status, file: Option<&str>| {
        let (mut panel, _tx) = desktop(&Rc::new(RefCell::new(state)), false);
        panel.set_extension_file(file.map(Into::into));
        panel.open_guide("claude-desktop");
        h.state_mut().set_clients(panel);
        h.run_steps(3);
    };
    show(&mut h, Status::NotRegistered, None);
    h.get_by_label(missing);
    assert_eq!(h.query_all_by_label("Claude Desktop: フォルダーを開く").count(), 0);
    assert_eq!(h.query_all_by_label("確認の画面が出たら、内容を見て入れます。").count(), 0);
    show(&mut h, Status::Extension, None);
    h.get_by_label(missing);
    h.get_by_label("Claude Desktop を終了します（通知領域のアイコンからも）。");
    // The file does not exist, so this fails without opening Explorer
    show(&mut h, Status::NotRegistered, Some("Z:/ない/lenpitsu.mcpb"));
    h.get_by_label("Claude Desktop: フォルダーを開く").click();
    h.run_steps(3);
    h.get_by_label_contains("フォルダーを開けませんでした: ");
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
    assert!(on(&h, if cfg!(windows) { "Windows に合わせる" } else { "OS に合わせる" }));
    h.get_by_role_and_label(Role::RadioButton, "English").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Dialog, "Settings");
    assert!(on(&h, "English") && !on(&h, if cfg!(windows) { "Match Windows" } else { "Follow the system" }));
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
        h.get_by_label("組み方").click();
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

/// The lists in "Document settings" come out above the window even after it is reopened. The same holds when
/// a click is so fast that the press and the release fall in one frame.
#[test]
fn lists_open_above_a_reopened_window() {
    let (_g, mut h) = harness();
    // Outside Windows, the place for added fonts is not decided yet ("Add fonts" does not open without one)
    h.state_mut().set_font_dir(Some(std::env::temp_dir().join(format!("pw-no-fonts-{}", std::process::id()))));
    let ctx = h.ctx.clone();
    let click = |h: &mut Harness<'static, App>, at: egui::Pos2| {
        h.hover_at(at);
        h.run_steps(1);
        for pressed in [true, false] {
            // `event` puts each event in a frame of its own, so it is not used here
            h.input_mut().events.push(Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
        h.run_steps(4);
    };
    for round in 0..3 {
        for (tab, lists) in [("保存の形と言語", 1), ("用紙と余白", 1), ("フォント", 2)] {
            h.state_mut().run(ids::PAPER, &ctx);
            h.run_steps(3);
            let at = h.query_all_by_role_and_label(Role::Tab, tab).last().unwrap().rect().center();
            click(&mut h, at);
            let window = ctx.layer_id_at(at);
            // The one near the top is the field in the ribbon
            let boxes = |h: &Harness<'static, App>| -> Vec<egui::Rect> { h.query_all_by_role(Role::ComboBox).map(|n| n.rect()).filter(|r| r.top() > 200.0).collect() };
            assert_eq!(boxes(&h).len(), lists, "{tab}");
            for i in 0..lists {
                // On PCs where the message about included fonts is long, the field is below the visible part
                let foot = h.get_by_role_and_label(Role::Button, "決定").rect().top() - 20.0;
                while boxes(&h)[i].bottom() > foot {
                    let before = boxes(&h)[i];
                    h.hover_at(egui::pos2(before.center().x, foot - 60.0));
                    h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -60.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE });
                    h.run_steps(20);
                    assert!(boxes(&h)[i].bottom() < before.bottom(), "送れない");
                }
                let r = boxes(&h)[i];
                assert_eq!(ctx.layer_id_at(r.center()), window);
                click(&mut h, r.center());
                assert_ne!(ctx.layer_id_at(r.center_bottom() + egui::vec2(0.0, 20.0)), window, "{round} 回目の {tab}");
                key(&mut h, Key::Escape);
            }
            // The same for a window that opens above a window
            if lists == 2 {
                let add = h.query_all_by_label("フォントを足す…").last().unwrap().rect().center();
                click(&mut h, add);
                h.get_by_role_and_label(Role::Dialog, "フォントを足す");
                assert_ne!(ctx.layer_id_at(add), window, "{round} 回目");
                key(&mut h, Key::Escape);
            }
            let ok = h.get_by_role_and_label(Role::Button, "決定").rect().center();
            click(&mut h, ok);
            assert_eq!(h.query_all_by_label("文書の設定").count(), 0);
        }
    }
}
