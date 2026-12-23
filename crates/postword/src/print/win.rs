//! Printing on Windows: the printer dialog (`PrintDlgEx`) and drawing with GDI.

use std::ffi::c_void;

use pw_page::Color;
use pw_page::vector::{Drawer, Place, Seg, Sink};
use windows::Win32::Foundation::{COLORREF, ERROR_CANCELLED, ERROR_PRINT_CANCELLED, GetLastError, GlobalFree, HGLOBAL, HWND, POINT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Printing::*;
use windows::Win32::Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;
use windows::core::{PCWSTR, PWSTR};

use super::{Ask, Edges, Picked, Printer, Work};

/// Resolution per inch when drawing (1pt is divided into 200, finer than the dots of the printer, so that
/// glyph shapes are not distorted).
const UNITS: i32 = 14400;
const PER_POINT: f32 = UNITS as f32 / 72.0;
/// Limit of the long side when sending pictures (dots).
const IMAGE_SIDE: f32 = 5000.0;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// A reason that came from Windows.
fn reason() -> String {
    windows::core::Error::from_thread().message()
}

/// Name and settings of a printer (the bytes of `DEVMODEW`).
#[derive(Clone)]
struct Device {
    name: String,
    mode: Vec<u64>,
}

impl Device {
    /// The default printer. If none is set, the first in the list.
    fn default_name() -> Option<String> {
        let mut n = 0;
        // The first call only asks for the length
        let _ = unsafe { GetDefaultPrinterW(None, &mut n) };
        if n > 1 {
            let mut buf = vec![0u16; n as usize];
            if unsafe { GetDefaultPrinterW(Some(PWSTR(buf.as_mut_ptr())), &mut n) }.as_bool() {
                return Some(String::from_utf16_lossy(&buf[..n as usize - 1]));
            }
        }
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        let (mut need, mut count) = (0, 0);
        let _ = unsafe { EnumPrintersW(flags, PCWSTR::null(), 4, None, &mut need, &mut count) };
        if need == 0 {
            return None;
        }
        // Allocate in units of 8 bytes to match the alignment of the structure
        let mut buf = vec![0u64; (need as usize).div_ceil(8)];
        let bytes = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr().cast::<u8>(), need as usize) };
        unsafe { EnumPrintersW(flags, PCWSTR::null(), 4, Some(bytes), &mut need, &mut count) }.ok()?;
        if count == 0 {
            return None;
        }
        let first = unsafe { &*buf.as_ptr().cast::<PRINTER_INFO_4W>() };
        unsafe { first.pPrinterName.to_string() }.ok()
    }

    /// Reads the settings of the named printer and sets the paper and orientation.
    fn open(name: &str, sheet: (f32, f32)) -> Result<Self, String> {
        let w = wide(name);
        let mut h = PRINTER_HANDLE::default();
        unsafe { OpenPrinterW(PCWSTR(w.as_ptr()), &mut h, None) }.map_err(|e| e.message())?;
        let r = (|| {
            let n = unsafe { DocumentPropertiesW(None, h, PCWSTR(w.as_ptr()), None, None, 0) };
            if n <= 0 {
                return Err(reason());
            }
            let mut mode = vec![0u64; (n as usize).div_ceil(8)];
            let p = mode.as_mut_ptr().cast::<DEVMODEW>();
            if unsafe { DocumentPropertiesW(None, h, PCWSTR(w.as_ptr()), Some(p), None, DM_OUT_BUFFER.0) } < 0 {
                return Err(reason());
            }
            let before = mode.clone();
            set_paper(unsafe { &mut *p }, sheet);
            // Show it to the printer, which corrects paper it does not have to something close
            if unsafe { DocumentPropertiesW(None, h, PCWSTR(w.as_ptr()), Some(p), Some(p), (DM_IN_BUFFER | DM_OUT_BUFFER).0) } < 0 {
                mode = before;
            }
            Ok(Self { name: name.to_string(), mode })
        })();
        let _ = unsafe { ClosePrinter(h) };
        r
    }

    fn mode_ptr(&self) -> *const DEVMODEW {
        self.mode.as_ptr().cast()
    }

    fn dc(&self) -> Result<Dc, String> {
        let w = wide(&self.name);
        let dc = unsafe { CreateDCW(windows::core::w!("WINSPOOL"), PCWSTR(w.as_ptr()), None, Some(self.mode_ptr())) };
        if dc.is_invalid() { Err(reason()) } else { Ok(Dc(dc)) }
    }
}

/// Paper number (width and height are portrait, in 0.1mm). Sizes not in the list are "custom size".
fn set_paper(m: &mut DEVMODEW, sheet: (f32, f32)) {
    let tenth = |v: f32| (v * 254.0 / 72.0).round() as i32;
    let (a, b) = (tenth(sheet.0.min(sheet.1)), tenth(sheet.0.max(sheet.1)));
    let near = |w: u16, h: u16| (i32::from(w) - a).abs() <= 5 && (i32::from(h) - b).abs() <= 5;
    let name = pw_model::PAPERS.iter().find(|p| near(p.1, p.2)).map(|p| p.0);
    let code: i16 = match name {
        Some("A3") => 8,
        Some("A4") => 9,
        Some("A5") => 11,
        Some("A6") => 70,
        Some("B4") => 12,
        Some("B5") => 13,
        Some("B6") => 88,
        Some("Letter") => 1,
        _ => 256,
    };
    // If a paper name (form) remains, it may take precedence
    m.dmFields &= !(DM_FORMNAME | DM_PAPERWIDTH | DM_PAPERLENGTH);
    m.dmFields |= DM_PAPERSIZE | DM_ORIENTATION;
    let p = unsafe { &mut m.Anonymous1.Anonymous1 };
    p.dmPaperSize = code;
    p.dmOrientation = if sheet.0 > sheet.1 { 2 } else { 1 };
    if code == 256 {
        m.dmFields |= DM_PAPERWIDTH | DM_PAPERLENGTH;
        p.dmPaperWidth = a.clamp(1, i32::from(i16::MAX)) as i16;
        p.dmPaperLength = b.clamp(1, i32::from(i16::MAX)) as i16;
    }
}

/// Drawing target of the printer.
struct Dc(HDC);

// An HDC made with CreateDC can be used from any thread as long as it is not used at the same time (unlike
// one from GetDC).
unsafe impl Send for Dc {}

impl Drop for Dc {
    fn drop(&mut self) {
        let _ = unsafe { DeleteDC(self.0) };
    }
}

impl Dc {
    fn cap(&self, i: GET_DEVICE_CAPS_INDEX) -> i32 {
        unsafe { GetDeviceCaps(Some(self.0), i) }
    }

    /// Width and height of the paper, and the unprintable edges (pt).
    fn paper(&self) -> (f32, f32, Edges) {
        let x = |v: i32| v as f32 * 72.0 / self.cap(LOGPIXELSX).max(1) as f32;
        let y = |v: i32| v as f32 * 72.0 / self.cap(LOGPIXELSY).max(1) as f32;
        let (w, h) = (self.cap(PHYSICALWIDTH), self.cap(PHYSICALHEIGHT));
        let (left, top) = (self.cap(PHYSICALOFFSETX), self.cap(PHYSICALOFFSETY));
        let (right, bottom) = (w - left - self.cap(HORZRES), h - top - self.cap(VERTRES));
        let edges = Edges { left: x(left), top: y(top), right: x(right.max(0)), bottom: y(bottom.max(0)) };
        (x(w), y(h), edges)
    }

    /// Sets the coordinate system to [`UNITS`] with the origin at the top left of the paper (it is reset for
    /// every sheet, so call this each time).
    fn set_units(&self) {
        unsafe {
            SetMapMode(self.0, MM_ANISOTROPIC);
            let _ = SetWindowExtEx(self.0, UNITS, UNITS, None);
            let _ = SetViewportExtEx(self.0, self.cap(LOGPIXELSX), self.cap(LOGPIXELSY), None);
            let _ = SetViewportOrgEx(self.0, -self.cap(PHYSICALOFFSETX), -self.cap(PHYSICALOFFSETY), None);
            SetPolyFillMode(self.0, WINDING);
        }
    }
}

/// Draws to GDI. Coordinates are [`UNITS`].
struct Gdi<'a> {
    dc: &'a Dc,
    /// Lower limit of line width (1 dot of the printer).
    thinnest: f32,
}

fn rgb(c: Color) -> COLORREF {
    COLORREF(u32::from(c.0) | u32::from(c.1) << 8 | u32::from(c.2) << 16)
}

impl Gdi<'_> {
    fn path(&self, path: &[Seg]) {
        let p = |x: f32, y: f32| POINT { x: x.round() as i32, y: y.round() as i32 };
        let dc = self.dc.0;
        unsafe {
            let _ = BeginPath(dc);
            for s in path {
                let _ = match *s {
                    Seg::Move(x, y) => MoveToEx(dc, p(x, y).x, p(x, y).y, None),
                    Seg::Line(x, y) => LineTo(dc, p(x, y).x, p(x, y).y),
                    Seg::Cubic(ax, ay, bx, by, x, y) => PolyBezierTo(dc, &[p(ax, ay), p(bx, by), p(x, y)]),
                    Seg::Close => CloseFigure(dc),
                };
            }
            let _ = EndPath(dc);
        }
    }
}

impl Sink for Gdi<'_> {
    fn fill(&mut self, path: &[Seg], color: Color) {
        self.path(path);
        unsafe {
            let brush = CreateSolidBrush(rgb(color));
            let old = SelectObject(self.dc.0, brush.into());
            let _ = FillPath(self.dc.0);
            SelectObject(self.dc.0, old);
            let _ = DeleteObject(brush.into());
        }
    }

    fn stroke(&mut self, path: &[Seg], width: f32, color: Color) {
        self.path(path);
        let brush = LOGBRUSH { lbStyle: BS_SOLID, lbColor: rgb(color), lbHatch: 0 };
        let style = PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_FLAT | PS_JOIN_ROUND;
        unsafe {
            let pen = ExtCreatePen(style, width.max(self.thinnest).round() as u32, &brush, None);
            let old = SelectObject(self.dc.0, pen.into());
            let _ = StrokePath(self.dc.0);
            SelectObject(self.dc.0, old);
            let _ = DeleteObject(pen.into());
        }
    }

    fn image(&mut self, x: f32, y: f32, w: f32, h: f32, data: &pw_model::ImageData) {
        // Shrink pictures finer than the dots of the printer to that resolution
        let side = (w.max(h) / self.thinnest).ceil().clamp(1.0, IMAGE_SIDE) as u32;
        let Some(pic) = pw_image::decode(data.bytes(), Some(side)) else { return };
        // Blend transparent parts with the white of the paper, and reorder to B, G, R
        let mut bytes = Vec::with_capacity(pic.rgba.len());
        for p in pic.rgba.as_chunks::<4>().0 {
            let a = u32::from(p[3]);
            let mix = |c: u8| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
            bytes.extend([mix(p[2]), mix(p[1]), mix(p[0]), 0]);
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: pic.width as i32,
                // Negative means top to bottom
                biHeight: -(pic.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let (l, t) = (x.round() as i32, y.round() as i32);
        let (r, b) = ((x + w).round() as i32, (y + h).round() as i32);
        unsafe {
            SetStretchBltMode(self.dc.0, HALFTONE);
            StretchDIBits(
                self.dc.0,
                l,
                t,
                r - l,
                b - t,
                0,
                0,
                pic.width as i32,
                pic.height as i32,
                Some(bytes.as_ptr().cast::<c_void>()),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }
}

/// The chosen printer.
pub struct WinPrinter {
    device: Device,
    /// The started print job.
    dc: Option<Dc>,
    /// Output file (only for checking. Normally the printer asks).
    file: Option<String>,
}

impl WinPrinter {
    /// Chooses by name (without a dialog). `file` is the output (used for checking with Microsoft Print to
    /// PDF).
    pub fn named(name: &str, sheet: (f32, f32), file: Option<String>) -> Result<Self, String> {
        Ok(Self { device: Device::open(name, sheet)?, dc: None, file })
    }
}

impl Printer for WinPrinter {
    fn paper(&self) -> Result<(f32, f32, Edges), String> {
        self.device.dc().map(|d| d.paper())
    }

    fn start(&mut self, title: &str) -> Result<bool, String> {
        let dc = self.device.dc()?;
        let name = wide(title);
        let file = self.file.as_deref().map(wide);
        let info = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: PCWSTR(name.as_ptr()),
            lpszOutput: file.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
            ..Default::default()
        };
        if unsafe { StartDocW(dc.0, &info) } <= 0 {
            let e = unsafe { GetLastError() };
            return if e == ERROR_CANCELLED || e == ERROR_PRINT_CANCELLED { Ok(false) } else { Err(reason()) };
        }
        self.dc = Some(dc);
        Ok(true)
    }

    fn print(&mut self, work: &Work, step: &mut dyn FnMut(usize) -> bool) -> Result<bool, String> {
        let dc = self.dc.take().ok_or_else(|| "not started".to_string())?;
        let fail = || {
            let r = reason();
            let _ = unsafe { AbortDoc(dc.0) };
            Err(r)
        };
        let mut drawer = Drawer::default();
        for (i, s) in work.sheets.iter().enumerate() {
            if !step(i) {
                let _ = unsafe { AbortDoc(dc.0) };
                return Ok(false);
            }
            if unsafe { StartPage(dc.0) } <= 0 {
                return fail();
            }
            dc.set_units();
            let mut sink = Gdi { dc: &dc, thinnest: UNITS as f32 / dc.cap(LOGPIXELSX).max(1) as f32 };
            for at in &s.spots {
                let to = Place { scale: at.scale * PER_POINT, x: at.x * PER_POINT, y: at.y * PER_POINT };
                drawer.draw(&work.head, &work.pages[at.page], to, &mut sink);
            }
            if unsafe { EndPage(dc.0) } <= 0 {
                return fail();
            }
        }
        if unsafe { EndDoc(dc.0) } <= 0 {
            return fail();
        }
        step(work.sheets.len());
        Ok(true)
    }
}

/// Copies into `GlobalAlloc` memory (the form passed to the print dialog).
fn global(bytes: &[u8]) -> Option<HGLOBAL> {
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
        let p = GlobalLock(h);
        if p.is_null() {
            let _ = GlobalFree(Some(h));
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(h);
        Some(h)
    }
}

/// Copies out of `GlobalAlloc` memory and returns it (the memory is freed).
fn take_global(h: HGLOBAL) -> Vec<u64> {
    if h.is_invalid() {
        return Vec::new();
    }
    unsafe {
        let n = GlobalSize(h);
        let p = GlobalLock(h);
        let mut v = vec![0u64; n.div_ceil(8)];
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(p.cast::<u8>(), v.as_mut_ptr().cast::<u8>(), n);
            let _ = GlobalUnlock(h);
        }
        let _ = GlobalFree(Some(h));
        v
    }
}

/// Puts a printer name into the form passed to the print dialog (`DEVNAMES`).
fn dev_names(name: &str) -> Vec<u8> {
    // The first four are the start of each string (counted in u16) and "is the default printer"
    let mut v: Vec<u16> = vec![4, 5, 0, 0, 0];
    v.extend(wide(name));
    v[2] = v.len() as u16;
    v.push(0);
    v.iter().flat_map(|u| u.to_ne_bytes()).collect()
}

fn name_in(names: &[u64]) -> Option<String> {
    let v: Vec<u16> = names.iter().flat_map(|u| u.to_ne_bytes()).collect::<Vec<u8>>().as_chunks().0.iter().map(|b| u16::from_ne_bytes(*b)).collect();
    let from = usize::from(*v.get(1)?);
    let name = v.get(from..)?;
    let end = name.iter().position(|c| *c == 0)?;
    (end > 0).then(|| String::from_utf16_lossy(&name[..end]))
}

/// Has the user choose a printer in the Windows print dialog.
pub fn pick(ask: Ask) -> Picked {
    let Some(name) = Device::default_name() else { return Picked::NoPrinter };
    // Even if the settings of the default printer cannot be read, let the user choose another in the dialog
    let device = Device::open(&name, ask.sheet).ok();
    let mode = device.as_ref().and_then(|d| {
        let bytes = unsafe { std::slice::from_raw_parts(d.mode.as_ptr().cast::<u8>(), d.mode.len() * 8) };
        global(bytes)
    });
    let names = device.as_ref().and_then(|d| global(&dev_names(&d.name)));
    let owner = ask.hwnd.map(|h| HWND(h as *mut c_void)).unwrap_or_else(|| unsafe { GetDesktopWindow() });
    let mut d = PRINTDLGEXW {
        lStructSize: size_of::<PRINTDLGEXW>() as u32,
        hwndOwner: owner,
        hDevMode: mode.unwrap_or_default(),
        hDevNames: names.unwrap_or_default(),
        Flags: PD_ALLPAGES | PD_NOPAGENUMS | PD_NOSELECTION | PD_NOCURRENTPAGE | PD_HIDEPRINTTOFILE | PD_USEDEVMODECOPIESANDCOLLATE,
        nCopies: 1,
        nStartPage: START_PAGE_GENERAL,
        ..Default::default()
    };
    let r = unsafe { PrintDlgExW(&mut d) };
    let (mode, names) = (take_global(d.hDevMode), take_global(d.hDevNames));
    if let Err(e) = r {
        return Picked::Failed(e.message());
    }
    if d.dwResultAction != PD_RESULT_PRINT {
        return Picked::Cancelled;
    }
    match name_in(&names) {
        Some(name) if mode.len() * 8 >= size_of::<DEVMODEW>() => Picked::Printer(Box::new(WinPrinter { device: Device { name, mode }, dc: None, file: None })),
        _ => Picked::Failed(String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printer_names_survive_the_trip() {
        let mut b = dev_names("Microsoft Print to PDF");
        b.resize(b.len().next_multiple_of(8), 0);
        let v: Vec<u64> = b.as_chunks().0.iter().map(|c| u64::from_ne_bytes(*c)).collect();
        assert_eq!(name_in(&v).as_deref(), Some("Microsoft Print to PDF"));
    }

    #[test]
    fn paper_and_direction_go_into_the_settings() {
        let mm = |v: f32| crate::print::dmm(v * 10.0);
        let mut m = DEVMODEW::default();
        set_paper(&mut m, (mm(297.0), mm(210.0)));
        let p = unsafe { m.Anonymous1.Anonymous1 };
        assert_eq!((p.dmPaperSize, p.dmOrientation), (9, 2));
        set_paper(&mut m, (mm(100.0), mm(180.0)));
        let p = unsafe { m.Anonymous1.Anonymous1 };
        assert_eq!((p.dmPaperSize, p.dmOrientation, p.dmPaperWidth, p.dmPaperLength), (256, 1, 1000, 1800));
    }
}
