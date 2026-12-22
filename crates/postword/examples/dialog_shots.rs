//! Screenshots for checking windows: the list of shared widgets and the rebuilt windows (Japanese and
//! English, at 100% and 150% scale). No window is opened.
//!
//! `cargo run -p postword --example dialog_shots -- <output folder>` (default `out/dialog-shots`)

use egui::{Color32, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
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
            let ok = |s| Cell::Mark(Icon::Check, theme::INSERT_GREEN, theme::INK, s);
            let bad = |s| Cell::Mark(Icon::Error, theme::DELETE_RED, theme::DELETE_RED, s);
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
        let edit = Edit { target: ids[i + 1].clone(), kind: EditKind::InsertAfter, text: "提案の文。".into() };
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

    let root = std::env::temp_dir().join(format!("pw-dialog-shots-{}", std::process::id()));
    for (lang, title) in [("ja", "原稿"), ("en", "Draft")] {
        postword::lang::set(lang);
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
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
            let discard = if lang == "ja" { "捨てる" } else { "Discard" };
            h.query_all_by_label(discard).next().unwrap().click();
            h.run_steps(4);
            save(&mut h, &dir, &format!("{lang}-recover-discard{suffix}.png"));
            let _ = std::fs::remove_dir_all(&root);
        }
    }
}
