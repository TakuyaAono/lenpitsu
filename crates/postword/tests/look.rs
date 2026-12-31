//! Themes, color sets and styles: how what is tried is gathered, what does not change, and how the panel
//! works.

mod common;

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::App;
use pw_core::command::{CommandId, ids};
use pw_i18n::tr;
use pw_model::{BaseFonts, BlockAttrs, BlockKind, BodyText, Document, IdGen, Look, Mode, PageSetup, Position, Selection, Tone};

fn doc() -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let kind = |l: u8| if l == 0 { BlockKind::Paragraph } else { BlockKind::Heading(l) };
    let blocks = [(1, "報告"), (0, "はじめの文。"), (2, "本の数"), (0, "文。"), (3, "図鑑"), (0, "終わりの文。")];
    let blocks = blocks.iter().map(|(l, t)| m.new_block(BlockAttrs::new(kind(*l)), t)).collect();
    Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
}

fn harness<'a>(doc: Document, lang: &str, size: (f32, f32)) -> Harness<'a, App> {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer(lang)));
    let mut app = App::new(doc, None);
    app.set_autosave_root(None);
    let mut h = common::show(app, size, 1.0 / 60.0, 4);
    h.state_mut().canvas_mut().focus();
    h.run_steps(2);
    h
}

fn run(h: &mut Harness<'_, App>, c: CommandId) {
    let ctx = h.ctx.clone();
    h.state_mut().run(c, &ctx);
    h.run_steps(6);
}

fn now<'a>(h: &'a Harness<'_, App>) -> &'a Document {
    h.state().session().doc()
}

fn press(h: &mut Harness<'_, App>, role: Role, name: &str) {
    h.get_by_role_and_label(role, name).click_accesskit();
    h.run_steps(5);
}

fn pick(h: &mut Harness<'_, App>, key: &str) {
    press(h, Role::RadioButton, &tr(key));
}

fn esc(h: &mut Harness<'_, App>) {
    h.key_press(Key::Escape);
    h.run_steps(4);
}

/// Choosing all five in turn and closing is still one undo. The paper, the margins and fonts chosen by name
/// do not change.
#[test]
fn trying_every_theme_is_one_undo() {
    for (lang, size) in [("ja", (1280.0, 800.0)), ("en", (1280.0, 800.0)), ("zh-Hans", (640.0, 400.0))] {
        let mut d = doc();
        d.page = Some(PageSetup { width: 1480, height: 2100, ..PageSetup::default_for(Mode::Yokogaki) }.normalized());
        d.fonts = BaseFonts { heading: Some("Meiryo".into()), ..Default::default() };
        let first = d.clone();
        let mut h = harness(d, lang, size);
        run(&mut h, ids::THEME);
        for t in ["report", "letter", "novel", "large"] {
            pick(&mut h, &format!("look-theme-{t}"));
            assert_eq!(now(&h).look, Look::themed(t), "{lang}");
            assert_eq!(now(&h).body_text, (t == "large").then_some(BodyText { size: 140, pitch: 245 }));
            assert_eq!((&now(&h).page, &now(&h).fonts, now(&h).mode), (&first.page, &first.fonts, first.mode));
        }
        esc(&mut h);
        assert!(h.query_by_role_and_label(Role::RadioButton, &tr("look-theme-report")).is_none());
        run(&mut h, ids::UNDO);
        assert_eq!((&now(&h).look, now(&h).body_text), (&None, None));
        assert!(!h.state().session().can_undo());
        run(&mut h, ids::REDO);
        assert_eq!(now(&h).look, Look::themed("large"));
        // Moving away from "Large print" brings back the size of the text too
        run(&mut h, ids::THEME);
        pick(&mut h, "look-theme-novel");
        assert_eq!((now(&h).look.clone(), now(&h).body_text), (Look::themed("novel"), None));
        // If it is put back before closing, no undo is added
        pick(&mut h, "look-theme-large");
        esc(&mut h);
        run(&mut h, ids::UNDO);
        assert_eq!((&now(&h).look, h.state().session().can_undo()), (&None, false));
        assert_eq!(now(&h).blocks(), first.blocks());
    }
}

/// If the size of the text was changed by hand after "Large print", it stays when moving to another theme.
#[test]
fn own_text_size_stays() {
    let mut d = doc();
    d.look = Look::themed("large");
    d.body_text = Some(BodyText { size: 120, pitch: 210 });
    let mut h = harness(d, "ja", (1280.0, 800.0));
    run(&mut h, ids::THEME);
    pick(&mut h, "look-theme-standard");
    assert_eq!((now(&h).look.clone(), now(&h).body_text), (None, Some(BodyText { size: 120, pitch: 210 })));
    // While trying, the size decided by hand is not forgotten
    pick(&mut h, "look-theme-large");
    pick(&mut h, "look-theme-report");
    assert_eq!(now(&h).body_text, Some(BodyText { size: 120, pitch: 210 }));
}

/// Choosing a color in a standard document puts it on the headings. Going back to "Black only" counts as not
/// having changed anything.
#[test]
fn colors() {
    let mut h = harness(doc(), "ja", (1280.0, 800.0));
    run(&mut h, ids::COLORS);
    pick(&mut h, "look-crimson");
    let l = now(&h).look.clone().unwrap();
    assert_eq!(l.heads.map(|h| h.color), [Tone::Dark, Tone::Dark, Tone::Light]);
    assert_eq!((l.theme.as_str(), l.colors.name.as_str(), l.colors.dark), ("standard", "crimson", [0x7E, 0x24, 0x36]));
    pick(&mut h, "look-black-only");
    assert_eq!((&now(&h).look, h.state().session().can_undo(), h.state().session().can_redo()), (&None, false, false));
    pick(&mut h, "look-indigo");
    // Pressing again closes it
    run(&mut h, ids::COLORS);
    assert!(h.query_by_role_and_label(Role::RadioButton, &tr("look-indigo")).is_none());
    run(&mut h, ids::UNDO);
    assert_eq!(now(&h).look, None);
}

/// Another change that went in while the list is open is not lost by trying another one.
#[test]
fn other_changes_while_trying_are_kept() {
    let mut h = harness(doc(), "ja", (1280.0, 800.0));
    run(&mut h, ids::THEME);
    pick(&mut h, "look-theme-report");
    // Something that runs even while the list is open (automatic approval of AI goes the same way)
    run(&mut h, ids::PAGE_BREAK);
    let first = now(&h).blocks().to_vec();
    assert_ne!(first, doc().blocks());
    pick(&mut h, "look-theme-novel");
    assert_eq!((now(&h).look.clone(), now(&h).blocks()), (Look::themed("novel"), &first[..]));
    esc(&mut h);
    run(&mut h, ids::UNDO);
    assert_eq!((now(&h).look.clone(), now(&h).blocks()), (Look::themed("report"), &first[..]));
}

fn spin(h: &mut Harness<'_, App>, key: &str, to: &str) {
    h.get_by_role_and_label(Role::SpinButton, &tr(key)).click();
    h.run_steps(4);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text(to.into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
}

/// The panel starts from the kind of the paragraph with the cursor. Changing a field goes into the document
/// at once, and one undo takes back what was done to the same field.
#[test]
fn styles() {
    for lang in ["ja", "en", "zh-Hans"] {
        let mut h = harness(doc(), lang, (1280.0, 800.0));
        let d = now(&h).clone();
        h.state_mut().canvas_mut().set_selection(&d, Selection::caret(Position::new(d.blocks()[2].id.clone(), 0)));
        run(&mut h, ids::EDIT_STYLES);
        let tab = tr("cmd-home-heading2");
        assert_eq!(h.get_by_role_and_label(Role::Tab, &tab).accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "{lang}");
        assert!(h.get_by_role_and_label(Role::Button, &tr("look-reset")).accesskit_node().is_disabled());
        // The color is "Black only", so it cannot be chosen
        assert!(h.get_by_role_and_label(Role::RadioButton, &tr("look-color-dark")).accesskit_node().is_disabled());
        spin(&mut h, "look-size", "1.5");
        spin(&mut h, "look-size", "1.52");
        spin(&mut h, "look-size", "1.7");
        assert_eq!(now(&h).look.as_ref().unwrap().heads[1].size, 170);
        spin(&mut h, "look-size", "9");
        assert_eq!(now(&h).look.as_ref().unwrap().heads[1].size, 300);
        pick(&mut h, "look-regular");
        press(&mut h, Role::CheckBox, &tr("look-center"));
        let two = now(&h).look.as_ref().unwrap().heads[1];
        assert_eq!((two.bold, two.center), (false, true));
        press(&mut h, Role::Tab, &tr("cmd-home-heading1"));
        assert!(h.get_by_role_and_label(Role::Button, &tr("look-reset")).accesskit_node().is_disabled());
        spin(&mut h, "look-before", "2.5");
        assert_eq!(now(&h).look.as_ref().unwrap().heads[0].before, 25);
        press(&mut h, Role::Button, &tr("look-reset-all"));
        assert_eq!(now(&h).look, None, "{lang}");
        for n in 0..5 {
            assert!(h.state().session().can_undo(), "{n}");
            run(&mut h, ids::UNDO);
        }
        assert_eq!((&now(&h).look, h.state().session().can_undo()), (&None, false));
        assert_eq!(now(&h).blocks(), d.blocks());
        press(&mut h, Role::Button, &tr("dialog-close"));
        assert!(h.query_by_role_and_label(Role::Tab, &tr("cmd-home-heading1")).is_none());
    }
}

/// The size of the text is the same value as in the document settings. Changing the size also changes the
/// line spacing, keeping the ratio.
#[test]
fn body_style() {
    let mut h = harness(doc(), "ja", (1280.0, 800.0));
    run(&mut h, ids::EDIT_STYLES);
    press(&mut h, Role::Tab, &tr("cmd-home-style_body"));
    spin(&mut h, "page-text-size", "12");
    assert_eq!(now(&h).body_text, Some(BodyText { size: 120, pitch: 210 }));
    spin(&mut h, "page-text-size", "10");
    assert_eq!(now(&h).body_text, None);
    spin(&mut h, "look-paragraph-gap", "1.2");
    assert_eq!(now(&h).look.as_ref().unwrap().gap, 12);
    press(&mut h, Role::Button, &tr("look-reset"));
    assert_eq!(now(&h).look, None);
}

/// Changing the theme after changes by hand gives the form of the theme, and tells how to get them back.
/// Without such changes nothing is said.
#[test]
fn replaced_styles_are_told() {
    let told = |h: &Harness<'_, App>| h.query_by_label_contains("Ctrl+Z で戻せます").is_some();
    let mut d = doc();
    let mut l = Look::themed("report").unwrap();
    d.look = Some(l.clone());
    let mut h = harness(d.clone(), "ja", (1280.0, 800.0));
    run(&mut h, ids::THEME);
    pick(&mut h, "look-theme-novel");
    esc(&mut h);
    assert!(!told(&h));
    l.heads[0].size = 200;
    d.look = Some(l);
    let mut h = harness(d, "ja", (1280.0, 800.0));
    run(&mut h, ids::THEME);
    pick(&mut h, "look-theme-novel");
    esc(&mut h);
    assert!(told(&h));
}

/// On manuscript paper the sizes and spaces cannot be pressed. The values stay, and apply again in horizontal
/// writing.
#[test]
fn manuscript_paper() {
    let mut d = doc();
    d.look = Look::themed("report");
    d.mode = Mode::Genko;
    let mut h = harness(d, "ja", (1280.0, 800.0));
    run(&mut h, ids::EDIT_STYLES);
    let off = |h: &Harness<'_, App>, r: Role, k: &str| h.get_by_role_and_label(r, &tr(k)).accesskit_node().is_disabled();
    assert!(off(&h, Role::SpinButton, "look-size") && off(&h, Role::SpinButton, "look-before") && off(&h, Role::RadioButton, "look-bold") && off(&h, Role::CheckBox, "look-center"));
    assert!(!off(&h, Role::RadioButton, "look-color-light"));
    pick(&mut h, "look-color-light");
    assert_eq!(now(&h).look.as_ref().unwrap().heads[0].color, Tone::Light);
    run(&mut h, ids::YOKOGAKI);
    assert!(!off(&h, Role::SpinButton, "look-size"));
    assert_eq!(now(&h).look.as_ref().unwrap().heads[0].before, 18);
}

/// Choosing "Large print" makes the lines in the writing view larger at once, and Ctrl+Z brings them back.
#[test]
fn large_print_shows_while_writing() {
    let mut h = harness(doc(), "ja", (1280.0, 800.0));
    let high = |h: &Harness<'_, App>| {
        let d = now(h);
        let r = h.state().canvas().range_rect(d, &d.blocks()[1].id, 0..1).unwrap();
        (r.width(), r.height())
    };
    let first = high(&h);
    run(&mut h, ids::THEME);
    pick(&mut h, "look-theme-large");
    let large = high(&h);
    assert!((large.0 / first.0 - 1.4).abs() < 0.02 && (large.1 / first.1 - 1.4).abs() < 0.05, "{first:?} {large:?}");
    esc(&mut h);
    run(&mut h, ids::UNDO);
    assert_eq!(high(&h), first);
}

/// A long document with paragraphs of various lengths.
fn long() -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let blocks = (0..600)
        .map(|i| if i % 20 == 0 { m.new_block(BlockAttrs::new(BlockKind::Heading(1)), &format!("見出し{i}")) } else { m.new_block(BlockAttrs::new(BlockKind::Paragraph), &"長い文です。".repeat(i % 40)) })
        .collect();
    Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
}

/// In a long document, both choosing "Large print" and going back stay at the place in view (the line of the
/// cursor if it is visible, otherwise the paragraph at the upper edge).
#[test]
fn the_place_is_kept_when_the_size_changes() {
    for caret_seen in [true, false] {
        let mut h = harness(long(), "ja", (1280.0, 800.0));
        let d = now(&h).clone();
        let id = d.blocks()[400].id.clone();
        let c = h.state_mut().canvas_mut();
        if caret_seen {
            c.set_selection(&d, Selection::caret(Position::new(id.clone(), 0)));
            c.reveal(pw_canvas::Reveal::Caret);
        } else {
            c.reveal(pw_canvas::Reveal::Top(Position::new(id.clone(), 0)));
        }
        h.run_steps(8);
        let y = |h: &Harness<'_, App>| h.state().canvas().range_rect(now(h), &id, 0..1).unwrap().top();
        let first = y(&h);
        run(&mut h, ids::THEME);
        pick(&mut h, "look-theme-large");
        h.run_steps(8);
        assert!((y(&h) - first).abs() < 30.0, "{caret_seen} {first} {}", y(&h));
        esc(&mut h);
        run(&mut h, ids::UNDO);
        h.run_steps(8);
        if caret_seen {
            assert!((y(&h) - first).abs() < 30.0, "{first} {}", y(&h));
        }
    }
}

/// Even if the list on the right was made narrow, the contents of the "Adjust styles" panel are not cut.
/// Going back to another list keeps the narrow width.
#[test]
fn the_style_panel_is_wide_enough() {
    let dir = std::env::temp_dir().join(format!("pw-style-width-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.toml");
    for lang in ["ja", "en", "zh-Hans"] {
        std::fs::write(&file, "[panels]\nright = 200.0\n").unwrap();
        std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer(lang)));
        let mut app = App::new(doc(), None);
        app.set_autosave_root(None);
        app.set_settings_path(Some(file.clone()));
        std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer(lang)));
        let mut h = common::show(app, (1280.0, 800.0), 1.0 / 60.0, 4);
        let edge = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::Splitter, &tr("right-panel-edge")).rect().center().x;
        run(&mut h, ids::EDIT_STYLES);
        let left = edge(&h);
        let tabs = h.query_all_by_role(Role::Tab).filter(|n| n.rect().left() > left).count();
        assert!(tabs >= 4, "{lang} {tabs}");
        for k in ["cmd-home-style_body", "cmd-home-heading1", "cmd-home-heading2", "cmd-home-heading3"].map(tr) {
            h.query_all_by_role_and_label(Role::Tab, &k).find(|n| n.rect().left() > left).expect("種類の札").click_accesskit();
            h.run_steps(5);
            for role in [Role::SpinButton, Role::RadioButton, Role::CheckBox, Role::Button, Role::ComboBox, Role::Label] {
                for n in h.query_all_by_role(role).filter(|n| n.rect().right() > left + 8.0 && n.rect().top() > 180.0 && n.rect().bottom() < 770.0) {
                    let r = n.rect();
                    assert!(r.left() >= left - 1.0 && r.right() <= 1272.0, "{lang} {k} {role:?} {:?} {r:?} 境目 {left}", n.accesskit_node().label());
                }
            }
        }
        run(&mut h, ids::EDIT_STYLES);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The place in view stays when the panel on the right opens in a narrow window and lines get shorter, when
/// it closes, and when the zoom changes.
#[test]
fn the_place_is_kept_when_the_lines_are_refitted() {
    for caret_seen in [true, false] {
        let mut h = harness(long(), "ja", (900.0, 700.0));
        let d = now(&h).clone();
        let id = d.blocks()[400].id.clone();
        let c = h.state_mut().canvas_mut();
        if caret_seen {
            c.set_selection(&d, Selection::caret(Position::new(id.clone(), 0)));
        }
        c.reveal(pw_canvas::Reveal::Top(Position::new(id.clone(), 0)));
        h.run_steps(8);
        let y = |h: &Harness<'_, App>| h.state().canvas().range_rect(now(h), &id, 0..1).unwrap();
        let first = y(&h);
        for open in [true, false] {
            run(&mut h, ids::EDIT_STYLES);
            h.run_steps(8);
            assert!((y(&h).top() - first.top()).abs() < 30.0, "{caret_seen} {open} {first:?} {:?}", y(&h));
        }
        h.state_mut().canvas_mut().set_zoom(1.5);
        h.run_steps(8);
        assert!((y(&h).top() - first.top()).abs() < 40.0, "{caret_seen} 倍率 {first:?} {:?}", y(&h));
    }
}
