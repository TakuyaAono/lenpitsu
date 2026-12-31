//! Opens Claude Desktop with the request filled in (the official link `claude://claude.ai/new?q=…`). The user
//! presses Send. https://support.claude.com/en/articles/14729294-open-claude-desktop-with-a-link (checked on
//! 2026-12-26)
//!
//! The contents of the document are not put into the link (its length is limited, and it stays in the
//! history). Claude reads them with the tools of the connected MCP server.

/// Upper limit of the length. The mechanism that opens links in Windows passes only about 2,000 characters.
pub const MAX_URL: usize = 2000;

/// The link that opens a new chat with the request filled in. It does not open if it is longer than
/// [`MAX_URL`].
pub fn new_chat(prompt: &str) -> String {
    format!("claude://claude.ai/new?q={}", crate::encode(prompt))
}

/// Opens a link with the app that handles it on this PC. Fails if there is none.
#[cfg(windows)]
pub fn open(url: &str) -> std::io::Result<()> {
    if !handler_exists() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    open_web(url)
}

/// Opens a web page in the usual browser.
#[cfg(windows)]
pub fn open_web(url: &str) -> std::io::Result<()> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{HSTRING, PCWSTR, w};
    // SAFETY: the strings end with NUL and live during the call
    let r = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // 32 or less is a failure (a rule of ShellExecute)
    if r.0 as usize > 32 { Ok(()) } else { Err(std::io::Error::other(format!("ShellExecute: {}", r.0 as usize))) }
}

/// Whether an app that opens `claude://` is registered (if not, Windows shows a window suggesting the Store
/// when trying to open it).
#[cfg(windows)]
fn handler_exists() -> bool {
    use windows::Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_PROGID, AssocQueryStringW};
    use windows::core::{PCWSTR, w};
    let mut n = 0u32;
    // SAFETY: only asks for the length. The string is a constant. If a length is returned (S_FALSE), it is
    // registered
    unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_PROGID, w!("claude"), PCWSTR::null(), None, &mut n) }.is_ok() && n > 1
}

/// Opens a link with the app that handles it on this PC. Fails if there is none.
#[cfg(not(windows))]
pub fn open(url: &str) -> std::io::Result<()> {
    let handler = std::process::Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/claude"]).output()?;
    if handler.stdout.trim_ascii().is_empty() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    open_web(url)
}

/// Opens a web page in the usual browser.
#[cfg(not(windows))]
pub fn open_web(url: &str) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let mut child = Command::new(program).arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    // Waits in the background so that the ended process does not stay
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_is_encoded() {
        assert_eq!(new_chat("a 校&正\n\"'%"), "claude://claude.ai/new?q=a%20%E6%A0%A1%26%E6%AD%A3%0A%22%27%25");
    }
}
