//! Adding and removing page breaks.
//!
//! Documents are written as one line of characters: `/` separates paragraphs, `^` at the start is a page
//! break, `#` is a picture, `|` is a table of 1 row and 2 columns, `・` is a list item and `*` is a heading.

use pw_model::{BlockAttrs, BlockKind, Document, IdGen, ImageData, ModelError, Picture, Position, Selection, Session, table_blocks};

use crate::edit::{self, BrokeBefore, insert_page_break as insert};
use crate::table::{self, TableOp};
use crate::picture;

fn image() -> Picture {
    Picture::new(ImageData::new("a.png", "image/png", vec![1, 2], Some((40, 20))), 600)
}

fn session(s: &str) -> Session {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let mut blocks = Vec::new();
    for (n, t) in s.split('/').enumerate() {
        let (on, t) = t.strip_prefix('^').map_or((false, t), |t| (true, t));
        let mut new = match t {
            "#" => vec![m.new_block(BlockAttrs::picture(image()), "")],
            "|" => table_blocks(&mut m, n as u32 + 1, &[vec!["左".into(), "右".into()]], 2, false),
            _ => {
                let item = BlockKind::ListItem { ordered: true, depth: 0 };
                let (kind, t) = t.strip_prefix('・').map(|t| (item, t)).or(t.strip_prefix('*').map(|t| (BlockKind::Heading(1), t))).unwrap_or((BlockKind::Paragraph, t));
                vec![m.new_block(BlockAttrs::new(kind), t)]
            }
        };
        new[0].attrs.break_before = on;
        blocks.extend(new);
    }
    Session::new(Document::from_blocks(blocks, IdGen::fixed(2)).unwrap())
}

fn show(s: &Session) -> String {
    let d = s.doc();
    d.check_invariants().unwrap();
    let mut out = Vec::new();
    for (i, b) in d.blocks().iter().enumerate() {
        let mark = if d.page_break_at(i) { "^" } else { "" };
        out.push(match b.kind() {
            BlockKind::Cell(_) if d.page_break_owner(i) < i => continue,
            BlockKind::Cell(_) => format!("{mark}|"),
            BlockKind::Picture => format!("{mark}#"),
            BlockKind::Toc(_) => format!("{mark}%"),
            BlockKind::ListItem { .. } => format!("{mark}・{}", b.text()),
            BlockKind::Heading(_) => format!("{mark}*{}", b.text()),
            BlockKind::Paragraph => format!("{mark}{}", b.text()),
        });
    }
    out.join("/")
}

fn at(s: &Session, i: usize, o: usize) -> Position {
    Position::new(s.doc().blocks()[i].id.clone(), o)
}

fn sel(s: &Session, (i, o): (usize, usize), (j, p): (usize, usize)) -> Selection {
    Selection { anchor: at(s, i, o), focus: at(s, j, p) }
}

/// Selects `a` to `b` of `from`, applies `f`, and returns the document and the caret (paragraph number and
/// position). Also checks that one Ctrl+Z restores it.
fn run(from: &str, a: (usize, usize), b: (usize, usize), f: impl Fn(&mut Session, &Selection) -> Result<Selection, ModelError>) -> (String, (usize, usize)) {
    let mut s = session(from);
    let before = show(&s);
    let range = sel(&s, a, b);
    let end = f(&mut s, &range).unwrap();
    let after = show(&s);
    let caret = (s.doc().index_of(&end.focus.block).unwrap(), end.focus.offset);
    if after != before {
        s.undo();
        assert_eq!(show(&s), before, "1 回で戻る: {from}");
        assert!(!s.can_undo());
        s.redo();
        assert_eq!(show(&s), after);
    }
    (after, caret)
}

fn ins(from: &str, a: (usize, usize), b: (usize, usize)) -> (String, (usize, usize), Option<BrokeBefore>) {
    let what = std::cell::Cell::new(None);
    let r = run(from, a, b, |s, sel| {
        let (sel, w) = insert(s, sel, 0)?;
        what.set(w);
        Ok(sel)
    });
    (r.0, r.1, what.get())
}

#[test]
fn inserting() {
    let go = |from: &str, i, o| ins(from, (i, o), (i, o));
    let text = |s: &str, at| (s.to_string(), at, None);
    assert_eq!(go("一二/三", 0, 1), text("一/^二/三", (1, 0)), "途中");
    assert_eq!(go("一/二", 1, 0), text("一/^二", (1, 0)), "頭では分けない");
    assert_eq!(go("一/二", 0, 1), text("一/^/二", (1, 0)), "終わり");
    assert_eq!(go("*見出し/二", 0, 3), text("*見出し/^/二", (1, 0)), "見出しの次は段落");
    assert_eq!(go("・一/・二", 0, 1), text("・一/^・/・二", (1, 0)), "箇条書きは続く");
    assert_eq!(go("・一二/・三", 0, 1), text("・一/^・二/・三", (1, 0)));
    assert_eq!(go("一/^二", 1, 0), text("一/^/^二", (2, 0)), "続けて 2 つで白いページ");
    assert_eq!(go("一/二", 0, 0), text("/^一/二", (1, 0)), "文書の最初");
    assert_eq!(go("一/^二三", 1, 1), text("一/^二/^三", (2, 0)), "前の半分のものは残る");
    // If there is a selection, deletes it first
    assert_eq!(ins("一二三", (0, 1), (0, 2)), text("一/^三", (1, 0)));
    assert_eq!(ins("一二/^三四", (0, 1), (1, 1)), text("一/^四", (1, 0)));
    assert_eq!(ins("一/二三/四", (1, 0), (1, 1)), text("一/^三/四", (1, 0)));
}

#[test]
fn inserting_at_tables_and_pictures() {
    let go = |from: &str, i| ins(from, (i, 0), (i, 0));
    let t = Some(BrokeBefore::Table);
    let p = Some(BrokeBefore::Picture);
    assert_eq!(go("一/|/二", 2), ("一/^|/二".into(), (2, 0), t), "どのセルでも表の前");
    assert_eq!(go("一/^|/二", 2), ("一/^|/二".into(), (2, 0), None));
    assert_eq!(go("|/二", 1), ("/^|/二".into(), (2, 0), t));
    assert_eq!(go("一/#", 1), ("一/^#".into(), (1, 0), p));
    assert_eq!(go("一/^#", 1), ("一/^#".into(), (1, 0), None));
    assert_eq!(go("#/一", 0), ("/^#/一".into(), (1, 0), p));
}

#[test]
fn removing_with_keys() {
    let back = |from: &str, i, o| run(from, (i, o), (i, o), |s, sel| edit::backspace(s, sel, 0));
    let del = |from: &str, i, o| run(from, (i, o), (i, o), |s, sel| edit::delete_forward(s, sel, 0));
    let text = |s: &str, at: (usize, usize)| (s.to_string(), at);
    assert_eq!(back("一/^二", 1, 0), text("一/二", (1, 0)), "段落はつながない");
    assert_eq!(back("一/^・二", 1, 0), text("一/・二", (1, 0)), "箇条書きのまま");
    assert_eq!(back("一/^|", 1, 0), text("一/|", (1, 0)));
    assert_eq!(back("一/^二", 1, 1), text("一/^", (1, 0)));
    assert_eq!(del("一/^二", 0, 1), text("一/二", (0, 1)));
    assert_eq!(del("一/^|", 0, 1), text("一/|", (0, 1)));
    assert_eq!(del("一/^#", 0, 1), text("一/#", (0, 1)));
    assert_eq!(del("^一/二", 0, 1), text("一二", (0, 1)));
    // An attribute without effect (at the start of the document) does not waste a press of Backspace
    assert_eq!(back("^・一", 0, 0), text("一", (0, 0)));
    // Selects the line and removes it
    assert_eq!(run("一/^二", (0, 1), (0, 1), |s, sel| edit::remove_page_break(s, sel, &s.doc().blocks()[1].id.clone(), 0)), text("一/二", (0, 1)));
}

#[test]
fn removing_with_a_selection() {
    let del = |from: &str, a, b| run(from, a, b, |s, sel| edit::backspace(s, sel, 0)).0;
    assert_eq!(del("一二/^三四", (0, 1), (1, 1)), "一四");
    assert_eq!(del("一/^二/^三/四", (0, 1), (2, 1)), "一/四");
    assert_eq!(del("一/^二三/四", (1, 0), (2, 0)), "一/^四", "始まりの段落の前のものは範囲の外");
    assert_eq!(del("一/^|/二", (0, 1), (3, 0)), "一二", "表ごと");
    assert_eq!(del("一/^#/二", (0, 1), (2, 1)), "一");
    assert_eq!(del("一/^二/|", (0, 0), (2, 1)), "/|");
}

#[test]
fn a_break_stays_when_its_paragraph_goes() {
    assert_eq!(run("一/^/|", (1, 0), (1, 0), |s, sel| edit::delete_forward(s, sel, 0)).0, "一/^/|".replace("^/|", "^|"));
    assert_eq!(run("一/^#/二", (1, 0), (1, 0), |s, sel| picture::delete(s, sel, &sel.focus.block.clone(), 0)).0, "一/^二");
    assert_eq!(run("一/^", (1, 0), (1, 0), |s, sel| picture::insert(s, sel, &picture::Place::Caret, vec![image()], 0)).0, "一/^#");
    assert_eq!(run("一/^/二", (1, 0), (1, 0), |s, sel| table::insert_table(s, sel, &[vec!["左".into(), "右".into()]], true, 0)).0, "一/^|//二", "空の段落は表の後ろに残る");
    let cmd = |c: TableOp| run("一/^|/二", (1, 0), (1, 0), move |s, sel| table::apply(s, sel, c, 0)).0;
    assert_eq!(cmd(TableOp::RowAbove), "一/^|/二");
    assert_eq!(cmd(TableOp::ColLeft), "一/^|/二");
    assert_eq!(cmd(TableOp::DeleteCol), "一/^|/二");
    assert_eq!(cmd(TableOp::DeleteTable), "一/^二");
}

#[test]
fn enter_and_typing_keep_the_break() {
    assert_eq!(run("一/^二三", (1, 1), (1, 1), |s, sel| edit::split(s, sel, 0)).0, "一/^二/三");
    assert_eq!(run("一/^二三", (1, 0), (1, 0), |s, sel| edit::split(s, sel, 0)).0, "一/^/二三");
    assert_eq!(run("一/^二三", (1, 0), (1, 2), |s, sel| edit::insert_text(s, sel, "四", &[], 0)).0, "一/^四");
    assert_eq!(run("一/^二", (1, 0), (1, 0), |s, sel| edit::set_kind(s, sel, BlockKind::Heading(1), 0)).0, "一/^*二");
}

/// The page break character in text copied from word processors.
#[test]
fn form_feeds_become_breaks() {
    let paste = |from: &str, i, o, t: &str| run(from, (i, o), (i, o), |s, sel| edit::insert_text(s, sel, t, &[], 0)).0;
    assert_eq!(paste("", 0, 0, "一\n\u{C}二"), "一/^二");
    assert_eq!(paste("", 0, 0, "一\u{C}二\n三"), "一/^二/三");
    assert_eq!(paste("", 0, 0, "一\n\u{C}\n二"), "一/^二");
    assert_eq!(paste("", 0, 0, "一\r\n\u{C}\r\n二"), "一/^二");
    assert_eq!(paste("", 0, 0, "一\n\u{C}\u{C}二"), "一/^/^二");
    assert_eq!(paste("甲乙", 0, 1, "一\u{C}二"), "甲一/^二乙");
    assert_eq!(paste("甲/|", 1, 0, "一\u{C}二"), "甲/|", "セルの中では改ページしない");
}

#[test]
fn copying_takes_the_breaks_inside() {
    let copy = |from: &str, a, b, to: &str, i, o| {
        let s = session(from);
        let blocks = edit::copy_blocks(s.doc(), &sel(&s, a, b));
        run(to, (i, o), (i, o), move |s, sel| edit::insert_blocks(s, sel, &blocks, 0)).0
    };
    assert_eq!(copy("一/^二/^三", (0, 0), (2, 1), "甲/", 1, 0), "甲/一/^二/^三");
    assert_eq!(copy("一/^二/三", (1, 0), (2, 1), "甲/", 1, 0), "甲/二/三", "範囲の前のものは写さない");
    assert_eq!(copy("一/^#/二", (0, 0), (2, 1), "甲/", 1, 0), "甲/一/^#/二");
    let s = session("一/^二");
    assert_eq!(edit::selected_text(s.doc(), &edit::select_all(s.doc())), "一\n二", "文字として写すときは入れない");
}
