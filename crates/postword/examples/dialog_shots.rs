//! Screenshots for checking windows: the list of shared widgets and the rebuilt windows (Japanese and
//! English, at 100% and 150% scale). No window is opened.
//!
//! `cargo run -p postword --example dialog_shots -- <output folder> [settings|proposals|math]` (default
//! `out/dialog-shots`; with `settings`, only the "Settings" window; with `proposals`, only the proposal panel
//! and the side-by-side window)

use egui::{Color32, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::ai::PanelAction;
use postword::{App, sample_document};
use pw_core::{DeleteGuard, Edit, EditKind};
use pw_ui::theme;
use pw_ui::widgets::*;

fn harness(app: App, scale: f32) -> Harness<'static, App> {
    Harness::builder()
        .with_size(Vec2::new(1280.0, 800.0) / scale)
        .with_pixels_per_point(scale)
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app)
}

fn save<S>(h: &mut Harness<'_, S>, dir: &std::path::Path, name: &str) {
    let p = dir.join(name);
    h.render().expect("描画").save(&p).expect("PNG の保存");
    println!("{}", p.display());
}

/// The list of widgets.
fn parts(ui: &mut egui::Ui) {
    theme::apply_dialog(ui.style_mut());
    let section = |ui: &mut egui::Ui, name: &str| {
        ui.add_space(12.0);
        ui.label(theme::heading(name));
        ui.separator();
    };
    egui::Frame::new().fill(theme::PAPER).inner_margin(32.0).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        ui.columns(2, |c| {
            let ui = &mut c[0];
            section(ui, "ボタン");
            ui.horizontal(|ui| {
                button(ui, ButtonKind::Primary, "保存する");
                button(ui, ButtonKind::Normal, "やめる");
                button(ui, ButtonKind::Danger, "捨てる");
                button(ui, ButtonKind::Quiet, "既定に戻す");
            });
            ui.horizontal(|ui| {
                button(ui, ButtonKind::Accent, "つなぐ");
                button(ui, ButtonKind::Normal, "キーボードで選択中").request_focus();
                button_enabled(ui, false, ButtonKind::Normal, "使えない");
            });
            section(ui, "入力と選択");
            ui.horizontal(|ui| {
                number(ui, 124.0, "上", &mut 18.0, 0.0..=99.0, "mm");
                let r = egui::ComboBox::from_id_salt("paper").selected_text("A5").show_ui(ui, |_| {});
                r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "用紙"));
            });
            ui.horizontal(|ui| {
                radio(ui, true, "選んだ");
                radio(ui, false, "選んでいない");
            });
            segmented(ui, 272.0, 0, &[(Some(Icon::Portrait), "縦長"), (Some(Icon::Landscape), "横長")]);
            section(ui, "図つきの選択");
            ui.horizontal(|ui| {
                let size = Vec2::new(270.0, 160.0);
                choice_card(ui, size, true, Icon::FixedPages, "固定", "ページの体裁を保つ。リフロー版も一緒に入る");
                choice_card(ui, size, false, Icon::FlowingText, "リフロー", "読む画面に合わせて文字が流れる。ページの体裁は入らない");
            });

            let ui = &mut c[1];
            section(ui, "文字");
            ui.label(theme::title("窓の題名 18 太字"));
            ui.label(theme::heading("区切りの見出し、項目名 14 太字"));
            ui.label(theme::body("ふつうの文、ボタン 14"));
            ui.label(theme::note("補足 13 薄墨"));
            section(ui, "お知らせ");
            notice(ui, NoticeKind::Done, "Claude Desktop につなぎました");
            notice(ui, NoticeKind::Warn, "別の場所の連筆につないであります");
            notice(ui, NoticeKind::Error, "設定を読めません");
            section(ui, "左の一覧、行、表");
            ui.scope(|ui| {
                ui.set_width(180.0);
                nav_item(ui, true, "用紙と余白");
                nav_item(ui, false, "保存の形と言語");
            });
            row_list(ui, |ui| {
                for (i, name) in ["Claude Desktop", "LM Studio"].into_iter().enumerate() {
                    let id = egui::Id::unique(("parts-row", i));
                    row(
                        ui,
                        id,
                        i == 0,
                        theme::PAPER,
                        |ui| {
                            ui.label(theme::heading(name));
                            ui.label(theme::note("まだつないでいません"));
                        },
                        |ui| button(ui, ButtonKind::Accent, "つなぐ"),
                    );
                }
            });
            let ok = |s| Cell::Mark(Icon::Check, theme::INSERT_GREEN, theme::INK, s, None);
            let bad = |s| Cell::Mark(Icon::Error, theme::DELETE_RED, theme::DELETE_RED, s, None);
            let line = |a, b, c: Cell<'static>, fill: Color32| (fill, vec![Cell::Soft(a), Cell::Plain("Claude Desktop"), Cell::Bold(b), c]);
            table(
                ui,
                &[("時刻", 15.0), ("AI アプリ", 25.0), ("したこと", 27.0), ("結果", 33.0)],
                &[
                    line("1 分前", "本文を読んだ", ok("93 字（続きあり）"), theme::PAPER),
                    line("2 分前", "ページの体裁を見た", bad("その文書は開いていない"), theme::DELETE_TINT),
                    line("3 分前", "本文を探した", ok("5 件見つかった"), theme::PAPER),
                ],
            );
        });
    });
}

/// A sample document. With `dirty` it has unsaved changes, and `proposals` proposals are waiting for
/// approval.
fn app(title: &str, dirty: bool, proposals: usize) -> App {
    let mut doc = sample_document();
    doc.meta.title = title.into();
    let mut app = App::new(doc.clone(), None);
    app.replace_document(doc, None);
    let (session, ai) = app.session_and_ai();
    let ids: Vec<_> = session.doc().blocks().iter().map(|b| b.id.clone()).collect();
    for i in 0..proposals {
        let edit = Edit::block(ids[i + 1].clone(), EditKind::InsertAfter, "提案の文。");
        let rev = session.doc().rev();
        ai.queue
            .propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, vec![edit], "段落を足す", "", 0)
            .expect("提案");
    }
    if dirty {
        app.set_document_language("fr");
    }
    app
}

/// "About Lenpitsu".
fn about_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_i18n::tr;
    for small in [false, true] {
        let mut a = app(if lang == "ja" { "原稿" } else { "Draft" }, false, 0);
        a.set_graphics("Direct3D 12", "Intel Iris Xe");
        a.open_about();
        let mut h = harness(a, scale);
        if small {
            h.set_size(egui::Vec2::new(640.0, 400.0));
        }
        let small = if small { "-small" } else { "" };
        h.run_steps(4);
        h.get_by_label(&tr("about-copy")).click_accesskit();
        h.run_steps(4);
        save(&mut h, dir, &format!("{lang}-about{small}{suffix}.png"));
        for (key, name) in [("about-tab-license", "license"), ("about-tab-software", "software")] {
            h.get_by_label(&tr(key)).click();
            h.run_steps(4);
            save(&mut h, dir, &format!("{lang}-about-{name}{small}{suffix}.png"));
        }
        h.get_by_label(&tr("about-software-find")).focus();
        h.run_steps(2);
        h.event(egui::Event::Text("self_c".into()));
        h.run_steps(4);
        save(&mut h, dir, &format!("{lang}-about-find{small}{suffix}.png"));
        h.get_by_label_contains("self_cell, ").click();
        h.run_steps(4);
        save(&mut h, dir, &format!("{lang}-about-one{small}{suffix}.png"));
    }
}

/// The "Settings" window. The states of the AI apps and the log are samples; the settings of this PC are
/// neither read nor written.
fn settings_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use postword::SettingsTab;
    use postword::clients::{Panel, Status, built_in};
    let open = |tab: SettingsTab| {
        let mut a = app(if lang == "ja" { "原稿" } else { "Draft" }, false, 0);
        a.set_settings_path(None);
        a.open_settings(tab);
        a
    };
    let clients = |state: &dyn Fn(&str) -> Status| {
        built_in().into_iter().map(|d| (d.clone(), state(&d.id))).collect::<Vec<_>>()
    };
    let usual = |id: &str| match id {
        "claude-desktop" => Status::Registered,
        "claude-code" => Status::Elsewhere("D:\\old\\lenpitsu-mcp.exe".into()),
        "lm-studio" | "vscode" | "cursor" => Status::NotRegistered,
        _ => Status::NotInstalled,
    };
    let mut h = harness(open(SettingsTab::Connect), scale);
    let (panel, _tx) = Panel::sample(clients(&usual), None);
    h.state_mut().set_clients(panel);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-settings-connect{suffix}.png"));
    h.get_by_label(&pw_i18n::tr("connect-manual")).scroll_to_me();
    h.run_steps(20);
    h.get_by_label(&pw_i18n::tr("connect-manual")).click();
    h.run_steps(4);
    h.get_by_label(&pw_i18n::tr("connect-http-enable")).scroll_to_me();
    h.run_steps(20);
    save(&mut h, dir, &format!("{lang}-settings-manual{suffix}.png"));
    // Changing → failed
    let (panel, tx) = Panel::sample(clients(&usual), Some("lm-studio"));
    let mut h = harness(open(SettingsTab::Connect), scale);
    h.state_mut().set_clients(panel);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-settings-changing{suffix}.png"));
    let reason = if lang == "ja" { "アクセスが拒否されました。" } else { "Access is denied." };
    tx.send(Err(format!("C:\\Users\\me\\.lmstudio\\mcp.json: {reason}"))).unwrap();
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-settings-failed{suffix}.png"));
    // After removal, unreadable settings, a long notice
    let after = |id: &str| match id {
        "claude-code" => Status::Unreadable("expected `,` at line 12".into()),
        "gemini-cli" | "claude-desktop" => Status::Registered,
        _ => Status::NotRegistered,
    };
    let (panel, tx) = Panel::sample(clients(&after), Some("cursor"));
    tx.send(Ok(())).unwrap();
    let mut h = harness(open(SettingsTab::Connect), scale);
    h.state_mut().set_clients(panel);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-settings-removed{suffix}.png"));
    // When installed as an extension, and when it is also registered in the settings
    for (name, state) in [("extension", Status::Extension), ("doubled", Status::Doubled)] {
        let both = |id: &str| if id == "claude-desktop" { state.clone() } else { usual(id) };
        let mut h = harness(open(SettingsTab::Connect), scale);
        h.state_mut().set_clients(Panel::sample(clients(&both), None).0);
        h.run_steps(4);
        save(&mut h, dir, &format!("{lang}-settings-{name}{suffix}.png"));
    }

    // Instructions for the extension
    let gone = Some("Z:/none/lenpitsu.mcpb".into());
    let file = Some("lenpitsu.mcpb".into());
    for (name, state, open_it, file) in [
        ("ext-closed", Status::NotRegistered, false, file.clone()),
        ("ext-install", Status::NotRegistered, true, file.clone()),
        ("ext-switch", Status::Registered, true, file.clone()),
        ("ext-reinstall", Status::Extension, true, file.clone()),
        ("ext-old", Status::ExtensionOld, false, file.clone()),
        ("ext-update", Status::ExtensionOld, true, file.clone()),
        ("ext-off", Status::ExtensionOff, false, file),
        ("ext-missing", Status::NotRegistered, true, None),
        ("ext-reinstall-missing", Status::Extension, true, None),
        ("ext-folder-failed", Status::NotRegistered, true, gone),
    ] {
        let one = |id: &str| if id == "claude-desktop" { state.clone() } else { usual(id) };
        let mut panel = Panel::sample(clients(&one), None).0;
        panel.set_extension_file(file);
        if open_it {
            panel.open_guide("claude-desktop");
        }
        let mut h = harness(open(SettingsTab::Connect), scale);
        h.state_mut().set_clients(panel);
        h.run_steps(4);
        if name == "ext-folder-failed" {
            let text = pw_i18n::tr("client-open-folder");
            h.get_by_label(&pw_i18n::t!("client-button-name", client = "Claude Desktop", action = text)).click();
            h.run_steps(4);
        }
        save(&mut h, dir, &format!("{lang}-settings-{name}{suffix}.png"));
        if name == "ext-install" && scale == 1.0 {
            h.set_size(Vec2::new(640.0, 400.0));
            h.run_steps(6);
            save(&mut h, dir, &format!("{lang}-settings-{name}-640.png"));
        }
    }

    let mut h = harness(open(SettingsTab::Log), scale);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-settings-log-empty{suffix}.png"));
    for (tool, secs, result) in sample_log() {
        let at = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(secs)).unwrap();
        let ok = !matches!(result, pw_mcp::LogResult::Failed { .. });
        let entry = pw_mcp::LogEntry { client: "Claude Desktop#1".into(), tool, target: String::new(), ok, result };
        h.state_mut().ai_mut().log.push(postword::ai::LogLine { at, entry });
    }
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-settings-log{suffix}.png"));

    let mut h = harness(open(SettingsTab::Language), scale);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-settings-language{suffix}.png"));
}

fn sample_log() -> Vec<(&'static str, u64, pw_mcp::LogResult)> {
    use pw_mcp::{FailReason, LogResult, Proposed};
    vec![
        ("list_documents", 4000, LogResult::Documents { count: 1 }),
        ("get_outline", 200, LogResult::Outline { blocks: 12 }),
        ("read_range", 190, LogResult::Read { chars: 93, more: true }),
        ("search", 150, LogResult::Search { hits: 5, capped: false }),
        ("get_layout_info", 130, LogResult::Failed { reason: FailReason::DocumentNotOpen, message: "not open".into() }),
        ("propose_edit", 80, LogResult::Proposed { id: "pr_1".into(), state: Proposed::Pending }),
        ("propose_edit", 70, LogResult::Failed { reason: FailReason::Refused, message: "read only".into() }),
        ("get_proposal_status", 20, LogResult::Status { id: "pr_1".into(), status: pw_core::ProposalStatus::Pending }),
    ]
}

/// The proposal panel and the side-by-side window.
fn proposal_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    // A proposal for a paragraph with furigana
    let rich = |s: &str| {
        let (t, marks) = pw_model::read_source(s);
        pw_model::Block::new(pw_model::BlockId::new("a").unwrap(), pw_model::BlockAttrs::new(pw_model::BlockKind::Paragraph), &t).with_marks(marks)
    };
    let block = rich("今日の<ruby>記録<rt>きろく</rt></ruby>を机の上に置いて帰った。明日の朝、また続きを書く。");
    let mut a = App::new(pw_model::Document::from_blocks(vec![block], pw_model::IdGen::fixed(1)).unwrap(), None);
    a.set_autosave_root(None);
    let (session, ai) = a.session_and_ai();
    let to = "今日の<ruby>記録<rt>きろく</rt></ruby>を<ruby>棚<rt>たな</rt></ruby>の上に置いて帰った。明日の朝、また続きを書く。";
    let edit = Edit::block(pw_model::BlockId::new("a").unwrap(), EditKind::Replace, to);
    let rev = session.doc().rev();
    ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, vec![edit], "", "", 0).unwrap();
    ai.arrived = true;
    let mut h = harness(a, scale);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-proposals-ruby{suffix}.png"));
    let ja = lang == "ja";
    let pick = |j: &'static str, e: &'static str| if ja { j } else { e };
    let old = pick(
        "連筆は、書いた文章を AI に添削してもらいながら仕上げるためのワープロです。本文はリフロー版として保存され、ページの体裁は筆者レイアウト版として同じ EPUB に収まります。",
        "Lenpitsu is a word processor for finishing your writing while an AI edits it. The text is saved as a reflowable version, and the page layout goes into the same EPUB as a fixed version.",
    );
    let new = pick(
        "連筆は、書いた文章を AI に添削してもらえるワープロです。本文はリフロー版として保存され、ページの体裁は筆者レイアウト版として一つの EPUB に入ります。",
        "Lenpitsu is a word processor that lets an AI edit your writing. The text is saved as a reflowable version, and the page layout is stored in one EPUB as a fixed version.",
    );
    let rewrite = pick(
        "この段落は、まったく別の言い方に書き換えた提案の例です。左右に並べると、元の文と見比べやすくなります。\n後ろに足した段落です。",
        "Here is a paragraph put in entirely different words. Side by side, the two are easier to compare.\nA paragraph added after it.",
    );
    for (name, long) in [("", 1), ("-long", 14)] {
        let mut a = app(pick("原稿", "Draft"), false, 0);
        let (session, ai) = a.session_and_ai();
        let ids: Vec<_> = session.doc().blocks().iter().map(|b| b.id.clone()).collect();
        let len = session.doc().blocks()[1].len();
        let op = session.doc_for_ops().delete_text_op(&ids[1], 0..len).unwrap();
        let ins = session.doc_for_ops().insert_text_op(&ids[1], 0, &old.repeat(long), &[]);
        let tx = pw_model::Transaction { ops: vec![op, ins], ..pw_model::Transaction::user() };
        session.commit(tx, pw_model::Coalesce::Never, 0).unwrap();
        let mut go = |edits: Vec<Edit>, summary: &str, reason: &str| {
            let rev = session.doc().rev();
            let r = ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, edits, summary, reason, 0);
            r.unwrap().id().to_string()
        };
        go(vec![Edit::title(pick("連筆の使い方", "How to use Lenpitsu"))], "", pick("内容から付けた", "Named after the content"));
        go(vec![Edit::block(ids[3].clone(), EditKind::Replace, rewrite)], pick("段落を書き直す", "Rewrite the paragraph"), "");
        let id = go(
            vec![Edit::block(ids[1].clone(), EditKind::Replace, new.repeat(long))],
            pick("言い回しを整える", "Smooth the wording"),
            pick("読みやすくするため", "To make it easier to read"),
        );
        ai.arrived = true;
        let mut h = harness(a, scale);
        h.run_steps(4);
        if long == 1 {
            save(&mut h, dir, &format!("{lang}-proposals{suffix}.png"));
            // 2 finished ones (one is undone and brought back)
            let ids: Vec<String> = h.state().ai().queue.proposals().iter().map(|p| p.id.clone()).collect();
            for a in [PanelAction::Accept(ids[1].clone(), None), PanelAction::Reject(ids[0].clone(), None)] {
                h.state_mut().ai_action(a);
            }
            h.run_steps(4);
            save(&mut h, dir, &format!("{lang}-proposals-done{suffix}.png"));
        }
        h.state_mut().ai_mut().comparing = Some((id, 0));
        h.run_steps(4);
        save(&mut h, dir, &format!("{lang}-compare{name}{suffix}.png"));
        if long == 1 {
            h.state_mut().ai_mut().comparing = Some(("pr_2".into(), 0));
            h.run_steps(4);
            save(&mut h, dir, &format!("{lang}-compare-rewrite{suffix}.png"));
        }
    }
}

/// Adds a table and other things to the end of the chapter, to pass for a file made by other software.
fn with_foreign_parts(epub: &[u8]) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let mut from = zip::ZipArchive::new(Cursor::new(epub)).unwrap();
    let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..from.len() {
        let mut f = from.by_index(i).unwrap();
        let name = f.name().unwrap().to_string();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        if name.ends_with("ch-001.xhtml") {
            let s = String::from_utf8(data).unwrap();
            let add = "<table><tr><td>甲</td></tr></table><p><img src='a.png' alt=''/></p><blockquote><p><ruby>漢<rt>かん</rt></ruby></p></blockquote></body>";
            data = s.replace("</body>", add).into_bytes();
        }
        let o = zip::write::SimpleFileOptions::default().compression_method(f.compression());
        to.start_file(name, o).unwrap();
        to.write_all(&data).unwrap();
    }
    to.finish().unwrap().into_inner()
}

/// The window shown when overwriting would lose something.
fn overwrite_shot(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    let file = std::env::temp_dir().join(format!("pw-overwrite-{}", std::process::id())).join("book.epub");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let bytes = pw_export::save(&mut sample_document(), &pw_export::SaveOptions::default()).unwrap();
    std::fs::write(&file, with_foreign_parts(&bytes)).unwrap();
    let mut a = App::new(sample_document(), None);
    a.set_autosave_root(None);
    a.open_path(&file);
    a.save_checked(file.clone(), true, None);
    let mut h = harness(a, scale);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-overwrite{suffix}.png"));
    // Changed elsewhere after it was opened
    std::fs::write(&file, &bytes).unwrap();
    let mut a = App::new(sample_document(), None);
    a.set_autosave_root(None);
    a.open_path(&file);
    std::fs::write(&file, with_foreign_parts(&bytes)).unwrap();
    a.save_checked(file.clone(), true, None);
    let mut h = harness(a, scale);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-overwrite-changed{suffix}.png"));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// The math window.
/// The small furigana window: adding, one character at a time, editing, when the button is disabled, and when
/// it does not fit below.
fn ruby_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_core::command::ids;
    let body = "借りる本は、図書館の入り口の台で受け付けます。貸し出しは<ruby>朝<rt>あさ</rt></ruby>の九時からです。<ruby>東京<rt>とうきょう</rt>都<rt>と</rt></ruby>立の館です。";
    let cases: &[(&str, (usize, usize), &str, bool)] = &[
        ("", (6, 9), "としょかん", false),
        ("-each", (23, 27), "か", false),
        ("-edit", (28, 28), "", false),
        // A reading attached to two characters together stays in one box
        ("-units", (37, 41), "", false),
        ("-small", (6, 9), "としょかん", true),
    ];
    for (name, (a, z), typed, small) in cases {
        let mut doc = pw_model::Document::new();
        let id = doc.blocks()[0].id.clone();
        let (t, marks) = pw_model::read_source(body);
        doc.apply(pw_model::Transaction { ops: vec![pw_model::Op::InsertText { block: id.clone(), at: 0, text: t, marks }], ..pw_model::Transaction::user() }).unwrap();
        let mut app = App::new(doc, None);
        app.set_autosave_root(None);
        let mut h = harness(app, scale);
        if *small {
            h.set_size(Vec2::new(640.0, 400.0));
        }
        let ctx = h.ctx.clone();
        h.run_steps(3);
        let doc = h.state().session().doc().clone();
        let at = |i: usize| pw_model::Position::new(id.clone(), i);
        h.state_mut().canvas_mut().set_selection(&doc, pw_model::Selection { anchor: at(*a), focus: at(*z) });
        h.state_mut().run(ids::INSERT_RUBY, &ctx);
        h.run_steps(5);
        if !typed.is_empty() {
            h.event(egui::Event::Text(typed.to_string()));
        }
        h.run_steps(4);
        save(&mut h, dir, &format!("{lang}-ruby{name}{suffix}.png"));
    }
}

/// The small footnote window, the numbers, an AI proposal, manuscript paper, and pages.
fn footnote_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_core::command::ids;
    let (body, note) = match lang {
        "ja" => ("吾輩は猫である。名前<footnote>人に付けられた呼び名。</footnote>はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所で泣いていた事だけは記憶している。", "夏目漱石の小説の書き出し。"),
        "en" => ("Call me Ishmael<footnote>The narrator.</footnote>. Some years ago, never mind how long precisely, I thought I would sail about a little and see the watery part of the world.", "The opening of Moby-Dick."),
        _ => ("学而时习之<footnote>出自《论语》。</footnote>，不亦说乎？有朋自远方来，不亦乐乎？人不知而不愠，不亦君子乎？", "《论语》的开头。"),
    };
    // Name, paragraph counted from the end of the text, where to select, text to type, screen size, whether
    // manuscript paper
    let long = note.repeat(14);
    #[expect(clippy::type_complexity)]
    let cases: &[(&str, usize, &str, Option<(f32, f32)>, bool)] = &[
        ("", 5, note, None, false),
        ("-edit", 11, "", None, false),
        ("-long", 5, &long, None, false),
        ("-small", 5, note, Some((640.0, 400.0)), false),
        ("-end", usize::MAX, note, Some((640.0, 400.0)), false),
        ("-genko", 5, note, None, true),
        ("-pages", 0, "", None, false),
        ("-pages-genko", 0, "", None, true),
        ("-proposal", 0, "", None, false),
    ];
    for (name, at, typed, size, genko) in cases {
        let mut m = pw_model::Document::with_id_gen(pw_model::IdGen::fixed(1));
        let (t, marks) = pw_model::read_source(body);
        let n = if *at == usize::MAX { 9 } else { 2 };
        let blocks: Vec<_> = (0..n).map(|_| m.new_block(pw_model::BlockAttrs::new(pw_model::BlockKind::Paragraph), &t).with_marks(marks.clone())).collect();
        let mut doc = pw_model::Document::from_blocks(blocks, pw_model::IdGen::fixed(2)).unwrap();
        if *genko {
            doc.mode = pw_model::Mode::Genko;
        }
        let mut app = App::new(doc, None);
        app.set_autosave_root(None);
        let mut h = harness(app, scale);
        if let Some((x, y)) = size {
            h.set_size(Vec2::new(*x, *y));
        }
        let ctx = h.ctx.clone();
        h.run_steps(3);
        let doc = h.state().session().doc().clone();
        let b = if *at == usize::MAX { doc.blocks().last().unwrap() } else { &doc.blocks()[0] };
        let note = b.footnotes()[0].0;
        let p = pw_model::Position::new(b.id.clone(), if *name == "-edit" { note + 1 } else { (*at).min(b.len()) });
        h.state_mut().canvas_mut().set_selection(&doc, pw_model::Selection::caret(p));
        h.run_steps(8);
        match *name {
            "-pages" | "-pages-genko" => {
                h.state_mut().run(ids::VIEW_PAGE, &ctx);
                h.run_steps(3);
                // When narrow, it becomes a button without text
                if let Some(b) = h.query_by_label(&pw_i18n::tr("page-view-whole")) {
                    b.click();
                }
                for _ in 0..40 {
                    h.run_steps(2);
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
            "-proposal" => {
                let id = doc.blocks()[0].id.clone();
                let text = body.replacen("</footnote>", "!!</footnote>", 1) + "<footnote>ABC</footnote>";
                let (session, ai) = h.state_mut().session_and_ai();
                let rev = session.doc().rev();
                ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, vec![Edit::block(id, EditKind::Replace, text)], "", "", 0).expect("提案");
                h.run_steps(5);
            }
            _ => {
                h.state_mut().run(ids::INSERT_FOOTNOTE, &ctx);
                h.run_steps(5);
                if !typed.is_empty() {
                    h.event(egui::Event::Text(typed.to_string()));
                }
                h.run_steps(5);
                if *name == "-long" {
                    h.event(egui::Event::Text("!".into()));
                    h.run_steps(5);
                }
            }
        }
        save(&mut h, dir, &format!("{lang}-footnote{name}{suffix}.png"));
    }
}

/// The version history panel, and the window for comparing versions.
fn history_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_core::command::ids;
    let (old, new, notes): (&[&str], &[&str], [&str; 3]) = match lang {
        "ja" => (
            &["# 夏の図書室だより", "　夏休みのあいだも、図書館は開いています。暑い日は涼しい部屋で、好きな本をゆっくり読んでください。", "## 夏休みの貸し出し", "　夏休みの前には、一人五冊まで本を借りられます。図鑑と冒険の本から先になくなります。", "## 返す日", "　おすすめの本は、来週の号でお知らせします。", "　返す日は八月三十一日の五時までです。"],
            &["# 夏の図書室だより", "　夏休みのあいだも、図書館は開いています。暑い日は涼しい部屋で、好きな本をゆっくり読んでください。", "## 夏休みの貸し出し", "　夏休みの前には、一人十冊まで本を借りられます。図鑑と冒険の本から先になくなります。詩集は最後まで残っていました。<footnote>図鑑は五冊まで。</footnote>", "## 返す日", "　返す日は八月三十一日の夕方までです。返却箱は正面玄関の横にあります。"],
            ["はじめの下書き", "先生に見せる前", "おすすめの本を足す前"],
        ),
        "en" => (
            &["# Summer library news", "The library stays open all summer. On hot days, come and read in a cool room.", "## Borrowing", "Before the holidays you can borrow up to five books each. Field guides and adventure stories go first.", "## Due date", "Next week we will list the books we recommend.", "Please return your books by five o'clock on August 31."],
            &["# Summer library news", "The library stays open all summer. On hot days, come and read in a cool room.", "## Borrowing", "Before the holidays you can borrow up to ten books each. Field guides and adventure stories go first. Poetry was the last to go.<footnote>Up to five field guides.</footnote>", "## Due date", "Please return your books by the evening of August 31. The return box is next to the front door."],
            ["First draft", "Before showing it to my teacher", "Before adding the recommended books"],
        ),
        _ => (
            &["# 夏季图书室通讯", "暑假期间图书馆照常开放。天热的时候，欢迎到凉快的房间里慢慢读书。", "## 暑假借书", "放假之前，每人最多可以借五本书。图鉴和冒险故事总是最先借完。", "## 还书日期", "推荐的书将在下周的通讯中公布。", "请在八月三十一日五点之前还书。"],
            &["# 夏季图书室通讯", "暑假期间图书馆照常开放。天热的时候，欢迎到凉快的房间里慢慢读书。", "## 暑假借书", "放假之前，每人最多可以借十本书。图鉴和冒险故事总是最先借完。诗集一直留到最后。<footnote>图鉴最多五本。</footnote>", "## 还书日期", "请在八月三十一日傍晚之前还书。还书箱在正门旁边。"],
            ["初稿", "给老师看之前", "添加推荐书之前"],
        ),
    };
    let tmp = std::env::temp_dir().join(format!("pw-history-shots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let make = |lines: &[&str]| {
        let mut m = pw_model::Document::with_id_gen(pw_model::IdGen::fixed(1));
        let blocks = lines.iter().enumerate().map(|(i, l)| {
            let level = l.chars().take_while(|c| *c == '#').count();
            let kind = if level > 0 { pw_model::BlockKind::Heading(level as u8) } else { pw_model::BlockKind::Paragraph };
            let (t, marks) = pw_model::read_source(l[level..].trim_start_matches(' '));
            // Gives paragraphs the same names in both versions (after one disappears, the rest shift)
            let id = if lines.len() == 6 && i == 5 { 6 } else { i };
            let _ = m.new_id(kind);
            pw_model::Block::new(pw_model::BlockId::new(format!("p{id}")).unwrap(), pw_model::BlockAttrs::new(kind), &t).with_marks(marks)
        });
        pw_model::Document::from_blocks(blocks.collect(), pw_model::IdGen::fixed(2)).unwrap()
    };
    let hour = 3_600_000u64;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let settle = |h: &mut Harness<'_, App>| {
        h.run_steps(2);
        h.state_mut().finish_history();
        h.run_steps(4);
    };
    for (name, size) in [("", None), ("-small", Some((640.0, 400.0)))] {
        let mut app = App::new(make(old), None);
        app.set_autosave_root(None);
        app.set_document_language(lang);
        let root = tmp.join(format!("history{name}"));
        app.set_history_root(Some(root.clone()));
        assert!(app.save_as(&tmp.join("news.epub"), true));
        let mut h = harness(app, scale);
        if let Some((x, y)) = size {
            h.set_size(Vec2::new(x, y));
        }
        let ctx = h.ctx.clone();
        h.state_mut().ribbon_mut().set_active_tab("file");
        h.run_steps(3);
        h.state_mut().run(ids::HISTORY, &ctx);
        settle(&mut h);
        save(&mut h, dir, &format!("{lang}-history-empty{name}{suffix}.png"));
        let refs = std::path::PathBuf::from(&root);
        let shift = |ago: u64| {
            // Makes the newest version look as if it was kept `ago` earlier
            let refs = std::fs::read_dir(&refs).unwrap().next().unwrap().unwrap().path().join("refs").join("versions");
            let last = std::fs::read_dir(&refs).unwrap().map(|f| f.unwrap().path()).max().unwrap();
            let hash = last.file_name().unwrap().to_string_lossy()[13..].to_string();
            std::fs::rename(&last, refs.join(format!("{:013}{hash}", now - ago))).unwrap();
        };
        let keep = |h: &mut Harness<'_, App>, note: &str, ago: u64| {
            h.state_mut().run(ids::KEEP_VERSION, &ctx);
            h.run_steps(2);
            h.event(egui::Event::Text(note.into()));
            h.run_steps(2);
            h.key_press(egui::Key::Enter);
            settle(h);
            shift(ago);
        };
        let write = |h: &mut Harness<'_, App>, doc: &pw_model::Document| {
            let (s, _) = h.state_mut().session_and_ai();
            let doc = doc.clone().in_place_of(s.doc());
            let meta = s.doc().meta.clone();
            s.replace(doc);
            s.doc_for_ops().meta = meta;
        };
        for (i, (n, ago)) in [(notes[0], 6 * 24 * hour), (notes[2], 24 * hour), ("", hour * 3 / 2), (notes[1], hour / 2)].into_iter().enumerate() {
            let mut lines = old.to_vec();
            lines.truncate(4 + i);
            write(&mut h, &make(&lines));
            keep(&mut h, n, ago);
        }
        write(&mut h, &make(new));
        h.state_mut().set_document_author("Aono");
        // The time was shifted, so read again
        for _ in 0..2 {
            h.state_mut().run(ids::HISTORY, &ctx);
        }
        settle(&mut h);
        h.get_all_by_role(egui::Role::ListBoxOption).next().unwrap().click_accesskit();
        settle(&mut h);
        save(&mut h, dir, &format!("{lang}-history{name}{suffix}.png"));
        h.key_press(egui::Key::Enter);
        settle(&mut h);
        save(&mut h, dir, &format!("{lang}-history-compare{name}{suffix}.png"));
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        h.get_by_label(&pw_i18n::tr("history-back")).click_accesskit();
        settle(&mut h);
        save(&mut h, dir, &format!("{lang}-history-back{name}{suffix}.png"));
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A sample picture (sky, mountains and sun).
fn landscape(w: u32, h: u32) -> Vec<u8> {
    let color = |x: u32, y: u32| -> [u8; 4] {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        let hill = |a: f32, b: f32, c: f32| v > a - b * (u * std::f32::consts::TAU * c).sin();
        let sun = ((u - 0.75) * w as f32 / h as f32).hypot(v - 0.25) < 0.1;
        match () {
            _ if hill(0.8, 0.06, 1.3) => [70, 120, 84, 255],
            _ if hill(0.62, 0.12, 0.9) => [120, 160, 122, 255],
            _ if sun => [236, 170, 80, 255],
            _ => [200, 222, (236.0 - v * 30.0) as u8, 255],
        }
    };
    let rgba = (0..h).flat_map(|y| (0..w).flat_map(move |x| color(x, y))).collect();
    pw_image::Pixels { width: w, height: h, rgba }.to_png().expect("PNG")
}

fn picture_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_i18n::tr;
    use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Picture, Position, Selection};
    let ja = lang == "ja";
    let texts = if ja {
        ["夏の図書室だより", "窓ぎわの本棚に、今年のおすすめをまとめました。図鑑と冒険の本から先になくなります。", "読み終えた本は、次に待っている人のために、早めに返してください。", "丘と日の絵"]
    } else {
        ["Summer library news", "This year's picks are on the shelf by the window. Field guides go first.", "Please return books early for the next reader.", "Hills under the sun"]
    };
    for name in ["", "-coarse", "-note", "-resize", "-drop", "-unshown", "-small"] {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let unshown = name == "-unshown";
        let bytes = match name {
            "-coarse" => landscape(320, 180),
            "-unshown" => b"<svg/>".to_vec(),
            _ => landscape(1600, 900),
        };
        let image = pw_export::images::image_data(if unshown { "map.svg" } else { "hill.png" }, None, bytes);
        let mut p = Picture::new(image, if name == "-coarse" { 1000 } else { 600 });
        if name == "-note" {
            p.alt = texts[3].into();
        }
        let mut blocks = vec![m.new_block(BlockAttrs::new(BlockKind::Heading(1)), texts[0]), m.new_block(BlockAttrs::new(BlockKind::Paragraph), texts[1])];
        if name != "-drop" {
            blocks.push(m.new_block(BlockAttrs::picture(p), ""));
        }
        blocks.push(m.new_block(BlockAttrs::new(BlockKind::Paragraph), texts[2]));
        let mut doc = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        doc.meta.language = if ja { "ja" } else { "en" }.into();
        let mut app = App::new(doc, None);
        app.set_autosave_root(None);
        let mut h = harness(app, scale);
        if name == "-small" {
            h.set_size(Vec2::new(640.0, 400.0));
        }
        h.run_steps(3);
        let doc = h.state().session().doc().clone();
        let id = doc.blocks()[2].id.clone();
        h.state_mut().canvas_mut().set_selection(&doc, Selection::caret(Position::new(id.clone(), 0)));
        // Wait for decoding on another thread
        for _ in 0..40 {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let rect = h.state().canvas().picture_rect(&id);
        let at = |h: &mut Harness<'static, App>, p| {
            h.event(egui::Event::PointerMoved(p));
            h.run_steps(1);
        };
        match name {
            "-note" => {
                h.get_by_label(&tr("picture-edit-description")).click();
                h.run_steps(8);
            }
            "-resize" => {
                let r = rect.unwrap();
                at(&mut h, r.right_bottom());
                h.event(egui::Event::PointerButton { pos: r.right_bottom(), button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
                h.run_steps(1);
                at(&mut h, r.right_bottom() + egui::vec2(12.0, 8.0));
                at(&mut h, r.right_bottom() + egui::vec2(24.0, 14.0));
            }
            "-drop" => {
                let first = doc.blocks()[1].id.clone();
                let r = h.state().canvas().range_rect(&doc, &first, 0..1).unwrap();
                at(&mut h, egui::pos2(r.left() + 220.0, r.bottom() + 14.0));
                h.input_mut().hovered_files = vec![egui::HoveredFile { path: Some("a.png".into()), ..Default::default() }];
            }
            _ => {}
        }
        h.run_steps(3);
        save(&mut h, dir, &format!("{lang}-picture{name}{suffix}.png"));
    }
}

/// "See as pages".
fn library_texts(ja: bool) -> [(u8, &'static str); 9] {
    if ja {
        [
            (1, "夏の図書室だより"),
            (0, "夏休みのあいだも、図書室は月曜と木曜に開いています。涼しい部屋で、ゆっくり本を選んでください。"),
            (2, "夏休みの貸し出し"),
            (0, "夏休みの前には、一人五冊まで本を借りられます。借りる本は、図書館の入り口の台で受け付けます。混み合うのは昼休みなので、急がない人は放課後に来てください。"),
            (2, "おすすめの本"),
            (0, "図鑑と冒険の本から先になくなり、詩集は最後まで残っていました。去年いちばん多く借りられたのは、星座の図鑑です。今年は同じ図鑑を三冊に増やしました。"),
            (0, "北の海を行く船の話も、高い学年の人に人気があります。物語の棚の、上から二段目にまとめてあります。"),
            (2, "返す日"),
            (0, "読み終えた本は、次に待っている人のために、早めに返してください。返す日は、八月三十一日の夕方までです。"),
        ]
    } else {
        [
            (1, "Summer library news"),
            (0, "The library stays open on Mondays and Thursdays during the holidays. Take your time and choose a book in a cool room."),
            (2, "Borrowing over the summer"),
            (0, "You can borrow up to five books before the holidays. Bring them to the desk by the door. Lunch breaks are busy, so come after school if you are not in a hurry."),
            (2, "Books we recommend"),
            (0, "Field guides and adventure stories go first; poetry is usually left until the end. Last year the most borrowed book was a guide to the stars, so we now have three copies."),
            (0, "Stories about ships in the northern sea are popular with older students. They are on the second shelf from the top."),
            (2, "When to return"),
            (0, "Please return books early for the next reader. The last day is the afternoon of August 31."),
        ]
    }
}

/// The print window. The printer is a fake.
fn print_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use postword::print::{Ask, Edges, Picked, Printer, Work, dmm};
    use pw_core::ids;
    use pw_i18n::{t, tr};
    use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mode};
    struct Slow((f32, f32), bool);
    impl Printer for Slow {
        fn paper(&self) -> Result<(f32, f32, Edges), String> {
            let e = if self.1 { dmm(260.0) } else { 0.0 };
            Ok((self.0.0, self.0.1, Edges { left: e, top: e, right: e, bottom: e }))
        }
        fn start(&mut self, _: &str) -> Result<bool, String> {
            Ok(true)
        }
        fn print(&mut self, work: &Work, step: &mut dyn FnMut(usize) -> bool) -> Result<bool, String> {
            for i in 0..work.sheets.len() * 100 {
                if !step(i.min(work.sheets.len() / 3)) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Ok(true)
        }
    }
    let texts = library_texts(lang == "ja");
    for name in ["", "-two", "-fit", "-centre", "-genko", "-bad", "-waiting", "-none", "-cut", "-sending", "-small", "-small-two"] {
        let genko = name == "-genko";
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let mut blocks = Vec::new();
        for turn in 0..3 {
            for (level, t) in &texts[if turn == 0 { 0 } else { 2 }..] {
                let kind = if *level == 0 { BlockKind::Paragraph } else { BlockKind::Heading(*level) };
                blocks.push(m.new_block(BlockAttrs::new(kind), t));
                if *level == 0 && !genko {
                    blocks.push(m.new_block(BlockAttrs::new(kind), t));
                }
            }
        }
        let mut doc = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        doc.meta.title = texts[0].1.into();
        if genko {
            doc.mode = Mode::Genko;
        }
        let mut app = App::new(doc.clone(), None);
        app.replace_document(doc, None);
        app.set_autosave_root(None);
        let cut = name == "-cut";
        let none = name == "-none";
        app.set_printer_picker(move |a: Ask| if none { Picked::NoPrinter } else { Picked::Printer(Box::new(Slow(a.sheet, cut))) });
        if name == "-waiting" {
            let (session, ai) = app.session_and_ai();
            let ids: Vec<_> = session.doc().blocks().iter().take(3).map(|b| b.id.clone()).collect();
            for id in ids {
                let rev = session.doc().rev();
                let edit = Edit::block(id, EditKind::InsertAfter, "提案の文。");
                ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, vec![edit], "", "", 0).expect("提案");
            }
        }
        let mut h = harness(app, scale);
        if name.starts_with("-small") {
            h.set_size(Vec2::new(640.0, 400.0));
        }
        h.run_steps(3);
        let ctx = h.ctx.clone();
        h.state_mut().run(ids::PRINT, &ctx);
        let wait = |h: &mut Harness<'static, App>| {
            for _ in 0..400 {
                h.run_steps(2);
                if h.state().print_ready() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            h.run_steps(3);
        };
        wait(&mut h);
        if matches!(name, "-two" | "-fit" | "-centre" | "-genko" | "-small-two") {
            h.get_by_label(&tr("print-paper-name")).click();
            h.run_steps(3);
            h.get_by_label(&t!("page-paper-item", name = "A4", width = 210.0, height = 297.0)).click();
            wait(&mut h);
            let pick = match name {
                "-fit" => Some("print-larger"),
                "-centre" => Some("print-centre"),
                _ => None,
            };
            if let Some(p) = pick {
                h.get_by_label(&tr(p)).click();
                wait(&mut h);
            }
        }
        if name == "-bad" {
            h.get_by_label(&tr("print-choose-name")).focus();
            h.run_steps(2);
            h.get_by_label(&tr("print-choose-name")).type_text("3-1, 9");
            h.run_steps(3);
        }
        if matches!(name, "-none" | "-cut" | "-sending") {
            h.get_by_label(&tr("print-go")).click();
            let until = std::time::Instant::now() + std::time::Duration::from_millis(1300);
            while std::time::Instant::now() < until {
                h.run_steps(2);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        save(&mut h, dir, &format!("{lang}-print{name}{suffix}.png"));
    }
}

fn page_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_core::ids;
    use pw_i18n::tr;
    use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mode, Picture};
    let ja = lang == "ja";
    let texts = library_texts(ja);
    for name in ["", "-spread", "-spread-genko", "-genko", "-waiting", "-reflow", "-holes", "-typed", "-small"] {
        let genko = name.ends_with("genko");
        if genko && !ja {
            continue;
        }
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let mut blocks = Vec::new();
        for turn in 0..3 {
            for (level, t) in &texts[if turn == 0 { 0 } else { 2 }..] {
                let kind = if *level == 0 { BlockKind::Paragraph } else { BlockKind::Heading(*level) };
                blocks.push(m.new_block(BlockAttrs::new(kind), t));
                if *level == 0 && !genko {
                    blocks.push(m.new_block(BlockAttrs::new(kind), t));
                }
            }
        }
        if name == "-holes" {
            let p = Picture::new(pw_export::images::image_data("map.svg", None, b"<svg/>".to_vec()), 600);
            blocks.insert(3, m.new_block(BlockAttrs::picture(p), ""));
        }
        let mut doc = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        doc.meta.title = texts[0].1.into();
        if genko {
            doc.mode = Mode::Genko;
        }
        let mut app = App::new(doc.clone(), None);
        app.replace_document(doc, None);
        app.set_autosave_root(None);
        if name == "-waiting" {
            let (session, ai) = app.session_and_ai();
            let ids: Vec<_> = session.doc().blocks().iter().take(3).map(|b| b.id.clone()).collect();
            for id in ids {
                let rev = session.doc().rev();
                let edit = Edit::block(id, EditKind::InsertAfter, "提案の文。");
                ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, vec![edit], "", "", 0).expect("提案");
            }
        }
        if name == "-reflow" {
            app.set_reflow_only(true);
        }
        let mut h = harness(app, scale);
        if name == "-small" {
            h.set_size(Vec2::new(640.0, 400.0));
        }
        h.run_steps(3);
        h.state_mut().ribbon_mut().set_active_tab("view");
        let ctx = h.ctx.clone();
        h.state_mut().run(ids::VIEW_PAGE, &ctx);
        let wait = |h: &mut Harness<'static, App>| {
            for _ in 0..400 {
                h.run_steps(2);
                if h.state().pages_ready() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            h.run_steps(3);
        };
        wait(&mut h);
        if name.starts_with("-spread") {
            h.get_by_label(&tr("page-view-two")).click();
            h.run_steps(2);
            // Hidden away when space is tight
            if let Some(n) = h.query_by_label(&tr("page-view-whole")) {
                n.click();
            }
            wait(&mut h);
        }
        if !name.contains("genko") && name != "-holes" {
            h.key_press(egui::Key::PageDown);
            wait(&mut h);
        }
        if name == "-typed" {
            h.event(egui::Event::Text("あ".into()));
            h.run_steps(3);
        }
        save(&mut h, dir, &format!("{lang}-pages{name}{suffix}.png"));
    }
}

/// The "Find" and "Replace" lists on the right.
fn find_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_core::ids;
    use pw_i18n::tr;
    use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Cell, Document, IdGen, Mark, MarkKind, Mode};
    let ja = lang == "ja";
    let texts = library_texts(ja);
    let (word, with, other) = if ja { ("図書", "書籍", "図書室だよ") } else { ("book", "volume", "BOOK") };
    for name in ["", "-replace", "-replaced", "-none", "-reading", "-pages", "-genko", "-small", "-start"] {
        if !ja && matches!(name, "-reading" | "-genko") {
            continue;
        }
        let mut n = 0;
        let mut make = |kind, t: &str| {
            n += 1;
            Block::new(BlockId::new(format!("b{n}")).unwrap(), BlockAttrs::new(kind), t)
        };
        let mut blocks = Vec::new();
        for (i, (level, t)) in texts.iter().enumerate() {
            blocks.push(make(if *level == 0 { BlockKind::Paragraph } else { BlockKind::Heading(*level) }, t));
            if i == 3 {
                let cells = if ja { ["返す場所", "時間", "図書館の入り口", "九時から五時"] } else { ["Return to", "Hours", "Book desk", "9 to 5"] };
                for (j, c) in cells.iter().enumerate() {
                    let cell = Cell { table: 1, row: j as u16 / 2, col: j as u16 % 2, header: j < 2, rows: 1, cols: 1 };
                    blocks.push(make(BlockKind::Cell(cell), c));
                }
            }
        }
        if name == "-reading" {
            let at = blocks[1].text().find("図書").map(|b| pw_model::text::grapheme_index(blocks[1].text(), b)).unwrap();
            let ruby = Mark::new(MarkKind::Ruby { text: "としょしつ".into(), alt: false }, at..at + 3);
            blocks[1] = blocks[1].clone().with_marks([ruby]);
        }
        let mut doc = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        doc.meta.title = texts[0].1.into();
        if name == "-genko" {
            doc.mode = Mode::Genko;
        }
        let mut app = App::new(Document::new(), None);
        app.set_autosave_root(None);
        app.replace_document(doc, None);
        if name.starts_with("-replace") {
            let (session, ai) = app.session_and_ai();
            let (rev, id) = (session.doc().rev(), session.doc().blocks()[1].id.clone());
            let edit = vec![Edit::block(id, EditKind::Replace, "…")];
            ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, edit, "", "", 0).expect("提案");
        }
        let mut h = harness(app, scale);
        if name == "-small" {
            h.set_size(Vec2::new(640.0, 400.0));
        }
        h.run_steps(3);
        let ctx = h.ctx.clone();
        if matches!(name, "-pages" | "-genko") {
            h.state_mut().run(ids::VIEW_PAGE, &ctx);
        }
        h.state_mut().run(if name.starts_with("-replace") || name == "-small" { ids::REPLACE } else { ids::FIND }, &ctx);
        h.run_steps(3);
        let settle = |h: &mut Harness<'static, App>| {
            h.run_steps(2);
            std::thread::sleep(std::time::Duration::from_millis(200));
            for _ in 0..400 {
                h.run_steps(2);
                if !h.state().page_view_open() || h.state().pages_ready() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            h.run_steps(3);
        };
        if name != "-start" {
            let typed = match name {
                "-reading" => "としょ",
                "-none" => other,
                _ => word,
            };
            h.event(egui::Event::Text(typed.into()));
            settle(&mut h);
        }
        let press = |h: &mut Harness<'static, App>, key: &str| {
            // In a low window the button can be hidden behind the bar at the bottom. It is not pressed by its
            // place
            h.get_by_label(&tr(key)).click_accesskit();
            h.run_steps(3);
        };
        if matches!(name, "-none" | "-reading") {
            press(&mut h, "find-options");
            press(&mut h, if name == "-none" { "find-case" } else { "find-reading" });
            settle(&mut h);
        }
        if name.starts_with("-replace") || name == "-small" {
            h.get_by_label(&tr("find-with")).focus();
            h.run_steps(2);
            h.event(egui::Event::Text(with.into()));
            settle(&mut h);
        } else if name.is_empty() {
            h.key_press(egui::Key::F3);
            settle(&mut h);
        }
        if name == "-replaced" {
            press(&mut h, "find-replace-all");
        }
        save(&mut h, dir, &format!("{lang}-find{name}{suffix}.png"));
    }
}

/// "Layout", and the pages after switching to manuscript paper.
fn sheet_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_canvas::Composition;
    use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Cell, Document, GridSetup, IdGen, ImageData, Mark, MarkKind, Mode, Picture, Position, Selection, text};
    let id = |s: &str| BlockId::new(s).unwrap();
    for name in ["", "-things", "-ime", "-ai", "-tcy", "-select", "-find", "-ruby", "-own", "-60", "-small"] {
        let mut app = App::new(Document::new(), None);
        app.set_autosave_root(None);
        let block = |n: &str, kind, t: &str| Block::new(id(n), BlockAttrs::new(kind), t);
        let long = "夏の図書室は、朝の九時から夕方の五時まで開いています。窓の大きい部屋なので、午前中は本を読む人でいっぱいになります。「静かに過ごしたい」という人には、二階の奥の席をおすすめします。";
        let ruby = |t: &str, r: std::ops::Range<usize>| Mark::new(MarkKind::Ruby { text: t.into(), alt: false }, r);
        let mut blocks = vec![
            block("title", BlockKind::Heading(1), "　　夏の図書室だより"),
            block("name", BlockKind::Paragraph, "　　　　　　　　　　　　　中村　はる"),
            block("a", BlockKind::Paragraph, &format!("　{long}")).with_marks([ruby("としょしつ", 3..6), ruby("まど", 28..29)]),
            block("b", BlockKind::Paragraph, "　本は一人十冊まで、二週間借りられます。返す日が休みに重なるときは、次の開いている日までに返してください。"),
        ];
        if name == "-things" {
            let cell = |n: &str, row, col, t: &str| block(n, BlockKind::Cell(Cell { table: 1, row, col, header: row == 0, rows: 1, cols: 1 }), t);
            let picture = |n: &str, alt: &str| {
                let mut b = block(n, BlockKind::Picture, "");
                let mut p = Picture::new(ImageData::new("a.png", "image/png", vec![1], Some((10, 10))), 500);
                p.alt = alt.into();
                b.attrs.picture = Some(p);
                b
            };
            blocks.extend([
                cell("c1", 0, 0, "曜日"),
                cell("c2", 0, 1, "開いている時間"),
                cell("c3", 1, 0, "月曜日"),
                cell("c4", 1, 1, "九時から五時"),
                picture("p1", "二階の窓ぎわの席"),
                picture("p2", ""),
                block("m", BlockKind::Paragraph, "　面積は\u{fffc}です。").with_marks([Mark::new(MarkKind::Math { latex: "S=ab".into(), display: false }, 4..5)]),
            ]);
        }
        if name == "-small" || name == "-60" {
            blocks.extend((0..12).map(|i| block(&format!("n{i}"), BlockKind::Paragraph, &format!("　{long}"))));
        }
        let mut doc = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        doc.set_mode(Mode::Genko);
        doc.grid = match name {
            "-own" => Some(GridSetup { chars: 30, lines: 15, ruled: false, ..GridSetup::default() }),
            "-60" => Some(GridSetup { chars: 60, lines: 60, ..GridSetup::default() }),
            _ => None,
        };
        doc.meta.title = "夏の図書室だより".into();
        app.replace_document(doc, None);
        let mut h = harness(app, scale);
        if name == "-small" {
            h.set_size(Vec2::new(640.0, 400.0));
        }
        h.run_steps(4);
        let doc = h.state().session().doc().clone();
        let at = |b: &str, o| Position::new(id(b), o);
        let select = |h: &mut Harness<'static, App>, a, f| h.state_mut().canvas_mut().set_selection(&doc, Selection { anchor: a, focus: f });
        match name {
            "-things" => select(&mut h, at("c3", 1), at("c3", 1)),
            "-select" => select(&mut h, at("a", 15), at("b", 8)),
            "-ruby" => {
                select(&mut h, at("a", 49), at("a", 51));
                h.run_steps(2);
                let ctx = h.ctx.clone();
                h.state_mut().run(pw_core::ids::INSERT_RUBY, &ctx);
            }
            "-find" => {
                let ctx = h.ctx.clone();
                h.state_mut().run(pw_core::ids::FIND, &ctx);
                h.run_steps(4);
                h.event(egui::Event::Text("図書室".into()));
                h.run_steps(2);
                std::thread::sleep(std::time::Duration::from_millis(200));
                h.run_steps(4);
            }
            "-tcy" => {
                let ctx = h.ctx.clone();
                let d = h.state().session().doc().clone();
                let b = d.block(&id("b")).unwrap();
                let at = Position::new(b.id.clone(), 1);
                let app = h.state_mut();
                pw_canvas::edit::insert_text(app.session_and_ai().0, &Selection::caret(at), "8月31日は休みです。", &[], 0).unwrap();
                let doc = app.session().doc().clone();
                app.canvas_mut().set_selection(&doc, Selection { anchor: Position::new(id("b"), 3), focus: Position::new(id("b"), 5) });
                app.run(pw_core::ids::INSERT_TCY, &ctx);
            }
            "-ai" => {
                let (session, ai) = h.state_mut().session_and_ai();
                let (rev, a) = (session.doc().rev(), session.doc().block(&id("a")).unwrap().source());
                let edits = vec![
                    Edit::block(id("a"), EditKind::Replace, a.replace("朝の九時から夕方の五時まで", "午前九時から午後五時まで")),
                    Edit::block(id("b"), EditKind::InsertAfter, "　夏休みの間は、土曜日も開いています。"),
                ];
                ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, edits, "", "", 0).expect("提案");
                h.run_steps(4);
                h.state_mut().canvas_mut().open_card_at(&id("a"));
            }
            "-ime" => {
                let b = doc.block(&id("a")).unwrap().text().to_string();
                let from = 2;
                let typed = "毎日朝早くから";
                let t = format!("{}{typed}{}", text::slice(&b, 0..from).unwrap(), text::slice(&b, from..text::grapheme_len(&b)).unwrap());
                let clauses = vec![(from..from + 2, false), (from + 2..from + 5, true), (from + 5..from + 7, false)];
                h.state_mut().canvas_mut().set_composition(Composition { block: Some(id("a")), text: t, range: from..from + 7, clauses, caret: from + 5 });
            }
            _ => {}
        }
        h.run_steps(6);
        save(&mut h, dir, &format!("{lang}-sheet{name}{suffix}.png"));
    }
}

/// The list of themes, the list of colors and the "Styles" panel, the text with each of them, and how the
/// pages look.
fn look_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_core::command::ids;
    use pw_model::{BlockAttrs, BlockKind, Colors, Document, IdGen, Look, Mark, MarkKind, Mode, Position, Selection};
    for name in ["themes", "colors", "styles", "styles-body", "styles-genko", "small", "letter", "novel", "large", "large-page", "crimson", "page", "standard"] {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let mut blocks: Vec<_> = library_texts(lang == "ja")
            .iter()
            .map(|(l, t)| m.new_block(BlockAttrs::new(if *l == 0 { BlockKind::Paragraph } else { BlockKind::Heading(*l) }), t))
            .collect();
        if lang == "ja" {
            blocks[0] = blocks[0].clone().with_marks([Mark::new(MarkKind::Ruby { text: "としょ".into(), alt: false }, 0..2)]);
        }
        let rows = [["2025", "12"], ["2026", "31"]].map(|r| r.map(String::from).to_vec());
        blocks.splice(3..3, pw_model::table_blocks(&mut m, 1, &rows, 2, true));
        let mut doc = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        doc.meta.language = lang.into();
        doc.look = match name {
            "letter" | "novel" | "large" => Look::themed(name),
            "large-page" => Look::themed("large"),
            "crimson" => Some(Look::default().with_colors(Colors::named(name).unwrap())),
            "standard" | "styles-body" => None,
            _ => Look::themed("report"),
        };
        if name.starts_with("large") {
            doc.body_text = Some(pw_model::BodyText { size: 140, pitch: 245 });
        }
        if name == "styles-genko" {
            doc.mode = Mode::Genko;
        }
        let mut app = App::new(Document::new(), None);
        app.set_autosave_root(None);
        app.replace_document(doc, None);
        let size = if name == "small" { Vec2::new(640.0, 400.0) } else { Vec2::new(1280.0, 800.0) / scale };
        let mut h = Harness::builder()
            .with_size(size)
            .with_pixels_per_point(scale)
            .with_context_setup(|ctx| {
                App::setup_context(ctx);
            })
            .wgpu()
            .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
        h.run_steps(4);
        let doc = h.state().session().doc().clone();
        let to = usize::from(name == "styles-body");
        h.state_mut().canvas_mut().set_selection(&doc, Selection::caret(Position::new(doc.blocks()[to].id.clone(), 0)));
        h.state_mut().ribbon_mut().set_active_tab("design");
        h.run_steps(4);
        let ctx = h.ctx.clone();
        let command = match name {
            "themes" | "small" => Some(ids::THEME),
            "colors" => Some(ids::COLORS),
            "styles" | "styles-body" | "styles-genko" => Some(ids::EDIT_STYLES),
            "page" | "large-page" => Some(ids::VIEW_PAGE),
            _ => None,
        };
        if let Some(c) = command {
            h.state_mut().run(c, &ctx);
        }
        let page = matches!(name, "page" | "large-page");
        for _ in 0..if page { 40 } else { 8 } {
            std::thread::sleep(std::time::Duration::from_millis(if page { 50 } else { 1 }));
            h.run_steps(1);
        }
        save(&mut h, dir, &format!("{lang}-look-{name}{suffix}.png"));
    }
}

/// Table of contents: as usual, when selected, without headings, and in page view.
fn toc_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use egui::{Key, Modifiers};
    use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Document, IdGen, Position, Selection, Toc};
    let id = |i: usize| BlockId::new(format!("b{i}")).unwrap();
    for name in ["", "-picked", "-row", "-empty", "-small", "-page"] {
        let mut blocks: Vec<Block> = library_texts(lang == "ja")
            .iter()
            .enumerate()
            .filter(|(_, (l, _))| name != "-empty" || *l == 0)
            .map(|(i, (l, t))| Block::new(id(i), BlockAttrs::new(if *l == 0 { BlockKind::Paragraph } else { BlockKind::Heading(*l) }), t))
            .collect();
        let at = usize::from(name != "-empty");
        blocks.insert(at, Block::new(BlockId::new("toc").unwrap(), BlockAttrs::new(BlockKind::Toc(Toc::default())), ""));
        let mut app = App::new(Document::new(), None);
        app.set_autosave_root(None);
        app.replace_document(Document::from_blocks(blocks, IdGen::fixed(2)).unwrap(), None);
        let size = if name == "-small" { Vec2::new(640.0, 400.0) } else { Vec2::new(1280.0, 800.0) / scale };
        let mut h = Harness::builder()
            .with_size(size)
            .with_pixels_per_point(scale)
            .with_context_setup(|ctx| {
                App::setup_context(ctx);
            })
            .wgpu()
            .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
        h.run_steps(4);
        let doc = h.state().session().doc().clone();
        let to = if matches!(name, "-picked" | "-row" | "-small") { at } else { at + 1 };
        h.state_mut().canvas_mut().set_selection(&doc, Selection::caret(Position::new(doc.blocks()[to].id.clone(), 0)));
        h.state_mut().canvas_mut().focus();
        h.run_steps(6);
        if name == "-row" {
            h.key_press_modifiers(Modifiers::NONE, Key::Tab);
            h.run_steps(4);
        }
        if name == "-page" {
            let ctx = h.ctx.clone();
            h.state_mut().run(pw_core::command::ids::VIEW_PAGE, &ctx);
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                h.run_steps(1);
            }
        }
        save(&mut h, dir, &format!("{lang}-toc{name}{suffix}.png"));
    }
}

/// Bands and tags of page breaks.
fn break_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use egui::accesskit::Role;
    use pw_model::{BlockAttrs, BlockId, BlockKind, Block, Document, GridSetup, IdGen, Mode, Position, Selection, table_blocks};
    let id = |i: usize| BlockId::new(format!("b{i}")).unwrap();
    for name in ["", "-picked", "-select", "-ai", "-table", "-small", "-genko", "-genko-picked", "-genko-ai", "-genko-table", "-genko-near"] {
        let genko = name.starts_with("-genko");
        let mut blocks: Vec<Block> = library_texts(lang == "ja")
            .iter()
            .enumerate()
            .map(|(i, (l, t))| Block::new(id(i), BlockAttrs::new(if *l == 0 { BlockKind::Paragraph } else { BlockKind::Heading(*l) }), t))
            .collect();
        let mut table = None;
        if name.ends_with("-table") {
            let mut made = Document::with_id_gen(IdGen::fixed(3));
            let rows = [vec!["1".into(), "2".into()], vec!["3".into(), "4".into()]];
            let mut cells = table_blocks(&mut made, 1, &rows, 2, false);
            table = Some(cells[1].id.clone());
            cells[0].attrs.break_before = true;
            blocks.splice(2..2, cells);
        } else {
            blocks[2].attrs.break_before = true;
        }
        // For one-line paragraphs in a row. Also used to look at how dashes connect
        if name == "-genko-near" {
            blocks[2] = Block::new(id(2), BlockAttrs { break_before: true, ..BlockAttrs::new(BlockKind::Paragraph) }, "二――二");
            blocks[3] = Block::new(id(3), BlockAttrs::new(BlockKind::Paragraph), "三————三");
        }
        let mut doc = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        if genko {
            doc.set_mode(Mode::Genko);
            doc.grid = Some(GridSetup { chars: 20, lines: 10, ..GridSetup::default() });
        }
        let mut app = App::new(Document::new(), None);
        app.set_autosave_root(None);
        app.replace_document(doc, None);
        let size = if name == "-small" { Vec2::new(640.0, 400.0) } else { Vec2::new(1280.0, 800.0) / scale };
        let mut h = Harness::builder()
            .with_size(size)
            .with_pixels_per_point(scale)
            .with_context_setup(|ctx| {
                App::setup_context(ctx);
            })
            .wgpu()
            .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
        h.run_steps(4);
        let doc = h.state().session().doc().clone();
        let to = |b: BlockId, o| Position::new(b, o);
        let select = match name {
            "-select" => Selection { anchor: to(id(1), 10), focus: to(id(3), 8) },
            // Show as far as the dashes
            "-genko-near" => Selection::caret(to(id(3), 6)),
            _ => Selection::caret(to(table.unwrap_or(id(2)), 0)),
        };
        h.state_mut().canvas_mut().set_selection(&doc, select);
        if name.ends_with("-ai") {
            let (session, ai) = h.state_mut().session_and_ai();
            let rev = session.doc().rev();
            let mut with = Edit::block(id(3), EditKind::InsertAfter, if lang == "ja" { "足した段落。" } else { "A new paragraph." });
            with.page_break = true;
            let edits = vec![Edit::page_break(id(2), false), Edit::page_break(id(4), true), with];
            ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, edits, "", "", 0).expect("提案");
            if genko {
                h.run_steps(4);
                h.state_mut().canvas_mut().open_card_at(&id(2));
            }
        }
        if name == "-genko-near" {
            let (session, ai) = h.state_mut().session_and_ai();
            let rev = session.doc().rev();
            ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, vec![Edit::page_break(id(3), true)], "", "", 0).expect("提案");
        }
        h.run_steps(6);
        if name.ends_with("-picked") || name == "-small" {
            let r = h.get_all_by_role_and_label(Role::Splitter, &pw_i18n::tr("page-break")).next().expect("改ページ").rect();
            let p = r.left_center() + Vec2::new(5.0, 0.0);
            h.hover_at(p);
            h.run_steps(1);
            h.drag_at(p);
            h.run_steps(1);
            h.drop_at(p);
            h.run_steps(4);
        }
        save(&mut h, dir, &format!("{lang}-break{name}{suffix}.png"));
    }
}

fn genko_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_core::ids;
    use pw_i18n::tr;
    use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Cell, Document, GridSetup, IdGen, ImageData, Mark, MarkKind, Mode, PageSetup, Picture};
    let texts = library_texts(lang == "ja");
    let make = |lost: bool| {
        let mut n = 0;
        let mut block = |kind, t: &str| {
            n += 1;
            Block::new(BlockId::new(format!("b{n}")).unwrap(), BlockAttrs::new(kind), t)
        };
        let mut blocks: Vec<Block> =
            texts.iter().map(|(l, t)| block(if *l == 0 { BlockKind::Paragraph } else { BlockKind::Heading(*l) }, t)).collect();
        if lost {
            for i in 0..4 {
                let cell = Cell { table: 1 + i / 2, row: 0, col: i as u16 % 2, header: false, rows: 1, cols: 1 };
                blocks.push(block(BlockKind::Cell(cell), "1"));
            }
            let math = |at: usize| Mark::new(MarkKind::Math { latex: "x+1".into(), display: false }, at..at + 1);
            blocks.push(block(BlockKind::Paragraph, "\u{fffc} \u{fffc} \u{fffc}").with_marks([math(0), math(2), math(4)]));
            let mut b = block(BlockKind::Picture, "");
            let mut p = Picture::new(ImageData::new("a.png", "image/png", vec![1], Some((10, 10))), 500);
            p.alt = texts[0].1.into();
            b.attrs.picture = Some(p);
            blocks.push(b);
        }
        let mut doc = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        doc.meta.title = texts[0].1.into();
        doc
    };
    let wait = |h: &mut Harness<'static, App>| {
        for _ in 0..400 {
            h.run_steps(2);
            if h.state().pages_ready() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run_steps(3);
    };
    let own = GridSetup { chars: 30, lines: 15, size: Some(105), ruled: false, strict: true, ..GridSetup::default() };
    for name in ["", "-lost", "-own", "-yoko", "-paper", "-small", "-tiny", "-done", "-done-lost", "-done-own", "-done-30", "-grid-off"] {
        let mut app = App::new(Document::new(), None);
        app.set_autosave_root(None);
        let mut doc = make(name.contains("lost"));
        if matches!(name, "-own" | "-tiny" | "-done-own" | "-done-30") {
            doc.set_mode(Mode::Genko);
            doc.page = Some(PageSetup::default_for(Mode::Genko).with_paper("A4").rotated());
            doc.grid = Some(match name {
                "-tiny" => GridSetup { chars: 60, lines: 60, ..GridSetup::default() },
                "-done-30" => GridSetup { chars: 30, lines: 15, ..GridSetup::default() },
                _ => own,
            });
        }
        app.replace_document(doc, None);
        let mut h = harness(app, scale);
        if name == "-small" {
            h.set_size(Vec2::new(640.0, 400.0));
        }
        h.state_mut().ribbon_mut().set_active_tab("layout");
        h.run_steps(3);
        let ctx = h.ctx.clone();
        let click = |h: &mut Harness<'static, App>, key: &str| {
            // In English, a ribbon tab and a box in the window have the same name (the window comes later).
            // In a narrow window some buttons are not shown
            if let Some(n) = h.query_all_by_label(&tr(key)).last() {
                n.click();
            }
            h.run_steps(4);
        };
        match name {
            "-yoko" => {
                h.state_mut().run(ids::PAPER, &ctx);
                h.run_steps(3);
                click(&mut h, "doc-settings-layout");
            }
            "-done-own" | "-done-30" => h.state_mut().run(ids::VIEW_PAGE, &ctx),
            "-grid-off" => {
                let at = h.get_by_label_contains(&tr("cmd-layout-grid")).rect().center();
                h.hover_at(at);
                h.run_steps(40);
            }
            _ => h.state_mut().run(ids::GENKO, &ctx),
        }
        h.run_steps(4);
        if name == "-paper" {
            click(&mut h, "doc-settings-page");
        }
        if name.starts_with("-done") {
            if h.state().page_position().is_none() && !h.state().page_view_open() {
                click(&mut h, "doc-settings-apply");
            }
            wait(&mut h);
            click(&mut h, "page-view-whole");
            wait(&mut h);
        }
        save(&mut h, dir, &format!("{lang}-genko{name}{suffix}.png"));
    }
}

fn math_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_core::command::ids;
    let ja = lang == "ja";
    let word = if ja { "速さ = 距離/時間" } else { "\"speed\" = \"distance\"/\"time\"" };
    let old = r"A = \boldsymbol{B} \otimes \boldsymbol{C}";
    let cases: &[(&str, &str, Option<&str>, Option<&str>)] = &[
        ("", "x = (-b +- sqrt(b^2 - 4ac))/(2a)", None, None),
        ("-empty", "", None, None),
        ("-small", "x = (-b +- sqrt(b^2 - 4ac))/(2a)", None, None),
        ("-error", " + (a", Some(r"x=\frac{a}{b}"), Some("math-group-brackets")),
        ("-word", word, None, Some("math-group-greek")),
        ("-latex", "", Some(old), Some("math-group-relations")),
        ("-text", "E = mc^2", Some(""), Some("math-group-arrows")),
    ];
    for (name, typed, original, group) in cases {
        let mut doc = pw_model::Document::new();
        let id = doc.blocks()[0].id.clone();
        let mut ops = Vec::new();
        if let Some(l) = original {
            let around = if ja { "エネルギーは$$になる。" } else { "The energy is $$ here." };
            let text = if l.is_empty() { around.replace("$$", "") } else { format!("${l}$") };
            let (t, marks) = pw_model::read_source(&text);
            ops.push(pw_model::Op::InsertText { block: id.clone(), at: 0, text: t, marks });
        }
        doc.apply(pw_model::Transaction { ops, ..pw_model::Transaction::user() }).unwrap();
        let mut a = App::new(doc, None);
        a.set_autosave_root(None);
        let mut h = harness(a, scale);
        if *name == "-small" {
            h.set_size(Vec2::new(640.0, 400.0));
        }
        h.run_steps(3);
        let doc = h.state().session().doc().clone();
        let at = |i| pw_model::Position::new(id.clone(), i);
        let sel = match original {
            Some("") => pw_model::Selection::caret(at(if ja { 6 } else { 14 })),
            Some(_) => pw_model::Selection { anchor: at(0), focus: at(1) },
            None => pw_model::Selection::caret(at(0)),
        };
        h.state_mut().canvas_mut().set_selection(&doc, sel);
        let ctx = h.ctx.clone();
        h.state_mut().run(ids::INSERT_MATH, &ctx);
        h.run_steps(3);
        if !typed.is_empty() {
            h.event(egui::Event::Text(typed.to_string()));
        }
        h.run_steps(20);
        if let Some(g) = group {
            h.get_by_label(&pw_i18n::tr(g)).click();
            h.run_steps(3);
        }
        save(&mut h, dir, &format!("{lang}-math{name}{suffix}.png"));
    }
}

/// Tables: the small size picker, the bar right after pasting, and the "Rows and columns" menu.
fn table_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    let mut h = harness(App::new(sample_document(), None), scale);
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Tab, &pw_i18n::tr("tab-insert")).click();
    h.run_steps(2);
    h.get_by_label(&pw_i18n::tr("cmd-insert-table")).click();
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-table-insert{suffix}.png"));
    let mut h = harness(App::new(pw_model::Document::new(), None), scale);
    h.run_steps(2);
    for t in ["\n", "月\t貸出\t返却\t貸出中\n4 月\t412\t388\t146\n5 月\t437\t421\t162\n6 月\t398\t405\t155\n"] {
        h.event(egui::Event::Paste(t.into()));
        h.run_steps(3);
    }
    save(&mut h, dir, &format!("{lang}-table-paste{suffix}.png"));
    h.get_by_label(&pw_i18n::tr("table-rows-cols")).click();
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-table-menu{suffix}.png"));
}

/// Stands in for an AI app: connects under the name `name` and stays connected.
fn stay_connected(app: &App, name: &str) {
    use rmcp::ServiceExt;
    use rmcp::model::{ClientCapabilities, ClientConfig, Implementation};
    let server = app.ai().server();
    let info = ClientConfig::new(ClientCapabilities::default(), Implementation::new(name.to_string(), "1"));
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio");
        rt.block_on(async move {
            let (a, b) = tokio::io::duplex(1 << 16);
            tokio::spawn(async move {
                let _ = server.serve_io(a).await;
            });
            let c = info.serve(b).await.expect("接続");
            let _ = c.waiting().await;
        });
    });
    let started = std::time::Instant::now();
    while app.ai().apps(started).iter().all(|a| a.1.is_some()) && started.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The bar at the bottom. The overwrite caret, manuscript paper, a narrow window, and the text shown on
/// hover.
fn status_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    let ja = lang == "ja";
    let title = if ja { "夏の図書室だより" } else { "Library news" };
    let caret = |h: &mut Harness<'static, App>, block: usize, offset: usize| {
        let doc = h.state().session().doc().clone();
        let p = pw_model::Position::new(doc.blocks()[block].id.clone(), offset);
        h.state_mut().canvas_mut().set_selection(&doc, pw_model::Selection::caret(p));
        h.run_steps(3);
        // While the blinking caret is visible
        while (h.ctx.input(|i| i.time) * 2.0) as i64 % 2 != 0 {
            h.run_steps(1);
        }
    };
    let mut a = app(title, true, 3);
    stay_connected(&a, "claude-ai");
    a.set_caps_lock(true);
    let mut h = harness(a, scale);
    h.run_steps(3);
    caret(&mut h, 1, 4);
    h.key_press(egui::Key::Insert);
    h.run_steps(3);
    save(&mut h, dir, &format!("{lang}-status-overwrite{suffix}.png"));
    // Manuscript paper
    let mut doc = h.state().session().doc().clone();
    doc.set_mode(pw_model::Mode::Genko);
    h.state_mut().replace_document(doc, None);
    // After the notice is gone
    h.state_mut().set_overwrite(false);
    h.state_mut().set_overwrite(true);
    h.run_steps(4);
    caret(&mut h, 1, 4);
    save(&mut h, dir, &format!("{lang}-status-genko{suffix}.png"));
    // Text shown on hover
    h.get_by_label(&pw_i18n::tr("status-caps")).hover();
    h.run_steps(30);
    save(&mut h, dir, &format!("{lang}-status-tip{suffix}.png"));
    // A narrow window
    let mut a = app(title, true, 3);
    stay_connected(&a, "claude-ai");
    a.set_caps_lock(true);
    a.set_overwrite(true);
    let mut h = harness(a, scale);
    h.set_size(Vec2::new(640.0, 400.0));
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-status-narrow{suffix}.png"));
    h.state_mut().notify(pw_i18n::tr("status-overwrite-on"));
    h.run_steps(2);
    save(&mut h, dir, &format!("{lang}-status-narrow-message{suffix}.png"));
    // Not connected, not saved yet
    let mut h = harness(App::new(pw_model::Document::new(), None), scale);
    h.run_steps(3);
    save(&mut h, dir, &format!("{lang}-status-new{suffix}.png"));
}

/// How the ribbon shrinks, and the font box of the "Home" tab.
fn ribbon_shots(dir: &std::path::Path, lang: &str) {
    use pw_model::{Position, Selection};
    let app = App::new(sample_document(), None);
    let mut h = harness(app, 1.0);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-ribbon-1280.png"));
    h.state_mut().ribbon_mut().set_compact(true);
    h.run_steps(3);
    save(&mut h, dir, &format!("{lang}-ribbon-line.png"));
    h.state_mut().ribbon_mut().set_compact(false);
    // Select text and open the list
    let id = h.state().session().doc().blocks().iter().find(|b| b.len() > 30).unwrap().id.clone();
    let at = |a, b| Selection { anchor: Position::new(id.clone(), a), focus: Position::new(id.clone(), b) };
    let select = |h: &mut Harness<'static, App>, s: Selection| {
        let doc = h.state().session().doc().clone();
        h.state_mut().canvas_mut().set_selection(&doc, s);
    };
    let mark = |h: &mut Harness<'static, App>, f: &str, r: std::ops::Range<usize>| {
        pw_canvas::edit::set_font(h.state_mut().session_and_ai().0, &at(r.start, r.end), Some(f), 0).unwrap();
    };
    mark(&mut h, "Yu Mincho", 4..12);
    mark(&mut h, "Example Mincho Pro", 14..20);
    select(&mut h, at(4, 12));
    h.run_steps(2);
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::HOME_FONT, &ctx);
    h.run_steps(5);
    save(&mut h, dir, &format!("{lang}-font-list.png"));
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    select(&mut h, at(14, 20));
    h.run_steps(3);
    save(&mut h, dir, &format!("{lang}-font-missing.png"));
    h.set_size(Vec2::new(640.0, 400.0));
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-ribbon-640.png"));
}

/// Base fonts, the list of fonts in use, and the notice when a font is not on this PC.
fn font_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_model::{Position, Selection};
    let mut a = App::new(sample_document(), None);
    let id = a.session().doc().blocks().iter().find(|b| b.len() > 30).unwrap().id.clone();
    for (x, y) in [(4, 12), (20, 26), (40, 48)] {
        let sel = Selection { anchor: Position::new(id.clone(), x), focus: Position::new(id.clone(), y) };
        let name = if lang == "ja" { "例の明朝 Pro" } else { "Example Mincho Pro" };
        pw_canvas::edit::set_font(a.session_and_ai().0, &sel, Some(name), 0).unwrap();
    }
    let doc = a.session().doc().clone();
    a.replace_document(doc, None);
    let mut h = harness(a, scale);
    h.state_mut().ribbon_mut().set_active_tab("design");
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-font-notice{suffix}.png"));
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::USED_FONTS, &ctx);
    h.run_steps(4);
    let replace = pw_i18n::tr("font-replace");
    let n = h.get_all_by_label(&replace).count();
    h.get_all_by_label(&replace).nth(n - 1).unwrap().click();
    h.run_steps(4);
    h.get_by_label(&pw_i18n::tr("font-place-next")).click();
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-font-panel{suffix}.png"));
    h.state_mut().run(pw_core::ids::FONTS, &ctx);
    h.run_steps(5);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, &pw_i18n::tr("doc-fonts-body")).click();
    h.run_steps(5);
    save(&mut h, dir, &format!("{lang}-font-base-list{suffix}.png"));
}

/// The "Choose fonts to include" window, and "Font embedding" in the document settings.
fn font_embed_shot(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    // Left on "Automatic" (the BIZ UD fonts of this PC cannot be embedded)
    let mut a = App::new(sample_document(), None);
    a.set_autosave_root(None);
    a.set_font_dir(Some(std::env::temp_dir().join("lenpitsu-shots-no-fonts")));
    let mut h = harness(a, scale);
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::USED_FONTS, &ctx);
    h.run_steps(4);
    h.get_by_label(&pw_i18n::tr("font-embed-open")).click();
    h.run_steps(5);
    save(&mut h, dir, &format!("{lang}-font-embed-get{suffix}.png"));
    h.get_all_by_label(&pw_i18n::tr("font-embed-get")).next().unwrap().click();
    h.run_steps(5);
    save(&mut h, dir, &format!("{lang}-font-get-biz{suffix}.png"));
    let mut doc = sample_document();
    doc.fonts.body = Some("Yu Mincho".into());
    let mut a = App::new(doc, None);
    let id = a.session().doc().blocks()[1].id.clone();
    let doc = a.session().doc().clone();
    let mut s = pw_model::Session::new(doc);
    let at = |n| pw_model::Position::new(id.clone(), n);
    pw_canvas::edit::insert_math(&mut s, &pw_model::Selection::caret(at(0)), "x^2", false, 0).unwrap();
    let sel = pw_model::Selection { anchor: at(2), focus: at(5) };
    pw_canvas::edit::set_font(&mut s, &sel, Some("例の隷書"), 0).unwrap();
    a.replace_document(s.doc().clone(), None);
    let mut h = harness(a, scale);
    let ctx = h.ctx.clone();
    h.run_steps(3);
    h.state_mut().run(pw_core::ids::FONTS, &ctx);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-font-base{suffix}.png"));
    for key in ["embed-change", "embed-choose", "font-embed-open"] {
        h.get_by_label(&pw_i18n::tr(key)).click();
        h.run_steps(4);
    }
    h.run_steps(5);
    h.get_all_by_label(&pw_i18n::tr("font-replace")).last().unwrap().click();
    h.run_steps(4);
    h.event(egui::Event::Text("Yu Min".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    h.get_all_by_label(&pw_i18n::tr("font-license")).last().unwrap().click();
    h.run_steps(5);
    save(&mut h, dir, &format!("{lang}-font-embed{suffix}.png"));
    if scale == 1.0 {
        h.set_size(Vec2::new(640.0, 400.0));
        h.run_steps(4);
        save(&mut h, dir, &format!("{lang}-font-embed-small.png"));
    }
}

/// The window on the first start, and "Fonts" in the settings.
fn font_first_shot(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use pw_i18n::tr;
    let root = std::env::temp_dir().join(format!("pw-first-shots-{}", std::process::id()));
    let start = |name: &str| {
        let mut a = App::new(sample_document(), None);
        a.set_autosave_root(None);
        a.set_font_dir(Some(root.join("fonts")));
        a.set_settings_path(Some(root.join(name)));
        a.set_font_fetch(std::sync::Arc::new(|_, _| Err(postword::fetch::FetchError::Network(String::new()))));
        a.offer_fonts(false);
        let mut h = harness(a, scale);
        h.run_steps(5);
        h
    };
    let mut h = start("a.toml");
    save(&mut h, dir, &format!("{lang}-font-first{suffix}.png"));
    if scale == 1.0 {
        h.set_size(Vec2::new(640.0, 400.0));
        h.run_steps(4);
        save(&mut h, dir, &format!("{lang}-font-first-small.png"));
        h.set_size(Vec2::new(1280.0, 800.0));
        h.run_steps(4);
    }
    // "Add fonts", with all the fonts of one source selected
    let mut g = start("b.toml");
    g.get_all_by_label(&tr("font-first-later")).last().unwrap().click();
    g.run_steps(4);
    g.state_mut().open_font_get();
    g.run_steps(5);
    g.get_all_by_label(&tr("font-pick-all")).next().unwrap().click();
    g.run_steps(4);
    save(&mut g, dir, &format!("{lang}-font-get-all{suffix}.png"));
    if scale == 1.0 {
        g.set_size(Vec2::new(640.0, 400.0));
        g.run_steps(4);
        save(&mut g, dir, &format!("{lang}-font-get-all-small.png"));
    }
    // While downloading, and when it failed
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.run_steps(1);
    }
    save(&mut h, dir, &format!("{lang}-font-first-failed{suffix}.png"));
    h.get_all_by_label(&tr("dialog-close")).last().unwrap().click();
    h.run_steps(4);
    h.state_mut().open_settings(postword::SettingsTab::Font);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-settings-font-failed{suffix}.png"));
    let mut h = start("a.toml");
    h.state_mut().open_settings(postword::SettingsTab::Font);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-settings-font-empty{suffix}.png"));
    for (id, file) in [("shippori-mincho", "ShipporiMincho-Regular.ttf"), ("shippori-mincho", "ShipporiMincho-Bold.ttf")] {
        std::fs::create_dir_all(root.join("fonts").join(id)).unwrap();
        std::fs::write(root.join("fonts").join(id).join(file), b"x").unwrap();
    }
    h.state_mut().fake_font_get("zen-old-mincho", "zen-maru-gothic");
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-settings-font{suffix}.png"));
    h.state_mut().set_font_dir(None);
    let _ = std::fs::remove_dir_all(&root);
}

/// The warning when saving, and "Included fonts" in the document settings.
fn font_warn_shot(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    let root = std::env::temp_dir().join(format!("pw-warn-shots-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut a = App::new(sample_document(), None);
    a.set_font_dir(Some(root.join("fonts")));
    a.set_autosave_root(None);
    let last = a.session().doc().blocks().last().unwrap().id.clone();
    let sel = pw_model::Selection { anchor: pw_model::Position::new(last.clone(), 0), focus: pw_model::Position::new(last, 1) };
    let _ = pw_canvas::edit::set_font(a.session_and_ai().0, &sel, Some("Yu Mincho"), 0);
    let mut h = harness(a, scale);
    h.run_steps(3);
    let name = match lang { "ja" => "図書館の一年.epub", "en" => "A Year at the Library.epub", _ => "图书馆的一年.epub" };
    h.state_mut().save_checked(root.join(name), false, None);
    h.run_steps(5);
    save(&mut h, dir, &format!("{lang}-embed-warn{suffix}.png"));
    if scale == 1.0 {
        h.set_size(Vec2::new(640.0, 400.0));
        h.run_steps(4);
        save(&mut h, dir, &format!("{lang}-embed-warn-small.png"));
        h.set_size(Vec2::new(1280.0, 800.0));
        h.run_steps(4);
    }
    h.get_by_label(&pw_i18n::tr("embed-leave")).click();
    h.run_steps(4);
    // The message for exporting to a long path
    let to = std::path::Path::new("D:\\資料\\図書館\\二〇二六年度\\図書委員会の活動の記録\\配布用").join(name);
    let told = h.state().exported(postword::app::Export::EpubFixed, &to, &[]);
    h.state_mut().notify(told);
    h.run_steps(3);
    save(&mut h, dir, &format!("{lang}-export-told{suffix}.png"));
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::FONTS, &ctx);
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-embed-fonts-tab{suffix}.png"));
    h.get_by_label(&pw_i18n::tr("embed-change")).click();
    h.run_steps(4);
    for (key, name) in [("embed-auto", "auto"), ("embed-choose", "choose"), ("embed-none", "none"), ("doc-settings-reflow", "reflow")] {
        h.get_all_by_label_contains(&pw_i18n::tr(key)).last().unwrap().click();
        h.run_steps(4);
        save(&mut h, dir, &format!("{lang}-embed-{name}{suffix}.png"));
    }
    h.state_mut().set_font_dir(None);
    let _ = std::fs::remove_dir_all(&root);
}

/// A sample of the user's list.
const MY_FONTS: &str = r#"
[[fonts]]
id = "example-gyosho"
name = "例の行書"
families = ["Example Gyosho"]
source = "google"
kind = "mincho"
languages = ["ja"]
license = "OFL-1.1"
base = "https://example.com/"
license_file = "OFL.txt"
files = [{ path = "a.ttf", bytes = 4200000, sha256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" }]
"#;

/// The "Add fonts" window. Downloaded fonts are dummy files; progress and failure are samples.
fn font_get_shot(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    let root = std::env::temp_dir().join(format!("pw-font-shots-{}", std::process::id()));
    let fonts = root.join("fonts");
    std::fs::create_dir_all(fonts.join("shippori-mincho")).unwrap();
    for f in ["ShipporiMincho-Regular.ttf", "ShipporiMincho-Bold.ttf"] {
        std::fs::write(fonts.join("shippori-mincho").join(f), b"x").unwrap();
    }
    let mut a = App::new(sample_document(), None);
    a.set_font_dir(Some(fonts));
    a.fake_font_get("zen-old-mincho", "zen-maru-gothic");
    // The user's list, and parts that cannot be read
    postword::font_catalog::set_catalog(postword::font_catalog::Catalog::read(None, Some(MY_FONTS)));
    a.open_font_get();
    let mut h = harness(a, scale);
    h.run_steps(5);
    save(&mut h, dir, &format!("{lang}-font-get{suffix}.png"));
    if scale == 1.0 {
        // The whole
        h.set_size(Vec2::new(1000.0, 1500.0));
        h.run_steps(6);
        save(&mut h, dir, &format!("{lang}-font-get-all.png"));
        h.set_size(Vec2::new(640.0, 400.0));
        h.run_steps(4);
        save(&mut h, dir, &format!("{lang}-font-get-small.png"));
    }
    h.state_mut().set_font_dir(None);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The notice of a new version, and "Lenpitsu updates" in Settings. Does not connect to GitHub.
#[cfg(windows)]
fn update_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use postword::clients::{Panel, Status, built_in};
    use postword::fetch::FetchError;
    use postword::{SettingsTab, update};
    use pw_i18n::tr;
    use std::sync::Arc;
    let list = |guard: bool| {
        let body = if guard { update::GUARD_MARK } else { "" };
        Ok(format!(r#"[{{"tag_name":"v2026.12.28.01","draft":false,"body":"{body}","assets":[{{"name":"Lenpitsu-2026.12.28.01-windows-x64.zip"}}]}}]"#).into_bytes())
    };
    let start = |reply: Result<Vec<u8>, FetchError>, claude: Status, small: bool, told: bool| {
        let mut a = App::new(sample_document(), None);
        a.set_autosave_root(None);
        let state = move |id: &str| if id == "claude-desktop" { claude.clone() } else { Status::NotInstalled };
        a.set_clients(Panel::sample_from(move || built_in().into_iter().map(|d| (d.clone(), state(&d.id))).collect(), None).0);
        let get = move |_: &str, sink: &mut dyn FnMut(&[u8]) -> bool| reply.clone().map(|b| {
            sink(&b);
        });
        a.set_updates(Arc::new(get), Box::new(|_| Ok(())));
        a.set_update_clock("2026.12.27.04", || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs());
        if told {
            a.tell_connections();
            a.tell_updates();
        }
        let mut h = harness(a, scale);
        if small {
            h.set_size(Vec2::new(640.0, 400.0));
        }
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            h.run_steps(1);
        }
        h
    };
    let click = |h: &mut Harness<'static, App>, key: &str| {
        h.query_all_by_label(&tr(key)).last().unwrap().click_accesskit();
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            h.run_steps(1);
        }
    };
    for small in [false, true] {
        if small && scale != 1.0 {
            continue;
        }
        let name = |what: &str| format!("{lang}-update-{what}{}{suffix}.png", if small { "-small" } else { "" });
        let mut h = start(list(false), Status::ExtensionOld, small, true);
        save(&mut h, dir, &name("notice"));
        click(&mut h, "update-open");
        save(&mut h, dir, &name("opened"));
        let mut h = start(list(true), Status::Elsewhere("D:/old/lenpitsu-mcp.exe".into()), small, true);
        save(&mut h, dir, &name("guard"));
        h.state_mut().open_settings(SettingsTab::Update);
        h.run_steps(4);
        save(&mut h, dir, &name("settings-guard"));
        for (what, reply) in [("none", Ok(b"[]".to_vec())), ("failed", Err(FetchError::Network(String::new()))), ("found", list(false))] {
            let mut h = start(reply, Status::Registered, small, false);
            h.state_mut().open_settings(SettingsTab::Update);
            h.run_steps(4);
            if what == "none" {
                save(&mut h, dir, &name("settings-never"));
            }
            click(&mut h, "update-check");
            save(&mut h, dir, &name(&format!("settings-{what}")));
        }
    }
    let mut h = start(list(false), Status::Registered, false, false);
    h.state_mut().open_about();
    h.run_steps(4);
    save(&mut h, dir, &format!("{lang}-update-about{suffix}.png"));
}

/// The windows and cards of "Ask AI to proofread". Does not open Claude Desktop, and neither reads nor writes
/// the settings of this PC. Stands in for ChatGPT. Connects nowhere.
#[derive(Clone, Default)]
struct FakeAi(std::sync::Arc<std::sync::Mutex<FakeState>>);

#[derive(Default)]
struct FakeState {
    account: Option<String>,
    /// When they run out, it keeps the caller waiting without an answer.
    answers: std::collections::VecDeque<Result<String, ask_assistant::AskError>>,
}

impl ask_assistant::Asker for FakeAi {
    fn sends_to(&self) -> ask_assistant::SendsTo {
        ask_assistant::SendsTo::Service("OpenAI")
    }

    fn models(&self, _: &ask_assistant::Cancel) -> Result<Vec<ask_assistant::Model>, ask_assistant::AskError> {
        Ok(vec![ask_assistant::Model { id: "one".into(), name: "GPT".into() }])
    }

    fn ask(&self, _: &ask_assistant::Question, _: Option<&str>, cancel: &ask_assistant::Cancel) -> Result<String, ask_assistant::AskError> {
        let next = self.0.lock().unwrap().answers.pop_front();
        next.unwrap_or_else(|| {
            cancel.sleep(std::time::Duration::from_secs(600));
            Err(ask_assistant::AskError::Cancelled)
        })
    }
}

impl ask_assistant::SignIn for FakeAi {
    fn account(&self) -> Option<String> {
        self.0.lock().unwrap().account.clone()
    }

    fn sign_in(&self) -> Result<Box<dyn ask_assistant::Waiting>, ask_assistant::AskError> {
        Ok(Box::new(self.clone()))
    }

    fn sign_out(&self) -> std::io::Result<()> {
        Ok(())
    }
}

impl ask_assistant::Waiting for FakeAi {
    fn url(&self) -> &str {
        "https://example.test/"
    }

    fn finish(self: Box<Self>, _: &ask_assistant::Page, _: &mut dyn FnMut(&str), cancel: &ask_assistant::Cancel) -> Result<(), ask_assistant::AskError> {
        cancel.sleep(std::time::Duration::from_secs(600));
        Err(ask_assistant::AskError::Cancelled)
    }
}

/// The scenes of ChatGPT in "Ask AI to proofread".
fn chatgpt_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use postword::clients::{Panel, Status, built_in};
    use ask_assistant::AskError;
    use pw_core::ids;
    use pw_i18n::tr;
    let none = || Ok(r#"{"fixes":[]}"#.to_string());
    let start = |account: Option<&str>, answers: Vec<Result<String, AskError>>, size: Option<Vec2>| {
        let ai = FakeAi::default();
        *ai.0.lock().unwrap() = FakeState { account: account.map(Into::into), answers: answers.into() };
        // A document long enough to be divided into 3 parts
        let long = "春の海を見ながら、友人と長い話をした。".repeat(150);
        let mut doc = sample_document();
        let id = doc.blocks().iter().filter(|b| b.len() > 4).nth(1).unwrap().id.clone();
        let op = doc.insert_text_op(&id, 0, &long, &[]);
        doc.apply(pw_model::Transaction { ops: vec![op], ..pw_model::Transaction::user() }).unwrap();
        let mut a = App::new(doc, None);
        a.set_autosave_root(None);
        a.set_clients(Panel::sample_from(|| built_in().into_iter().map(|d| (d.clone(), if d.id == "claude-desktop" { Status::Registered } else { Status::NotInstalled })).collect(), None).0);
        a.set_chatgpt(std::sync::Arc::new(ai));
        let mut h = harness(a, scale);
        if let Some(s) = size {
            h.set_size(s);
        }
        h.run_steps(3);
        h
    };
    let settle = |h: &mut Harness<'static, App>| {
        for _ in 0..8 {
            std::thread::sleep(std::time::Duration::from_millis(15));
            h.run_steps(2);
        }
    };
    let click = |h: &mut Harness<'static, App>, text: &str| {
        h.query_all_by_label(text).last().unwrap_or_else(|| panic!("{text}")).click_accesskit();
        h.run_steps(5);
    };
    let pick = |h: &mut Harness<'static, App>| {
        let ctx = h.ctx.clone();
        h.state_mut().run(ids::PROOFREAD, &ctx);
        h.run_steps(5);
        click(h, &pw_i18n::t!("proof-beta-name", ai = "ChatGPT"));
    };
    let me = Some("aono@example.test");
    for (name, size) in [("", None), ("-small", Some(Vec2::new(640.0, 400.0)))] {
        if size.is_some() && scale != 1.0 {
            continue;
        }
        let shot = |h: &mut Harness<'static, App>, what: &str| save(h, dir, &format!("{lang}-gpt-{what}{name}{suffix}.png"));
        let mut h = start(None, vec![], size);
        pick(&mut h);
        shot(&mut h, "pick");
        click(&mut h, &tr("proof-continue-chatgpt"));
        shot(&mut h, "guide");
        click(&mut h, &tr("training-sign-in"));
        settle(&mut h);
        click(&mut h, &tr("tab-review"));
        shot(&mut h, "login");
        h.state_mut().open_settings(postword::SettingsTab::Proofread);
        h.run_steps(4);
        shot(&mut h, "settings-login");
        let mut h = start(me, vec![none()], size);
        h.state_mut().open_settings(postword::SettingsTab::Proofread);
        settle(&mut h);
        shot(&mut h, "settings");
        for (what, answers) in [
            ("running", vec![none()]),
            ("done", vec![none(), none(), none(), none()]),
            ("partial", vec![none(), Ok("?".into()), Ok("?".into()), none(), none()]),
            ("limit", vec![none(), Err(AskError::Limit)]),
            ("other", vec![none(), Err(AskError::Other("HTTP 500".into()))]),
            ("answer", vec![Ok("?".into()), Ok("?".into())]),
        ] {
            let mut h = start(me, answers, size);
            pick(&mut h);
            click(&mut h, &tr("proof-start"));
            settle(&mut h);
            click(&mut h, &tr("tab-review"));
            shot(&mut h, what);
            if what == "running" {
                click(&mut h, &tr("confirm-cancel"));
                shot(&mut h, "stopped");
            }
        }
    }
}

fn proofread_shots(dir: &std::path::Path, lang: &str, scale: f32, suffix: &str) {
    use postword::clients::{Panel, Status, built_in};
    use pw_core::ids;
    use pw_i18n::tr;
    let start_with = |doc: pw_model::Document, claude: Status, opens: bool, size: Option<Vec2>| {
        let mut a = App::new(doc, None);
        a.set_autosave_root(None);
        a.set_link_opener(Box::new(move |_| if opens { Ok(()) } else { Err(std::io::ErrorKind::NotFound.into()) }));
        let state = move |id: &str| if id == "claude-desktop" { claude.clone() } else { Status::NotInstalled };
        a.set_clients(Panel::sample_from(move || built_in().into_iter().map(|d| (d.clone(), state(&d.id))).collect(), None).0);
        let mut h = harness(a, scale);
        if let Some(s) = size {
            h.set_size(s);
        }
        h.run_steps(3);
        h
    };
    let start = |claude, opens, size| start_with(sample_document(), claude, opens, size);
    let run = |h: &mut Harness<'static, App>, id| {
        let ctx = h.ctx.clone();
        h.state_mut().run(id, &ctx);
        h.run_steps(5);
    };
    let click = |h: &mut Harness<'static, App>, key: &str| {
        h.query_all_by_label(&tr(key)).last().unwrap().click_accesskit();
        h.run_steps(5);
    };
    // A large document (the last chapter has no text)
    let book = || {
        use pw_model::{BlockAttrs, BlockKind, Document, IdGen};
        let heads = match lang {
            "ja" => ["第一章 図書館の一年", "第二章 本を選ぶ", "第三章 夏休み"],
            "en" => ["Chapter 1: A year at the library, from the first day of spring to the last day of winter", "Chapter 2: Choosing books", "Chapter 3: Summer holidays"],
            _ => ["第一章 图书馆的一年", "第二章 选书", "第三章 暑假"],
        };
        let line = match lang {
            "ja" => "夏休みになると、子どもたちが朝から並びます。冷房のきいた部屋で、好きな本を読みます。",
            "en" => "When the summer holidays begin, children line up from the morning. ",
            _ => "一到暑假，孩子们从早上就排起了队。大家在凉爽的房间里读喜欢的书。",
        };
        let para = line.repeat(400 / line.chars().count());
        let mut make = Document::with_id_gen(IdGen::fixed(3));
        let mut blocks = Vec::new();
        for (i, head) in heads.into_iter().enumerate() {
            let head = if i == 2 { "" } else { head };
            blocks.push(make.new_block(BlockAttrs::new(BlockKind::Heading(1)), head));
            for _ in 0..[16, 60, 0][i] {
                blocks.push(make.new_block(BlockAttrs::new(BlockKind::Paragraph), &para));
            }
        }
        blocks.push(make.new_block(BlockAttrs::new(BlockKind::Paragraph), ""));
        Document::from_blocks(blocks, IdGen::fixed(4)).unwrap()
    };
    let small = Some(Vec2::new(640.0, 400.0));
    for (name, size) in [("", None), ("-small", small)] {
        if size.is_some() && scale != 1.0 {
            continue;
        }
        let shot = |h: &mut Harness<'static, App>, what: &str| save(h, dir, &format!("{lang}-proof-{what}{name}{suffix}.png"));
        for (what, state) in [("notice-old", Status::ExtensionOld), ("notice-elsewhere", Status::Elsewhere("D:/old/lenpitsu-mcp.exe".into()))] {
            let mut h = start(state, true, size);
            h.state_mut().tell_connections();
            h.run_steps(3);
            shot(&mut h, what);
        }
        let mut h = start_with(book(), Status::Registered, true, size);
        click(&mut h, "tab-review");
        shot(&mut h, "large");
        run(&mut h, ids::PROOFREAD);
        shot(&mut h, "choose");
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        click(&mut h, "proof-open-claude");
        shot(&mut h, "sent-chapter");
        let doc = h.state().session().doc().clone();
        let at = pw_model::Selection::caret(pw_model::Position::new(doc.blocks().last().unwrap().id.clone(), 0));
        h.state_mut().canvas_mut().set_selection(&doc, at);
        run(&mut h, ids::PROOFREAD);
        shot(&mut h, "choose-empty");
        let mut h = start(Status::Registered, true, size);
        run(&mut h, ids::PROOFREAD);
        shot(&mut h, "pick");
        click(&mut h, "proof-open-claude");
        click(&mut h, "tab-review");
        shot(&mut h, "sent");
        h.get_by_role_and_label(egui::accesskit::Role::Button, &tr("cmd-review-proofread_options")).click();
        h.run_steps(5);
        shot(&mut h, "options");
        click(&mut h, "proof-steps-link");
        shot(&mut h, "steps");
        click(&mut h, "proof-steps-raw");
        shot(&mut h, "steps-raw");
        click(&mut h, "proof-steps-view");
        let look = |h: &mut Harness<'static, App>, kind: &str| {
            let name = tr(kind);
            match h.query_all_by_role_and_label(egui::accesskit::Role::Tab, &name).last() {
                Some(n) => n.click_accesskit(),
                None => {
                    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, &tr("proof-kind")).click_accesskit();
                    h.run_steps(4);
                    h.query_all_by_label(&name).last().unwrap().click_accesskit();
                }
            }
            h.run_steps(5);
        };
        look(&mut h, "proof-kind-letter");
        shot(&mut h, "steps-letter");
        click(&mut h, "proof-kind-copy");
        shot(&mut h, "steps-copy");
        let (name, line) = match lang {
            "ja" => ("社内のお知らせ", "敬語をそろえる\n"),
            "en" => ("Office notices", "Keep the polite style consistent\n"),
            _ => ("公司通知", "统一敬语\n"),
        };
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, &tr("proof-kind-name")).type_text(tr("proof-kind-letter").as_str());
        h.run_steps(4);
        shot(&mut h, "steps-used");
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        shot(&mut h, "steps-discard");
        click(&mut h, "proof-steps-discard-no");
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, &tr("proof-kind-name")).focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, &tr("proof-kind-name")).type_text(name);
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::MultilineTextInput, &tr("proof-steps-checks")).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(1);
        h.get_by_role_and_label(egui::accesskit::Role::MultilineTextInput, &tr("proof-steps-checks")).type_text(line);
        h.run_steps(4);
        click(&mut h, "proof-steps-save");
        click(&mut h, "proof-kind-use");
        shot(&mut h, "steps-own");
        click(&mut h, "proof-kind-more");
        shot(&mut h, "steps-more");
        let file = std::env::temp_dir().join(format!("{name}.toml"));
        h.state_mut().export_proof_steps(&file);
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        shot(&mut h, "steps-exported");
        h.state_mut().import_proof_steps(&file);
        h.run_steps(8);
        shot(&mut h, "steps-import");
        let _ = std::fs::remove_file(&file);
        click(&mut h, "confirm-cancel");
        h.state_mut().export_proof_steps(std::path::Path::new("Z:/none/none.toml"));
        h.run_steps(4);
        shot(&mut h, "steps-not-exported");
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        shot(&mut h, "options-own");
        click(&mut h, "proof-start");
        shot(&mut h, "sent-own");
        run(&mut h, ids::PROOFREAD_OPTIONS);
        click(&mut h, "proof-steps-link");
        click(&mut h, "proof-kind-more");
        click(&mut h, "proof-kind-delete");
        shot(&mut h, "steps-deleted");
        // Only the selected part
        let mut h = start(Status::Registered, true, size);
        run(&mut h, ids::PROOFREAD);
        click(&mut h, "proof-open-claude");
        let doc = h.state().session().doc().clone();
        let id = doc.blocks().iter().find(|b| b.len() > 12 && b.kind() == pw_model::BlockKind::Paragraph).unwrap().id.clone();
        let at = |o| pw_model::Position::new(id.clone(), o);
        h.state_mut().canvas_mut().set_selection(&doc, pw_model::Selection { anchor: at(2), focus: at(12) });
        run(&mut h, ids::PROOFREAD);
        click(&mut h, "tab-review");
        h.get_by_role_and_label(egui::accesskit::Role::Button, &tr("cmd-review-proofread")).hover();
        h.run_steps(40);
        shot(&mut h, "part");
        // Corrections, and points for the author to check
        let mut h = start(Status::Registered, true, size);
        let (session, ai) = h.state_mut().session_and_ai();
        let (rev, id) = (session.doc().rev(), session.doc().blocks().iter().find(|b| b.len() > 4 && b.kind() == pw_model::BlockKind::Paragraph).unwrap().id.clone());
        let (summary, fixed, reason, one, two) = match lang {
            "ja" => ("校正", "これから寒さが厳しくなりますので、お気をつけ下さい。", "誤字（下しさい）", "「初夏の候」と「冬の訪れ」で、季節が合いません。どちらかに決めてください。", "お見舞いの品を「同封」と「来週中に発送」の両方で書いています。"),
            "en" => ("Proofreading", "Please take care, as it will be getting colder.", "Typo", "“Early summer” and “the coming of winter” do not match. Please choose one.", "The gift is said to be “enclosed” and also “sent next week”."),
            _ => ("校对", "今后天气会更冷，请多保重。", "错别字", "“初夏”和“冬天将至”季节不一致，请选择其一。", "礼物一处写“随信附上”，另一处写“下周寄出”。"),
        };
        let edit = Edit { reason: reason.into(), ..Edit::block(id.clone(), EditKind::Replace, fixed) };
        let r = ai.queue.propose(session, ai.policy, DeleteGuard::default(), "Claude Desktop#1", rev, vec![edit], summary, "", 0).unwrap();
        let notes = vec![(Some(id), one.to_string()), (None, two.to_string())];
        ai.queue.add_notes(session.doc(), ai.policy, "Claude Desktop#1", Some(r.id()), rev, summary, notes).unwrap();
        ai.queue.check_note(r.id(), 1);
        ai.arrived = true;
        h.run_steps(4);
        click(&mut h, "tab-review");
        shot(&mut h, "questions");
        let id = h.state().ai().queue.proposals()[0].id.clone();
        h.state_mut().ai_action(PanelAction::Accept(id, None));
        h.run_steps(4);
        shot(&mut h, "questions-left");
        let mut h = start(Status::NotRegistered, true, size);
        run(&mut h, ids::PROOFREAD);
        shot(&mut h, "unlinked");
        click(&mut h, "client-connect");
        shot(&mut h, "training");
        click(&mut h, "client-connect");
        shot(&mut h, "linked");
        h.state_mut().open_settings(postword::SettingsTab::Proofread);
        h.run_steps(4);
        shot(&mut h, "settings");
        click(&mut h, "training-title");
        h.get_by_label(&pw_i18n::t!("proof-beta-name", ai = "ChatGPT")).click_accesskit();
        h.run_steps(4);
        shot(&mut h, "training-link");
        let mut h = start(Status::Registered, false, size);
        h.state_mut().ai_mut().policy = pw_core::AiPolicy::ReadOnly;
        run(&mut h, ids::PROOFREAD);
        shot(&mut h, "read-only");
        click(&mut h, "proof-read-only-start");
        click(&mut h, "proof-open-claude");
        shot(&mut h, "not-opened");
    }
}

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "out/dialog-shots".into()));
    std::fs::create_dir_all(&dir).expect("出力先");
    postword::lang::set("ja");
    let mut h = Harness::builder()
        .with_size(Vec2::new(1280.0, 800.0))
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .wgpu()
        .build_ui(parts);
    h.run_steps(3);
    save(&mut h, &dir, "parts.png");

    let only = std::env::args().nth(2).filter(|o| o != "all");
    let only_settings = only.as_deref() == Some("settings");
    let root = std::env::temp_dir().join(format!("pw-dialog-shots-{}", std::process::id()));
    // The 3rd argument limits it to one language (with `all` as the 2nd, every window)
    let one = std::env::args().nth(3);
    for (lang, title) in [("ja", "原稿"), ("en", "Draft"), ("zh-Hans", "草稿")] {
        if one.as_deref().is_some_and(|o| o != lang) {
            continue;
        }
        postword::lang::set(lang);
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            if only.is_none() || only.as_deref() == Some("proposals") {
                proposal_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("math") {
                math_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("ruby") {
                ruby_shots(&dir, lang, scale, suffix);
            }
            #[cfg(windows)]
            if only.is_none() || only.as_deref() == Some("update") {
                update_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("proofread") {
                proofread_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("chatgpt") {
                chatgpt_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("footnote") {
                footnote_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("history") {
                history_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("picture") {
                picture_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("pages") {
                page_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("genko") {
                genko_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("toc") {
                toc_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("look") {
                look_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("breaks") {
                break_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("sheets") {
                sheet_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("status") {
                status_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("find") {
                find_shots(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("print") {
                print_shots(&dir, lang, scale, suffix);
            }
            if scale == 1.0 && (only.is_none() || only.as_deref() == Some("ribbon")) {
                ribbon_shots(&dir, lang);
            }
            if only.is_none() || only.as_deref() == Some("fonts") {
                font_shots(&dir, lang, scale, suffix);
                font_embed_shot(&dir, lang, scale, suffix);
                font_get_shot(&dir, lang, scale, suffix);
                font_warn_shot(&dir, lang, scale, suffix);
                font_first_shot(&dir, lang, scale, suffix);
            }
            if only.is_none() || only.as_deref() == Some("about") {
                about_shots(&dir, lang, scale, suffix);
            }
            if matches!(only.as_deref(), Some("about" | "history" | "footnote" | "proposals" | "math" | "ribbon" | "fonts" | "ruby" | "proofread" | "update" | "pages" | "print" | "find" | "genko" | "sheets" | "status" | "breaks" | "toc" | "look")) {
                continue;
            }
            if only.is_none() || only.as_deref() == Some("tables") {
                table_shots(&dir, lang, scale, suffix);
            }
            if only.as_deref() == Some("overwrite") {
                overwrite_shot(&dir, lang, scale, suffix);
            }
            if matches!(only.as_deref(), Some("tables" | "overwrite")) {
                continue;
            }
            settings_shots(&dir, lang, scale, suffix);
            overwrite_shot(&dir, lang, scale, suffix);
            if only_settings {
                continue;
            }
            for (name, dirty, proposals, command) in [
                ("confirm-changes", true, 0, pw_core::ids::NEW),
                ("confirm-both", true, 3, pw_core::ids::OPEN),
                ("confirm-proposals", false, 3, pw_core::ids::NEW),
            ] {
                let mut h = harness(app(title, dirty, proposals), scale);
                h.run_steps(2);
                let ctx = h.ctx.clone();
                h.state_mut().run(command, &ctx);
                h.run_steps(4);
                save(&mut h, &dir, &format!("{lang}-{name}{suffix}.png"));
            }
            // On closing (for the screenshot, only the close request is sent)
            let mut h = harness(app(title, true, 3), scale);
            h.run_steps(2);
            h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
            h.run_steps(4);
            save(&mut h, &dir, &format!("{lang}-confirm-close{suffix}.png"));

            // Document settings
            let doc_settings = |genko: bool, title: &str| {
                let mut a = app(title, false, 0);
                if genko {
                    let mut d = pw_model::Document::new();
                    d.mode = pw_model::Mode::Genko;
                    a.replace_document(d, None);
                }
                let mut h = harness(a, scale);
                h.run_steps(2);
                let ctx = h.ctx.clone();
                h.state_mut().run(pw_core::ids::PAPER, &ctx);
                h.run_steps(4);
                h
            };
            let tab = |i: &str| {
                pw_i18n::tr(match i {
                    "form" => "doc-settings-form",
                    _ => "doc-settings-meta",
                })
            };
            let mut h = doc_settings(false, title);
            save(&mut h, &dir, &format!("{lang}-doc-page{suffix}.png"));
            for name in ["form", "meta"] {
                h.get_by_label(&tab(name)).click();
                h.run_steps(4);
                save(&mut h, &dir, &format!("{lang}-doc-{name}{suffix}.png"));
            }
            let mut h = doc_settings(true, title);
            save(&mut h, &dir, &format!("{lang}-doc-genko{suffix}.png"));

            // Recovery: the 1st as is, the 2nd after pressing "Discard"
            for (pid, original) in [("4000000003", Some("C:\\Users\\me\\Documents\\原稿.epub")), ("4000000004", None)] {
                let d = root.join(pid);
                std::fs::create_dir_all(&d).unwrap();
                std::fs::write(d.join("x.epub"), b"").unwrap();
                if let Some(o) = original {
                    std::fs::write(d.join("x.path"), o).unwrap();
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let mut a = App::new(sample_document(), None);
            a.set_autosave_root(Some(root.clone()));
            a.find_recoverable();
            let mut h = harness(a, scale);
            h.run_steps(4);
            save(&mut h, &dir, &format!("{lang}-recover{suffix}.png"));
            h.query_all_by_label(&pw_i18n::tr("recover-discard")).next().unwrap().click();
            h.run_steps(4);
            save(&mut h, &dir, &format!("{lang}-recover-discard{suffix}.png"));
            let _ = std::fs::remove_dir_all(&root);
        }
    }
}
