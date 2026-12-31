//! The document does not break however the table of contents, the look, the size of the text, vertical
//! writing, AI proposals, and saving and opening again are combined at random.
//!
//! - The look, the layout, page view, saving, and receiving and rejecting proposals do not change a single
//!   paragraph
//! - Approval changes only what the proposal is about
//! - After saving and opening again, it is the same document. The laid out pages have all of the text
//! - Undoing everything brings back the paragraphs as they were when opened

mod common;

use egui::accesskit::Role;
use egui::{Event, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::App;
use postword::ai::PanelAction;
use proptest::prelude::*;
use pw_core::command::ids;
use pw_core::{AiPolicy, Edit, EditKind};
use pw_i18n::tr;
use pw_model::{Block, BlockAttrs, BlockKind, BodyText, Document, IdGen, ImageData, MarkKind, Mode, Picture, Position, Selection};

#[derive(Clone, Debug)]
enum Act {
    Caret(usize, usize, Option<(usize, usize)>),
    Type,
    Key(u8),
    Toc,
    Break,
    Theme(usize),
    Color(usize),
    CloseList,
    Styles(usize, u8),
    Body(u16),
    Mode(bool),
    Pages,
    Propose(u8, usize),
    Accept(usize),
    Reject(usize),
    Revert,
    Undo(usize),
    Redo(usize),
    Save(bool),
}

fn act() -> impl Strategy<Value = Act> {
    let n = || any::<usize>();
    prop_oneof![
        5 => (n(), n(), proptest::option::of((0usize..4, n()))).prop_map(|(b, o, s)| Act::Caret(b, o, s)),
        3 => Just(Act::Type),
        4 => (0u8..4).prop_map(Act::Key),
        3 => Just(Act::Toc),
        2 => Just(Act::Break),
        3 => (0usize..5).prop_map(Act::Theme),
        2 => (0usize..6).prop_map(Act::Color),
        1 => Just(Act::CloseList),
        2 => (0usize..4, 0u8..4).prop_map(|(k, b)| Act::Styles(k, b)),
        1 => (50u16..400).prop_map(Act::Body),
        2 => any::<bool>().prop_map(Act::Mode),
        1 => Just(Act::Pages),
        5 => (0u8..5, n()).prop_map(|(k, b)| Act::Propose(k, b)),
        3 => n().prop_map(Act::Accept),
        2 => n().prop_map(Act::Reject),
        1 => Just(Act::Revert),
        3 => (1usize..4).prop_map(Act::Undo),
        2 => (1usize..4).prop_map(Act::Redo),
        2 => any::<bool>().prop_map(Act::Save),
    ]
}

fn start() -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let mut out = Vec::new();
    let mut add = |m: &mut Document, kind: BlockKind, src: &str| {
        let (t, marks) = pw_model::read_source(src);
        out.push(m.new_block(BlockAttrs::new(kind), &t).with_marks(marks));
    };
    add(&mut m, BlockKind::Heading(1), "大見出<ruby>図鑑<rt>ずかん</rt></ruby>");
    add(&mut m, BlockKind::Paragraph, "吾輩は<ruby>猫<rt>ねこ</rt></ruby>である<footnote>注釈文</footnote>。名前は$x^2$まだ無い。");
    add(&mut m, BlockKind::Heading(2), "中見出<footnote>見出の注</footnote>");
    add(&mut m, BlockKind::ListItem { ordered: true, depth: 0 }, "項目一");
    add(&mut m, BlockKind::Paragraph, "");
    let png = pw_image::Pixels { width: 3, height: 2, rgba: vec![9; 24] }.to_png().unwrap();
    out.push(m.new_block(BlockAttrs::picture(Picture::new(ImageData::new("a.png", "image/png", png, Some((3, 2))), 500)), ""));
    let rows: Vec<Vec<String>> = [["甲", "乙"], ["丙", ""]].iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect();
    out.extend(pw_model::table_blocks(&mut m, 1, &rows, 2, true));
    out.push(m.new_block(BlockAttrs::new(BlockKind::Heading(3)), "小見出"));
    out.push(m.new_block(BlockAttrs::new(BlockKind::Paragraph), "終段落。"));
    Document::from_blocks(out, IdGen::fixed(2)).unwrap()
}

/// What stays after saving, for each paragraph.
fn shape(d: &Document) -> Vec<String> {
    let mut tables = Vec::new();
    d.blocks()
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let mut k = b.kind();
            if let BlockKind::Cell(c) = &mut k {
                if !tables.contains(&c.table) {
                    tables.push(c.table);
                }
                c.table = tables.iter().position(|t| *t == c.table).unwrap() as u32;
            }
            format!("{} {k:?} {:?} {} {}", b.id, b.source(), b.picture().is_some(), d.page_break_at(i))
        })
        .collect()
}

fn doc<'a>(h: &'a Harness<'_, App>) -> &'a Document {
    h.state().session().doc()
}

fn run(h: &mut Harness<'_, App>, c: pw_core::command::CommandId) {
    let ctx = h.ctx.clone();
    h.state_mut().run(c, &ctx);
    h.run_steps(2);
}

fn press(h: &mut Harness<'_, App>, role: Role, name: &str) {
    if let Some(n) = h.query_by_role_and_label(role, name).filter(|n| !n.accesskit_node().is_disabled()) {
        n.click_accesskit();
        h.run_steps(2);
    }
}

/// The characters on the laid out pages, and those that should be in the text (only kanji; the table of
/// contents adds the same characters, so only missing ones are looked at).
fn missing_on_pages(d: &Document) -> Vec<char> {
    let kanji = |s: &str| s.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).collect::<Vec<_>>();
    let laid = pw_export::layout::layout(d, "題").unwrap();
    let mut have = Vec::new();
    for i in laid.pages.iter().flat_map(|p| &p.items) {
        let r = match i {
            pw_page::Item::Glyphs(r) => r,
            pw_page::Item::Cell(c) => &c.run,
            _ => continue,
        };
        r.glyphs.iter().for_each(|g| have.extend(kanji(&g.text)));
    }
    let notes = d.blocks().iter().flat_map(|b| b.marks().iter()).filter_map(|m| if let MarkKind::Footnote(t) = &m.kind { Some(kanji(&t.to_string())) } else { None });
    let mut want: Vec<char> = d.blocks().iter().flat_map(|b| kanji(b.text())).chain(notes.flatten()).collect();
    want.retain(|c| {
        let at = have.iter().position(|x| x == c);
        at.map(|i| have.swap_remove(i)).is_none()
    });
    want
}

/// Checks that it is the same after saving and opening again, and that the laid out pages have all the
/// characters.
fn saved(h: &mut Harness<'_, App>, path: &std::path::Path) -> Result<Document, TestCaseError> {
    h.state_mut().save_to(&path).unwrap();
    let d = doc(h).clone();
    let back = pw_export::load(&std::fs::read(&path).unwrap()).unwrap().doc;
    prop_assert_eq!(shape(&back), shape(&d), "保存して開き直したもの");
    prop_assert_eq!((&back.look, back.body_text, back.mode), (&d.look, d.body_text, d.mode));
    let lost = missing_on_pages(&d);
    prop_assert!(lost.is_empty(), "ページにない字 {:?} {:#?}", lost, shape(&d));
    pw_export::docx::write(&d, "題").unwrap();
    Ok(d)
}

/// With `ready`, starts from where a table of contents and a theme have been put in.
fn check(ready: bool, acts: Vec<Act>) -> Result<(), TestCaseError> {
    let _lang = pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja"));
    let dir = std::env::temp_dir().join(format!("lenpitsu-combo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("文書.epub");
    let mut app = App::new(start(), None);
    app.set_autosave_root(None);
    let mut h: Harness<'_, App> = common::show(app, (1000.0, 700.0), 0.25, 2);
    h.state_mut().canvas_mut().focus();
    let mut first = doc(&h).blocks().to_vec();
    let mut next = 0x5000u32;
    let mut fresh = || {
        next += 1;
        char::from_u32(next).unwrap().to_string()
    };
    let begin = if ready { vec![Act::Caret(1, 0, None), Act::Toc, Act::Theme(1), Act::CloseList] } else { vec![] };
    for a in begin.into_iter().chain(acts) {
        let before = doc(&h).blocks().to_vec();
        let look = doc(&h).look.clone();
        let mut same = true;
        match &a {
            Act::Caret(b, o, to) => {
                let d = doc(&h).clone();
                let at = |b: usize, o: usize| {
                    let b = &d.blocks()[b % d.blocks().len()];
                    Position::new(b.id.clone(), o % (b.len() + 1))
                };
                let b = b % d.blocks().len();
                let anchor = at(b, *o);
                let focus = to.map_or(anchor.clone(), |(n, o)| at(b + n, o));
                h.state_mut().canvas_mut().set_selection(&d, Selection { anchor, focus });
                h.state_mut().canvas_mut().focus();
            }
            Act::Type => {
                same = false;
                h.event(Event::Text(fresh()));
            }
            Act::Key(k) => {
                same = false;
                h.key_press([Key::Enter, Key::Backspace, Key::Delete, Key::Tab][usize::from(*k)]);
            }
            Act::Toc | Act::Break => {
                same = false;
                run(&mut h, if matches!(a, Act::Toc) { ids::INSERT_TOC } else { ids::PAGE_BREAK });
            }
            Act::Theme(i) | Act::Color(i) => {
                let theme = matches!(a, Act::Theme(_));
                let key = if theme { format!("look-theme-{}", pw_model::Look::THEMES[*i]) } else { ["look-black-only", "look-indigo", "look-green", "look-crimson", "look-brown", "look-purple"][*i].into() };
                if h.query_by_role_and_label(Role::RadioButton, &tr(&key)).is_none() {
                    run(&mut h, if theme { ids::THEME } else { ids::COLORS });
                }
                press(&mut h, Role::RadioButton, &tr(&key));
            }
            Act::CloseList => h.key_press(Key::Escape),
            Act::Styles(k, b) => {
                if h.query_by_role_and_label(Role::Tab, &tr("cmd-home-heading1")).is_none() {
                    run(&mut h, ids::EDIT_STYLES);
                }
                press(&mut h, Role::Tab, &tr(["cmd-home-style_body", "cmd-home-heading1", "cmd-home-heading2", "cmd-home-heading3"][*k]));
                match b {
                    0 => press(&mut h, Role::CheckBox, &tr("look-center")),
                    1 => press(&mut h, Role::RadioButton, &tr("look-regular")),
                    2 => press(&mut h, Role::Button, &tr("look-reset")),
                    _ => press(&mut h, Role::Button, &tr("look-reset-all")),
                }
            }
            Act::Body(size) => h.state_mut().set_body_text(BodyText::with_ratio(*size, 1.75)),
            Act::Mode(genko) => h.state_mut().set_mode(if *genko { Mode::Genko } else { Mode::Yokogaki }),
            Act::Pages => {
                let on = h.state().page_view_open();
                run(&mut h, if on { ids::VIEW_EDIT } else { ids::VIEW_PAGE });
            }
            Act::Propose(k, b) => {
                let (s, ai) = h.state_mut().session_and_ai();
                let id = s.doc().blocks()[b % s.doc().blocks().len()].id.clone();
                let e = match k {
                    0 => Edit::block(id, EditKind::Replace, fresh()),
                    1 => Edit::block(id, EditKind::InsertAfter, format!("## {}\n{}", fresh(), fresh())),
                    2 => Edit::block(id, EditKind::Delete, ""),
                    3 => Edit::page_break(id, true),
                    _ => Edit::page_break(id, false),
                };
                let _ = ai.queue.submit(s.doc(), AiPolicy::Approval, "test", s.doc().rev(), vec![e], "", "");
            }
            Act::Accept(k) | Act::Reject(k) => {
                let pending = h.state().ai().pending_edits();
                if let Some((id, i, target)) = pending.get(k % pending.len().max(1)).cloned() {
                    if matches!(a, Act::Reject(_)) {
                        h.state_mut().ai_action(PanelAction::Reject(id, Some(i)));
                    } else {
                        same = false;
                        h.state_mut().ai_action(PanelAction::Accept(id, Some(i)));
                        // In paragraphs that are not concerned, neither the text nor the marks change (the
                        // mark of a page break may move to the one next to it)
                        for b in before.iter().filter(|b| Some(&b.id) != target.as_ref()) {
                            let now = doc(&h).block(&b.id);
                            prop_assert_eq!(now.map(Block::source), Some(b.source()), "承認で、対象でない段落が変わった");
                        }
                    }
                }
            }
            Act::Revert => {
                same = false;
                h.state_mut().ai_action(PanelAction::Revert(None));
            }
            Act::Undo(n) | Act::Redo(n) => {
                same = false;
                for _ in 0..*n {
                    run(&mut h, if matches!(a, Act::Undo(_)) { ids::UNDO } else { ids::REDO });
                }
            }
            Act::Save(open) => {
                let d = saved(&mut h, &path)?;
                if *open {
                    h.state_mut().open_path(&path);
                    first = doc(&h).blocks().to_vec();
                    prop_assert_eq!(shape(doc(&h)), shape(&d));
                    h.state_mut().canvas_mut().focus();
                    same = false;
                }
            }
        }
        h.run_steps(2);
        doc(&h).check_invariants().unwrap();
        if same {
            prop_assert_eq!(doc(&h).blocks(), &before[..], "{:?} が段落を変えた", a);
        }
        // A key may press a sample in the open list (Enter)
        if matches!(a, Act::Caret(..) | Act::Type | Act::Toc | Act::Break | Act::Mode(_) | Act::Pages | Act::Propose(..) | Act::Accept(..) | Act::Reject(_)) {
            prop_assert_eq!(&doc(&h).look, &look, "{:?} が見た目を変えた", a);
        }
    }
    let end = saved(&mut h, &path)?.blocks().to_vec();
    let mut n = 0;
    while h.state().session().can_undo() {
        run(&mut h, ids::UNDO);
        n += 1;
        prop_assert!(n < 1000);
    }
    prop_assert_eq!(doc(&h).blocks(), &first[..], "全部取り消したもの");
    for _ in 0..n {
        run(&mut h, ids::REDO);
    }
    if !h.state().session().can_redo() {
        prop_assert_eq!(doc(&h).blocks(), &end[..], "全部やり直したもの");
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("LENPITSU_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(40),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn new_features_together_never_break_the_document(ready in any::<bool>(), acts in proptest::collection::vec(act(), 1..50)) {
        check(ready, acts)?;
    }
}
