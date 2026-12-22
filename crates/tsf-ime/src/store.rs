//! The text store for TSF (`ITextStoreACP`), and [`TsfIme`], the interface for the application.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, E_NOTIMPL, E_UNEXPECTED, HWND, POINT, RECT, S_OK, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, FORMATETC, IDataObject};
use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BOOL, VT_I4};
use windows::Win32::UI::Input::Ime::{HIMC, IACE_DEFAULT, ImmAssociateContextEx, ImmGetContext, ImmGetOpenStatus, ImmReleaseContext};
use windows::Win32::UI::TextServices::*;
use windows::core::{BOOL, ComObject, GUID, HRESULT, IUnknown, Interface, PCWSTR, PWSTR, Ref, implement};

use crate::{Clause, ClauseKind, Error, ImeEvent, Layout, PxRect};

impl From<windows::core::Error> for Error {
    fn from(e: windows::core::Error) -> Self {
        Error::Tsf(e.code().0, e.message())
    }
}

/// State shared by the application and the text store.
#[derive(Default)]
struct Shared {
    text: Vec<u16>,
    /// Selection (UTF-16). start <= end.
    sel: (usize, usize),
    composition: Option<Range<usize>>,
    clauses: Vec<Clause>,
    vertical: bool,
    layout: Layout,
    events: Vec<ImeEvent>,
}

impl Shared {
    fn replace(&mut self, start: usize, end: usize, new: &[u16]) {
        self.text.splice(start..end, new.iter().copied());
    }
}

/// The text store passed to TSF. Exchanges with TSF happen only on the same thread (the UI thread).
#[implement(ITextStoreACP, ITfContextOwnerCompositionSink, ITfTextEditSink, ITfMouseTrackerACP)]
struct Store {
    shared: Rc<RefCell<Shared>>,
    hwnd: HWND,
    sink: RefCell<Option<ITextStoreACPSink>>,
    sink_mask: Cell<u32>,
    /// The current lock (TS_LF_READ / TS_LF_READWRITE; 0 is no lock).
    lock: Cell<u32>,
    /// A lock requested asynchronously during a lock.
    pending: Cell<u32>,
    /// Attributes the IME asked for (returned by RetrieveRequestedAttrs).
    requested: RefCell<Vec<GUID>>,
    cat_mgr: ITfCategoryMgr,
    attr_mgr: ITfDisplayAttributeMgr,
    /// Mouse sinks registered by the IME (to pass clicks on the composition string to the IME).
    mouse_sinks: RefCell<Vec<MouseSink>>,
    next_cookie: Cell<u32>,
}

struct MouseSink {
    cookie: u32,
    range: ITfRangeACP,
    sink: ITfMouseSink,
}

const READ: u32 = TS_LF_READ.0;
const READWRITE: u32 = TS_LF_READWRITE.0;

impl Store {
    fn can_read(&self) -> bool {
        self.lock.get() & READ == READ
    }

    fn can_write(&self) -> bool {
        self.lock.get() & READWRITE == READWRITE
    }

    fn sink(&self) -> Option<ITextStoreACPSink> {
        self.sink.borrow().clone()
    }

    fn origin(&self) -> POINT {
        let mut p = POINT { x: 0, y: 0 };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut p);
        }
        p
    }

    fn to_screen(&self, r: PxRect) -> RECT {
        let o = self.origin();
        RECT { left: r.left + o.x, top: r.top + o.y, right: r.right + o.x, bottom: r.bottom + o.y }
    }

    fn push(&self, e: ImeEvent) {
        self.shared.borrow_mut().events.push(e);
    }

    fn attr_value(&self, id: &GUID) -> VARIANT {
        let vertical = self.shared.borrow().vertical;
        if *id == TSATTRID_Text_VerticalWriting {
            variant_bool(vertical)
        } else if *id == TSATTRID_Text_Orientation {
            // Direction of the text (in units of 0.1 degrees, counterclockwise). Vertical writing is 270
            // degrees
            variant_i4(if vertical { 2700 } else { 0 })
        } else {
            VARIANT::default()
        }
    }

    fn request_attrs(&self, count: u32, filter: *const GUID) {
        let wanted = if filter.is_null() || count == 0 {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(filter, count as usize) }
        };
        let supported: Vec<GUID> = wanted
            .iter()
            .copied()
            .filter(|g| *g == TSATTRID_Text_VerticalWriting || *g == TSATTRID_Text_Orientation)
            .collect();
        if !supported.is_empty() {
            let names = supported.iter().map(|g| attr_name(g)).collect();
            self.push(ImeEvent::AttrsRequested(names));
        }
        *self.requested.borrow_mut() = supported;
    }

    /// Reads the current composition range (with several compositions, the range enclosing all of them).
    fn read_composition(&self, ctx: &ITfContext) -> windows::core::Result<Option<Range<usize>>> {
        let comp: ITfContextComposition = ctx.cast()?;
        let views = unsafe { comp.EnumCompositions()? };
        let mut out: Option<Range<usize>> = None;
        loop {
            let mut v = [None];
            let mut fetched = 0;
            unsafe { views.Next(&mut v, &mut fetched)? };
            if fetched == 0 {
                break;
            }
            let Some(view) = v[0].take() else { break };
            let r = range_of(&unsafe { view.GetRange()? })?;
            out = Some(match out {
                Some(o) => o.start.min(r.start)..o.end.max(r.end),
                None => r,
            });
        }
        Ok(out)
    }

    /// Reads the display attributes (clause boundaries) of the composition string.
    fn read_clauses(&self, ctx: &ITfContext, ec: u32) -> windows::core::Result<Vec<Clause>> {
        let mut out = Vec::new();
        unsafe {
            let prop = ctx.GetProperty(&GUID_PROP_ATTRIBUTE)?;
            let mut ranges = None;
            prop.EnumRanges(ec, &mut ranges, None::<&ITfRange>)?;
            let Some(ranges) = ranges else { return Ok(out) };
            loop {
                let mut r = [None];
                let mut fetched = 0;
                ranges.Next(&mut r, &mut fetched)?;
                if fetched == 0 {
                    break;
                }
                let Some(range) = r[0].take() else { break };
                let v = prop.GetValue(ec, &range)?;
                let inner = &v.Anonymous.Anonymous;
                if inner.vt != VT_I4 {
                    continue;
                }
                let atom = inner.Anonymous.lVal as u32;
                let guid = self.cat_mgr.GetGUID(atom)?;
                let mut info = None;
                self.attr_mgr.GetDisplayAttributeInfo(&guid, &mut info, std::ptr::null_mut())?;
                let Some(info) = info else { continue };
                let mut da = TF_DISPLAYATTRIBUTE::default();
                info.GetAttributeInfo(&mut da)?;
                let acp: ITfRangeACP = range.cast()?;
                let (mut start, mut len) = (0, 0);
                acp.GetExtent(&mut start, &mut len)?;
                if len > 0 {
                    out.push(Clause { range: start as usize..(start + len) as usize, kind: clause_kind(da.bAttr) });
                }
            }
        }
        out.sort_by_key(|c| c.range.start);
        Ok(out)
    }
}

fn attr_name(g: &GUID) -> &'static str {
    if *g == TSATTRID_Text_VerticalWriting {
        "VerticalWriting"
    } else if *g == TSATTRID_Text_Orientation {
        "Orientation"
    } else {
        "?"
    }
}

fn clause_kind(a: TF_DA_ATTR_INFO) -> ClauseKind {
    match a {
        TF_ATTR_INPUT => ClauseKind::Input,
        TF_ATTR_TARGET_CONVERTED => ClauseKind::TargetConverted,
        TF_ATTR_CONVERTED => ClauseKind::Converted,
        TF_ATTR_TARGET_NOTCONVERTED => ClauseKind::TargetNotConverted,
        TF_ATTR_INPUT_ERROR => ClauseKind::InputError,
        TF_ATTR_FIXEDCONVERTED => ClauseKind::FixedConverted,
        _ => ClauseKind::Other,
    }
}

fn variant_bool(b: bool) -> VARIANT {
    VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
                vt: VT_BOOL,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: VARIANT_0_0_0 { boolVal: if b { VARIANT_TRUE } else { VARIANT_FALSE } },
            }),
        },
    }
}

fn variant_i4(v: i32) -> VARIANT {
    VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
                vt: VT_I4,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: VARIANT_0_0_0 { lVal: v },
            }),
        },
    }
}

fn range_of(range: &ITfRange) -> windows::core::Result<Range<usize>> {
    let acp: ITfRangeACP = range.cast()?;
    let (mut start, mut len) = (0, 0);
    unsafe { acp.GetExtent(&mut start, &mut len)? };
    Ok(start as usize..(start + len) as usize)
}

fn utf16<'a>(p: &PCWSTR, cch: u32) -> &'a [u16] {
    if p.is_null() || cch == 0 { &[] } else { unsafe { std::slice::from_raw_parts(p.0, cch as usize) } }
}

impl ITextStoreACP_Impl for Store_Impl {
    fn AdviseSink(&self, riid: *const GUID, punk: Ref<IUnknown>, dwmask: u32) -> windows::core::Result<()> {
        if riid.is_null() || unsafe { *riid } != ITextStoreACPSink::IID {
            return Err(E_INVALIDARG.into());
        }
        let unk = punk.ok()?;
        let mut cur = self.sink.borrow_mut();
        if let Some(existing) = cur.as_ref() {
            // For the same sink, only update the kinds of notification. Only one other sink is possible
            if existing.cast::<IUnknown>()? == *unk {
                self.sink_mask.set(dwmask);
                return Ok(());
            }
            return Err(E_FAIL.into());
        }
        *cur = Some(unk.cast()?);
        self.sink_mask.set(dwmask);
        Ok(())
    }

    fn UnadviseSink(&self, _punk: Ref<IUnknown>) -> windows::core::Result<()> {
        *self.sink.borrow_mut() = None;
        self.sink_mask.set(0);
        Ok(())
    }

    fn RequestLock(&self, dwlockflags: u32) -> windows::core::Result<HRESULT> {
        let sink = self.sink().ok_or(windows::core::Error::from(E_UNEXPECTED))?;
        let want = dwlockflags & READWRITE;
        if self.lock.get() != 0 {
            if dwlockflags & TS_LF_SYNC != 0 {
                return Ok(TS_E_SYNCHRONOUS);
            }
            self.pending.set(self.pending.get() | want);
            return Ok(TS_S_ASYNC);
        }
        self.lock.set(want);
        let hr = unsafe { sink.OnLockGranted(TEXT_STORE_LOCK_FLAGS(want)) };
        self.lock.set(0);
        // Grant the asynchronous locks requested during the lock in order
        loop {
            let p = self.pending.replace(0);
            if p == 0 {
                break;
            }
            self.lock.set(p);
            let _ = unsafe { sink.OnLockGranted(TEXT_STORE_LOCK_FLAGS(p)) };
            self.lock.set(0);
        }
        Ok(match hr {
            Ok(()) => S_OK,
            Err(e) => e.code(),
        })
    }

    fn GetStatus(&self) -> windows::core::Result<TS_STATUS> {
        Ok(TS_STATUS { dwDynamicFlags: 0, dwStaticFlags: TS_SS_NOHIDDENTEXT })
    }

    fn QueryInsert(&self, acpteststart: i32, acptestend: i32, _cch: u32, pacpresultstart: *mut i32, pacpresultend: *mut i32) -> windows::core::Result<()> {
        let len = self.shared.borrow().text.len() as i32;
        if acpteststart < 0 || acpteststart > acptestend || acptestend > len {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            if !pacpresultstart.is_null() {
                *pacpresultstart = acpteststart;
            }
            if !pacpresultend.is_null() {
                *pacpresultend = acptestend;
            }
        }
        Ok(())
    }

    fn GetSelection(&self, ulindex: u32, ulcount: u32, pselection: *mut TS_SELECTION_ACP, pcfetched: *mut u32) -> windows::core::Result<()> {
        if !self.can_read() {
            return Err(TS_E_NOLOCK.into());
        }
        if ulindex != 0 && ulindex != TS_DEFAULT_SELECTION {
            return Err(E_INVALIDARG.into());
        }
        let (s, e) = self.shared.borrow().sel;
        unsafe {
            if ulcount == 0 || pselection.is_null() {
                if !pcfetched.is_null() {
                    *pcfetched = 0;
                }
                return Ok(());
            }
            *pselection = TS_SELECTION_ACP {
                acpStart: s as i32,
                acpEnd: e as i32,
                style: TS_SELECTIONSTYLE { ase: TS_AE_END, fInterimChar: false.into() },
            };
            if !pcfetched.is_null() {
                *pcfetched = 1;
            }
        }
        Ok(())
    }

    fn SetSelection(&self, ulcount: u32, pselection: *const TS_SELECTION_ACP) -> windows::core::Result<()> {
        if !self.can_write() {
            return Err(TS_E_NOLOCK.into());
        }
        if ulcount == 0 || pselection.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let sel = unsafe { *pselection };
        let len = self.shared.borrow().text.len() as i32;
        if sel.acpStart < 0 || sel.acpStart > sel.acpEnd || sel.acpEnd > len {
            return Err(TS_E_INVALIDPOS.into());
        }
        let (s, e) = (sel.acpStart as usize, sel.acpEnd as usize);
        self.shared.borrow_mut().sel = (s, e);
        self.push(ImeEvent::SelectionChanged(s..e));
        Ok(())
    }

    fn GetText(
        &self,
        acpstart: i32,
        acpend: i32,
        pchplain: PWSTR,
        cchplainreq: u32,
        pcchplainret: *mut u32,
        prgruninfo: *mut TS_RUNINFO,
        cruninforeq: u32,
        pcruninforet: *mut u32,
        pacpnext: *mut i32,
    ) -> windows::core::Result<()> {
        if !self.can_read() {
            return Err(TS_E_NOLOCK.into());
        }
        let sh = self.shared.borrow();
        let len = sh.text.len() as i32;
        let end = if acpend == -1 { len } else { acpend };
        if acpstart < 0 || acpstart > len || end < acpstart || end > len {
            return Err(TS_E_INVALIDPOS.into());
        }
        let end = end.min(acpstart + cchplainreq as i32);
        let n = (end - acpstart) as usize;
        unsafe {
            if n > 0 && !pchplain.is_null() {
                std::ptr::copy_nonoverlapping(sh.text[acpstart as usize..].as_ptr(), pchplain.0, n);
            }
            if !pcchplainret.is_null() {
                *pcchplainret = n as u32;
            }
            if cruninforeq > 0 && !prgruninfo.is_null() {
                *prgruninfo = TS_RUNINFO { uCount: n as u32, r#type: TS_RT_PLAIN };
                if !pcruninforet.is_null() {
                    *pcruninforet = 1;
                }
            } else if !pcruninforet.is_null() {
                *pcruninforet = 0;
            }
            if !pacpnext.is_null() {
                *pacpnext = end;
            }
        }
        Ok(())
    }

    fn SetText(&self, _dwflags: u32, acpstart: i32, acpend: i32, pchtext: &PCWSTR, cch: u32) -> windows::core::Result<TS_TEXTCHANGE> {
        if !self.can_write() {
            return Err(TS_E_NOLOCK.into());
        }
        let new = utf16(pchtext, cch);
        let mut sh = self.shared.borrow_mut();
        let len = sh.text.len() as i32;
        if acpstart < 0 || acpstart > acpend || acpend > len {
            return Err(TS_E_INVALIDPOS.into());
        }
        let (s, e) = (acpstart as usize, acpend as usize);
        sh.replace(s, e, new);
        let new_end = s + new.len();
        sh.sel = (new_end, new_end);
        sh.events.push(ImeEvent::TextChanged { start: s, old_end: e, new_end, text: String::from_utf16_lossy(new) });
        Ok(TS_TEXTCHANGE { acpStart: s as i32, acpOldEnd: e as i32, acpNewEnd: new_end as i32 })
    }

    fn GetFormattedText(&self, _acpstart: i32, _acpend: i32) -> windows::core::Result<IDataObject> {
        Err(E_NOTIMPL.into())
    }

    fn GetEmbedded(&self, _acppos: i32, _rguidservice: *const GUID, _riid: *const GUID) -> windows::core::Result<IUnknown> {
        Err(E_NOTIMPL.into())
    }

    fn QueryInsertEmbedded(&self, _pguidservice: *const GUID, _pformatetc: *const FORMATETC) -> windows::core::Result<BOOL> {
        Ok(false.into())
    }

    fn InsertEmbedded(&self, _dwflags: u32, _acpstart: i32, _acpend: i32, _pdataobject: Ref<IDataObject>) -> windows::core::Result<TS_TEXTCHANGE> {
        Err(E_NOTIMPL.into())
    }

    fn InsertTextAtSelection(&self, dwflags: u32, pchtext: &PCWSTR, cch: u32, pacpstart: *mut i32, pacpend: *mut i32, pchange: *mut TS_TEXTCHANGE) -> windows::core::Result<()> {
        let (s, e) = self.shared.borrow().sel;
        if dwflags & TS_IAS_QUERYONLY != 0 {
            if !self.can_read() {
                return Err(TS_E_NOLOCK.into());
            }
            unsafe {
                if !pacpstart.is_null() {
                    *pacpstart = s as i32;
                }
                if !pacpend.is_null() {
                    *pacpend = e as i32;
                }
            }
            return Ok(());
        }
        if !self.can_write() {
            return Err(TS_E_NOLOCK.into());
        }
        let new = utf16(pchtext, cch);
        let new_end = s + new.len();
        {
            let mut sh = self.shared.borrow_mut();
            sh.replace(s, e, new);
            sh.sel = (new_end, new_end);
            sh.events.push(ImeEvent::TextChanged { start: s, old_end: e, new_end, text: String::from_utf16_lossy(new) });
        }
        unsafe {
            if !pacpstart.is_null() {
                *pacpstart = s as i32;
            }
            if !pacpend.is_null() {
                *pacpend = new_end as i32;
            }
            if !pchange.is_null() {
                *pchange = TS_TEXTCHANGE { acpStart: s as i32, acpOldEnd: e as i32, acpNewEnd: new_end as i32 };
            }
        }
        Ok(())
    }

    fn InsertEmbeddedAtSelection(&self, _dwflags: u32, _pdataobject: Ref<IDataObject>, _pacpstart: *mut i32, _pacpend: *mut i32, _pchange: *mut TS_TEXTCHANGE) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn RequestSupportedAttrs(&self, _dwflags: u32, cfilterattrs: u32, pafilterattrs: *const GUID) -> windows::core::Result<()> {
        self.request_attrs(cfilterattrs, pafilterattrs);
        Ok(())
    }

    fn RequestAttrsAtPosition(&self, _acppos: i32, cfilterattrs: u32, pafilterattrs: *const GUID, _dwflags: u32) -> windows::core::Result<()> {
        self.request_attrs(cfilterattrs, pafilterattrs);
        Ok(())
    }

    fn RequestAttrsTransitioningAtPosition(&self, _acppos: i32, _cfilterattrs: u32, _pafilterattrs: *const GUID, _dwflags: u32) -> windows::core::Result<()> {
        // The attributes are the same throughout the document, so none change with the position
        self.requested.borrow_mut().clear();
        Ok(())
    }

    fn FindNextAttrTransition(&self, _acpstart: i32, acphalt: i32, _cfilterattrs: u32, _pafilterattrs: *const GUID, _dwflags: u32, pacpnext: *mut i32, pffound: *mut BOOL, plfoundoffset: *mut i32) -> windows::core::Result<()> {
        unsafe {
            if !pacpnext.is_null() {
                *pacpnext = acphalt;
            }
            if !pffound.is_null() {
                *pffound = false.into();
            }
            if !plfoundoffset.is_null() {
                *plfoundoffset = 0;
            }
        }
        Ok(())
    }

    fn RetrieveRequestedAttrs(&self, ulcount: u32, paattrvals: *mut TS_ATTRVAL, pcfetched: *mut u32) -> windows::core::Result<()> {
        let mut req = self.requested.borrow_mut();
        let n = (ulcount as usize).min(req.len());
        let taken: Vec<GUID> = req.drain(..n).collect();
        drop(req);
        unsafe {
            for (i, id) in taken.iter().enumerate() {
                paattrvals.add(i).write(TS_ATTRVAL { idAttr: *id, dwOverlapId: 0, varValue: self.attr_value(id) });
            }
            if !pcfetched.is_null() {
                *pcfetched = n as u32;
            }
        }
        Ok(())
    }

    fn GetEndACP(&self) -> windows::core::Result<i32> {
        if !self.can_read() {
            return Err(TS_E_NOLOCK.into());
        }
        Ok(self.shared.borrow().text.len() as i32)
    }

    fn GetActiveView(&self) -> windows::core::Result<u32> {
        Ok(1)
    }

    fn GetACPFromPoint(&self, _vcview: u32, ptscreen: *const POINT, _dwflags: u32) -> windows::core::Result<i32> {
        if !self.can_read() {
            return Err(TS_E_NOLOCK.into());
        }
        if ptscreen.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let p = unsafe { *ptscreen };
        let o = self.origin();
        Ok(self.shared.borrow().layout.position_at(p.x - o.x, p.y - o.y) as i32)
    }

    fn GetTextExt(&self, _vcview: u32, acpstart: i32, acpend: i32, prc: *mut RECT, pfclipped: *mut BOOL) -> windows::core::Result<()> {
        if !self.can_read() {
            return Err(TS_E_NOLOCK.into());
        }
        if acpstart < 0 || acpend < acpstart {
            return Err(TS_E_INVALIDPOS.into());
        }
        let r = self.shared.borrow().layout.range_rect(acpstart as usize, acpend as usize);
        let Some(r) = r else { return Err(TS_E_NOLAYOUT.into()) };
        unsafe {
            if !prc.is_null() {
                *prc = self.to_screen(r);
            }
            if !pfclipped.is_null() {
                *pfclipped = false.into();
            }
        }
        Ok(())
    }

    fn GetScreenExt(&self, _vcview: u32) -> windows::core::Result<RECT> {
        let r = self.shared.borrow().layout.editor;
        Ok(self.to_screen(r))
    }

    fn GetWnd(&self, _vcview: u32) -> windows::core::Result<HWND> {
        Ok(self.hwnd)
    }
}

impl ITfContextOwnerCompositionSink_Impl for Store_Impl {
    fn OnStartComposition(&self, _pcomposition: Ref<ITfCompositionView>) -> windows::core::Result<BOOL> {
        self.push(ImeEvent::CompositionStarted);
        Ok(true.into())
    }

    fn OnUpdateComposition(&self, _pcomposition: Ref<ITfCompositionView>, prangenew: Ref<ITfRange>) -> windows::core::Result<()> {
        if let Ok(range) = prangenew.ok() {
            let r = range_of(range)?;
            let mut sh = self.shared.borrow_mut();
            sh.composition = Some(r.clone());
            sh.events.push(ImeEvent::CompositionUpdated(r));
        }
        Ok(())
    }

    fn OnEndComposition(&self, _pcomposition: Ref<ITfCompositionView>) -> windows::core::Result<()> {
        let mut sh = self.shared.borrow_mut();
        sh.composition = None;
        sh.clauses.clear();
        sh.events.push(ImeEvent::CompositionEnded);
        Ok(())
    }
}

impl ITfMouseTrackerACP_Impl for Store_Impl {
    fn AdviseMouseSink(&self, range: Ref<ITfRangeACP>, psink: Ref<ITfMouseSink>) -> windows::core::Result<u32> {
        let range = range.ok()?.clone();
        let sink = psink.ok()?.clone();
        let cookie = self.next_cookie.get().wrapping_add(1).max(1);
        self.next_cookie.set(cookie);
        self.mouse_sinks.borrow_mut().push(MouseSink { cookie, range, sink });
        self.push(ImeEvent::MouseSinks(self.mouse_sinks.borrow().len()));
        Ok(cookie)
    }

    fn UnadviseMouseSink(&self, dwcookie: u32) -> windows::core::Result<()> {
        self.mouse_sinks.borrow_mut().retain(|m| m.cookie != dwcookie);
        self.push(ImeEvent::MouseSinks(self.mouse_sinks.borrow().len()));
        Ok(())
    }
}

impl ITfTextEditSink_Impl for Store_Impl {
    fn OnEndEdit(&self, pic: Ref<ITfContext>, ecreadonly: u32, _peditrecord: Ref<ITfEditRecord>) -> windows::core::Result<()> {
        let ctx = pic.ok()?;
        let clauses = self.read_clauses(ctx, ecreadonly).unwrap_or_default();
        // OnUpdateComposition may not be called (Microsoft IME). Read the composition range again on every
        // edit
        let comp = self.read_composition(ctx).ok().flatten();
        let mut sh = self.shared.borrow_mut();
        if comp != sh.composition {
            sh.composition = comp.clone();
            if let Some(r) = comp {
                sh.events.push(ImeEvent::CompositionUpdated(r));
            }
        }
        if sh.clauses != clauses {
            sh.clauses = clauses.clone();
            sh.events.push(ImeEvent::ClausesChanged(clauses));
        }
        Ok(())
    }
}

/// One TSF document (= one canvas). Create it on the UI thread and use it only there.
///
/// ```no_run
/// # fn hwnd() -> isize { 0 }
/// let ime = tsf_ime::TsfIme::new(hwnd()).unwrap();
/// ime.focus().unwrap();
/// // every frame: draw ime.text(), ime.composition() and ime.clauses(), and pass the character rectangles with ime.set_layout(...)
/// ```
pub struct TsfIme {
    shared: Rc<RefCell<Shared>>,
    store: ComObject<Store>,
    thread_mgr: ITfThreadMgr,
    doc_mgr: ITfDocumentMgr,
    source: ITfSource,
    edit_cookie: u32,
    hwnd: HWND,
    #[cfg(feature = "testing")]
    client_id: u32,
    /// The document of the window before this one was tied to it (the default document that passes IMM input
    /// through TSF). [`TsfIme::blur`] returns the focus to it.
    prev_doc: RefCell<Option<ITfDocumentMgr>>,
    /// A document that takes no IME input. The focus is kept here while there is no text box
    /// ([`TsfIme::disable`]).
    off_doc: ITfDocumentMgr,
}

/// Creates a document that takes no IME input. Contains an empty context marked as not using the keyboard
/// (without a place for the focus, Windows returns it to the default IMM document, and a composition starts
/// there).
fn disabled_doc(thread_mgr: &ITfThreadMgr, client_id: u32) -> windows::core::Result<ITfDocumentMgr> {
    unsafe {
        let doc = thread_mgr.CreateDocumentMgr()?;
        let mut ctx = None;
        let mut ec = 0;
        doc.CreateContext(client_id, 0, None, &mut ctx, &mut ec)?;
        let ctx = ctx.ok_or(windows::core::Error::from(E_UNEXPECTED))?;
        let mgr: ITfCompartmentMgr = ctx.cast()?;
        for id in [GUID_COMPARTMENT_KEYBOARD_DISABLED, GUID_COMPARTMENT_EMPTYCONTEXT] {
            mgr.GetCompartment(&id)?.SetValue(client_id, &variant_i4(1))?;
        }
        doc.Push(&ctx)?;
        Ok(doc)
    }
}

impl TsfIme {
    /// Creates a TSF document for a window (an `HWND` value). After calling [`TsfIme::focus`], IME input goes
    /// into this document.
    pub fn new(hwnd: isize) -> Result<Self, Error> {
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        unsafe {
            // If already initialized as STA, it only returns S_FALSE
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let thread_mgr: ITfThreadMgr = CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER)?;
            let client_id = thread_mgr.Activate()?;
            let cat_mgr: ITfCategoryMgr = CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)?;
            let attr_mgr: ITfDisplayAttributeMgr = CoCreateInstance(&CLSID_TF_DisplayAttributeMgr, None, CLSCTX_INPROC_SERVER)?;
            let shared = Rc::new(RefCell::new(Shared::default()));
            let store = ComObject::new(Store {
                shared: shared.clone(),
                hwnd,
                sink: RefCell::new(None),
                sink_mask: Cell::new(0),
                lock: Cell::new(0),
                pending: Cell::new(0),
                requested: RefCell::new(Vec::new()),
                cat_mgr,
                attr_mgr,
                mouse_sinks: RefCell::new(Vec::new()),
                next_cookie: Cell::new(0),
            });
            let doc_mgr = thread_mgr.CreateDocumentMgr()?;
            let unk: IUnknown = store.to_interface();
            let mut ctx = None;
            let mut ec = 0;
            doc_mgr.CreateContext(client_id, 0, &unk, &mut ctx, &mut ec)?;
            let context = ctx.ok_or(Error::Tsf(E_UNEXPECTED.0, "CreateContext が文脈を返さない".into()))?;
            doc_mgr.Push(&context)?;
            let source: ITfSource = context.cast()?;
            let edit_sink: ITfTextEditSink = store.to_interface();
            let edit_cookie = source.AdviseSink(&ITfTextEditSink::IID, &edit_sink)?;
            // Do not tie it to the window (AssociateFocus is not used). If tied, the default document for
            // other text boxes in the same window (which passes IMM input through TSF) is not created, and
            // the IME does not work there. Instead, focus / ensure_focus moves the focus to this document
            // only while the canvas has focus
            let prev_doc = RefCell::new(None);
            let off_doc = disabled_doc(&thread_mgr, client_id)?;
            // winit detaches the IMM input context when the IME is set not to be used. Restore the default
            // context
            let _ = ImmAssociateContextEx(hwnd, HIMC::default(), IACE_DEFAULT);
            Ok(Self {
                shared, store, thread_mgr, doc_mgr, source,
                edit_cookie,
                hwnd,
                #[cfg(feature = "testing")]
                client_id,
                prev_doc,
                off_doc,
            })
        }
    }

    /// Moves the TSF focus to this document (call it when the canvas gets focus).
    pub fn focus(&self) -> Result<(), Error> {
        unsafe {
            if let Ok(cur) = self.thread_mgr.GetFocus()
                && cur != self.doc_mgr
                && cur != self.off_doc
            {
                *self.prev_doc.borrow_mut() = Some(cur);
            }
            self.thread_mgr.SetFocus(&self.doc_mgr)?;
            // Restore the input context detached by disable
            let _ = ImmAssociateContextEx(self.hwnd, HIMC::default(), IACE_DEFAULT);
        }
        Ok(())
    }

    /// Moves the TSF focus to this document if it is not there. Call it every frame while the canvas has
    /// focus and the window is active (when the user switches windows and comes back, Windows moves the focus
    /// to the default document).
    pub fn ensure_focus(&self) -> Result<(), Error> {
        let ok = unsafe { self.thread_mgr.GetFocus() }.is_ok_and(|d| d == self.doc_mgr);
        if ok { Ok(()) } else { self.focus() }
    }

    /// Commits the composition if there is one (leaving the composition string in the text as it is). Does
    /// nothing otherwise. Call it when another place on the canvas is clicked, and so on.
    pub fn complete_composition(&self) -> Result<(), Error> {
        if self.shared.borrow().composition.is_none() {
            return Ok(());
        }
        unsafe {
            let ctx = self.doc_mgr.GetTop()?;
            let svc: ITfContextOwnerCompositionServices = ctx.cast()?;
            svc.TerminateComposition(None)?;
        }
        Ok(())
    }

    /// Removes the tie between the window and this document (call it when the focus moved to another text box
    /// in the same window). While removed, IME input arrives by the conventional route (IMM, IME events of
    /// winit). [`TsfIme::focus`] restores it.
    pub fn blur(&self) {
        unsafe {
            // Return to the document that had the focus before focus (the default document that passes IMM
            // input)
            match self.prev_doc.borrow().as_ref() {
                Some(d) => {
                    let _ = self.thread_mgr.SetFocus(d);
                }
                // There is nowhere to return to (the window has not become active yet). If it stayed in this
                // document, characters for another box would come in here, so move to the document that takes
                // no input. Once active, Windows moves it to the default document
                None => {
                    let _ = self.thread_mgr.SetFocus(&self.off_doc);
                }
            }
            let _ = ImmAssociateContextEx(self.hwnd, HIMC::default(), IACE_DEFAULT);
        }
    }

    /// Accepts no IME input anywhere (such as while a window with only buttons is open). Call it every frame
    /// while the window is active. Restored with [`TsfIme::focus`] (to this document) or [`TsfIme::blur`] (to
    /// another text box).
    pub fn disable(&self) -> Result<(), Error> {
        unsafe {
            let cur = self.thread_mgr.GetFocus().ok();
            if cur.as_ref() == Some(&self.off_doc) {
                return Ok(());
            }
            if let Some(cur) = cur
                && cur != self.doc_mgr
            {
                *self.prev_doc.borrow_mut() = Some(cur);
            }
            self.thread_mgr.SetFocus(&self.off_doc)?;
            // Do not accept it by the IMM route either
            let _ = ImmAssociateContextEx(self.hwnd, HIMC::default(), 0);
        }
        Ok(())
    }

    /// Whether IME input is accepted nowhere ([`TsfIme::disable`]).
    pub fn is_disabled(&self) -> bool {
        unsafe { self.thread_mgr.GetFocus() }.is_ok_and(|d| d == self.off_doc)
    }

    /// Whether the TSF focus is on this document.
    pub fn has_focus(&self) -> bool {
        unsafe { self.thread_mgr.GetFocus() }.is_ok_and(|d| d == self.doc_mgr)
    }

    /// Passes a mouse operation on the composition string to the IME. `index` is the position of the
    /// character under the pointer (UTF-16), `quarter` is which of the 4 parts of that character from the
    /// left (0 to 3), and `pressed` is whether the left button is down. True if the IME took and handled it
    /// (if false, the application handles it, for example by committing the composition). Always false if the
    /// IME has registered no mouse sink.
    pub fn mouse_event(&self, index: usize, quarter: u32, pressed: bool) -> bool {
        let sinks: Vec<(ITfRangeACP, ITfMouseSink)> = self
            .store
            .mouse_sinks
            .borrow()
            .iter()
            .map(|m| (m.range.clone(), m.sink.clone()))
            .collect();
        let quarter = quarter.min(3);
        for (range, sink) in sinks {
            let (mut start, mut len) = (0i32, 0i32);
            if unsafe { range.GetExtent(&mut start, &mut len) }.is_err() || start < 0 || len < 0 {
                continue;
            }
            let (start, len) = (start as usize, len as usize);
            if index < start || index >= start + len {
                continue;
            }
            let (edge, quadrant) = crate::mouse_edge(index - start, quarter);
            let status = if pressed { 0x0001 } else { 0 }; // MK_LBUTTON
            if let Ok(eaten) = unsafe { sink.OnMouseEvent(edge, quadrant, status) } {
                return eaten.as_bool();
            }
        }
        false
    }

    /// Whether the IME has registered a mouse sink.
    pub fn tracks_mouse(&self) -> bool {
        !self.store.mouse_sinks.borrow().is_empty()
    }

    /// For investigation: returns where the TSF focus is and the state of the IMM input context as a string.
    pub fn debug_state(&self) -> String {
        unsafe {
            let focus = match self.thread_mgr.GetFocus() {
                Ok(d) if d == self.doc_mgr => "この文書",
                Ok(d) if d == self.off_doc => "受けない文書",
                Ok(d) if self.prev_doc.borrow().as_ref() == Some(&d) => "前の文書",
                Ok(_) => "別の文書",
                Err(_) => "なし",
            };
            let prev = if self.prev_doc.borrow().is_some() { "あり" } else { "なし" };
            let himc = ImmGetContext(self.hwnd);
            let imm = if himc.is_invalid() {
                "入力文脈なし".to_string()
            } else {
                let open = ImmGetOpenStatus(himc).as_bool();
                let _ = ImmReleaseContext(self.hwnd, himc);
                format!("入力文脈あり（IME {}）", if open { "オン" } else { "オフ" })
            };
            format!("TSF のフォーカス: {focus}、前の文書: {prev}、IMM: {imm}")
        }
    }

    /// Text (including the composition string).
    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.shared.borrow().text)
    }

    /// Text (UTF-16).
    pub fn text_utf16(&self) -> Vec<u16> {
        self.shared.borrow().text.clone()
    }

    /// Selection (UTF-16). If empty, the caret position.
    pub fn selection(&self) -> Range<usize> {
        let (s, e) = self.shared.borrow().sel;
        s..e
    }

    /// The composition range (UTF-16). `None` if nothing is being composed.
    pub fn composition(&self) -> Option<Range<usize>> {
        self.shared.borrow().composition.clone()
    }

    /// Clauses of the composition (range and kind).
    pub fn clauses(&self) -> Vec<Clause> {
        self.shared.borrow().clauses.clone()
    }

    /// Events that arrived since the last call.
    pub fn take_events(&self) -> Vec<ImeEvent> {
        std::mem::take(&mut self.shared.borrow_mut().events)
    }

    fn notify<F: FnOnce(&ITextStoreACPSink) -> windows::core::Result<()>>(&self, mask: u32, f: F) {
        if self.store.lock.get() != 0 || self.store.sink_mask.get() & mask == 0 {
            return;
        }
        if let Some(sink) = self.store.sink() {
            let _ = f(&sink);
        }
    }

    /// Whether the writing is vertical. The IME uses it to place the candidate window and so on.
    pub fn set_vertical(&self, vertical: bool) {
        let len = {
            let mut sh = self.shared.borrow_mut();
            if sh.vertical == vertical {
                return;
            }
            sh.vertical = vertical;
            sh.text.len() as i32
        };
        self.notify(TS_AS_ATTR_CHANGE, |s| unsafe {
            s.OnAttrsChange(0, len, &[TSATTRID_Text_VerticalWriting, TSATTRID_Text_Orientation])
        });
        self.notify(TS_AS_LAYOUT_CHANGE, |s| unsafe { s.OnLayoutChange(TS_LC_CHANGE, 1) });
    }

    /// Passes the layout of characters (may be called at every drawing; the IME is told only when it
    /// changed).
    pub fn set_layout(&self, layout: Layout) {
        {
            let mut sh = self.shared.borrow_mut();
            if sh.layout == layout {
                return;
            }
            sh.layout = layout;
        }
        self.notify(TS_AS_LAYOUT_CHANGE, |s| unsafe { s.OnLayoutChange(TS_LC_CHANGE, 1) });
    }

    /// An edit by the application itself: replaces `range` (UTF-16) with `text` and puts the caret after the
    /// inserted string. Not possible during a composition ([`Error::Busy`]).
    pub fn replace(&self, range: Range<usize>, text: &str) -> Result<(), Error> {
        if self.store.lock.get() != 0 || self.shared.borrow().composition.is_some() {
            return Err(Error::Busy);
        }
        let new: Vec<u16> = text.encode_utf16().collect();
        let change = {
            let mut sh = self.shared.borrow_mut();
            if range.start > range.end || range.end > sh.text.len() {
                return Err(Error::InvalidRange);
            }
            sh.replace(range.start, range.end, &new);
            let new_end = range.start + new.len();
            sh.sel = (new_end, new_end);
            TS_TEXTCHANGE { acpStart: range.start as i32, acpOldEnd: range.end as i32, acpNewEnd: new_end as i32 }
        };
        self.notify(TS_AS_TEXT_CHANGE, |s| unsafe { s.OnTextChange(TS_ST_NONE, &change) });
        self.notify(TS_AS_SEL_CHANGE, |s| unsafe { s.OnSelectionChange() });
        Ok(())
    }

    /// A change of the selection by the application itself (moving the caret and so on).
    pub fn set_selection(&self, range: Range<usize>) -> Result<(), Error> {
        if self.store.lock.get() != 0 {
            return Err(Error::Busy);
        }
        {
            let mut sh = self.shared.borrow_mut();
            if range.start > range.end || range.end > sh.text.len() {
                return Err(Error::InvalidRange);
            }
            if sh.sel == (range.start, range.end) {
                return Ok(());
            }
            sh.sel = (range.start, range.end);
        }
        self.notify(TS_AS_SEL_CHANGE, |s| unsafe { s.OnSelectionChange() });
        Ok(())
    }
}

/// For tests: starts a composition and inserts characters in place of a real IME.
#[cfg(feature = "testing")]
pub mod testing {
    use super::*;

    /// Creates a stand-in for the default document (normally created by Windows for IMM input) and puts the
    /// focus on it.
    pub fn focus_default_document() -> Result<(), Error> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let mgr: ITfThreadMgr = CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER)?;
            mgr.Activate()?;
            let doc = mgr.CreateDocumentMgr()?;
            mgr.SetFocus(&doc)?;
            // Letting go of it loses the focus too, so keep it during the test
            std::mem::forget((mgr, doc));
        }
        Ok(())
    }

    /// Creates a window that is not shown and returns its handle value.
    pub fn hidden_window() -> isize {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WINDOW_EX_STYLE, WS_OVERLAPPED};
        let class = windows::core::w!("STATIC");
        let w = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), class, None, WS_OVERLAPPED, 0, 0, 100, 100, None, None, None, None) };
        w.expect("ウィンドウ").0 as isize
    }

    #[implement(ITfCompositionSink)]
    struct Ended;

    impl ITfCompositionSink_Impl for Ended_Impl {
        fn OnCompositionTerminated(&self, _ec: u32, _c: Ref<ITfComposition>) -> windows::core::Result<()> {
            Ok(())
        }
    }

    #[implement(ITfEditSession)]
    struct Compose {
        ctx: ITfContext,
        text: Vec<u16>,
        /// Keeps the composition alive (letting go of it ends it).
        keep: Rc<RefCell<Option<ITfComposition>>>,
    }

    impl ITfEditSession_Impl for Compose_Impl {
        fn DoEditSession(&self, ec: u32) -> windows::core::Result<()> {
            unsafe {
                let at: ITfInsertAtSelection = self.ctx.cast()?;
                let range = at.InsertTextAtSelection(ec, TF_IAS_QUERYONLY, &self.text)?;
                let comp: ITfContextComposition = self.ctx.cast()?;
                let c = comp.StartComposition(ec, &range, &ITfCompositionSink::from(Ended))?;
                let r = c.GetRange()?;
                r.SetText(ec, 0, &self.text)?;
                r.Collapse(ec, TF_ANCHOR_END)?;
                let sel = TF_SELECTION {
                    range: std::mem::ManuallyDrop::new(Some(r)),
                    style: TF_SELECTIONSTYLE { ase: TF_AE_END, fInterimChar: false.into() },
                };
                let sels = [sel];
                let done = self.ctx.SetSelection(ec, &sels);
                let [sel] = sels;
                drop(std::mem::ManuallyDrop::into_inner(sel.range));
                done?;
                *self.keep.borrow_mut() = Some(c);
            }
            Ok(())
        }
    }

    /// The composition string. Letting go of it ends the composition.
    pub struct Composing(#[allow(dead_code)] Rc<RefCell<Option<ITfComposition>>>);

    impl TsfIme {
        /// Starts a composition at the caret position, with `text` being composed.
        pub fn compose_for_test(&self, text: &str) -> Result<Composing, Error> {
            let keep = Rc::new(RefCell::new(None));
            unsafe {
                let ctx = self.doc_mgr.GetTop()?;
                let s: ITfEditSession =
                    Compose { ctx: ctx.clone(), text: text.encode_utf16().collect(), keep: keep.clone() }.into();
                let hr = ctx.RequestEditSession(self.client_id, &s, TF_ES_SYNC | TF_ES_READWRITE)?;
                hr.ok()?;
            }
            Ok(Composing(keep))
        }
    }
}

impl Drop for TsfIme {
    fn drop(&mut self) {
        unsafe {
            let _ = self.source.UnadviseSink(self.edit_cookie);
            self.store.mouse_sinks.borrow_mut().clear();
            if let Some(d) = self.prev_doc.borrow().as_ref() {
                let _ = self.thread_mgr.SetFocus(d);
            }
            let _ = self.doc_mgr.Pop(TF_POPF_ALL);
            let _ = self.off_doc.Pop(TF_POPF_ALL);
            let _ = self.thread_mgr.Deactivate();
        }
    }
}
