//! Screenshots for checking the UI languages. For each language, takes every ribbon tab and the "Display
//! language" and "Connecting AI" windows (no window is opened).
//!
//! `cargo run -p postword --example lang_shots -- <output folder> [language tag ...]` (default
//! `out/lang-shots`, `ja en`)

use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::{App, sample_document};

fn harness(app: App) -> Harness<'static, App> {
    harness_at(app, 1.0)
}

fn harness_at(app: App, scale: f32) -> Harness<'static, App> {
    Harness::builder()
        .with_size(Vec2::new(1280.0, 800.0))
        .with_pixels_per_point(scale)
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
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = std::path::PathBuf::from(args.first().cloned().unwrap_or_else(|| "out/lang-shots".into()));
    let langs: Vec<String> = if args.len() > 1 { args[1..].to_vec() } else { vec!["ja".into(), "en".into(), "zh-Hans".into()] };
    std::fs::create_dir_all(&dir).expect("出力先");
    for lang in langs {
        let tag = postword::lang::set(&lang);
        // 150% scale (to see blurring of icon lines)
        let mut h = harness_at(App::new(sample_document(), None), 1.5);
        for id in ["home", "file"] {
            h.state_mut().ribbon_mut().set_active_tab(id);
            h.run_steps(3);
            save(&mut h, &dir, &format!("{tag}-tab-{id}-150.png"));
        }
        let mut h = harness(App::new(sample_document(), None));
        h.run_steps(3);
        let ids: Vec<&'static str> = h.state().ribbon().tabs().iter().map(|t| t.id).collect();
        for id in ids {
            h.state_mut().ribbon_mut().set_active_tab(id);
            h.run_steps(2);
            save(&mut h, &dir, &format!("{tag}-tab-{id}.png"));
        }
        // One-row ribbon (Home), the "…" of tabs that do not fit, and command search
        h.state_mut().ribbon_mut().set_active_tab("home");
        h.state_mut().ribbon_mut().set_compact(true);
        h.run_steps(3);
        save(&mut h, &dir, &format!("{tag}-compact.png"));
        h.get_by_label("…").click();
        h.run_steps(4);
        save(&mut h, &dir, &format!("{tag}-compact-more.png"));
        h.key_press(egui::Key::Escape);
        h.state_mut().ribbon_mut().set_compact(false);
        h.state_mut().ribbon_mut().focus_search();
        h.run_steps(3);
        h.event(egui::Event::Text(if tag == "ja" { "書" } else { "text" }.into()));
        h.run_steps(4);
        save(&mut h, &dir, &format!("{tag}-search.png"));
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        h.state_mut().ribbon_mut().set_active_tab("view");
        let ctx = h.ctx.clone();
        h.state_mut().run(pw_core::command::ids::LANGUAGE, &ctx);
        h.state_mut().run(pw_core::command::ids::VIEW_PROPOSALS, &ctx);
        h.run_steps(3);
        save(&mut h, &dir, &format!("{tag}-language.png"));

        // Document format settings
        let mut h = harness(App::new(sample_document(), None));
        h.state_mut().ribbon_mut().set_active_tab("layout");
        let ctx = h.ctx.clone();
        h.state_mut().run(pw_core::command::ids::DOCUMENT_FORMAT, &ctx);
        h.run_steps(3);
        save(&mut h, &dir, &format!("{tag}-format.png"));

        // Page setup
        let mut h = harness(App::new(sample_document(), None));
        h.state_mut().ribbon_mut().set_active_tab("layout");
        let ctx = h.ctx.clone();
        h.state_mut().run(pw_core::command::ids::PAPER, &ctx);
        h.run_steps(3);
        save(&mut h, &dir, &format!("{tag}-page.png"));

        // Connecting AI (only reads the state of the clients installed on this PC; does not rewrite settings)
        let mut app = App::new(sample_document(), None);
        app.open_settings(postword::SettingsTab::Connect);
        let mut h = harness(app);
        h.run_steps(4);
        save(&mut h, &dir, &format!("{tag}-connect.png"));
    }
}
