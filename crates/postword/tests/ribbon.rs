//! How the ribbon shrinks, and the font box of the "Home" tab.
#![cfg_attr(not(windows), allow(dead_code, unused_imports))] // The only test that uses it is for Windows

mod common;

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::App;
use pw_core::command::{self, ids};
use pw_i18n::tr;
use pw_model::{Document, MarkKind, Position, Selection, Session};

fn harness<'a>(doc: Document, lang: &str, width: f32) -> Harness<'a, App> {
    // Do not disturb the language of other tests running in parallel
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer(lang)));
    let mut app = App::new(doc, None);
    app.set_autosave_root(None);
    common::show(app, (width, 700.0), 0.25, 4)
}

/// At any width, the ribbon buttons are inside the window, and all of them can be reached, including through
/// "…".
fn every_button_is_reachable(lang: &str) {
    for width in [1280.0, 1024.0, 640.0] {
        let mut h = harness(Document::new(), lang, width);
        let tabs = h.state().ribbon().tabs().to_vec();
        for compact in [false, true] {
            h.state_mut().ribbon_mut().set_compact(compact);
            for t in &tabs {
                h.state_mut().ribbon_mut().set_active_tab(t.id);
                h.run_steps(3);
                let more = h.query_by_label("…").is_some();
                if more {
                    let r = h.get_by_label("…").rect();
                    assert!(r.right() <= width, "{lang} {width} {} … {r:?}", t.id);
                    h.get_by_label("…").click();
                    h.run_steps(4);
                }
                for it in t.groups.iter().flat_map(|g| &g.items) {
                    let name = command::info(it.cmd).unwrap().label();
                    // The name may also match a tab name in the lower row and so on, so look at the one in
                    // the upper part of the window
                    let r = h.query_all_by_label(&name).map(|n| n.rect()).find(|r| r.top() > 60.0);
                    let r = r.unwrap_or_else(|| panic!("{lang} {width} {} {name} がない", t.id));
                    assert!(r.left() >= 0.0 && r.right() <= width, "{lang} {width} {} {name} {r:?}", t.id);
                }
                if more {
                    h.key_press(Key::Escape);
                    h.run_steps(3);
                }
            }
        }
    }
}

#[test]
fn every_button_is_reachable_ja() {
    every_button_is_reachable("ja");
}

#[test]
fn every_button_is_reachable_zh() {
    every_button_is_reachable("zh-Hans");
}

#[test]
fn every_button_is_reachable_en() {
    every_button_is_reachable("en");
}

fn text_doc(s: &str) -> (Document, pw_model::BlockId) {
    let mut session = Session::new(Document::new());
    let sel = pw_canvas::edit::select_all(session.doc());
    pw_canvas::edit::insert_text(&mut session, &sel, s, &[], 0).unwrap();
    let id = session.doc().blocks()[0].id.clone();
    (session.doc().clone(), id)
}

fn select(h: &mut Harness<'_, App>, id: &pw_model::BlockId, from: usize, to: usize) {
    let doc = h.state().session().doc().clone();
    let sel = Selection { anchor: Position::new(id.clone(), from), focus: Position::new(id.clone(), to) };
    h.state_mut().canvas_mut().set_selection(&doc, sel);
    h.run_steps(2);
}

fn fonts(h: &Harness<'_, App>) -> Vec<(String, std::ops::Range<usize>)> {
    let b = &h.state().session().doc().blocks()[0];
    b.marks().iter().filter(|m| matches!(&m.kind, MarkKind::Font(_))).map(|m| (format!("{:?}", m.kind), m.range.clone())).collect()
}

fn field(h: &Harness<'_, App>) -> String {
    h.query_all_by_label(&tr("cmd-home-font")).find_map(|n| n.accesskit_node().value()).unwrap_or_default()
}

/// Press the box, search by name, and Enter applies it to the selected text. Typing continues, and one undo
/// reverts it.
#[test]
#[cfg(windows)]
fn picking_a_font_keeps_the_selection_and_typing() {
    let (doc, id) = text_doc("一人五冊まで借りられる");
    let mut h = harness(doc, "ja", 1280.0);
    h.state_mut().canvas_mut().focus();
    select(&mut h, &id, 2, 4);
    let base = field(&h);
    h.get_by_label(&tr("cmd-home-font")).click();
    h.run_steps(3);
    h.event(egui::Event::Text("ms got".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(fonts(&h), [("Font(\"MS Gothic\")".to_string(), 2..4)]);
    assert_eq!(field(&h), "ＭＳ ゴシック");
    let sel = h.state().canvas().selection().clone();
    assert_eq!((sel.anchor.offset, sel.focus.offset), (2, 4));
    // The focus is back in the text, so typing works at once
    h.event(egui::Event::Text("五".into()));
    h.run_steps(2);
    assert_eq!(h.state().session().doc().blocks()[0].text(), "一人五まで借りられる");
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::UNDO, &ctx);
    h.state_mut().run(ids::UNDO, &ctx);
    h.run_steps(2);
    assert!(fonts(&h).is_empty());

    // A mixed selection is "Several fonts". "Same as…" clears the choice
    select(&mut h, &id, 0, 3);
    h.state_mut().run(ids::HOME_FONT, &ctx);
    h.run_steps(2);
    h.event(egui::Event::Text("ms got".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    select(&mut h, &id, 0, 6);
    assert_eq!(field(&h), tr("font-mixed"));
    h.state_mut().run(ids::HOME_FONT, &ctx);
    h.run_steps(3);
    h.get_by_label(&tr("font-follow-body")).click();
    h.run_steps(3);
    assert!(fonts(&h).is_empty());
    assert_eq!(field(&h), base);
    // Esc changes nothing
    h.state_mut().run(ids::HOME_FONT, &ctx);
    h.run_steps(3);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label(&tr("font-follow-body")).is_none() && fonts(&h).is_empty());
}

/// Of the commands that are not made yet, only the table of contents has a button (the others are not on the
/// ribbon). Pressing it does nothing, and hovering says so. The command search shows all of them, and says
/// the same.
#[test]
fn commands_not_made_yet_say_so() {
    let hidden = [ids::THEME, ids::COLORS, ids::EDIT_STYLES, ids::COLUMNS];
    for lang in ["ja", "en", "zh-Hans"] {
        let mut h = harness(Document::new(), lang, 1280.0);
        let why = tr("not-yet");
        assert_ne!(why, "not-yet");
        for t in h.state().ribbon().tabs().to_vec() {
            h.state_mut().ribbon_mut().set_active_tab(t.id);
            h.run_steps(3);
            for cmd in t.groups.iter().flat_map(|g| &g.items).map(|i| i.cmd) {
                let says = h.state().cmd_state(cmd).why == Some("not-yet");
                assert_eq!(says, cmd == ids::INSERT_TOC, "{cmd:?}");
                if !says {
                    continue;
                }
                let before = h.state().session().doc().clone();
                let name = command::info(cmd).unwrap().label();
                h.get_by_role_and_label(egui::accesskit::Role::Button, &name).click();
                h.run_steps(2);
                assert_eq!(h.state().session().doc().blocks(), before.blocks());
                h.get_by_role_and_label(egui::accesskit::Role::Button, &name).hover();
                h.run_steps(8);
                assert!(h.query_by_label(&why).is_some(), "{lang} {name}");
            }
        }
        for cmd in hidden {
            assert_eq!(h.state().cmd_state(cmd).why, Some("not-yet"));
        }
        // It does not say "works in the writing view" even while looking at the pages
        let ctx = h.ctx.clone();
        h.state_mut().run(ids::VIEW_PAGE, &ctx);
        assert_eq!(h.state().cmd_state(ids::INSERT_TOC).why, Some("not-yet"));
        h.state_mut().run(ids::VIEW_EDIT, &ctx);

        h.state_mut().ribbon_mut().set_active_tab("home");
        h.run_steps(3);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, &tr("command-search")).click();
        h.run_steps(3);
        let name = command::info(ids::COLUMNS).unwrap().label();
        h.event(egui::Event::Text(name.clone()));
        h.run_steps(4);
        h.get_by_role_and_label(egui::accesskit::Role::Button, &name).hover();
        h.run_steps(8);
        assert!(h.query_by_label(&why).is_some(), "{lang} 検索");
    }
}
