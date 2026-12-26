//! Tells how to install a Japanese font where there is none (Linux; Windows and Mac come with one).
//!
//! When every letter on the screen is an empty box, notices inside the app cannot be read either, so this
//! also goes to the terminal and to the notifications of the system. A system without a Japanese font cannot
//! draw Japanese in its notifications, so the notification is in English.

use eframe::egui;

/// Title and text of the notification.
#[cfg(target_os = "linux")]
const NOTICE: (&str, &str) = (
    "Lenpitsu needs a Japanese font",
    "Install a Japanese font, then start Lenpitsu again. On Ubuntu and Debian: sudo apt install fonts-noto-cjk",
);

/// The text for the terminal. The Japanese can be read when the terminal is connected from another PC.
const TERMINAL: &str = "lenpitsu: No Japanese font was found. Install one, then start Lenpitsu again.
lenpitsu: 日本語のフォントが見つかりません。フォントを入れてから、連筆を開き直してください。
lenpitsu: Ubuntu, Debian: sudo apt install fonts-noto-cjk";

/// If no font can draw the letters of the display language, switches the screen to English (the setting stays
/// as it is) and tells so in the terminal and in a notification. Does nothing when the screen can be read (an
/// English screen without a Japanese font).
pub fn tell(ctx: &egui::Context) {
    if pw_ui::fonts::system_can_draw(&pw_i18n::tr("ui-font-missing-install")) {
        return;
    }
    eprintln!("{TERMINAL}");
    crate::lang::set("en");
    crate::App::setup_context(ctx);
    #[cfg(target_os = "linux")]
    std::thread::spawn(|| {
        if let Err(e) = notify() {
            eprintln!("lenpitsu: {e}");
        }
    });
}

/// Shows a notification of the system, and asks for it to stay until it is closed.
#[cfg(target_os = "linux")]
fn notify() -> zbus::Result<()> {
    use std::collections::HashMap;
    use zbus::zvariant::Value;
    let name = "org.freedesktop.Notifications";
    let conn = zbus::blocking::Connection::session()?;
    let proxy = zbus::blocking::Proxy::new(&conn, name, "/org/freedesktop/Notifications", name)?;
    let hints = HashMap::from([("urgency", Value::U8(2))]);
    let actions: &[&str] = &[];
    let _id: u32 = proxy.call("Notify", &("Lenpitsu", 0u32, "lenpitsu", NOTICE.0, NOTICE.1, actions, hints, 0i32))?;
    Ok(())
}
