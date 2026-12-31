//! However many editing operations follow each other at random, text that was not touched does not disappear
//! or change.
//!
//! Checked after each operation:
//! - Apart from the selection and the inserted letters, not one letter of the document changes
//! - What was copied has all the letters of the selection
//! - An operation that fails does not change the document. Undoing and redoing gives the same document
//!
//! At the end, undoing everything gives the first document and redoing everything gives the last one, also
//! after saving and opening it again.

use proptest::prelude::*;
use proptest::sample::select;
use pw_canvas::edit;
use pw_canvas::table::{self, TableOp};
use pw_model::{Block, BlockAttrs, BlockKind, Document, IdGen, ImageData, Look, MarkKind, Mode, Op, Picture, Position, Selection, Session, Toc};

const TEXTS: &[&str] = &[
    "あ", "漢字", "abc ", "👨\u{200d}👩\u{200d}👧", "🇯", "🏽", "👍", "\u{200d}", "か\u{3099}", "\u{3099}", "、", "「", "12", "\u{3000}", " ", "一行\n二行", "\n", "a\tb", "x\u{b}y", "前\u{c}後", "\u{200b}", "\u{202e}",
];

#[derive(Clone, Debug)]
enum Act {
    Type(&'static str, bool),
    Overwrite(&'static str),
    Backspace,
    Delete,
    Enter,
    /// Copies (cuts if true) and pastes somewhere else.
    Move(bool, (usize, usize)),
    PageBreak,
    Mark(u8),
    Kind(u8),
    Ruby,
    Note(bool),
    Table(usize, usize),
    TableOp(u8),
    NextCell(bool),
    /// Inserts a table of contents (moves there if there is one). With a number, changes the settings of the
    /// selected one (3 deletes it).
    Toc(Option<u8>),
    /// Changes the look. If true, after taking back the change just before (as when trying several in a row
    /// in the list).
    Look(usize, bool),
    Undo,
    Redo,
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        5 => (select(TEXTS), any::<bool>()).prop_map(|(t, b)| Act::Type(t, b)),
        1 => select(TEXTS).prop_map(Act::Overwrite),
        3 => Just(Act::Backspace),
        2 => Just(Act::Delete),
        3 => Just(Act::Enter),
        5 => (any::<bool>(), any::<(usize, usize)>()).prop_map(|(c, p)| Act::Move(c, p)),
        1 => Just(Act::PageBreak),
        2 => (0u8..6).prop_map(Act::Mark),
        2 => (0u8..7).prop_map(Act::Kind),
        1 => Just(Act::Ruby),
        2 => any::<bool>().prop_map(Act::Note),
        1 => (1usize..4, 1usize..4).prop_map(|(r, c)| Act::Table(r, c)),
        2 => (0u8..8).prop_map(Act::TableOp),
        1 => any::<bool>().prop_map(Act::NextCell),
        2 => proptest::option::of(0u8..4).prop_map(Act::Toc),
        1 => (0usize..5, any::<bool>()).prop_map(|(t, b)| Act::Look(t, b)),
        1 => Just(Act::Undo),
        1 => Just(Act::Redo),
    ]
}

/// An operation, and what is selected before it (`None` leaves it as it was after the previous operation).
type Step = (Act, Option<((usize, usize), Option<(usize, usize)>)>);

fn step() -> impl Strategy<Value = Step> {
    (act(), proptest::option::of((any::<(usize, usize)>(), proptest::option::of((0usize..4, any::<usize>())))))
}

/// The first document. It has one each of a heading, a list, a picture, a table, furigana, a footnote and
/// math.
fn start() -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let mut out = Vec::new();
    let mut add = |m: &mut Document, kind: BlockKind, src: &str| {
        let (t, marks) = pw_model::read_source(src);
        let b = m.new_block(BlockAttrs::new(kind), &t).with_marks(marks);
        out.push(b);
    };
    add(&mut m, BlockKind::Heading(1), "見出し");
    add(&mut m, BlockKind::Paragraph, "吾輩は<ruby>猫<rt>ねこ</rt></ruby>である<footnote>注の文</footnote>。名前は$x^2$まだ無い。");
    add(&mut m, BlockKind::Paragraph, "");
    add(&mut m, BlockKind::ListItem { ordered: false, depth: 0 }, "項目 one");
    let png = pw_image::Pixels { width: 3, height: 2, rgba: vec![9; 24] }.to_png().unwrap();
    let picture = Picture::new(ImageData::new("a.png", "image/png", png, Some((3, 2))), 500);
    out.push(m.new_block(BlockAttrs::picture(picture), ""));
    let rows: Vec<Vec<String>> = [["甲", "乙\n二段目"], ["丙", ""]].iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect();
    out.extend(pw_model::table_blocks(&mut m, 1, &rows, 2, true));
    out.push(m.new_block(BlockAttrs::new(BlockKind::Paragraph), "終わりの段落。"));
    Document::from_blocks(out, IdGen::fixed(2)).unwrap()
}

/// The letters of the document one after another, without paragraph breaks.
fn flat(blocks: &[Block]) -> String {
    blocks.iter().map(|b| b.text()).collect()
}

/// A position in `flat` (in bytes).
fn at(d: &Document, p: &Position) -> usize {
    let i = d.index_of(&p.block).expect("選んだ所の段落");
    flat(&d.blocks()[..i]).len() + pw_model::text::byte_offset(d.blocks()[i].text(), p.offset).expect("選んだ所の字")
}

/// Pasting a table into a cell gives text separated by tabs. Tabs are not compared.
fn no_tabs(s: &str) -> String {
    s.replace('\t', "")
}

fn sorted(s: &str) -> Vec<char> {
    let mut c: Vec<char> = s.chars().collect();
    c.sort_unstable();
    c
}

fn place(d: &Document, (b, o): (usize, usize)) -> Position {
    let b = &d.blocks()[b % d.blocks().len()];
    Position::new(b.id.clone(), o % (b.len() + 1))
}

/// The kind of a paragraph. The numbers of tables have no meaning, so they are numbered again in order of
/// appearance.
fn kinds(blocks: &[Block]) -> Vec<BlockKind> {
    let mut tables = Vec::new();
    let mut of = |b: &Block| {
        let Some(mut c) = b.kind().cell() else { return b.kind() };
        if !tables.contains(&c.table) {
            tables.push(c.table);
        }
        c.table = tables.iter().position(|t| *t == c.table).unwrap() as u32;
        BlockKind::Cell(c)
    };
    blocks.iter().map(&mut of).collect()
}

/// The contents of the document (names and kinds of paragraphs, letters, formatting, page breaks).
/// Horizontal-in-vertical text is compared by the ranges set side by side.
fn shape(d: &Document) -> Vec<String> {
    let look = |(i, k): (usize, BlockKind)| {
        let b = &d.blocks()[i];
        // The number of a footnote is itself a superscript link, so other links and superscript do not remain
        // on it (it looks the same)
        let note = |i: usize| b.marks().iter().any(|m| matches!(m.kind, MarkKind::Footnote(_)) && m.range.contains(&i));
        let mut marks: Vec<_> = Vec::new();
        for m in b.marks().iter().filter(|m| !matches!(m.kind, MarkKind::Tcy(_))) {
            // Furigana is compared by range (the mark that keeps it from joining with its neighbor has no
            // meaning when they are apart, and is dropped on saving)
            if let MarkKind::Ruby { text, .. } = &m.kind {
                marks.push(format!("{:?} {text}", m.range));
                continue;
            }
            let hidden = |i: &usize| matches!(m.kind, MarkKind::Link(_) | MarkKind::Superscript) && note(*i);
            marks.extend(m.range.clone().filter(|i| !hidden(i)).map(|i| format!("{i} {:?}", m.kind)));
        }
        marks.sort();
        format!("{} {k:?} {:?} {marks:?} {:?} {}", b.id, b.text(), b.tcy_ranges(), d.page_break_at(i))
    };
    kinds(d.blocks()).into_iter().enumerate().map(look).collect()
}

/// With `genko`, tries a document that was turned into manuscript paper after a table of contents was
/// inserted in horizontal writing (the table of contents is not visible).
fn run(steps: Vec<Step>, genko: Option<usize>) -> Result<(), TestCaseError> {
    let mut s = Session::new(start());
    if let Some(at) = genko {
        let at = Selection::caret(place(s.doc(), (at, 0)));
        let _ = pw_canvas::toc::insert(&mut s, &at, 0);
        let mut d = s.doc().clone();
        d.mode = Mode::Genko;
        s = Session::new(d);
    }
    let first = s.doc().blocks().to_vec();
    let mut sel = Selection::caret(place(s.doc(), (0, 0)));
    let mut tried = None;
    for (n, (act, pick)) in steps.into_iter().enumerate() {
        let now = n as u64 * 100;
        if let Some((a, len)) = pick {
            let anchor = place(s.doc(), a);
            let focus = len.map_or(anchor.clone(), |(more, o)| place(s.doc(), (a.0 % s.doc().blocks().len() + more, o)));
            sel = Selection { anchor, focus };
        }
        sel = edit::clamp_sel(s.doc(), &sel);
        let (from, to) = edit::ordered(s.doc(), &sel);
        let (a, b) = (at(s.doc(), &from), at(s.doc(), &to));
        let old = flat(s.doc().blocks());
        let before = s.doc().blocks().to_vec();
        let gone = format!("{}{}", &old[..a], &old[b..]);
        let with = |t: &str| no_tabs(&format!("{}{t}{}", &old[..a], &old[b..]));
        // The inserted letters are split into paragraphs at line breaks and page breaks
        let plain = |t: &str| t.replace(['\n', '\u{b}', '\u{c}'], "");
        let mut want: Option<String> = Some(no_tabs(&old));
        let mut copied = None;
        let done = match &act {
            Act::Type(t, bold) => {
                want = Some(with(&plain(t)));
                edit::insert_text(&mut s, &sel, t, if *bold { &[MarkKind::Bold] } else { &[] }, now)
            }
            Act::Overwrite(t) => {
                want = (!sel.is_caret()).then(|| with(&plain(t)));
                edit::overwrite_text(&mut s, &sel, t, &[], now)
            }
            Act::Backspace | Act::Delete => {
                want = (!sel.is_caret()).then(|| no_tabs(&gone));
                if matches!(act, Act::Backspace) { edit::backspace(&mut s, &sel, now) } else { edit::delete_forward(&mut s, &sel, now) }
            }
            Act::Enter => {
                want = Some(no_tabs(&gone));
                edit::split(&mut s, &sel, now)
            }
            Act::Move(cut, to) => {
                let blocks = edit::copy_blocks(s.doc(), &sel);
                prop_assert_eq!(no_tabs(&flat(&blocks)), no_tabs(&old[a..b]), "写したもの: {:?}", sel);
                // The same after going through the saved form, as with another window
                if !blocks.is_empty() {
                    let through = postword::app::clip::pack(&blocks).and_then(|b| postword::app::clip::unpack(&b));
                    let look = |b: &[Block]| b.iter().zip(kinds(b)).map(|(b, k)| format!("{k:?} {:?} {}", b.source(), b.picture().is_some())).collect::<Vec<_>>();
                    prop_assert_eq!(through.map(|t| look(&t)), Some(look(&blocks)));
                }
                if *cut && !sel.is_caret() {
                    sel = match edit::backspace(&mut s, &sel, now) {
                        Ok(sel) => sel,
                        Err(e) => return Err(TestCaseError::fail(format!("切り取れない: {e:?} {sel:?} {:#?}", shape(s.doc())))),
                    };
                }
                let rest = flat(s.doc().blocks());
                prop_assert_eq!(&rest, if *cut { &gone } else { &old });
                let to = edit::clamp_sel(s.doc(), &Selection::caret(place(s.doc(), *to)));
                let c = at(s.doc(), &to.focus);
                want = Some(no_tabs(&format!("{}{}{}", &rest[..c], flat(&blocks), &rest[c..])));
                copied = Some(blocks);
                edit::insert_blocks(&mut s, &to, copied.as_ref().unwrap(), now)
            }
            Act::PageBreak => {
                want = None;
                edit::insert_page_break(&mut s, &sel, now).map(|x| x.0)
            }
            Act::Mark(k) => {
                let kind = [MarkKind::Bold, MarkKind::Italic, MarkKind::Underline, MarkKind::Superscript, MarkKind::Link("https://example.com/".into()), MarkKind::Font("M+ 1p".into())];
                edit::toggle_mark(&mut s, &sel, kind[usize::from(*k)].clone(), now)
            }
            Act::Kind(k) => match k {
                0 => edit::set_kind(&mut s, &sel, BlockKind::Paragraph, now),
                1 => edit::set_kind(&mut s, &sel, BlockKind::Heading(2), now),
                2 | 3 => edit::toggle_list(&mut s, &sel, *k == 2, now),
                4 => edit::indent(&mut s, &sel, 1, now),
                5 => edit::toggle_protect(&mut s, &sel, now),
                _ => edit::toggle_tcy(&mut s, &sel, now),
            },
            Act::Ruby => {
                // Only the ranges for which the window opens (furigana that is touched takes all of its base
                // characters, and places with only math, footnotes or spaces are left out)
                let block = s.doc().block(&from.block).unwrap();
                let hit = |m: &&pw_model::Mark| matches!(m.kind, MarkKind::Ruby { .. }) && m.range.start < to.offset && from.offset < m.range.end;
                let r = block.marks().iter().filter(hit).fold(from.offset..to.offset, |r, m| r.start.min(m.range.start)..r.end.max(m.range.end));
                let part = if from.block == to.block && r.len() <= 20 { pw_model::text::graphemes(block.text()).get(r.clone()).unwrap_or_default().concat() } else { String::new() };
                if part.trim().is_empty() || part.contains(pw_model::OBJECT) {
                    Ok(sel.clone())
                } else {
                    edit::set_ruby(&mut s, &sel, &from.block, r.clone(), &[(r, "よみ".into())], now)
                }
            }
            Act::Note(math) => {
                want = None;
                if *math {
                    edit::insert_math(&mut s, &sel, "x^2", false, now)
                } else if let Some((p, false)) = edit::footnote_place(s.doc(), &sel) {
                    let c = at(s.doc(), &p);
                    want = Some(no_tabs(&format!("{}{}{}", &old[..c], pw_model::OBJECT, &old[c..])));
                    edit::insert_footnote(&mut s, &sel, &p, "足した注", now)
                } else {
                    Ok(sel.clone())
                }
            }
            Act::Table(r, c) => {
                let rows = vec![vec!["升".to_string(); *c]; *r];
                want = None;
                table::insert_table(&mut s, &sel, &rows, true, now)
            }
            Act::TableOp(k) => {
                use TableOp::*;
                let op = [RowAbove, RowBelow, ColLeft, ColRight, ToggleHeader, DeleteRow, DeleteCol, DeleteTable][usize::from(*k)];
                if *k >= 5 {
                    want = None;
                }
                table::apply(&mut s, &sel, op, now)
            }
            Act::Toc(None) => pw_canvas::toc::insert(&mut s, &sel, now).map(|x| x.0),
            Act::Toc(Some(k)) => match pw_canvas::toc::toc_at(s.doc(), &sel) {
                Some((id, _)) if *k == 3 => pw_canvas::picture::delete(&mut s, &sel, &id, now),
                Some((id, t)) => pw_canvas::toc::set(&mut s, &sel, &id, Toc { depth: k + 1, title: !t.title }, now),
                None => Ok(sel.clone()),
            },
            Act::Look(t, again) => {
                let stamp = |s: &Session| (s.last_seq(), s.doc().rev());
                if *again && tried == Some(stamp(&s)) {
                    s.take_back();
                }
                let after = Look::themed(Look::THEMES[*t]).and_then(Look::normalized);
                let op = Op::SetLook { before: s.doc().look.clone(), after };
                let done = edit::apply_ops(&mut s, &sel, vec![op], now);
                tried = Some(stamp(&s));
                done
            }
            Act::NextCell(back) => table::next_cell(&mut s, &sel, *back, now),
            Act::Undo | Act::Redo => {
                want = None;
                if matches!(act, Act::Undo) { s.undo() } else { s.redo() };
                Ok(edit::clamp_sel(s.doc(), &sel))
            }
        };
        let new = no_tabs(&flat(s.doc().blocks()));
        match done {
            Ok(next) => {
                // Tables and pictures may go after the paragraph or the table where they are pasted. Only the
                // number of letters is compared
                let moved = copied.as_ref().is_some_and(|c| c.iter().any(|b| b.kind().cell().is_some() || b.is_whole()));
                // When both sides of the deleted part join into one letter, the typed letters go after it
                let glued = !pw_model::text::graphemes(&gone).iter().scan(0, |n, g| Some(std::mem::replace(n, *n + g.len()))).chain([gone.len()]).any(|n| n == a);
                if moved || glued && want.is_some() {
                    prop_assert_eq!(sorted(&new), sorted(want.as_ref().unwrap()), "{:?} を {:?} で", act, sel);
                } else if let Some(want) = want {
                    prop_assert_eq!(&new, &want, "{:?} を {:?} で。写したもの {:?}\n前 {:#?}\n後 {:#?}", act, sel, copied, before, s.doc().blocks());
                }
                prop_assert_eq!(&edit::clamp_sel(s.doc(), &next), &next, "{:?} のあとのカーソル", act);
                sel = next;
            }
            // Typed and pasted text is never dropped
            Err(e) if want.is_some() && matches!(act, Act::Type(..) | Act::Move(..)) => return Err(TestCaseError::fail(format!("{act:?} が失敗: {e:?}"))),
            Err(_) => prop_assert_eq!(s.doc().blocks(), &before[..], "失敗した {:?} が文書を変えた", act),
        }
        if genko.is_some() {
            prop_assert!(s.doc().toc().is_some(), "見えない目次が、{:?} で消えた", act);
        }
        prop_assert!(s.doc().check_invariants().is_ok(), "{:?} のあと {:?}", act, s.doc().check_invariants());
    }
    let (end, look) = (s.doc().blocks().to_vec(), s.doc().look.clone());
    while s.undo().is_some() {}
    prop_assert_eq!(&s.doc().look, &None);
    prop_assert_eq!(s.doc().blocks(), &first[..]);
    while s.redo().is_some() {}
    // If it ended with an undo on the way, redo goes on to the end. One more round trip gives the same
    let last = s.doc().blocks().to_vec();
    while s.undo().is_some() {}
    while s.redo().is_some() {}
    prop_assert_eq!(s.doc().blocks(), &last[..]);
    for blocks in [end, last] {
        let mut d = Document::from_blocks(blocks, IdGen::fixed(3)).unwrap();
        d.look = look.clone();
        let bytes = pw_export::save(&mut d, &pw_export::SaveOptions { draft: true, ..Default::default() }).unwrap();
        let back = pw_export::load(&bytes).unwrap().doc;
        prop_assert_eq!(&back.look, &d.look);
        prop_assert_eq!(shape(&back), shape(&d), "保存して開き直したもの");
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(300), failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn untouched_text_never_changes(steps in proptest::collection::vec(step(), 1..25), genko in proptest::option::weighted(0.2, 0usize..20)) {
        run(steps, genko)?;
    }
}

/// The number of documents to try. To check more deeply, raise it with the environment variable
/// `LENPITSU_CASES`. In every combination of tables in a row and page breaks, any selection can be deleted,
/// and the deletion undone.
#[test]
fn any_range_can_be_deleted() {
    let base = start();
    for first in [1, 4, 10] {
        let mut s = Session::new(base.clone());
        let caret = |s: &Session, i: usize| Selection::caret(Position::new(s.doc().blocks()[i].id.clone(), 0));
        let rows = |r, c| vec![vec!["升".to_string(); c]; r];
        let sel = caret(&s, first);
        let Ok(sel) = table::insert_table(&mut s, &sel, &rows(2, 2), true, 0) else { continue };
        let _ = table::insert_table(&mut s, &sel, &rows(2, 1), true, 1);
        for brk in 0..s.doc().blocks().len() {
            let mut s = Session::new(s.doc().clone());
            let sel = caret(&s, brk);
            let _ = edit::insert_page_break(&mut s, &sel, 0);
            let mut s = Session::new(s.doc().clone());
            let before = s.doc().blocks().to_vec();
            let ends: Vec<Position> = before.iter().flat_map(|b| [0, b.len()].map(|o| Position::new(b.id.clone(), o))).collect();
            for (i, a) in ends.iter().enumerate() {
                for z in &ends[i + 1..] {
                    let sel = Selection { anchor: a.clone(), focus: z.clone() };
                    if sel.is_caret() {
                        continue;
                    }
                    if let Err(e) = edit::backspace(&mut s, &sel, 0) {
                        panic!("{e:?} {sel:?} {:#?}", shape(s.doc()));
                    }
                    s.doc().check_invariants().unwrap();
                    s.undo();
                    assert_eq!(s.doc().blocks(), &before[..]);
                }
            }
        }
    }
}

/// Text that is only a combining mark or a variation selector can go right after the mark of a footnote or a
/// formula. It is still there after saving and opening again.
#[test]
fn a_lone_mark_can_follow_a_note_or_a_formula() {
    for src in ["前<footnote>注</footnote>後", "前$x^2$後"] {
        for t in ["\u{3099}", "\u{fe0f}", "\u{1f3fd}", "\u{200d}", "\u{3099}か\u{3099}"] {
            let mut m = Document::with_id_gen(IdGen::fixed(1));
            let (text, marks) = pw_model::read_source(src);
            let b = m.new_block(BlockAttrs::new(BlockKind::Paragraph), &text).with_marks(marks);
            let mut s = Session::new(Document::from_blocks(vec![b], IdGen::fixed(2)).unwrap());
            let first = s.doc().blocks().to_vec();
            let at = Selection::caret(Position::new(first[0].id.clone(), 2));
            let after = edit::insert_text(&mut s, &at, t, &[], 0).unwrap();
            let typed = s.doc().blocks().to_vec();
            assert_eq!(typed[0].text(), format!("前\u{fffc}{t}後"));
            assert_eq!(typed[0].marks(), first[0].marks(), "印は 1 字のまま");
            let mut d = Document::from_blocks(typed.clone(), IdGen::fixed(3)).unwrap();
            let bytes = pw_export::save(&mut d, &Default::default()).unwrap();
            assert_eq!(shape(&pw_export::load(&bytes).unwrap().doc), shape(&d));
            let mut sel = after;
            for _ in 0..pw_model::text::grapheme_len(t) {
                sel = edit::backspace(&mut s, &sel, 0).unwrap();
            }
            assert_eq!(s.doc().blocks(), &first[..]);
        }
    }
}

fn cases(usual: u32) -> u32 {
    std::env::var("LENPITSU_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(usual)
}
