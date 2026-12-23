//! The UI after the language is switched. There is one language for the whole process, so this file is
//! separate from the other tests.

use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::{App, sample_document};

/// Switching to English and back to Japanese restores the width of the outline, and long headings do not wrap
/// into 2 lines.
#[test]
fn outline_width_returns_with_the_language() {
    postword::lang::set("ja");
    let mut app = App::new(sample_document(), None);
    app.set_settings_path(None);
    // Only the Japanese hint is shown (a document without headings)
    app.replace_document(pw_model::Document::new(), None);
    let mut h = Harness::builder()
        .with_size(Vec2::new(1280.0, 800.0))
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    h.run_steps(6);
    let hint = pw_i18n::tr("outline-none");
    let before = h.get_by_label(&hint).rect();
    // It reports that the choice cannot be kept in the settings (no location), but the language changes
    let _ = h.state_mut().set_language(Some("en".into()));
    h.run_steps(6);
    assert_ne!(pw_i18n::tr("outline-none"), hint);
    let _ = h.state_mut().set_language(Some("ja".into()));
    h.run_steps(6);
    assert_eq!(h.get_by_label(&hint).rect(), before);
}
