//! Copying to another window keeps footnotes, furigana, math, pictures, tables and formatting.
//! The tests do not touch the clipboard of the person using the PC, but use a stand-in.

mod common;

use std::cell::RefCell;

use egui::Event;
use egui_kittest::Harness;
use postword::App;
use postword::app::clip;
use pw_canvas::ClipLink;
use pw_model::{Block, BlockAttrs, BlockKind, Document, IdGen, ImageData, Mark, MarkKind, Picture, Position, Selection};

type Held = Option<(String, Option<Vec<u8>>)>;

thread_local! {
    static CLIP: RefCell<Held> = const { RefCell::new(None) };
}

fn link() -> ClipLink {
    ClipLink {
        write: |_, t, b| {
            CLIP.set(Some((t.into(), clip::pack(b))));
            true
        },
        read: |t| CLIP.with_borrow(|c| c.as_ref().filter(|c| c.0 == t).and_then(|c| clip::unpack(c.1.as_ref()?))),
    }
}

fn window(doc: Document) -> Harness<'static, App> {
    let mut app = App::new(doc, None);
    app.canvas_mut().set_clip_link(Some(link()));
    common::show(app, (1000.0, 700.0), 0.25, 3)
}

fn copy_all(h: &mut Harness<'static, App>, ev: Event) {
    let all = pw_canvas::edit::select_all(h.state().session().doc());
    select(h, all);
    h.event(ev);
    h.run_steps(2);
}

fn select(h: &mut Harness<'static, App>, sel: Selection) {
    let doc = h.state().session().doc().clone();
    h.state_mut().canvas_mut().set_selection(&doc, sel);
    h.state_mut().canvas_mut().focus();
    h.run_steps(2);
}

/// Pastes the text of the clipboard (in the form the window receives it).
fn paste(h: &mut Harness<'static, App>) {
    let t = CLIP.with_borrow(|c| c.as_ref().unwrap().0.clone());
    assert!(!t.is_empty(), "字が空だと、貼り付けが窓に届かない");
    h.event(Event::Paste(t));
    h.run_steps(2);
}

/// The contents without the IDs and the numbers of horizontal-in-vertical runs.
fn shape(blocks: &[Block]) -> Vec<(BlockAttrs, String, Vec<Mark>)> {
    let mark = |m: &Mark| if matches!(m.kind, MarkKind::Tcy(_)) { Mark::new(MarkKind::Tcy(0), m.range.clone()) } else { m.clone() };
    blocks.iter().map(|b| (b.attrs.clone(), b.text().to_string(), b.marks().iter().map(mark).collect())).collect()
}

fn everything() -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let para = |m: &mut Document, kind, src: &str, extra: Vec<Mark>| {
        let (t, mut marks) = pw_model::read_source(src);
        marks.extend(extra);
        m.new_block(BlockAttrs::new(kind), &t).with_marks(marks)
    };
    let tcy = Mark::new(MarkKind::tcy(), 0..2);
    let mut v = vec![
        para(&mut m, BlockKind::Paragraph, "12 本文<footnote>注の文</footnote>と<ruby>漢字<rt>かんじ</rt></ruby>と$x^2$", vec![tcy, Mark::new(MarkKind::Bold, 3..5)]),
        para(&mut m, BlockKind::Heading(2), "見出し", vec![Mark::new(MarkKind::Font("M+".into()), 0..2)]),
        para(&mut m, BlockKind::ListItem { ordered: true, depth: 1 }, "  空白の\tある項目 ", vec![Mark::new(MarkKind::Link("https://example.com/?a=1&b".into()), 2..4)]),
        para(&mut m, BlockKind::Paragraph, "", vec![]),
    ];
    let image = ImageData::new("a.png", "image/png", vec![1, 2, 3, 4], Some((3, 2)));
    let mut p = Picture::new(image, 40);
    p.alt = "絵の説明".into();
    v.push(m.new_block(BlockAttrs::picture(p), ""));
    let rows = vec![vec!["月".to_string(), "数".into()], vec!["4 月\n（春）".into(), "\"1,200\"".into()]];
    v.extend(pw_model::table_blocks(&mut m, 1, &rows, 2, true));
    v.push(para(&mut m, BlockKind::Paragraph, "終わり", vec![]));
    v[1].attrs.break_before = true;
    Document::from_blocks(v, IdGen::fixed(2)).unwrap()
}

#[test]
fn everything_goes_to_another_window() {
    let doc = everything();
    let mut a = window(doc.clone());
    copy_all(&mut a, Event::Copy);
    let mut b = window(Document::new());
    b.state_mut().canvas_mut().focus();
    b.run_steps(2);
    paste(&mut b);
    assert_eq!(shape(b.state().session().doc().blocks()), shape(doc.blocks()));
}

/// The same when it is cut and moved to another window.
#[test]
fn cutting_moves_everything() {
    let doc = everything();
    let mut a = window(doc.clone());
    copy_all(&mut a, Event::Cut);
    let mut b = window(Document::new());
    b.state_mut().canvas_mut().focus();
    b.run_steps(2);
    paste(&mut b);
    assert_eq!(shape(b.state().session().doc().blocks()), shape(doc.blocks()));
}

/// Cutting only the number of a footnote and pasting it brings the footnote back.
#[test]
fn a_footnote_alone_can_be_moved() {
    let doc = common::with_source("本文<footnote>注の文</footnote>の続き");
    let id = doc.blocks()[0].id.clone();
    let at = |n| Position::new(id.clone(), n);
    let mut a = window(doc);
    select(&mut a, Selection { anchor: at(2), focus: at(3) });
    a.event(Event::Cut);
    a.run_steps(2);
    assert!(a.state().session().doc().blocks()[0].footnotes().is_empty());
    select(&mut a, Selection::caret(at(5)));
    paste(&mut a);
    assert_eq!(a.state().session().doc().blocks()[0].footnotes(), [(5, "注の文")]);
}

/// Even if the text is the same, what was copied later in the other window is pasted.
#[test]
fn the_latest_copy_wins() {
    let mut a = window(common::with_source("<ruby>漢字<rt>かんじ</rt></ruby>"));
    let mut b = window(common::with_source("漢字"));
    copy_all(&mut a, Event::Copy);
    copy_all(&mut b, Event::Copy);
    let end = Position::new(a.state().session().doc().blocks()[0].id.clone(), 2);
    select(&mut a, Selection::caret(end));
    paste(&mut a);
    let doc = a.state().session().doc();
    assert_eq!(doc.blocks()[0].source(), "<ruby>漢字<rt>かんじ</rt></ruby>漢字");
}

/// If it cannot be put on the clipboard, it is not cut (nothing is removed that was not copied).
#[test]
fn nothing_is_cut_when_the_clipboard_is_busy() {
    let mut a = window(common::with_source("大事な文"));
    a.state_mut().canvas_mut().set_clip_link(Some(ClipLink { write: |_, _, _| false, read: |_| None }));
    copy_all(&mut a, Event::Cut);
    assert_eq!(a.state().session().doc().plain_text(), "大事な文");
    assert_eq!(a.state().message(), Some(pw_i18n::tr("cut-failed").as_str()));
    // The same for "Cut" on the ribbon
    let ctx = a.ctx.clone();
    a.state_mut().run(pw_core::ids::CUT, &ctx);
    a.run_steps(2);
    assert_eq!(a.state().session().doc().plain_text(), "大事な文");
}
