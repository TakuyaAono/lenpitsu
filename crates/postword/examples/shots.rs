//! Screenshots for checking the UI. Drawn to PNG without opening a window (does not touch the screen of the
//! PC).
//!
//! `cargo run -p postword --example shots -- <output folder>` (default `out/m1-shots`)

use egui::Vec2;
use egui_kittest::Harness;
use postword::{App, sample_document};
use pw_model::{Position, Selection};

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
    let dir = std::path::PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "out/m1-shots".into()),
    );
    std::fs::create_dir_all(&dir).expect("出力先");

    // 1. The normal ribbon (Home) and the text, with part of the 2nd paragraph selected
    let mut app = App::new(sample_document(), None);
    let doc = app.session().doc().clone();
    let b1 = doc.blocks()[1].id.clone();
    app.canvas_mut().set_selection(
        &doc,
        Selection {
            anchor: Position::new(b1.clone(), 4),
            focus: Position::new(b1, 20),
        },
    );
    let mut h = harness(app);
    h.run_steps(4);
    save(&mut h, &dir, "m1-editor.png");

    // 2. The one-row ribbon
    h.state_mut().ribbon_mut().set_compact(true);
    h.run_steps(3);
    save(&mut h, &dir, "m1-ribbon-compact.png");
    h.state_mut().ribbon_mut().set_compact(false);

    // 3. Command search (looked up by the name used in Word, 「太字」)
    h.state_mut().ribbon_mut().focus_search();
    h.run_steps(2);
    h.event(egui::Event::Text("太字".into()));
    h.run_steps(3);
    save(&mut h, &dir, "m1-command-search.png");
    h.event(egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(2);

    // 4. The Insert tab (commands that do not work in M1 are gray)
    h.state_mut().ribbon_mut().set_active_tab("insert");
    h.run_steps(3);
    save(&mut h, &dir, "m1-ribbon-insert.png");
}
