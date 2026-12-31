//! The Save As dialog. The save format (both versions / reflowable only) can be chosen in "File type", and
//! whether to include fonts with a check box.
//!
//! rfd does not return the chosen file type, and both types have the extension `.epub`, so the destination
//! does not tell them apart. On Windows we therefore use the standard save dialog (`IFileSaveDialog`)
//! directly. On other systems the rfd dialog is used, and the format and the fonts stay as in the document
//! format settings.

use std::path::PathBuf;

/// Initial values when the dialog opens.
#[derive(Clone, Debug)]
pub struct Request {
    pub file_name: String,
    /// The folder opened first (left to the OS if there is none).
    pub dir: Option<PathBuf>,
    /// The format selected at first (the value of the document format settings).
    pub reflow_only: bool,
    /// Include fonts (with the fixed form).
    pub fonts: bool,
    /// Parent window.
    pub parent: Option<isize>,
}

/// The chosen destination and format, and whether to include fonts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub path: PathBuf,
    pub reflow_only: bool,
    pub fonts: bool,
}

/// Asks. `None` if cancelled.
#[cfg(not(windows))]
pub fn ask(r: &Request) -> Result<Option<Choice>, String> {
    let mut d = rfd::FileDialog::new().add_filter(pw_i18n::t!("file-filter-epub"), &["epub"]).set_file_name(&r.file_name);
    if let Some(dir) = &r.dir {
        d = d.set_directory(dir);
    }
    Ok(d.save_file().map(|path| Choice { path, reflow_only: r.reflow_only, fonts: r.fonts }))
}

#[cfg(windows)]
pub use win::ask;

#[cfg(windows)]
mod win {
    use super::{Choice, Request};
    use pw_i18n::t;
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FileSaveDialog, IFileDialogCustomize, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    use windows::core::{HRESULT, HSTRING, Interface, PCWSTR, Result, w};

    /// Number of the file type (from 1).
    const TYPE_BOTH: u32 = 1;
    const TYPE_REFLOW: u32 = 2;
    /// The number of the "Include fonts" check box.
    const FONTS: u32 = 1;

    /// Keeps COM initialized only while it is used (if already initialized, this only increases the count).
    struct Com(bool);

    impl Com {
        fn new() -> Self {
            // SAFETY: the matching CoUninitialize is called in Drop only on success
            Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: paired with CoInitializeEx in new
                unsafe { CoUninitialize() }
            }
        }
    }

    /// Asks. `None` if cancelled.
    pub fn ask(r: &Request) -> std::result::Result<Option<Choice>, String> {
        let _com = Com::new();
        run(r).map_err(|e| e.message())
    }

    fn run(r: &Request) -> Result<Option<Choice>> {
        let d = build(r)?;
        // SAFETY: the parent window lives until the application ends
        if let Err(e) = unsafe { d.Show(r.parent.map(|h| HWND(h as *mut _))) } {
            return if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) { Ok(None) } else { Err(e) };
        }
        // SAFETY: the result is read after Show succeeded. The string is copied before it is freed
        let path = unsafe {
            let p = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = PathBuf::from(String::from_utf16_lossy(p.as_wide()));
            CoTaskMemFree(Some(p.0 as *const _));
            path
        };
        Ok(Some(Choice { path, reflow_only: selected_reflow(&d)?, fonts: selected_fonts(&d)? }))
    }

    /// Creates the dialog and sets the initial values (does not show it yet).
    fn build(r: &Request) -> Result<IFileSaveDialog> {
        let both = HSTRING::from(t!("file-type-both"));
        let reflow = HSTRING::from(t!("file-type-reflow"));
        let types = [&both, &reflow].map(|n| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: w!("*.epub") });
        // SAFETY: every string passed lives until the call ends (the dialog copies them)
        unsafe {
            let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM)?;
            d.SetFileTypes(&types)?;
            d.SetFileTypeIndex(if r.reflow_only { TYPE_REFLOW } else { TYPE_BOTH })?;
            d.SetDefaultExtension(w!("epub"))?;
            d.SetFileName(&HSTRING::from(r.file_name.as_str()))?;
            let more: IFileDialogCustomize = d.cast()?;
            more.AddCheckButton(FONTS, &HSTRING::from(t!("embed-save-check")), r.fonts)?;
            if let Some(item) = r.dir.as_deref().and_then(folder) {
                d.SetFolder(&item)?;
            }
            Ok(d)
        }
    }

    /// The folder (`None` if it is gone; opens at the default place of the OS).
    fn folder(dir: &Path) -> Option<IShellItem> {
        // SAFETY: the strings live during the call
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(dir), None) }.ok()
    }

    fn selected_reflow(d: &IFileSaveDialog) -> Result<bool> {
        // SAFETY: only queries a dialog that has been created
        Ok(unsafe { d.GetFileTypeIndex()? } == TYPE_REFLOW)
    }

    fn selected_fonts(d: &IFileSaveDialog) -> Result<bool> {
        // SAFETY: only queries a dialog that has been created
        Ok(unsafe { d.cast::<IFileDialogCustomize>()?.GetCheckButtonState(FONTS)? }.as_bool())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Checks, without showing the dialog, that the settings of the document become the initial choice of
        /// "File type" and the check box.
        #[test]
        fn initial_type_follows_document_format() {
            let _com = Com::new();
            for (reflow_only, fonts) in [(false, true), (true, true), (false, false)] {
                let r = Request {
                    file_name: "題名.epub".into(),
                    dir: Some(std::env::temp_dir()),
                    reflow_only,
                    fonts,
                    parent: None,
                };
                let d = build(&r).unwrap();
                assert_eq!((selected_reflow(&d).unwrap(), selected_fonts(&d).unwrap()), (reflow_only, fonts));
            }
        }
    }
}
