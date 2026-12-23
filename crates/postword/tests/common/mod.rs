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
