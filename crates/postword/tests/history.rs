//! Version history: keeping, going back, comparing, and when it cannot be read.

mod common;

use std::path::PathBuf;

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use postword::App;
use postword::app::Export;
use pw_core::command::ids;
use pw_core::{Edit, EditKind};
use pw_i18n::{t, tr};
use pw_model::{Block, BlockAttrs, BlockKind, Cell, Coalesce, Document, IdGen, ImageData, MarkKind, Mode, PageSetup, Picture, Transaction, text};

struct Tmp(PathBuf);

impl Tmp {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("pw-versions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }

    fn app(&self, doc: Document) -> App {
        std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
        let mut a = App::new(doc, None);
        a.set_autosave_root(None);
        a.set_history_root(Some(self.0.join("history")));
        a
    }

    /// Shows a saved document with the history panel open.
    fn open<'a>(&self, doc: Document) -> Harness<'a, App> {
        let mut a = self.app(doc);
        assert!(a.save_as(&self.0.join("図書室だより.epub"), true));
        let mut h = common::show(a, (1264.0, 784.0), 1.0 / 60.0, 3);
        run(&mut h, ids::HISTORY);
        h
    }

    /// The folder of the document in the history folder.
    fn repo(&self) -> PathBuf {
        std::fs::read_dir(self.0.join("history")).unwrap().next().unwrap().unwrap().path()
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn doc(paras: &[&str]) -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let blocks = paras
        .iter()
        .map(|s| {
            let (t, marks) = pw_model::read_source(s);
            m.new_block(BlockAttrs::new(BlockKind::Paragraph), &t).with_marks(marks)
        })
        .collect();
    Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
}

fn settle(h: &mut Harness<'_, App>) {
    h.run_steps(2);
    h.state_mut().finish_history();
    h.run_steps(3);
}

fn run(h: &mut Harness<'_, App>, id: pw_core::CommandId) {
    let ctx = h.ctx.clone();
    h.state_mut().run(id, &ctx);
    settle(h);
}

fn press(h: &mut Harness<'_, App>, key: &str) {
    h.get_by_role_and_label(egui::Role::Button, &tr(key)).click();
    settle(h);
}

fn enabled(h: &Harness<'_, App>, key: &str) -> bool {
    !h.get_by_role_and_label(egui::Role::Button, &tr(key)).accesskit_node().is_disabled()
}

fn insert(h: &mut Harness<'_, App>, block: usize, s: &str) {
    let (session, _) = h.state_mut().session_and_ai();
    let op = session.doc().insert_text_op(&session.doc().blocks()[block].id.clone(), 0, s, &[]);
    session.commit(Transaction { ops: vec![op], ..Transaction::user() }, Coalesce::Never, 0).unwrap();
    settle(h);
}

fn note(h: &mut Harness<'_, App>, s: &str) {
    h.get_by_role_and_label(egui::Role::TextInput, &tr("history-note-field")).focus();
    h.run_steps(2);
    h.event(egui::Event::Text(s.into()));
    h.run_steps(2);
}

fn key(h: &mut Harness<'_, App>, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    settle(h);
}

/// Clicks a row of the list (counted from the newest).
fn select(h: &mut Harness<'_, App>, i: usize) {
    let rows: Vec<_> = h.get_all_by_role(egui::Role::ListBoxOption).collect();
    // There are buttons in the row too, so click where the time is
    let r = rows[i].rect();
    drop(rows);
    let at = r.left_top() + egui::vec2(20.0, 14.0);
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    settle(h);
}

fn body(h: &Harness<'_, App>) -> Vec<String> {
    h.state().session().doc().blocks().iter().map(Block::source).collect()
}

fn message(h: &Harness<'_, App>) -> String {
    h.state().message().unwrap_or_default().to_string()
}

#[test]
fn keep_and_go_back() {
    let t = Tmp::new("back");
    let mut h = t.open(doc(&["夏の図書室", "五冊まで借りられます。"]));
    let file = t.0.join("図書室だより.epub");
    let saved = std::fs::read(&file).unwrap();
    assert!(h.query_by_label(&tr("history-empty")).is_some());
    // Unsaved changes are included too
    insert(&mut h, 1, "一人");
    note(&mut h, "先生に見せる前");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(message(&h), tr("history-kept"));
    let v = h.state().versions().to_vec();
    let info = v[0].info.clone().unwrap();
    assert_eq!((v.len(), info.note.as_str(), info.chars, info.file.as_str()), (1, "先生に見せる前", 18, "図書室だより.epub"));
    // The same contents cannot be kept twice. Even when selected, there is nothing to compare or go back to
    assert!(!enabled(&h, "history-keep"));
    assert!(h.query_by_label(&tr("history-already")).is_some());
    note(&mut h, "もう一度");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.state().versions().len(), 1);
    select(&mut h, 0);
    assert!(h.query_by_label(&tr("history-same")).is_some());
    assert!(!enabled(&h, "history-compare") && !enabled(&h, "history-back"));

    insert(&mut h, 0, "新しい");
    assert!(enabled(&h, "history-keep") && enabled(&h, "history-back"));
    press(&mut h, "history-back");
    assert_eq!(body(&h), ["夏の図書室", "一人五冊まで借りられます。"]);
    assert!(message(&h).contains("に戻しました。戻す前の内容も版に残しました"), "{}", message(&h));
    let v = h.state().versions().to_vec();
    assert!(v.len() == 2 && v[0].info.as_ref().unwrap().before_back);
    // The selected version is the one gone back to, the same as the current document. The undo record is new
    assert!(h.query_by_label(&tr("history-same")).is_some());
    assert!(h.state().is_dirty() && !h.state().session().can_undo());
    assert_eq!(std::fs::read(&file).unwrap(), saved, "ファイルは変えない");

    // Goes back to "Before going back". There is a version with the same contents, so none is added
    select(&mut h, 0);
    press(&mut h, "history-back");
    assert_eq!(body(&h)[0], "新しい夏の図書室");
    assert_eq!(h.state().versions().len(), 2);
    assert!(!message(&h).contains("戻す前"), "{}", message(&h));
}

/// Text, formatting, tables, pictures, math, furigana, footnotes, page breaks and settings are the same after
/// keeping and going back.
#[test]
fn everything_comes_back() {
    let t = Tmp::new("all");
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let mut blocks = Vec::new();
    let mut add = |kind: BlockKind, s: &str, look: Option<MarkKind>| {
        let (t, marks) = pw_model::read_source(s);
        let n = text::grapheme_len(&t);
        let more = look.map(|k| pw_model::Mark::new(k, 0..n.min(2)));
        blocks.push(m.new_block(BlockAttrs::new(kind), &t).with_marks(marks.into_iter().chain(more)));
    };
    add(BlockKind::Heading(1), "夏の図書室", None);
    for (i, k) in [MarkKind::Bold, MarkKind::Italic, MarkKind::Underline, MarkKind::Strike, MarkKind::Superscript, MarkKind::Link("https://example.com/".into()), MarkKind::Font("Yu Gothic".into())].into_iter().enumerate() {
        add(BlockKind::Paragraph, &format!("本を {i} 冊読む"), Some(k));
    }
    add(BlockKind::Paragraph, "<ruby>記録<rt>きろく</rt></ruby>と $x^2$ と注<footnote>五冊まで。</footnote>、空白  2 つ", None);
    add(BlockKind::Paragraph, "$$\\frac{1}{2}$$", None);
    add(BlockKind::Paragraph, "", None);
    add(BlockKind::ListItem { ordered: true, depth: 0 }, "一つめ", None);
    add(BlockKind::ListItem { ordered: false, depth: 1 }, "二つめ", None);
    for (r, c, s) in [(0, 0, "学年"), (0, 1, "人数"), (1, 0, "一年"), (1, 1, "38")] {
        add(BlockKind::Cell(Cell::new(5, r, c, r == 0)), s, None);
    }
    add(BlockKind::Paragraph, "12 月と 31 日", None);
    add(BlockKind::Paragraph, "終わり", None);
    let png = pw_image::Pixels { width: 3, height: 2, rgba: [9, 80, 70, 255].repeat(6) }.to_png().unwrap();
    let mut p = Picture::new(ImageData::new("棚.png", "image/png", png, Some((3, 2))), 400);
    p.alt = "本棚".into();
    let id = m.new_id(BlockKind::Picture);
    blocks.push(Block::new(id, BlockAttrs::picture(p), ""));
    let last = blocks.len() - 2;
    blocks[last].attrs.break_before = true;
    let n = text::grapheme_len("12");
    blocks[last - 1] = blocks[last - 1].clone().with_marks([pw_model::Mark::new(MarkKind::tcy(), 0..n)]);
    let mut d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
    d.page = Some(PageSetup { top: 12, ..d.page_setup().with_paper("A4") });
    d.set_mode(Mode::Genko);
    d.grid = Some(pw_model::GridSetup { chars: 30, strict: true, ..Default::default() });
    d.body_text = Some(pw_model::BodyText { size: 110, pitch: 200 });
    d.fonts.body = Some("Yu Mincho".into());
    d.embedding = pw_model::FontEmbedding::Chosen;
    d.embed_fonts = vec!["Yu Mincho".into()];

    let mut h = t.open(d);
    h.state_mut().set_document_title("夏のたより");
    h.state_mut().set_document_author("図書係");
    h.state_mut().set_document_language("en");
    settle(&mut h);
    let of = |h: &Harness<'_, App>| {
        let doc = h.state().session().doc();
        let marks = |b: &Block| {
            let mut v: Vec<String> = b.marks().iter().map(|m| if matches!(m.kind, MarkKind::Tcy(_)) { format!("tcy {:?}", m.range) } else { format!("{m:?}") }).collect();
            v.sort();
            v
        };
        let blocks: Vec<_> = doc.blocks().iter().enumerate().map(|(i, b)| (b.id.clone(), b.kind().cell().map_or(format!("{:?}", b.kind()), |c| format!("{} {} {}", c.row, c.col, c.header)), b.text().to_string(), marks(b), doc.page_break_at(i), b.picture().map(|p| (p.image.bytes().to_vec(), p.alt.clone(), p.width)))).collect();
        (blocks, h.state().format())
    };
    let before = of(&h);
    press(&mut h, "history-keep");
    assert!(!enabled(&h, "history-keep"));

    // Change everything
    h.state_mut().set_mode(Mode::Yokogaki);
    h.state_mut().set_document_title("");
    h.state_mut().set_document_author("");
    h.state_mut().set_body_text(Default::default());
    h.state_mut().set_reflow_only(false);
    insert(&mut h, 0, "冬の");
    select(&mut h, 0);
    press(&mut h, "history-back");
    let after = of(&h);
    assert_eq!(after.1, before.1);
    for (a, b) in after.0.iter().zip(&before.0) {
        assert_eq!(a, b);
    }
    assert_eq!(after.0.len(), before.0.len());
    // Counts as the same version even when the digest is computed again (type one character and undo it)
    insert(&mut h, 0, "あ");
    assert!(enabled(&h, "history-keep"));
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::UNDO, &ctx);
    settle(&mut h);
    assert!(!enabled(&h, "history-keep"), "読み直した文書の要約値が、残したときと違う");
}

#[test]
fn what_stays_when_going_back() {
    let t = Tmp::new("stays");
    let mut h = t.open(doc(&["一", "二", "三"]));
    press(&mut h, "history-keep");
    let ctx = h.ctx.clone();
    h.state_mut().run(ids::AI_READ_ONLY, &ctx);
    h.state_mut().run(ids::AI_APPROVAL, &ctx);
    // Paragraph protection and pending proposals
    let id = h.state().session().doc().blocks()[2].id.clone();
    let (s, ai) = h.state_mut().session_and_ai();
    let mut attrs = s.doc().blocks()[2].attrs.clone();
    let before = attrs.clone();
    attrs.protected = true;
    s.commit(Transaction { ops: vec![pw_model::Op::SetAttrs { block: id, before, after: attrs }], ..Transaction::user() }, Coalesce::Never, 0).unwrap();
    let target = s.doc().blocks()[0].id.clone();
    let e = Edit::block(target, EditKind::Replace, "壱");
    ai.queue.submit(s.doc(), pw_core::AiPolicy::Approval, "test", s.doc().rev(), vec![e], "", "").unwrap();
    insert(&mut h, 1, "二の");
    select(&mut h, 0);
    assert!(h.query_by_label(&t!("history-pending", count = 1)).is_some());
    let rev = h.state().session().doc().rev();
    press(&mut h, "history-back");
    let a = h.state();
    assert_eq!(body(&h), ["一", "二", "三"]);
    assert!(a.session().doc().blocks()[2].attrs.protected);
    assert!(a.session().doc().rev() > rev, "版番号は戻らない");
    assert_eq!(a.ai().queue.pending_count(), 0);
    assert_eq!(a.path(), Some(t.0.join("図書室だより.epub").as_path()));
}

/// Fonts that were in a version remain when it is brought back and saved, even if they are not on this PC.
#[test]
fn fonts_in_a_version_come_back() {
    let t = Tmp::new("fonts");
    let family = "Lenpitsu No Such Font";
    let mut d = doc(&["一", "二"]);
    d.fonts.body = Some(family.into());
    d.embedding = pw_model::FontEmbedding::Chosen;
    d.embed_fonts = vec![family.into()];
    // Make a document with fonts inside (the contents need not be readable)
    let plain = pw_export::save(&mut d, &pw_export::SaveOptions::default()).unwrap();
    let made = common::add_to_epub(&plain, "shared/fonts/old-400.ttf", &[0, 1, 0, 0, 7, 7], |name, s| {
        if name != "postword/manifest.json" {
            return s;
        }
        let mut v: serde_json::Value = serde_json::from_str(&s).unwrap();
        v["embedded_fonts"] = serde_json::json!([{ "family": family, "files": [[400, "shared/fonts/old-400.ttf"]] }]);
        v.to_string()
    });
    let fonts = |p: &std::path::Path| pw_export::load(&std::fs::read(p).unwrap()).unwrap().layout.carried_fonts();
    let p = t.0.join("字.epub");
    std::fs::write(&p, &made).unwrap();
    assert_eq!(fonts(&p), [family]);
    let mut a = t.app(doc(&["空"]));
    a.open_path(&p);
    let mut h = common::show(a, (1264.0, 784.0), 1.0 / 60.0, 3);
    run(&mut h, ids::HISTORY);
    press(&mut h, "history-keep");
    // After saving without the fonts and opening again, they are gone
    {
        let d = h.state_mut().session_and_ai().0.doc_for_ops();
        d.fonts.body = None;
        d.embed_fonts.clear();
    }
    insert(&mut h, 0, "新");
    assert!(h.state_mut().save_as(&p, true));
    assert!(fonts(&p).is_empty());
    h.state_mut().open_path(&p);
    settle(&mut h);
    select(&mut h, 0);
    press(&mut h, "history-back");
    assert!(h.state_mut().save_as(&p, true));
    assert_eq!(h.state().session().doc().fonts.body.as_deref(), Some(family));
    assert_eq!(fonts(&p), [family]);
}

#[test]
fn a_long_note_and_the_command() {
    let t = Tmp::new("note");
    let mut h = t.open(doc(&["字"]));
    run(&mut h, ids::HISTORY);
    assert!(h.query_by_label(&tr("history-place")).is_none(), "もう一度押すと閉じる");
    run(&mut h, ids::KEEP_VERSION);
    // The field has the focus, so typing can start right away
    h.event(egui::Event::Text("あ".repeat(100)));
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::Enter);
    let v = h.state().versions().to_vec();
    assert_eq!(v[0].info.as_ref().unwrap().note.chars().count(), 80);
    assert_eq!(body(&h), ["字"]);
    // Enter during composition does not keep it
    insert(&mut h, 0, "い");
    h.get_by_role_and_label(egui::Role::TextInput, &tr("history-note-field")).focus();
    h.run_steps(2);
    h.event(egui::Event::Ime(egui::ImeEvent::Preedit { text: "へんかん".into(), active_range_chars: None }));
    h.run_steps(1);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.state().versions().len(), 1);
}

#[test]
fn unsaved_documents_save_first() {
    let t = Tmp::new("unsaved");
    let mut h = common::show(t.app(doc(&["字"])), (1264.0, 784.0), 1.0 / 60.0, 3);
    run(&mut h, ids::HISTORY);
    assert!(h.query_by_label(&tr("history-save-first")).is_some());
    assert!(h.query_by_label(&tr("history-note-field")).is_none());
    assert!(h.state_mut().save_as(&t.0.join("a.epub"), true));
    settle(&mut h);
    press(&mut h, "history-keep");
    // The history stays the same when saved under another name. The earlier name is shown in the row
    insert(&mut h, 0, "二");
    assert!(h.state_mut().save_as(&t.0.join("b.epub"), true));
    settle(&mut h);
    assert_eq!(h.state().versions().len(), 1);
    assert!(h.query_by_label("a.epub").is_some());
    // It is still there after opening again. It does not mix with the history of other documents
    h.state_mut().open_path(&t.0.join("a.epub"));
    settle(&mut h);
    assert_eq!(h.state().versions().len(), 1);
    h.state_mut().replace_document(doc(&["ほか"]), None);
    settle(&mut h);
    assert_eq!(h.state().versions().len(), 0);
}

#[test]
fn when_it_cannot_be_kept() {
    let t = Tmp::new("fail");
    let mut h = t.open(doc(&["一"]));
    press(&mut h, "history-keep");
    insert(&mut h, 0, "二");
    // The place cannot be written to
    let objects = t.repo().join("objects");
    std::fs::rename(&objects, t.0.join("away")).unwrap();
    std::fs::write(&objects, "").unwrap();
    note(&mut h, "消さない");
    press(&mut h, "history-keep");
    assert!(h.query_by_label(&tr("history-keep-failed")).is_some());
    assert_eq!(h.state().versions().len(), 1);
    // The version to go back to cannot be read, so it does not go back, and that is shown in the row
    select(&mut h, 0);
    press(&mut h, "history-back");
    assert_eq!(body(&h), ["二一"]);
    assert!(h.query_by_label(&tr("history-one-unreadable")).is_some());
    // Once fixed, it can be kept with the note as written
    std::fs::remove_file(&objects).unwrap();
    std::fs::rename(t.0.join("away"), &objects).unwrap();
    press(&mut h, "history-keep");
    let v = h.state().versions().to_vec();
    assert_eq!((v.len(), v[0].info.as_ref().unwrap().note.as_str()), (2, "消さない"));

    // It can be read but not written: does not go back
    insert(&mut h, 0, "三");
    for n in 0..=255u8 {
        let d = objects.join(format!("{n:02x}"));
        if !d.exists() {
            std::fs::write(&d, "").unwrap();
        }
    }
    select(&mut h, 0);
    press(&mut h, "history-back");
    assert_eq!(body(&h), ["三二一"]);
    assert_eq!(message(&h), tr("history-back-failed"));
    assert_eq!(h.state().versions().len(), 2);
}

#[test]
fn an_unreadable_history_is_left_alone() {
    let t = Tmp::new("unreadable");
    let mut h = t.open(doc(&["一"]));
    press(&mut h, "history-keep");
    let head = t.repo().join("HEAD");
    std::fs::write(&head, "?").unwrap();
    run(&mut h, ids::HISTORY);
    run(&mut h, ids::HISTORY);
    assert!(h.query_by_label(&tr("history-unreadable")).is_some());
    assert!(h.query_by_label(&tr("history-keep")).is_none());
    std::fs::write(&head, "ref: refs/heads/main\n").unwrap();
    press(&mut h, "history-retry");
    assert_eq!(h.state().versions().len(), 1);
}

#[test]
fn two_windows_and_other_panels() {
    let t = Tmp::new("two");
    let mut h = t.open(doc(&["一"]));
    let mut other = t.app(doc(&[""]));
    other.open_path(&t.0.join("図書室だより.epub"));
    let mut other = common::show(other, (1264.0, 784.0), 1.0 / 60.0, 3);
    run(&mut other, ids::HISTORY);
    press(&mut h, "history-keep");
    insert(&mut other, 0, "二");
    press(&mut other, "history-keep");
    // A version kept by another window appears after opening again. Find takes its place
    run(&mut h, ids::FIND);
    assert!(h.query_by_label(&tr("history-place")).is_none());
    run(&mut h, ids::HISTORY);
    assert!(h.query_by_label(&tr("find-word")).is_none());
    assert_eq!(h.state().versions().len(), 2);
}

#[test]
fn compare_two_versions() {
    let t = Tmp::new("compare");
    let mut h = t.open(doc(&["図書室だより", "一人五冊まで借りられます。図鑑から先になくなります。冒険の本と詩集は、夏休みの終わりまで残っています。", "同じ段落です。", "返す日は五時までです。"]));
    press(&mut h, "history-keep");
    insert(&mut h, 3, "夏の");
    insert(&mut h, 1, "なんと、");
    h.state_mut().set_document_author("図書係");
    select(&mut h, 0);
    // Even when moving from the field by clicking a row, Enter does not go into the text
    note(&mut h, "あ");
    select(&mut h, 0);
    key(&mut h, Modifiers::NONE, Key::Enter);
    let at = |n: usize| t!("history-change-at", total = 2, n = n);
    assert!(h.query_by_label(&at(1)).is_some());
    // The title is the same as the file name in both, so it is not among the changes
    assert!(h.query_by_label("文書の設定も変わっています: 作者 なし → 図書係").is_some());
    // A long paragraph on the left wraps within the left column
    let middle = h.get_by_label(&tr("history-current")).rect().left() - 20.0;
    let long: Vec<_> = h.get_all_by_label_contains("図鑑から先になくなります。冒険の本と詩集は、夏休みの終わりまで残っています。").map(|n| n.rect()).filter(|r| r.left() < middle).collect();
    assert!(!long.is_empty() && long.iter().all(|r| r.right() <= middle), "{long:?} {middle}");
    key(&mut h, Modifiers::NONE, Key::F3);
    assert!(h.query_by_label(&at(2)).is_some());
    key(&mut h, Modifiers::NONE, Key::F3);
    assert!(h.query_by_label(&at(1)).is_some(), "最後の次は最初");
    key(&mut h, Modifiers::SHIFT, Key::F3);
    assert!(h.query_by_label(&at(2)).is_some());
    // Open "unchanged paragraphs"
    let same = t!("history-same-paragraphs", count = 1);
    assert_eq!(h.query_all_by_label("同じ段落です。").count(), 0);
    let fold = h.get_all_by_label(&same).nth(1).unwrap().rect();
    h.hover_at(fold.center());
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: fold.center(), button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
    assert_eq!(h.query_all_by_label("同じ段落です。").count(), 2);
    // Enter only closes it
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(h.query_by_label(&tr("history-compare-title")).is_none());
    assert_eq!(body(&h)[1], "なんと、一人五冊まで借りられます。図鑑から先になくなります。冒険の本と詩集は、夏休みの終わりまで残っています。");
    press(&mut h, "history-compare");
    // Goes back from the bottom left of the window (the button of the same name in the panel is behind the
    // window)
    let back = h.get_all_by_role_and_label(egui::Role::Button, &tr("history-back")).map(|n| n.rect()).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    h.hover_at(back.center());
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: back.center(), button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    settle(&mut h);
    assert_eq!(body(&h)[1], "一人五冊まで借りられます。図鑑から先になくなります。冒険の本と詩集は、夏休みの終わりまで残っています。");
    assert_eq!(h.state().format().author, "");
}

#[test]
fn moves_with_the_keyboard() {
    let t = Tmp::new("keys");
    let mut h = t.open(doc(&["一"]));
    for s in ["二", "三", "四"] {
        press(&mut h, "history-keep");
        insert(&mut h, 0, s);
    }
    let chosen = |h: &Harness<'_, App>| h.get_all_by_role(egui::Role::ListBoxOption).position(|n| n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True));
    assert_eq!(chosen(&h), None, "初めはどれも選ばない");
    select(&mut h, 0);
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(chosen(&h), Some(2));
    key(&mut h, Modifiers::NONE, Key::ArrowUp);
    assert_eq!(chosen(&h), Some(1));
}

/// The notes and places of versions are not in what is written out.
#[test]
fn versions_stay_out_of_files() {
    let t = Tmp::new("out");
    let mut h = t.open(doc(&["一"]));
    note(&mut h, "ひみつのひとこと");
    key(&mut h, Modifiers::NONE, Key::Enter);
    insert(&mut h, 0, "二");
    for (form, name) in [(Export::Docx, "a.docx"), (Export::Markdown, "a.md"), (Export::EpubReflow, "c.epub")] {
        h.state_mut().export(form, &t.0.join(name)).unwrap();
    }
    assert!(h.state_mut().save_as(&t.0.join("b.epub"), true));
    for name in ["a.docx", "a.md", "c.epub", "b.epub"] {
        let bytes = std::fs::read(t.0.join(name)).unwrap();
        let mut all = String::from_utf8_lossy(&bytes).to_string();
        if let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(&bytes)) {
            for i in 0..z.len() {
                let mut data = Vec::new();
                std::io::Read::read_to_end(&mut z.by_index(i).unwrap(), &mut data).unwrap();
                all.push_str(&String::from_utf8_lossy(&data));
            }
        }
        assert!(!all.contains("ひみつ") && !all.contains("pw-versions-out"), "{name}");
    }
}

/// Speed with a long document (310,000 characters, 3,100 paragraphs) and 200 versions.
/// `cargo test --release -p postword --test history -- --ignored --nocapture`
#[test]
#[ignore = "速さを測る。ふだんは動かさない"]
fn speed() {
    let t = Tmp::new("speed");
    let paras: Vec<String> = (0..3100).map(|i| format!("{i} 番目の段落。{}", "夏休みのあいだも図書館は開いています。".repeat(5))).collect();
    let mut h = t.open(doc(&paras.iter().map(String::as_str).collect::<Vec<_>>()));
    let time = |name: &str, h: &mut Harness<'_, App>, f: &mut dyn FnMut(&mut Harness<'_, App>)| {
        let start = std::time::Instant::now();
        f(h);
        println!("{name}: {:?}", start.elapsed());
    };
    time("何もしない 5 フレーム", &mut h, &mut |h| h.run_steps(5));
    time("残す", &mut h, &mut |h| press(h, "history-keep"));
    for i in 0..60 {
        let (s, _) = h.state_mut().session_and_ai();
        let op = s.doc().insert_text_op(&s.doc().blocks()[i * 50].id.clone(), 3, "直した", &[]);
        s.commit(Transaction { ops: vec![op], ..Transaction::user() }, Coalesce::Never, 0).unwrap();
    }
    h.run_steps(3);
    time("2 つめを残す", &mut h, &mut |h| press(h, "history-keep"));
    select(&mut h, 1);
    time("比べる", &mut h, &mut |h| press(h, "history-compare"));
    time("次の変わった所へ 20 回", &mut h, &mut |h| (0..20).for_each(|_| { h.key_press(Key::F3); h.run_steps(1); }));
    key(&mut h, Modifiers::NONE, Key::Escape);
    time("戻す", &mut h, &mut |h| press(h, "history-back"));
    let size: u64 = std::fs::read_dir(t.repo().join("objects")).unwrap().flat_map(|d| std::fs::read_dir(d.unwrap().path()).unwrap()).map(|f| f.unwrap().metadata().unwrap().len()).sum();
    println!("2 つの版の大きさ: {} KB", size / 1024);
    // 200 versions (only for the list, so add references to the same contents)
    let refs = t.repo().join("refs").join("versions");
    let one = std::fs::read_dir(&refs).unwrap().next().unwrap().unwrap().path();
    let hash = one.file_name().unwrap().to_string_lossy()[13..].to_string();
    for i in 0..198u64 {
        std::fs::copy(&one, refs.join(format!("{:013}{hash}", 1_700_000_000_000 + i * 7_000_000))).unwrap();
    }
    run(&mut h, ids::HISTORY);
    time("200 の版を読む", &mut h, &mut |h| run(h, ids::HISTORY));
    assert_eq!(h.state().versions().len(), 200);
    time("200 の版で 5 フレーム", &mut h, &mut |h| h.run_steps(5));
}
