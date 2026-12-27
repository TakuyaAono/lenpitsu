//! What is put on the clipboard together with the text, so that footnotes, furigana, math, pictures and
//! formatting also arrive when pasting into another Lenpitsu window.
//!
//! It is an EPUB with only the copied paragraphs (written in the same way as when saving). Other apps see
//! only the text. Nothing is written to disk.

#[cfg(windows)]
use pw_canvas::ClipLink;
use pw_export::SaveOptions;
use pw_model::{Block, Document, IdGen};

/// Turns the copied paragraphs into the form for the clipboard.
pub fn pack(blocks: &[Block]) -> Option<Vec<u8>> {
    if blocks.is_empty() {
        return None;
    }
    let mut doc = Document::from_blocks(blocks.to_vec(), IdGen::new()).ok()?;
    let opts = SaveOptions { app_version: env!("CARGO_PKG_VERSION").into(), draft: true, ..SaveOptions::default() };
    pw_export::save(&mut doc, &opts).ok()
}

/// Turns what [`pack`] made back into paragraphs. `None` if it cannot be read (it is then pasted as text).
pub fn unpack(bytes: &[u8]) -> Option<Vec<Block>> {
    pw_export::load(bytes).ok().map(|l| l.doc.blocks().to_vec())
}

/// The clipboard of this PC.
#[cfg(windows)]
pub fn system() -> ClipLink {
    ClipLink { write: |text, blocks| windows_clip::write(text, pack(blocks).as_deref()), read: |text| unpack(&windows_clip::read(text)?) }
}

#[cfg(windows)]
mod windows_clip {
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    use windows::core::w;

    const CF_UNICODETEXT: u32 = 13;

    /// The open clipboard. Dropping it closes it.
    struct Open;

    impl Open {
        /// While another app is using it, wait a little and try to open it again.
        fn new() -> Option<Self> {
            for i in 0..10 {
                if i > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                let window = unsafe { GetActiveWindow() };
                if unsafe { OpenClipboard((!window.is_invalid()).then_some(window)) }.is_ok() {
                    return Some(Self);
                }
            }
            None
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            let _ = unsafe { CloseClipboard() };
        }
    }

    fn format() -> Option<u32> {
        let f = unsafe { RegisterClipboardFormatW(w!("Lenpitsu EPUB fragment")) };
        (f != 0).then_some(f)
    }

    /// Puts one item on the open clipboard.
    fn put(_: &Open, format: u32, bytes: &[u8]) -> bool {
        // SAFETY: writes only the allocated length. What was put there belongs to Windows, so it is freed
        // only when that failed.
        unsafe {
            let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
            let p = GlobalLock(mem);
            if p.is_null() {
                let _ = GlobalFree(Some(mem));
                return false;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
            let _ = GlobalUnlock(mem);
            let ok = SetClipboardData(format, Some(HANDLE(mem.0))).is_ok();
            if !ok {
                let _ = GlobalFree(Some(mem));
            }
            ok
        }
    }

    /// Takes one item from the open clipboard.
    fn get(_: &Open, format: u32) -> Option<Vec<u8>> {
        // SAFETY: the contents belong to Windows, so only as many bytes as its size are copied.
        unsafe {
            let mem = HGLOBAL(GetClipboardData(format).ok()?.0);
            let p = GlobalLock(mem);
            if p.is_null() {
                return None;
            }
            let v = std::slice::from_raw_parts(p.cast::<u8>(), GlobalSize(mem)).to_vec();
            let _ = GlobalUnlock(mem);
            Some(v)
        }
    }

    /// Puts the text and the form only Lenpitsu reads at the same time. False if the text cannot be put.
    pub fn write(text: &str, own: Option<&[u8]>) -> bool {
        // Use the line breaks of Windows for the other apps
        let text: Vec<u8> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        let own = own.and_then(|b| {
            // The allocated size may be rounded up, so the length is written at the start
            let len = u64::try_from(b.len()).ok()?.to_le_bytes();
            Some((format()?, [&len[..], b].concat()))
        });
        let Some(c) = Open::new() else { return false };
        if unsafe { EmptyClipboard() }.is_err() || !put(&c, CF_UNICODETEXT, &text) {
            return false;
        }
        if let Some((f, b)) = own {
            put(&c, f, &b);
        }
        true
    }

    /// What Lenpitsu put there. `None` if the current text differs from `text` (such as right after something
    /// else was copied).
    pub fn read(text: &str) -> Option<Vec<u8>> {
        let f = format()?;
        unsafe { IsClipboardFormatAvailable(f) }.ok()?;
        let c = Open::new()?;
        let now: Vec<u16> = get(&c, CF_UNICODETEXT)?.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|u| *u != 0).collect();
        if String::from_utf16_lossy(&now).replace("\r\n", "\n") != text.replace("\r\n", "\n") {
            return None;
        }
        let v = get(&c, f)?;
        let (len, rest) = v.split_first_chunk::<8>()?;
        rest.get(..usize::try_from(u64::from_le_bytes(*len)).ok()?).map(<[u8]>::to_vec)
    }
}
