//! Shared parts of the UI tests.

use egui::Vec2;
use egui_kittest::Harness;
use postword::App;

/// Runs the application without showing it. `dt` is the seconds per step, `steps` the number of initial
/// steps.
pub fn show<'a>(app: App, (width, height): (f32, f32), dt: f32, steps: usize) -> Harness<'a, App> {
    let mut h = Harness::builder()
        .with_size(Vec2::new(width, height))
        .with_step_dt(dt)
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    h.run_steps(steps);
    h
}

/// Rewrites a file inside the EPUB with `edit` (stands in for a file edited with another tool).
#[allow(dead_code)]
pub fn rewrite_epub(bytes: &[u8], edit: impl Fn(&str, String) -> String) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let mut from = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..from.len() {
        let mut f = from.by_index(i).unwrap();
        let name = f.name().unwrap().to_string();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        let data = String::from_utf8(data).map_or_else(|e| e.into_bytes(), |s| edit(&name, s).into_bytes());
        to.start_file(name, zip::write::SimpleFileOptions::default().compression_method(f.compression())).unwrap();
        to.write_all(&data).unwrap();
    }
    to.finish().unwrap().into_inner()
}
