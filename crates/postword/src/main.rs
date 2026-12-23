//! Lenpitsu itself. Startup and window.
//!
//! A file passed as an argument is opened. `--sample` opens a sample document. `--log <file>` writes a log
//! for checking (focus, text being composed, text of the document). `--lang <language tag>` chooses the UI
//! language (takes precedence over the settings; for checking).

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
    // The file to open (when an .epub is opened from Explorer)
    let open = args
        .iter()
        .skip(1)
        .enumerate()
        .find(|(i, a)| !a.starts_with("--") && (*i == 0 || !matches!(args[*i].as_str(), "--log" | "--lang")))
        .map(|(_, a)| std::path::PathBuf::from(a));
    let log = args
        .iter()
        .position(|a| a == "--log")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    let lang = args.iter().position(|a| a == "--lang").and_then(|i| args.get(i + 1)).cloned();
    postword::lang::init(lang.as_deref());
    postword::app::fonts::prepare();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([640.0, 400.0])
            .with_title(pw_i18n::tr("app-title")),
        ..Default::default()
    };
    eframe::run_native(
        "lenpitsu",
        options,
        Box::new(move |cc| {
            let doc = if sample {
                sample_document()
            } else {
                postword::lang::new_document()
            };
            let font_ok = App::setup_context(&cc.egui_ctx);
            let mut app = App::new(doc, hwnd(cc));
            app.set_settings_path(postword::settings::Settings::path());
            if !font_ok {
                app.notify(pw_i18n::tr("ui-font-missing"));
            }
            if let Some(p) = &open {
                app.open_path(p);
            }
            // If documents ended without being saved last time, report them
            app.find_recoverable();
            #[cfg(windows)]
            app.start_mcp();
            // Write down the location, so that a relay placed elsewhere, such as by the extension (.mcpb),
            // can start Lenpitsu
            if let (Some(file), Ok(exe)) = (pw_mcp::location::default_file(), std::env::current_exe())
                && let Err(e) = pw_mcp::location::record(&file, &exe)
            {
                eprintln!("lenpitsu: {}: {e}", file.display());
            }
            if let Some(p) = &log
                && let Err(e) = app.set_log(p)
            {
                app.notify(pw_i18n::t!("log-write-failed", error = e.to_string()));
            }
            Ok(Box::new(Main(app)))
        }),
    )
}
