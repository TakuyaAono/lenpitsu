//! The "About Lenpitsu" window.

mod common;

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::App;
use pw_core::command::ids;
use pw_i18n::{t, tr};
use pw_model::Document;

type H = Harness<'static, App>;

fn open(lang: &str, size: (f32, f32)) -> H {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer(lang)));
    let mut app = App::new(Document::new(), None);
    app.set_autosave_root(None);
    app.set_graphics("Direct3D 12", "Test GPU");
    let mut h = common::show(app, size, 0.05, 3);
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::ABOUT, &ctx);
    h.run_steps(3);
    h
}

fn shows(h: &H, s: &str) -> bool {
    h.query_all_by_label(s).any(|n| n.accesskit_node().raw_bounds().is_some())
}

fn tab(h: &mut H, key: &str) {
    h.get_by_role_and_label(Role::Tab, &tr(key)).click();
    h.run_steps(3);
}

fn key(h: &mut H, k: Key) {
    h.key_press_modifiers(Modifiers::NONE, k);
    h.run_steps(3);
}

/// Names the rows of the list have for screen readers (only the visible ones).
fn rows(h: &H) -> Vec<String> {
    let all = h.query_all_by_role(Role::Button).filter_map(|n| n.accesskit_node().label());
    all.filter(|l| l.matches(", ").count() == 2).collect()
}

fn find(h: &mut H, s: &str) {
    let name = tr("about-software-find");
    h.get_by_role_and_label(Role::TextInput, &name).focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text(s.into()));
    h.run_steps(3);
}

fn copied(h: &H) -> Option<String> {
    h.output().platform_output.commands.iter().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None })
}

#[test]
fn three_tabs_in_every_language() {
    for lang in ["ja", "en", "zh-Hans"] {
        for size in [(1280.0, 820.0), (640.0, 400.0)] {
            let mut h = open(lang, size);
            for s in [&t!("app-title"), env!("CARGO_PKG_VERSION"), "TakuyaAono", &tr("about-license-mit"), &tr("about-build-dev")] {
                assert!(shows(&h, s), "{lang} {s}");
            }
            tab(&mut h, "about-tab-license");
            let name = tr("about-tab-license");
            let license = h.get_by_role_and_label(Role::MultilineTextInput, &name);
            assert!(license.accesskit_node().value().unwrap().contains("Copyright (c) 2026 TakuyaAono"));
            tab(&mut h, "about-tab-software");
            let first = rows(&h).remove(0);
            assert!(first.starts_with(&tr("about-software-rust")) && first.ends_with("MIT OR Apache-2.0"), "{first}");
            // Opening it again starts from "Version"
            key(&mut h, Key::Escape);
            assert!(!shows(&h, &tr("about-software-intro")));
            let ctx = h.ctx.clone();
            h.state_mut().run(ids::ABOUT, &ctx);
            h.run_steps(3);
            assert!(shows(&h, "TakuyaAono"));
        }
    }
}

/// The copied text is in English whatever the UI language. It does not include the user name, the PC name or
/// the locations of folders.
#[test]
fn the_copied_text_is_english_and_has_nothing_personal() {
    for lang in ["ja", "en", "zh-Hans"] {
        let mut h = open(lang, (1280.0, 820.0));
        h.get_by_role_and_label(Role::Button, &tr("about-copy")).click();
        let mut got = None;
        for _ in 0..4 {
            h.step();
            got = got.or_else(|| copied(&h));
        }
        let got = got.expect("写した文");
        assert!(shows(&h, &tr("about-copied")));
        assert!(got.is_ascii(), "{got}");
        let heads: Vec<&str> = got.lines().map(|l| l.split(": ").next().unwrap()).collect();
        assert_eq!(heads, [&format!("Lenpitsu {}", env!("CARGO_PKG_VERSION")), "Build", "OS", "Display language", "Display", "Graphics"]);
        assert!(got.contains(&format!("Display language: {lang}\n")) && got.contains("Graphics: Direct3D 12, Test GPU"), "{got}");
        #[cfg(windows)]
        assert!(got.contains("OS: Windows 1") && !got.contains("unknown"), "{got}");
        for v in ["USERNAME", "COMPUTERNAME", "USERPROFILE"] {
            if let Ok(v) = std::env::var(v) {
                assert!(!got.to_lowercase().contains(&v.to_lowercase()), "{v}");
            }
        }
        assert!(!got.contains('\\') && !got.contains(":/"));
    }
}

#[test]
fn finding_and_coming_back() {
    let mut h = open("ja", (1280.0, 820.0));
    tab(&mut h, "about-tab-software");
    let all = rows(&h).len();
    find(&mut h, "EGUI-W");
    assert_eq!(rows(&h).iter().map(|r| r.split(',').next().unwrap()).collect::<Vec<_>>(), ["egui-wgpu", "egui-winit"]);
    assert!(shows(&h, "2 件"));
    // Can be found by license too
    find(&mut h, "unicode-3");
    assert!(rows(&h).len() > 5 && rows(&h).iter().all(|r| r.contains("Unicode-3.0")));
    find(&mut h, "どこにもない");
    assert!(rows(&h).is_empty() && shows(&h, "見つかりません。") && shows(&h, "0 件"));
    find(&mut h, "egui-w");
    h.get_by_label_contains("egui-winit, ").click();
    h.run_steps(3);
    assert!(shows(&h, "https://github.com/emilk/egui") || shows(&h, "https://github.com/emilk/egui/tree/main/crates/egui-winit"));
    assert!(h.query_all_by_role(Role::MultilineTextInput).count() >= 1);
    h.get_by_role_and_label(Role::Button, "一覧に戻る").click();
    h.run_steps(4);
    assert_eq!(rows(&h).len(), 2, "探した字が残る");
    h.get_by_role_and_label(Role::TextInput, "名前かライセンスで探す").focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    key(&mut h, Key::Backspace);
    assert_eq!(rows(&h).len(), all);
}

/// Arrow keys move to rows that are not visible, and Enter opens one. On going back, the same row is
/// selected.
#[test]
fn rows_by_keyboard() {
    let mut h = open("ja", (1280.0, 820.0));
    tab(&mut h, "about-tab-software");
    let first = rows(&h);
    h.get_by_label(&first[0]).focus();
    h.run_steps(2);
    let focused = |h: &H| h.query_all_by_role(Role::Button).find(|n| n.accesskit_node().is_focused()).and_then(|n| n.accesskit_node().label());
    for _ in 0..40 {
        key(&mut h, Key::ArrowDown);
    }
    let at = focused(&h).expect("行を選んでいる");
    assert!(!first.contains(&at) && rows(&h).contains(&at), "{at}");
    key(&mut h, Key::Enter);
    assert!(rows(&h).is_empty() && shows(&h, "一覧に戻る"));
    h.get_by_role_and_label(Role::Button, "一覧に戻る").click();
    h.run_steps(4);
    assert_eq!(focused(&h), Some(at));
    for _ in 0..41 {
        key(&mut h, Key::ArrowUp);
    }
    assert_eq!(focused(&h), Some(first[0].clone()));
    assert_eq!(rows(&h)[0], first[0]);
}
