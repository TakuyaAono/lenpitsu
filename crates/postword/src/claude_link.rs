//! Opens Claude Desktop with the request filled in (the official link `claude://claude.ai/new?q=…`). The user
//! presses Send. https://support.claude.com/en/articles/14729294-open-claude-desktop-with-a-link (checked
//! 2026-12-26)
//!
//! The contents of the document are not put in the link. Claude reads them with the tools of the connected
//! Lenpitsu.

/// The function that opens links. In tests and screenshots it is replaced with one that opens nothing.
pub type Opener = Box<dyn Fn(&str) -> std::io::Result<()>>;

/// Upper limit of the length. The mechanism that opens links in Windows passes only about 2,000 characters.
pub const MAX_URL: usize = 2000;

/// A link that opens a new chat with the request filled in.
pub fn new_chat(prompt: &str) -> String {
    let mut url = String::from("claude://claude.ai/new?q=");
    for b in prompt.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// Opens a link with the app that handles it on this PC. Fails if there is none.
#[cfg(windows)]
pub fn open(url: &str) -> std::io::Result<()> {
    if !handler_exists() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    shell_open(url.as_ref())
}

/// Opens a link or file with the app that handles it.
#[cfg(windows)]
pub(crate) fn shell_open(what: &std::ffi::OsStr) -> std::io::Result<()> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{HSTRING, PCWSTR, w};
    // SAFETY: the strings end with NUL and live during the call
    let r = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(what), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // 32 or less is a failure (a rule of ShellExecute)
    if r.0 as usize > 32 { Ok(()) } else { Err(std::io::Error::other(format!("ShellExecute: {}", r.0 as usize))) }
}

/// Whether an app that opens `claude://` is registered (if not, Windows shows a window suggesting the Store
/// when trying to open it).
#[cfg(windows)]
fn handler_exists() -> bool {
    registered(windows::Win32::UI::Shell::ASSOCF_IS_PROTOCOL, "claude")
}

/// Whether an app that opens the extension of this file is registered.
#[cfg(windows)]
pub(crate) fn has_handler(file: &std::path::Path) -> bool {
    let ext = file.extension().map(|e| format!(".{}", e.to_string_lossy()));
    ext.is_some_and(|e| registered(windows::Win32::UI::Shell::ASSOCF_NONE, &e))
}

#[cfg(windows)]
fn registered(kind: windows::Win32::UI::Shell::ASSOCF, name: &str) -> bool {
    use windows::Win32::UI::Shell::{ASSOCSTR_PROGID, AssocQueryStringW};
    use windows::core::{HSTRING, PCWSTR};
    let mut n = 0u32;
    // SAFETY: only asks for the length. The string lives during the call. If a length is returned (S_FALSE),
    // it is registered
    unsafe { AssocQueryStringW(kind, ASSOCSTR_PROGID, &HSTRING::from(name), PCWSTR::null(), None, &mut n) }.is_ok() && n > 1
}

/// Opens a link with the app that handles it on this PC. Fails if there is none.
#[cfg(not(windows))]
pub fn open(url: &str) -> std::io::Result<()> {
    let handler = std::process::Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/claude"]).output()?;
    if handler.stdout.trim_ascii().is_empty() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    crate::folder::open(std::path::Path::new(url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_is_encoded() {
        assert_eq!(new_chat("a 校&正\n\"'%"), "claude://claude.ai/new?q=a%20%E6%A0%A1%26%E6%AD%A3%0A%22%27%25");
    }
}
