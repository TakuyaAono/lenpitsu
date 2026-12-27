//! How things are put on and read from the clipboard of Windows. So as not to touch the clipboard of the
//! person using the PC, it runs after moving to a window station of its own (each one has its own clipboard).
#![cfg(windows)]

use postword::app::clip;
use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Mark, MarkKind};
use windows::Win32::System::DataExchange::{CountClipboardFormats, EmptyClipboard, OpenClipboard, CloseClipboard};
use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS, GetProcessWindowStation, SetProcessWindowStation, SetThreadDesktop};
use windows::core::w;

/// Moves to a clipboard of its own.
fn own_station() {
    const ALL: u32 = 0x1000_0000; // GENERIC_ALL
    unsafe {
        let old = GetProcessWindowStation().unwrap();
        let st = CreateWindowStationW(None, 0, ALL, None).expect("ウィンドウステーション");
        assert_ne!(old, st);
        SetProcessWindowStation(st).unwrap();
        let d = CreateDesktopW(w!("lenpitsu-test"), None, None, DESKTOP_CONTROL_FLAGS(0), ALL, None).expect("デスクトップ");
        SetThreadDesktop(d).unwrap();
        assert_eq!(CountClipboardFormats(), 0, "新しいクリップボードは空のはず");
    }
}

#[test]
fn copies_go_through_the_windows_clipboard() {
    own_station();
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let (t, mut marks) = pw_model::read_source("<ruby>漢字<rt>かんじ</rt></ruby>の注<footnote>注の文</footnote>");
    marks.push(Mark::new(MarkKind::Bold, 0..2));
    let a = m.new_block(BlockAttrs::new(BlockKind::Paragraph), &t).with_marks(marks);
    let b = m.new_block(BlockAttrs::new(BlockKind::Heading(1)), "見出し");
    let link = clip::system();
    assert!((link.write)(&egui::Context::default(), "漢字の注\n見出し", &[a.clone(), b.clone()]));
    let plain = || arboard::Clipboard::new().unwrap().get_text().unwrap();
    assert_eq!(plain(), "漢字の注\r\n見出し", "ほかのソフトには字だけが見える");
    let back = (link.read)("漢字の注\r\n見出し").expect("連筆の形がない");
    assert_eq!(back.len(), 2);
    for (x, y) in back.iter().zip([&a, &b]) {
        assert_eq!((x.kind(), x.text(), x.marks()), (y.kind(), y.text(), y.marks()));
    }
    assert!((link.read)("別の字").is_none());

    // For what has no paragraph form (part of a table and so on), only the text is put. What was there before
    // does not remain
    assert!((link.write)(&egui::Context::default(), "字だけ", &[]));
    assert!((link.read)("字だけ").is_none());
    assert_eq!(plain(), "字だけ");

    // After another app has copied something
    assert!((link.write)(&egui::Context::default(), "漢字の注\n見出し", &[a, b]));
    arboard::Clipboard::new().unwrap().set_text("漢字の注\n見出し").unwrap();
    assert!((link.read)("漢字の注\n見出し").is_none(), "字が同じでも、あとから写したほうを使う");
    unsafe {
        OpenClipboard(None).unwrap();
        EmptyClipboard().unwrap();
        CloseClipboard().unwrap();
    }
}
