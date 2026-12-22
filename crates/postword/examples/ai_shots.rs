//! Screenshots of the AI features (proposal panel, text, AI tab). Drawn to PNG without opening a window.
//!
//! `cargo run -p postword --example ai_shots -- <output folder>` (default `out/m2-shots`)

use egui::Vec2;
use egui_kittest::Harness;
use postword::{App, sample_document};
use pw_core::{DeleteGuard, Edit, EditKind};

fn harness(app: App) -> Harness<'static, App> {
    Harness::builder()
        .with_size(Vec2::new(1280.0, 800.0))
        .with_pixels_per_point(1.0)
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app)
}

fn save(h: &mut Harness<'static, App>, dir: &std::path::Path, name: &str) {
    let img = h.render().expect("描画");
    let p = dir.join(name);
    img.save(&p).expect("PNG の保存");
    println!("{}", p.display());
}

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "out/m2-shots".into()));
    std::fs::create_dir_all(&dir).expect("出力先");

    let mut app = App::new(sample_document(), None);
    {
        let (session, ai) = app.session_and_ai();
        let doc = session.doc();
        let ids: Vec<_> = doc.blocks().iter().map(|b| b.id.clone()).collect();
        let text1 = doc.blocks()[1].text().to_string();
        let rev = doc.rev();
        // A proposal that rewords the 2nd paragraph, one that adds a paragraph after it, and one that deletes
        // the 3rd paragraph
        let replaced = text1.replacen("書けます", "書くことができます", 1).replacen("。", "、", 1);
        let p = ai.queue.propose(
            session,
            ai.policy,
            DeleteGuard::default(),
            "Claude Desktop#1",
            rev,
            vec![
                Edit { target: ids[1].clone(), kind: EditKind::Replace, text: replaced },
                Edit { target: ids[1].clone(), kind: EditKind::InsertAfter, text: "AI の提案は、承認するまで本文に入りません。".into() },
            ],
            "言い回しを整える",
            "読みやすくするため",
            0,
        );
        println!("{p:?}");
        let p = ai.queue.propose(
            session,
            ai.policy,
            DeleteGuard::default(),
            "Claude Desktop#1",
            rev,
            vec![Edit { target: ids[2].clone(), kind: EditKind::Delete, text: String::new() }],
            "重複する段落を消す",
            "",
            0,
        );
        println!("{p:?}");
        ai.arrived = true;
    }
    let mut h = harness(app);
    h.run_steps(4);
    save(&mut h, &dir, "m2-proposals.png");

    h.state_mut().ribbon_mut().set_active_tab("ai");
    h.run_steps(3);
    save(&mut h, &dir, "m2-ribbon-ai.png");

    // Edit and accept ("Edit" in the panel)
    use egui_kittest::kittest::Queryable;
    h.query_all_by_label("直す").next().unwrap().click();
    h.run_steps(3);
    save(&mut h, &dir, "m2-amend.png");
    h.get_by_label("直すのをやめる").click();
    h.run_steps(2);

    // Compare a large rewrite side by side
    {
        let app = h.state_mut();
        let (session, ai) = app.session_and_ai();
        let doc = session.doc();
        let id = doc.blocks()[3].id.clone();
        let rev = doc.rev();
        let r = ai
            .queue
            .propose(
                session,
                ai.policy,
                DeleteGuard::default(),
                "Claude Desktop#1",
                rev,
                vec![Edit {
                    target: id,
                    kind: EditKind::Replace,
                    text: "この段落は、まったく別の言い方に書き換えた提案の例です。左右に並べると、元の文と見比べやすくなります。".into(),
                }],
                "段落を書き直す",
                "",
                0,
            )
            .unwrap();
        ai.comparing = Some((r.id().to_string(), 0));
    }
    h.run_steps(4);
    save(&mut h, &dir, "m2-compare.png");
    h.state_mut().ai_mut().comparing = None;

    // Notice of a document that ended without being saved
    let root = std::env::temp_dir().join(format!("pw-shots-{}", std::process::id()));
    let dead = root.join("4000000003");
    std::fs::create_dir_all(&dead).unwrap();
    std::fs::write(dead.join("x.epub"), b"").unwrap();
    std::fs::write(dead.join("x.path"), "C:\\Users\\me\\Documents\\原稿.epub").unwrap();
    std::fs::create_dir_all(root.join("4000000004")).unwrap();
    std::fs::write(root.join("4000000004").join("y.epub"), b"").unwrap();
    let mut app = App::new(sample_document(), None);
    app.set_autosave_root(Some(root.clone()));
    app.find_recoverable();
    let mut h = harness(app);
    h.run_steps(4);
    save(&mut h, &dir, "m2-recover.png");
    let _ = std::fs::remove_dir_all(&root);

    // How to connect (the HTTP section)
    let mut app = App::new(sample_document(), None);
    app.open_settings(postword::SettingsTab::Connect);
    let mut h = harness(app);
    h.run_steps(4);
    save(&mut h, &dir, "m2-connect.png");
}
