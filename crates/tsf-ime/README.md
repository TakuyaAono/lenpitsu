# tsf-ime

A crate for receiving Windows Japanese input directly from the Text Services Framework (TSF) in an editing canvas that draws its own text.
It handles the following, which IME support based on IMM32 (as in winit) cannot provide.

- **Clause boundaries and attributes** (being typed, converted, focused clause). Underlines can be drawn per clause, as in Word
- **Position of the candidate window in vertical writing**. The text store tells the IME that the text is vertical (`TSATTRID_Text_VerticalWriting`) and returns a rectangle per character
- **Reconversion**. The text store shows committed text to the IME

## Usage

```rust,no_run
use tsf_ime::{Layout, PxRect, TsfIme};

# fn hwnd() -> isize { 0 }
let ime = TsfIme::new(hwnd()).unwrap(); // tie it to the application window (HWND)
ime.focus().unwrap();                     // when the canvas gets focus

// every frame
let text = ime.text();                    // text including the composition string
let composing = ime.composition();        // composition range (UTF-16)
let clauses = ime.clauses();              // range and kind of each clause (draw the focused clause with a thick underline)
// …after drawing, pass the rectangle of each character (physical pixels in client coordinates)
ime.set_layout(Layout { char_rects: vec![], caret: PxRect::default(), editor: PxRect::default() });
ime.set_vertical(true);

// edits by the application itself (input without the IME, deletion, cursor movement)
ime.replace(ime.selection(), "字").unwrap();
```

- The IME writes the composition string directly into this document. The application does not need to receive "preedit" and "commit" events and insert the text itself. An application that keeps the master copy of the text elsewhere copies `TextChanged` from [`TsfIme::take_events`] into its own document
- All positions are in UTF-16 units
- Create it on the UI thread and use it only there. Applications using winit must not enable the IME support of winit (`set_ime_allowed`)
- Windows only. An empty crate on other systems

## Status

A minimal version for the M0 technical validation of Renpitsu (連筆). Checked with Microsoft IME.

The license is MIT. The only dependencies are `windows` and `windows-core` (MIT OR Apache-2.0).
