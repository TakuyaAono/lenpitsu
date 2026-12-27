//! However typing, composing, pasting, commands, saving and switching windows are mixed at random, not one
//! typed letter is lost or doubled.
//!
//! Every typed letter is different, and there are no operations that delete. At the end, each typed letter
//! must be in the text exactly once.
#![cfg(windows)]

mod common;

use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use postword::App;
use proptest::prelude::*;
use pw_core::ids;
use pw_model::Document;

#[derive(Clone, Debug)]
enum Act {
    Type,
    Paste,
    /// Starts a composition (without ending it). The next operation happens during the composition.
    Compose,
    /// Commits and goes on typing.
    CommitAndType,
    Key(u8, bool),
    Command(u8),
    UndoRedo,
    Save,
    /// Moves to another window and comes back.
    Leave,
    /// Moves to the search box and comes back.
    Search,
    /// Commits the text being composed, then a change from outside the screen such as the AI permission (only
    /// advances one frame).
    Wait,
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        4 => Just(Act::Type),
        2 => Just(Act::Paste),
        5 => Just(Act::Compose),
        2 => Just(Act::CommitAndType),
        5 => (0u8..8, any::<bool>()).prop_map(|(k, c)| Act::Key(k, c)),
        3 => (0u8..18).prop_map(Act::Command),
        2 => Just(Act::UndoRedo),
        1 => Just(Act::Save),
        1 => Just(Act::Leave),
        1 => Just(Act::Search),
        1 => Just(Act::Wait),
    ]
}

/// At the end, the letters in the document and the typed letters.
fn run(genko: bool, acts: &[Act]) -> (Vec<char>, Vec<char>, String) {
    tsf_ime::testing::focus_default_document().unwrap();
    let dir = std::env::temp_dir().join(format!("lenpitsu-typing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("文書.epub");
    let mut doc = Document::new();
    if genko {
        doc.mode = pw_model::Mode::Genko;
    }
    let mut app = App::new(doc, Some(tsf_ime::testing::hidden_window()));
    app.set_autosave_root(None);
    let mut h: Harness<'static, App> = common::show(app, (1000.0, 700.0), 0.25, 2);
    let mut typed = Vec::new();
    let mut next = 0x4e00u32;
    let mut fresh = |n: usize| -> String {
        let s: String = (0..n).filter_map(|i| char::from_u32(next + i as u32)).collect();
        next += n as u32;
        typed.extend(s.chars());
        s
    };
    let mut composing = None;
    let finish = |h: &mut Harness<'static, App>, c: &mut Option<tsf_ime::testing::Composing>| {
        if h.state().ime().unwrap().is_composing() {
            h.state().ime().unwrap().tsf().complete_composition().unwrap();
        }
        *c = None;
    };
    for a in acts {
        match a {
            Act::Type => h.event(Event::Text(fresh(1))),
            Act::Paste => h.event(Event::Paste(format!("{}\n{}", fresh(2), fresh(1)))),
            Act::Compose => {
                finish(&mut h, &mut composing);
                h.run_steps(2);
                composing = Some(h.state().ime().unwrap().tsf().compose_for_test(&fresh(2)).unwrap());
            }
            Act::CommitAndType => {
                finish(&mut h, &mut composing);
                h.event(Event::Text(fresh(1)));
            }
            Act::Key(k, ctrl) => {
                // Keys during a composition are taken by the Japanese input method, so they do not reach the
                // window
                if h.state().ime().unwrap().is_composing() {
                    finish(&mut h, &mut composing);
                    h.run_steps(1);
                }
                let key = [Key::Enter, Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End, Key::Tab][usize::from(*k)];
                h.key_press_modifiers(if *ctrl { Modifiers::CTRL | Modifiers::COMMAND } else { Modifiers::NONE }, key);
            }
            Act::Command(k) => {
                let ids = [
                    ids::BOLD, ids::ITALIC, ids::SUPERSCRIPT, ids::BULLETS, ids::NUMBERING, ids::INDENT_MORE, ids::INDENT_LESS, ids::HEADING1, ids::STYLE_BODY, ids::PAGE_BREAK,
                    ids::STRIKE, ids::ZOOM_OUT, ids::ZOOM_IN, ids::VIEW_OUTLINE, ids::ORIENTATION, ids::AI_PROTECT, ids::VIEW_EDIT, ids::RIBBON_COMPACT,
                ];
                let ctx = h.ctx.clone();
                h.state_mut().run(ids[usize::from(*k)], &ctx);
            }
            Act::UndoRedo => {
                let ctx = h.ctx.clone();
                h.state_mut().run(ids::UNDO, &ctx);
                h.run_steps(2);
                h.state_mut().run(ids::REDO, &ctx);
            }
            Act::Save => h.state_mut().save_to(&path).unwrap(),
            Act::Leave => {
                for on in [false, true] {
                    h.input_mut().focused = on;
                    h.event(Event::WindowFocused(on));
                    h.run_steps(1);
                }
            }
            Act::Search => {
                h.state_mut().ribbon_mut().focus_search();
                h.run_steps(3);
                h.state_mut().canvas_mut().focus();
                h.run_steps(1);
            }
            Act::Wait => h.run_steps(2),
        }
        h.run_steps(1);
    }
    finish(&mut h, &mut composing);
    h.run_steps(3);
    let text = h.state().session().doc().plain_text();
    // Saving writes the same contents, including the letters that were being composed
    h.state_mut().save_to(&path).unwrap();
    let saved = pw_export::load(&std::fs::read(&path).unwrap()).unwrap().doc.plain_text();
    assert_eq!(saved, text);
    let mut have: Vec<char> = text.chars().filter(|c| ('\u{4e00}'..'\u{9fff}').contains(c)).collect();
    have.sort_unstable();
    (have, typed, text)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("LENPITSU_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(40),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn typed_letters_are_never_lost(genko in any::<bool>(), acts in proptest::collection::vec(act(), 1..20)) {
        let (have, typed, text) = run(genko, &acts);
        prop_assert_eq!(have, typed, "{:?}", text);
    }
}
