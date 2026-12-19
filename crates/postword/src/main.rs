//! Renpitsu itself. Startup and window.
//!
//! `--sample` opens a sample document. `--log <file>` writes a log for checking (focus, text being composed,
//! text of the document).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use postword::{App, sample_document};

struct Main(App);

impl eframe::App for Main {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.ui(ui);
    }
}

fn hwnd(cc: &eframe::CreationContext<'_>) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let h = cc.window_handle().ok()?;
    match h.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let sample = args.iter().any(|a| a == "--sample");
    let log = args
        .iter()
        .position(|a| a == "--log")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([640.0, 400.0])
            .with_title("連筆 Renpitsu"),
        ..Default::default()
    };
    eframe::run_native(
        "renpitsu",
        options,
        Box::new(move |cc| {
            let doc = if sample {
                sample_document()
            } else {
                pw_model::Document::new()
            };
            let font_ok = App::setup_context(&cc.egui_ctx);
            let mut app = App::new(doc, hwnd(cc));
            if !font_ok {
                app.notify("日本語の UI フォントが見つからない");
            }
            if let Some(p) = &log
                && let Err(e) = app.set_log(p)
            {
                app.notify(format!("記録を書けない: {e}"));
            }
            Ok(Box::new(Main(app)))
        }),
    )
}
