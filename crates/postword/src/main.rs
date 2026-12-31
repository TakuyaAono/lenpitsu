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

    #[cfg(not(windows))]
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        pw_canvas::drop_control_commits(&mut raw.events);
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
        // So that it points to the same file even if the save dialog or something else changes the current
        // folder
        .map(|(_, a)| std::path::absolute(a).unwrap_or_else(|_| a.into()));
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
            .with_title(pw_i18n::tr("app-title"))
            // On Linux, the name that ties the window to the menu entry (lenpitsu.desktop)
            .with_app_id("lenpitsu")
            .with_icon(window_icon()),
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
            #[cfg(not(windows))]
            if !font_ok {
                postword::no_font::tell(&cc.egui_ctx);
            }
            let hwnd = hwnd(cc);
            #[cfg(windows)]
            if let Some(h) = hwnd {
                set_window_icon(h);
            }
            let mut app = App::new(doc, hwnd);
            if let Some(g) = &cc.wgpu_render_state {
                let i = g.adapter.get_info();
                let method = match i.backend.to_str() {
                    "dx12" => "Direct3D 12",
                    "vulkan" => "Vulkan",
                    "metal" => "Metal",
                    "gl" => "OpenGL",
                    other => other,
                };
                app.set_graphics(method, &i.name);
            }
            app.canvas_mut().set_clip_link(Some(postword::app::clip::system()));
            app.set_settings_path(postword::settings::Settings::path());
            #[cfg(windows)]
            if !font_ok {
                app.notify(pw_i18n::tr("ui-font-missing"));
            }
            if let Some(p) = &open {
                app.open_path(p);
            }
            // If documents ended without being saved last time, report them
            app.find_recoverable();
            app.start_mcp();
            app.set_link_opener(Box::new(postword::claude_link::open));
            #[cfg(windows)]
            if let Some(dir) = pw_dirs::local() {
                app.set_chatgpt(std::sync::Arc::new(ask_assistant::chatgpt::ChatGpt::new("Lenpitsu", Default::default(), &dir.join("chatgpt.bin"))));
            }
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
            app.tell_connections();
            // A development build does not check at startup
            #[cfg(windows)]
            {
                app.set_updates(std::sync::Arc::new(postword::fetch::get), Box::new(postword::claude_link::open_web));
                if postword::app::is_release() {
                    app.tell_updates();
                    app.offer_fonts(open.is_some());
                }
            }
            // Shown last, so that no other notice covers it
            #[cfg(not(windows))]
            if !font_ok {
                app.warn(pw_i18n::tr("ui-font-missing-install"));
            }
            Ok(Box::new(Main(app)))
        }),
    )
}

/// The icon given when the window is created. Empty on Windows (eframe then does nothing), where
/// `set_window_icon` sets a picture for each size.
#[cfg(windows)]
fn window_icon() -> egui::IconData {
    egui::IconData::default()
}

/// The icon given when the window is created.
#[cfg(not(windows))]
fn window_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../docs/screens/app-icon/lenpitsu-256.png")).unwrap_or_default()
}

/// Picks the icons of the window and the taskbar from those in the exe. Uses the image that fits the scale of
/// the display, never shrinking a large one.
#[cfg(windows)]
fn set_window_icon(hwnd: isize) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::WindowsAndMessaging::{ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON};
    use windows::core::PCWSTR;
    /// The number of the icon that `build.rs` put in.
    const ICON: PCWSTR = PCWSTR(std::ptr::without_provenance(1));
    let hwnd = HWND(hwnd as *mut _);
    // SAFETY: only our own window and the icons in our own exe are handled. The icons are used until the end,
    // so they are not destroyed.
    unsafe {
        let Ok(exe) = GetModuleHandleW(None) else { return };
        let dpi = GetDpiForWindow(hwnd).max(96);
        for (metric, which) in [(SM_CXICON, ICON_BIG), (SM_CXSMICON, ICON_SMALL)] {
            let size = GetSystemMetricsForDpi(metric, dpi);
            if let Ok(icon) = LoadImageW(Some(exe.into()), ICON, IMAGE_ICON, size, size, LR_DEFAULTCOLOR) {
                SendMessageW(hwnd, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.0 as isize)));
            }
        }
    }
}
