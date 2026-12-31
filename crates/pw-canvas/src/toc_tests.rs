//! Editing the table of contents: the table of ways to insert it, undo, ways to delete it, copy and paste,
//! and a table of contents that manuscript paper does not show.

use pw_model::{BlockAttrs, BlockKind, Document, IdGen, ImageData, Mode, Picture, Position, Selection, Session, Toc, table_blocks};

use crate::{edit, toc};

/// Paragraphs separated by `/`. `#` is a picture, `|` a table, `%` the table of contents, `*` a heading, and
/// `^` at the start a page break before it.
fn session(s: &str) -> Session {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let mut blocks = Vec::new();
    let mut tables = 0;
    for t in s.split('/') {
        let (on, t) = t.strip_prefix('^').map_or((false, t), |t| (true, t));
        let mut new = match t {
            "#" => vec![m.new_block(BlockAttrs::picture(Picture::new(ImageData::new("a.png", "image/png", vec![1], Some((4, 2))), 500)), "")],
            "|" => {
                tables += 1;
                table_blocks(&mut m, tables, &[vec!["左".into(), "右".into()]], 2, false)
            }
            "%" => vec![m.new_block(BlockAttrs::new(BlockKind::Toc(Toc::default())), "")],
            t => {
                let (k, t) = t.strip_prefix('*').map_or((BlockKind::Paragraph, t), |t| (BlockKind::Heading(1), t));
                vec![m.new_block(BlockAttrs::new(k), t)]
            }
        };
        new[0].attrs.break_before = on;
        blocks.extend(new);
    }
    Session::new(Document::from_blocks(blocks, IdGen::fixed(2)).unwrap())
}

fn show(d: &Document) -> String {
    d.check_invariants().unwrap();
    let mut out = Vec::new();
    for (i, b) in d.blocks().iter().enumerate() {
        let mark = if d.page_break_at(i) { "^" } else { "" };
        let t = match b.kind() {
            BlockKind::Cell(_) if d.page_break_owner(i) < i => continue,
            BlockKind::Cell(_) => "|".into(),
            BlockKind::Picture => "#".into(),
            BlockKind::Toc(_) => "%".into(),
            BlockKind::Heading(_) => format!("*{}", b.text()),
            _ => b.text().to_string(),
        };
        out.push(format!("{mark}{t}"));
    }
    out.join("/")
}

fn at(s: &Session, i: usize, o: usize) -> Selection {
    Selection::caret(Position::new(s.doc().blocks()[i].id.clone(), o))
}

fn range(s: &Session, a: (usize, usize), b: (usize, usize)) -> Selection {
    Selection { anchor: at(s, a.0, a.1).focus, focus: at(s, b.0, b.1).focus }
}

/// The whole table of ways to insert it. One Ctrl+Z brings it back.
#[test]
fn where_it_goes() {
    for (from, i, o, want) in [
        // Takes the place of an empty paragraph. If it is the last, an empty paragraph is added
        ("前//後", 1, 0, "前/%/後"),
        ("前/", 1, 0, "前/%/"),
        ("", 0, 0, "%/"),
        ("前/^/後", 1, 0, "前/^%/後"),
        // The start of a paragraph
        ("前/後", 1, 0, "前/%/後"),
        ("前", 0, 0, "%/前"),
        ("前/^後", 1, 0, "前/^%/後"),
        ("前/*章", 1, 0, "前/%/*章"),
        // The middle or the end
        ("前文/後", 0, 1, "前文/%/後"),
        ("前文/後", 0, 2, "前文/%/後"),
        ("前文/^後", 0, 2, "前文/%/^後"),
        ("前文", 0, 1, "前文/%/"),
        // In a table, and at a picture
        ("前/|/後", 2, 1, "前/%/|/後"),
        ("|/後", 1, 0, "%/|/後"),
        ("前/^|/後", 2, 0, "前/^%/|/後"),
        ("前/#/後", 1, 0, "前/%/#/後"),
        ("前/^#", 1, 0, "前/^%/#"),
    ] {
        let mut s = session(from);
        let sel = at(&s, i, o);
        let (sel, had) = toc::insert(&mut s, &sel, 0).unwrap();
        assert_eq!(show(s.doc()), want, "{from}");
        assert!(!had && toc::toc_at(s.doc(), &sel).is_some(), "{from}");
        s.undo().unwrap();
        assert_eq!(show(s.doc()), from);
        assert!(!s.can_undo());
    }
    // Selected text is not deleted. The rule for the start of the selection applies
    let mut s = session("前文/後文");
    let sel = range(&s, (1, 1), (0, 1));
    toc::insert(&mut s, &sel, 0).unwrap();
    assert_eq!(show(s.doc()), "前文/%/後文");
    // A second one is not made
    let sel = at(&s, 2, 1);
    let (sel, had) = toc::insert(&mut s, &sel, 0).unwrap();
    assert!(had && toc::toc_at(s.doc(), &sel).is_some());
    assert_eq!(show(s.doc()), "前文/%/後文");
}

#[test]
fn settings_change_one_step_at_a_time() {
    let mut s = session("前/%/後");
    let sel = at(&s, 1, 0);
    let (id, t) = toc::toc_at(s.doc(), &sel).unwrap();
    toc::set(&mut s, &sel, &id, Toc { depth: 1, ..t }, 0).unwrap();
    toc::set(&mut s, &sel, &id, Toc { depth: 1, title: false }, 0).unwrap();
    assert_eq!(s.doc().toc().unwrap().1, Toc { depth: 1, title: false });
    s.undo().unwrap();
    assert_eq!(s.doc().toc().unwrap().1, Toc { depth: 1, title: true });
    s.undo().unwrap();
    assert_eq!(s.doc().toc().unwrap().1, t);
    assert!(!s.can_undo());
}

/// Deleting with the keys. From the paragraph next to it, the first press only selects it.
#[test]
fn keys_around_it() {
    let mut s = session("前/%/後");
    let on = at(&s, 1, 0);
    let sel = at(&s, 2, 0);
    let sel = edit::backspace(&mut s, &sel, 0).unwrap();
    assert_eq!((show(s.doc()), &sel), ("前/%/後".into(), &on));
    let sel = at(&s, 0, 1);
    let sel = edit::delete_forward(&mut s, &sel, 0).unwrap();
    assert_eq!((show(s.doc()), &sel), ("前/%/後".into(), &on));
    edit::delete_forward(&mut s, &sel, 0).unwrap();
    assert_eq!(show(s.doc()), "前/後");
    s.undo().unwrap();
    // Typed text goes to the start of the paragraph right after it. If there is none, one is added
    edit::insert_text(&mut s, &on, "字", &[], 0).unwrap();
    assert_eq!(show(s.doc()), "前/%/字後");
    let mut s = session("前/%");
    let on = at(&s, 1, 0);
    edit::insert_text(&mut s, &on, "字", &[], 0).unwrap();
    assert_eq!(show(s.doc()), "前/%/字");
    let on = at(&s, 1, 0);
    edit::split(&mut s, &on, 0).unwrap();
    assert_eq!(show(s.doc()), "前/%//字");
    edit::insert_page_break(&mut s, &on, 0).unwrap();
    assert_eq!(show(s.doc()), "前/^%//字");
}

#[test]
fn copies_and_pastes() {
    // Cuts across the table of contents and pastes somewhere else
    let mut s = session("前/%/*章/後");
    let sel = range(&s, (0, 1), (2, 1));
    let blocks = edit::copy_blocks(s.doc(), &sel);
    assert_eq!(edit::selected_text(s.doc(), &sel), "\n目次\n- 章\n章");
    // If the table of contents is replaced too, it goes in
    edit::insert_blocks(&mut s, &sel, &blocks, 0).unwrap();
    assert_eq!(show(s.doc()), "前/%/*章/後");
    // If it is still there, it does not go in
    let end = at(&s, 3, 1);
    edit::insert_blocks(&mut s, &end, &blocks, 0).unwrap();
    assert_eq!(show(s.doc()), "前/%/*章/後/*章");
    // Only the table of contents
    let on = at(&s, 1, 0);
    let only = edit::copy_blocks(s.doc(), &on);
    let mut to = session("字/");
    let sel = at(&to, 1, 0);
    edit::insert_blocks(&mut to, &sel, &only, 0).unwrap();
    assert_eq!(show(to.doc()), "字/%");
    let sel = at(&to, 0, 1);
    edit::insert_blocks(&mut to, &sel, &only, 0).unwrap();
    assert_eq!(show(to.doc()), "字/%");
    let mut to = session("|/後");
    let sel = at(&to, 0, 1);
    edit::insert_blocks(&mut to, &sel, &only, 0).unwrap();
    assert_eq!(show(to.doc()), "|/後");
}

/// Manuscript paper does not show it, so it is not deleted or copied, and the cursor does not stop there. Its
/// page break can be deleted as that of the next paragraph.
#[test]
fn hidden_in_a_manuscript() {
    let hidden = |t: &str| {
        let mut s = session(t);
        s.doc_for_ops().mode = Mode::Genko;
        s
    };
    let mut s = hidden("前/%/後/終");
    assert_eq!(edit::clamp_sel(s.doc(), &at(&s, 1, 0)), at(&s, 2, 0));
    let sel = at(&s, 2, 0);
    edit::backspace(&mut s, &sel, 0).unwrap();
    assert_eq!(show(s.doc()), "前後/%/終");
    s.undo().unwrap();
    let sel = at(&s, 0, 1);
    edit::delete_forward(&mut s, &sel, 0).unwrap();
    assert_eq!(show(s.doc()), "前後/%/終");
    s.undo().unwrap();
    let sel = range(&s, (0, 0), (3, 1));
    assert!(edit::copy_blocks(s.doc(), &sel).iter().all(|b| b.kind().toc().is_none()));
    assert_eq!(edit::selected_text(s.doc(), &sel), "前\n後\n終");
    edit::backspace(&mut s, &sel, 0).unwrap();
    assert_eq!(show(s.doc()), "/%");
    s.undo().unwrap();
    assert_eq!(show(s.doc()), "前/%/後/終");

    let mut s = hidden("前/^%/後");
    let sel = at(&s, 2, 0);
    edit::backspace(&mut s, &sel, 0).unwrap();
    assert_eq!(show(s.doc()), "前/%/後");
    for (from, a, b, want) in [("#/%/#", (0, 0), (2, 0), "/%"), ("前/#/%/|/後", (0, 1), (3, 0), "前/%/|/後"), ("|/%/後", (0, 0), (3, 1), "%/"), ("%/前/後", (1, 0), (2, 1), "%/")] {
        let mut s = hidden(from);
        let sel = range(&s, a, b);
        edit::backspace(&mut s, &sel, 0).unwrap();
        assert_eq!(show(s.doc()), want, "{from}");
        s.undo().unwrap();
        assert_eq!(show(s.doc()), from);
    }
    // It is possible to write even in a document with only a table of contents
    let mut s = hidden("%");
    let sel = at(&s, 0, 0);
    edit::insert_text(&mut s, &sel, "字", &[], 0).unwrap();
    assert_eq!(show(s.doc()), "%/字");
    let (_, had) = toc::insert(&mut s, &sel, 0).unwrap();
    assert!(!had);
}
