//! Opens a folder in the file manager of the OS (Explorer and so on).

use std::path::Path;
use std::process::Command;

#[cfg(windows)]
fn explorer() -> Command {
    let windows = std::env::var_os("WINDIR").map_or_else(|| std::path::PathBuf::from(r"C:\Windows"), std::path::PathBuf::from);
    Command::new(windows.join("explorer.exe"))
}

/// Opens a folder.
#[cfg(windows)]
pub fn open(dir: &Path) -> std::io::Result<()> {
    explorer().arg(dir).spawn().map(|_| ())
}

/// Opens a folder with a file selected.
#[cfg(windows)]
pub fn show(file: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // Explorer does not return failure when the file is missing; it opens another folder
    std::fs::metadata(file)?;
    // "/select," and the path are one argument, with only the path in quotes (the usual way quotes the whole,
    // which Explorer cannot read)
    explorer().raw_arg(format!("/select,\"{}\"", file.display())).spawn().map(|_| ())
}

/// Opens a folder.
#[cfg(not(windows))]
pub fn open(dir: &Path) -> std::io::Result<()> {
    let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let mut child = Command::new(program)
        .arg(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| std::io::Error::new(e.kind(), format!("{program}: {e}")))?;
    // Waits in the background so that the ended process does not stay
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Opens the folder of a file (there is no common way to select it, so it is only opened).
#[cfg(not(windows))]
pub fn show(file: &Path) -> std::io::Result<()> {
    std::fs::metadata(file)?;
    open(file.parent().unwrap_or(Path::new("/")))
}
