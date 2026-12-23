//! Tests of Ops, transactions and history.

use pw_model::*;

fn doc_with(texts: &[&str]) -> Document {
    let mut d = Document::with_id_gen(IdGen::fixed(1_766_000_000_000));
    let first = d.blocks()[0].id.clone();
    let mut tx = Transaction::user();
    tx.push(d.insert_text_op(&first, 0, texts[0], &[]));
    let mut after = first;
    for t in &texts[1..] {
        let b = d.new_block(BlockAttrs::new(BlockKind::Paragraph), t);
        let id = b.id.clone();
        tx.push(Op::InsertBlock {
            after: Some(after),
            block: b,
        });
        after = id;
    }
    d.apply(tx).unwrap();
    d
}

fn id(d: &Document, i: usize) -> BlockId {
    d.blocks()[i].id.clone()
}

#[test]
fn insert_and_delete_roundtrip() {
    let mut d = doc_with(&["吾輩は猫である。"]);
    let b = id(&d, 0);
    let before = d.clone();
    let mut tx = Transaction::user();
    tx.push(d.insert_text_op(&b, 3, "まだ", &[MarkKind::Bold]));
    let a = d.apply(tx).unwrap();
    assert_eq!(d.blocks()[0].text(), "吾輩はまだ猫である。");
    assert_eq!(d.blocks()[0].marks().ranges_of(&MarkKind::Bold), vec![3..5]);
    let mut undo = Transaction::user();
    undo.ops = a.inverse;
    d.apply(undo).unwrap();
    assert_eq!(d.blocks(), before.blocks());
}

#[test]
fn split_and_merge_paragraph() {
    // Enter: delete the rest and put it into a new paragraph
    let mut d = doc_with(&["前半後半"]);
    let b = id(&d, 0);
    let bold = d.set_mark_op(&b, 1..3, MarkKind::Bold, true).unwrap();
    d.apply(Transaction {
        ops: vec![bold],
        ..Transaction::user()
    })
    .unwrap();
    let del = d.delete_text_op(&b, 2..4).unwrap();
    let Op::DeleteText { text, marks, .. } = del.clone() else {
        unreachable!()
    };
    let nb = d
        .new_block(BlockAttrs::new(BlockKind::Paragraph), &text)
        .with_marks(marks);
    let nid = nb.id.clone();
    let before = d.clone();
    let mut tx = Transaction::user();
    tx.push(del).push(Op::InsertBlock {
        after: Some(b.clone()),
        block: nb,
    });
    let a = d.apply(tx).unwrap();
    assert_eq!(d.plain_text(), "前半\n後半");
    assert_eq!(d.block(&b).unwrap().marks().ranges_of(&MarkKind::Bold), vec![1..2]);
    assert_eq!(d.block(&nid).unwrap().marks().ranges_of(&MarkKind::Bold), vec![0..1]);
    // The original ID stays with the first half
    assert_eq!(d.blocks()[0].id, b);
    d.apply(Transaction {
        ops: a.inverse,
        ..Transaction::user()
    })
    .unwrap();
    assert_eq!(d.blocks(), before.blocks());
    assert_eq!(d.block(&b).unwrap().marks().ranges_of(&MarkKind::Bold), vec![1..3]);
}

#[test]
fn failed_transaction_changes_nothing() {
    let mut d = doc_with(&["あいう", "えお"]);
    let b0 = id(&d, 0);
    let before = d.clone();
    let mut tx = Transaction::user();
    tx.push(d.insert_text_op(&b0, 1, "X", &[]));
    tx.push(d.insert_text_op(&b0, 99, "Y", &[]));
    assert!(matches!(d.apply(tx), Err(ModelError::OutOfRange { .. })));
    assert_eq!(d.blocks(), before.blocks());
    assert_eq!(d.rev(), before.rev());
}

#[test]
fn stale_delete_is_rejected() {
    let mut d = doc_with(&["あいうえお"]);
    let b = id(&d, 0);
    let stale = d.delete_text_op(&b, 0..2).unwrap();
    let mut tx = Transaction::user();
    tx.push(d.insert_text_op(&b, 0, "ん", &[]));
    d.apply(tx).unwrap();
    // Not applied, because what it deletes has changed
    let mut tx = Transaction::user();
    tx.push(stale);
    assert!(matches!(d.apply(tx), Err(ModelError::Mismatch(_))));
}

#[test]
fn combining_mark_alone_is_rejected() {
    let mut d = doc_with(&["か"]);
    let b = id(&d, 0);
    let mut tx = Transaction::user();
    tx.push(d.insert_text_op(&b, 1, "\u{3099}", &[]));
    assert!(matches!(d.apply(tx), Err(ModelError::GraphemeMerge(_))));
    assert_eq!(d.blocks()[0].text(), "か");
}

#[test]
fn deleting_last_block_leaves_empty_paragraph() {
    let mut d = doc_with(&["だけ"]);
    let b = id(&d, 0);
    let mut tx = Transaction::user();
    tx.push(d.delete_block_op(&b).unwrap());
    let a = d.apply(tx).unwrap();
    assert_eq!(d.blocks().len(), 1);
    assert_eq!(d.blocks()[0].text(), "");
    d.apply(Transaction {
        ops: a.inverse,
        ..Transaction::user()
    })
    .unwrap();
    assert_eq!(d.plain_text(), "だけ");
    assert_eq!(id(&d, 0), b);
}

#[test]
fn move_block() {
    let mut d = doc_with(&["一", "二", "三"]);
    let (b0, b2) = (id(&d, 0), id(&d, 2));
    let mut tx = Transaction::user();
    tx.push(d.move_block_op(&b2, None).unwrap());
    let a = d.apply(tx).unwrap();
    assert_eq!(d.plain_text(), "三\n一\n二");
    d.apply(Transaction {
        ops: a.inverse,
        ..Transaction::user()
    })
    .unwrap();
    assert_eq!(d.plain_text(), "一\n二\n三");
    let mut tx = Transaction::user();
    tx.push(d.move_block_op(&b0, Some(b2)).unwrap());
    d.apply(tx).unwrap();
    assert_eq!(d.plain_text(), "二\n三\n一");
}

#[test]
fn heading_attrs() {
    let mut d = doc_with(&["題"]);
    let b = id(&d, 0);
    let mut a = d.blocks()[0].attrs.clone();
    a.kind = BlockKind::Heading(7);
    let mut tx = Transaction::user();
    tx.push(d.set_attrs_op(&b, a.clone()).unwrap());
    assert!(matches!(d.apply(tx), Err(ModelError::Invalid(_))));
    a.kind = BlockKind::Heading(2);
    let mut tx = Transaction::user();
    tx.push(d.set_attrs_op(&b, a).unwrap());
    d.apply(tx).unwrap();
    assert_eq!(d.blocks()[0].kind(), BlockKind::Heading(2));
}

// ---- History ----

fn type_char(s: &mut Session, b: &BlockId, at: usize, c: &str, t: u64) {
    let op = s.doc().insert_text_op(b, at, c, &[]);
    let n = pw_model::text::grapheme_len(c);
    let tx = Transaction::user().with_selection(
        Some(Selection::caret(Position::new(b.clone(), at))),
        Some(Selection::caret(Position::new(b.clone(), at + n))),
    );
    let mut tx = tx;
    tx.push(op);
    s.commit(tx, Coalesce::Typing, t).unwrap();
}

#[test]
fn typing_is_coalesced() {
    let d = doc_with(&[""]);
    let b = id(&d, 0);
    let mut s = Session::new(d);
    for (i, c) in ["こ", "ん", "に", "ち", "は"].iter().enumerate() {
        type_char(&mut s, &b, i, c, 100 * i as u64);
    }
    assert_eq!(s.doc().plain_text(), "こんにちは");
    let r = s.undo().unwrap();
    assert_eq!(s.doc().plain_text(), "");
    assert_eq!(r.selection, Some(Selection::caret(Position::new(b.clone(), 0))));
    assert!(!s.can_undo());
    let r = s.redo().unwrap();
    assert_eq!(s.doc().plain_text(), "こんにちは");
    assert_eq!(r.selection, Some(Selection::caret(Position::new(b, 5))));
}

#[test]
fn coalescing_breaks_on_pause_and_punctuation() {
    let d = doc_with(&[""]);
    let b = id(&d, 0);
    let mut s = Session::new(d);
    type_char(&mut s, &b, 0, "あ", 0);
    type_char(&mut s, &b, 1, "い", 100);
    // There was a pause
    type_char(&mut s, &b, 2, "う", 100 + COALESCE_MS + 1);
    type_char(&mut s, &b, 3, "。", 700);
    // Separated after a full stop
    type_char(&mut s, &b, 4, "え", 800);
    s.undo();
    assert_eq!(s.doc().plain_text(), "あいう。");
    s.undo();
    assert_eq!(s.doc().plain_text(), "あい");
    s.undo();
    assert_eq!(s.doc().plain_text(), "");
}

#[test]
fn commit_clears_redo() {
    let d = doc_with(&[""]);
    let b = id(&d, 0);
    let mut s = Session::new(d);
    type_char(&mut s, &b, 0, "あ", 0);
    s.undo();
    assert!(s.can_redo());
    type_char(&mut s, &b, 0, "い", 2000);
    assert!(!s.can_redo());
}

// ---- Property test: applying and reverting random sequences of Ops restores the document and keeps the invariants ----

mod props {
    use super::*;
    use proptest::prelude::*;

    #[derive(Clone, Debug)]
    enum Act {
        Insert { block: usize, at: usize, text: String, bold: bool },
        Delete { block: usize, a: usize, b: usize },
        Mark { block: usize, a: usize, b: usize, on: bool, kind: u8 },
        Split { block: usize, at: usize },
        Merge { block: usize },
        Move { block: usize, to: usize },
        Kind { block: usize, k: u8 },
    }

    fn act() -> impl Strategy<Value = Act> {
        let text = proptest::sample::select(vec![
            "あ", "漢字", "abc", "👨\u{200d}👩\u{200d}👧", "が", "「」", " ", "\u{3099}",
        ])
        .prop_map(String::from);
        prop_oneof![
            (any::<usize>(), any::<usize>(), text, any::<bool>())
                .prop_map(|(block, at, text, bold)| Act::Insert { block, at, text, bold }),
            (any::<usize>(), any::<usize>(), any::<usize>())
                .prop_map(|(block, a, b)| Act::Delete { block, a, b }),
            (any::<usize>(), any::<usize>(), any::<usize>(), any::<bool>(), 0u8..3)
                .prop_map(|(block, a, b, on, kind)| Act::Mark { block, a, b, on, kind }),
            (any::<usize>(), any::<usize>()).prop_map(|(block, at)| Act::Split { block, at }),
            any::<usize>().prop_map(|block| Act::Merge { block }),
            (any::<usize>(), any::<usize>()).prop_map(|(block, to)| Act::Move { block, to }),
            (any::<usize>(), 0u8..3).prop_map(|(block, k)| Act::Kind { block, k }),
        ]
    }

    fn ops_for(d: &mut Document, a: &Act) -> Vec<Op> {
        let n = d.blocks().len();
        let pick = |i: usize| i % n;
        match a {
            Act::Insert { block, at, text, bold } => {
                let b = &d.blocks()[pick(*block)];
                let at = at % (b.len() + 1);
                let marks = if *bold { vec![MarkKind::Bold] } else { vec![] };
                vec![d.insert_text_op(&b.id.clone(), at, text, &marks)]
            }
            Act::Delete { block, a, b } => {
                let blk = &d.blocks()[pick(*block)];
                let len = blk.len() + 1;
                let (x, y) = (a % len, b % len);
                let id = blk.id.clone();
                vec![d.delete_text_op(&id, x.min(y)..x.max(y)).unwrap()]
            }
            Act::Mark { block, a, b, on, kind } => {
                let blk = &d.blocks()[pick(*block)];
                let len = blk.len() + 1;
                let (x, y) = (a % len, b % len);
                let id = blk.id.clone();
                let kind = match kind {
                    0 => MarkKind::Bold,
                    1 => MarkKind::Italic,
                    _ => MarkKind::Link("https://example.com/".into()),
                };
                vec![d.set_mark_op(&id, x.min(y)..x.max(y), kind, *on).unwrap()]
            }
            Act::Split { block, at } => {
                let blk = d.blocks()[pick(*block)].clone();
                let at = at % (blk.len() + 1);
                let del = d.delete_text_op(&blk.id, at..blk.len()).unwrap();
                let Op::DeleteText { text, marks, .. } = del.clone() else {
                    unreachable!()
                };
                let nb = d
                    .new_block(blk.attrs.clone(), &text)
                    .with_marks(marks);
                vec![
                    del,
                    Op::InsertBlock {
                        after: Some(blk.id.clone()),
                        block: nb,
                    },
                ]
            }
            Act::Merge { block } => {
                let i = pick(*block);
                if i == 0 {
                    return vec![];
                }
                let prev = d.blocks()[i - 1].clone();
                let cur = d.blocks()[i].clone();
                let del = d.delete_block_op(&cur.id).unwrap();
                vec![
                    del,
                    Op::InsertText {
                        block: prev.id.clone(),
                        at: prev.len(),
                        text: cur.text().to_string(),
                        marks: cur.marks().iter().cloned().collect(),
                    },
                ]
            }
            Act::Move { block, to } => {
                let id = d.blocks()[pick(*block)].id.clone();
                let others: Vec<BlockId> = d
                    .blocks()
                    .iter()
                    .map(|b| b.id.clone())
                    .filter(|x| *x != id)
                    .collect();
                let to = to % (others.len() + 1);
                let after = to.checked_sub(1).map(|j| others[j].clone());
                vec![d.move_block_op(&id, after).unwrap()]
            }
            Act::Kind { block, k } => {
                let b = &d.blocks()[pick(*block)];
                let mut a = b.attrs.clone();
                a.kind = match k {
                    0 => BlockKind::Paragraph,
                    1 => BlockKind::Heading(2),
                    _ => BlockKind::ListItem {
                        ordered: false,
                        depth: 1,
                    },
                };
                let id = b.id.clone();
                vec![d.set_attrs_op(&id, a).unwrap()]
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(300))]

        #[test]
        fn apply_then_inverse_restores(acts in proptest::collection::vec(act(), 1..40)) {
            let mut d = doc_with(&["吾輩は猫である。", "名前はまだ無い。"]);
            let start = d.blocks().to_vec();
            let mut applied = Vec::new();
            for a in &acts {
                let ops = ops_for(&mut d, a);
                let snapshot = d.blocks().to_vec();
                match d.apply(Transaction { ops, ..Transaction::user() }) {
                    Ok(x) => applied.push(x),
                    // A failed transaction (such as inserting only a combining character) does not change the
                    // document
                    Err(_) => prop_assert_eq!(d.blocks(), &snapshot[..]),
                }
                prop_assert!(d.check_invariants().is_ok(), "{:?}", d.check_invariants());
            }
            for x in applied.into_iter().rev() {
                d.apply(Transaction { ops: x.inverse, ..Transaction::user() }).unwrap();
            }
            prop_assert_eq!(d.blocks(), &start[..]);
        }

        #[test]
        fn session_undo_all_redo_all(acts in proptest::collection::vec(act(), 1..30)) {
            let d = doc_with(&["一行目", "二行目"]);
            let start = d.blocks().to_vec();
            let mut s = Session::new(d);
            for (i, a) in acts.iter().enumerate() {
                let ops = ops_for(s.doc_for_ops(), a);
                let _ = s.commit(Transaction { ops, ..Transaction::user() }, Coalesce::Typing, i as u64 * 10);
            }
            let end = s.doc().blocks().to_vec();
            while s.undo().is_some() {}
            prop_assert_eq!(s.doc().blocks(), &start[..]);
            while s.redo().is_some() {}
            prop_assert_eq!(s.doc().blocks(), &end[..]);
        }
    }
}

#[test]
fn changed_at_tracks_edits_per_block() {
    let mut d = Document::with_id_gen(IdGen::fixed(1));
    let a = d.blocks()[0].id.clone();
    let b = d.new_block(BlockAttrs::new(BlockKind::Paragraph), "二");
    let b_id = b.id.clone();
    d.apply(Transaction {
        ops: vec![Op::InsertBlock { after: Some(a.clone()), block: b }],
        ..Transaction::user()
    })
    .unwrap();
    assert_eq!(d.rev(), 1);
    assert_eq!(d.changed_at(&a), 0);
    assert_eq!(d.changed_at(&b_id), 1);
    let op = d.insert_text_op(&a, 0, "一", &[]);
    d.apply(Transaction { ops: vec![op], ..Transaction::user() }).unwrap();
    assert_eq!(d.changed_at(&a), 2);
    assert_eq!(d.changed_at(&b_id), 1);
}

#[test]
fn revert_only_ai_transactions() {
    let mut d = Document::with_id_gen(IdGen::fixed(1));
    let a = d.blocks()[0].id.clone();
    let b = d.new_block(BlockAttrs::new(BlockKind::Paragraph), "二");
    let b_id = b.id.clone();
    d.apply(Transaction { ops: vec![Op::InsertBlock { after: Some(a.clone()), block: b }], ..Transaction::user() }).unwrap();
    let mut s = Session::new(d);
    let ai = Origin::Ai { client: "c".into(), request_id: "pr_1".into() };
    // The AI writes in the 1st paragraph and a person in the 2nd
    let op = s.doc().insert_text_op(&a, 0, "AI の文", &[]);
    s.commit(Transaction { ops: vec![op], ..Transaction::new(ai.clone()) }, Coalesce::Never, 0).unwrap();
    let op = s.doc().insert_text_op(&b_id, 1, "人の文", &[]);
    s.commit(Transaction { ops: vec![op], ..Transaction::user() }, Coalesce::Never, 10).unwrap();
    let is_pr1 = |o: &Origin| matches!(o, Origin::Ai { request_id, .. } if request_id == "pr_1");
    s.revert_where(is_pr1, 20).unwrap();
    assert_eq!(s.doc().plain_text(), "\n二人の文");
    // Undoing the revert itself brings the AI text back
    s.undo().unwrap();
    assert_eq!(s.doc().plain_text(), "AI の文\n二人の文");
    // If a person edited the same paragraph afterwards, do not revert
    let op = s.doc().insert_text_op(&a, 0, "人が", &[]);
    s.commit(Transaction { ops: vec![op], ..Transaction::user() }, Coalesce::Never, 30).unwrap();
    assert!(matches!(s.revert_where(is_pr1, 40), Err(RevertError::Conflict(_))));
    assert_eq!(s.doc().plain_text(), "人がAI の文\n二人の文");
}

/// Title changes can be undone and redone too. A title a person set in between is not overwritten.
#[test]
fn title_op_undoes_without_overwriting_a_human_title() {
    let mut s = Session::new(Document::new());
    s.doc_for_ops().meta.title = "甲".into();
    s.doc_for_ops().meta.title_from_file = true;
    let op = s.doc().set_title_op("春の記録");
    s.commit(Transaction { ops: vec![op], ..Transaction::user() }, Coalesce::Never, 0).unwrap();
    assert_eq!(s.doc().meta.title, "春の記録");
    assert!(!s.doc().meta.title_from_file);
    s.undo().unwrap();
    assert_eq!((s.doc().meta.title.as_str(), s.doc().meta.title_from_file), ("甲", true));
    // Redo works even if the save location changed and the title from the file name with it
    s.doc_for_ops().meta.title = "乙".into();
    s.redo().unwrap();
    assert_eq!(s.doc().meta.title, "春の記録");
    s.doc_for_ops().meta.title = "人が付けた題名".into();
    s.undo().unwrap();
    assert_eq!(s.doc().meta.title, "人が付けた題名");
}
