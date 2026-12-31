//! Connects Japanese input (TSF of Windows, `tsf-ime`) with the canvas.
//!
//! The TSF document holds only the text of the block (paragraph) with the caret. The authoritative document
//! is in pw-model; text committed by the IME is turned into a diff and inserted as a transaction (so it is
//! part of undo and the operation log). The text being composed does not go into the document; the canvas
//! shows the TSF string as it is.
//!
//! Usage: every frame, call [`ImeBridge::before`] before drawing the canvas and [`ImeBridge::after`] after
//! drawing it.

use std::ops::Range;

use egui::Rect;
use pw_model::{BlockId, Position, Selection, Session, text};
use tsf_ime::{Layout, PxRect, TsfIme};

use crate::canvas::{Canvas, Composition};
use crate::edit;

/// Turns a UTF-16 position into a grapheme position (inside a grapheme, the position after it).
pub fn utf16_to_grapheme(s: &str, u: usize) -> usize {
    let mut n = 0;
    for (b, c) in s.char_indices() {
        if n >= u {
            return text::grapheme_index(s, b);
        }
        n += c.len_utf16();
    }
    text::grapheme_len(s)
}

/// Turns a grapheme position into a UTF-16 position.
pub fn grapheme_to_utf16(s: &str, g: usize) -> usize {
    let b = text::byte_offset(s, g).unwrap_or(s.len());
    s[..b].encode_utf16().count()
}

fn g_range(s: &str, r: Range<usize>) -> Range<usize> {
    utf16_to_grapheme(s, r.start)..utf16_to_grapheme(s, r.end)
}

/// Where IME input goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    /// The canvas.
    Canvas,
    /// Another input box (`TextEdit` of egui; arrives as IME events of winit).
    Other,
    /// There is no input box anywhere.
    Off,
}

/// Connects TSF and the canvas.
pub struct ImeBridge {
    tsf: TsfIme,
    /// The block that is in the TSF document.
    block: Option<BlockId>,
    /// The text last put into the TSF document.
    pushed: String,
    target: Target,
    /// Converting existing characters again (the range being converted contains characters that were already
    /// there).
    again: bool,
    /// Notifications from the IME in this frame (for investigation).
    recent: Vec<tsf_ime::ImeEvent>,
    /// Mouse operations passed to the IME in this frame (character position in UTF-16, quarter of the
    /// character, whether pressed, whether the IME took it).
    recent_mouse: Vec<(usize, u32, bool, bool)>,
}

impl ImeBridge {
    /// Attaches to a window (the value of `HWND`).
    pub fn new(hwnd: isize) -> Result<Self, tsf_ime::Error> {
        let tsf = TsfIme::new(hwnd)?;
        Ok(Self {
            tsf,
            block: None,
            pushed: String::new(),
            target: Target::Other,
            again: false,
            recent: Vec::new(),
            recent_mouse: Vec::new(),
        })
    }

    /// Mouse operations passed to the IME in this frame (for investigation).
    pub fn recent_mouse(&self) -> &[(usize, u32, bool, bool)] {
        &self.recent_mouse
    }

    /// Notifications from the IME in this frame (for investigation).
    pub fn recent_events(&self) -> &[tsf_ime::ImeEvent] {
        &self.recent
    }

    /// State for investigation ([`TsfIme::debug_state`]).
    pub fn debug_state(&self) -> String {
        self.tsf.debug_state()
    }

    /// The TSF document (for investigation and tests).
    pub fn tsf(&self) -> &TsfIme {
        &self.tsf
    }

    /// Whether it is composing.
    pub fn is_composing(&self) -> bool {
        self.tsf.composition().is_some()
    }

    /// If composing, commits now and puts the text into the document (when a shortcut is pressed while
    /// composing and so on). True if the document changed.
    pub fn commit_now(&mut self, canvas: &mut Canvas, session: &mut Session, now_ms: u64) -> bool {
        if !self.is_composing() {
            return false;
        }
        let _ = self.tsf.complete_composition();
        self.before(canvas, session, now_ms)
    }

    /// Call before drawing the canvas. Puts text committed by the IME into the document and passes the
    /// composition to the canvas for display. True if the document changed.
    pub fn before(&mut self, canvas: &mut Canvas, session: &mut Session, now_ms: u64) -> bool {
        self.recent = self.tsf.take_events();
        let t = self.tsf.text();
        self.recent_mouse.clear();
        for m in std::mem::take(&mut canvas.ime_mouse) {
            let index = grapheme_to_utf16(&t, m.grapheme);
            let eaten = self.tsf.mouse_event(index, m.quarter, m.pressed);
            self.recent_mouse.push((index, m.quarter, m.pressed, eaten));
            if m.pressed && !eaten {
                canvas.commit_requested = true;
            }
        }
        if std::mem::take(&mut canvas.commit_requested) {
            let _ = self.tsf.complete_composition();
        }
        let Some(block) = self.block.clone() else {
            canvas.composition = Composition::default();
            return false;
        };
        if session.doc().block(&block).is_none() {
            self.block = None;
            canvas.composition = Composition::default();
            return false;
        }
        let t = self.tsf.text();
        if let Some(c) = self.tsf.composition() {
            let sel = self.tsf.selection();
            self.again = t.encode_utf16().count() < self.pushed.encode_utf16().count() + c.len();
            canvas.set_composition(Composition {
                block: Some(block),
                range: g_range(&t, c),
                clauses: self
                    .tsf
                    .clauses()
                    .into_iter()
                    .map(|cl| (g_range(&t, cl.range), cl.kind.is_target()))
                    .collect(),
                caret: utf16_to_grapheme(&t, sel.end),
                text: t,
            });
            return false;
        }
        canvas.composition = Composition::default();
        let again = std::mem::take(&mut self.again);
        if t == self.pushed {
            return false;
        }
        // The IME rewrote the text (committed)
        let marks = canvas.typing_marks(session.doc());
        let before = canvas.selection().clone();
        let doc_text = session.doc().block(&block).map(|b| b.text().to_string()).unwrap_or_default();
        // If it was typed over a selection across paragraphs, or if the text changed during the conversion,
        // only the typed text goes in If a picture or the table of contents was selected, it goes into the
        // paragraph below (`edit::insert_text`)
        let on_picture = session.doc().block(&block).is_some_and(|b| b.is_whole());
        if before.anchor.block != before.focus.block || doc_text != self.pushed || on_picture {
            let (at, typed) = typed_part(&self.pushed, &t);
            self.block = None;
            let sel = if before.anchor.block != before.focus.block {
                before
            } else {
                Selection::caret(Position::new(block, at.min(text::grapheme_len(&doc_text))))
            };
            if typed.is_empty() {
                return false;
            }
            let r = if again {
                edit::insert_text(session, &sel, &typed, &marks, now_ms)
            } else {
                canvas.type_text(session, &sel, &typed, &marks, now_ms)
            };
            return match r {
                Ok(s) => {
                    canvas.after_external_edit(s);
                    true
                }
                Err(_) => false,
            };
        }
        // Overwrite replaces as many characters after as were committed. Characters chosen again
        // (reconversion) and selected characters are only replaced themselves
        if canvas.overwrite() && !again && before.is_caret()
            && let Some(typed) = typed_at(&self.pushed, &t, before.focus.offset)
        {
            // The text of TSF is matched to the document in the next `after`
            self.block = None;
            return match canvas.type_text(session, &before, &typed, &marks, now_ms) {
                Ok(s) => {
                    canvas.after_external_edit(s);
                    true
                }
                Err(_) => false,
            };
        }
        let caret = utf16_to_grapheme(&t, self.tsf.selection().end);
        let b2 = block.clone();
        let r = edit::sync_block_text(
            session,
            &block,
            &t,
            &marks,
            &before,
            move |_| Selection::caret(Position::new(b2, caret)),
            now_ms,
        );
        self.pushed = t;
        match r {
            Ok(Some(sel)) => {
                canvas.after_external_edit(sel);
                true
            }
            Ok(None) => false,
            Err(_) => {
                // It could not be inserted (only combining characters and so on). Set the TSF side back to
                // the document
                self.block = None;
                false
            }
        }
    }

    /// Call after drawing the canvas. Tells TSF about document changes and the caret, and passes the
    /// character rectangles. Call it after drawing the other windows too. `window_focused` is whether the
    /// window is active (`InputState::focused` of egui), `text_field` whether an input box other than the
    /// canvas has the focus.
    ///
    /// If it returns true, committed text is not in the document yet. Draw one more frame
    /// ([`ImeBridge::before`] inserts it).
    #[must_use]
    pub fn after(
        &mut self,
        canvas: &Canvas,
        session: &Session,
        ppp: f32,
        window_focused: bool,
        text_field: bool,
    ) -> bool {
        let target = if canvas.is_focused() {
            Target::Canvas
        } else if text_field {
            Target::Other
        } else {
            Target::Off
        };
        let changed = target != self.target;
        if changed && self.target == Target::Canvas {
            // Commit the text being composed before detaching (when the ribbon is pressed, a window is opened
            // and so on)
            let _ = self.tsf.complete_composition();
        }
        self.target = target;
        // On switching away from the window and back, Windows moves the focus to the default document. Check
        // every frame
        match target {
            Target::Canvas if changed || window_focused => {
                let _ = self.tsf.ensure_focus();
            }
            Target::Off if changed || window_focused => {
                let _ = self.tsf.disable();
            }
            Target::Other if changed => self.tsf.blur(),
            _ => {}
        }
        let doc = session.doc();
        let composing = self.is_composing();
        // The committed text goes into the document in the next before. Until then, leave the text and caret
        // of TSF alone (passing the old caret of the document would go back to before the committed text, and
        // the characters that follow would go in front of it)
        if !composing && self.block.is_some() && self.tsf.text() != self.pushed {
            return true;
        }
        let sel = canvas.selection();
        let caret_block = sel.focus.block.clone();
        if !composing {
            let Some(b) = doc.block(&caret_block) else {
                return false;
            };
            if self.block.as_ref() != Some(&caret_block) || self.pushed != b.text() {
                let len = self.tsf.text_utf16().len();
                if self.tsf.replace(0..len, b.text()).is_ok() {
                    self.pushed = b.text().to_string();
                    self.block = Some(caret_block.clone());
                }
            }
            let t = b.text();
            let focus = grapheme_to_utf16(t, sel.focus.offset);
            let anchor = if sel.anchor.block == caret_block {
                grapheme_to_utf16(t, sel.anchor.offset)
            } else {
                focus
            };
            let _ = self
                .tsf
                .set_selection(anchor.min(focus)..anchor.max(focus));
        }
        // Character rectangles (in UTF-16 units)
        let Some(block) = self.block.clone() else {
            return false;
        };
        let shown = if composing {
            self.tsf.text()
        } else {
            doc.block(&block).map(|b| b.text().to_string()).unwrap_or_default()
        };
        let rects = canvas.char_rects(doc, &block);
        let px = |r: Rect| {
            PxRect::new(
                (r.left() * ppp).round() as i32,
                (r.top() * ppp).round() as i32,
                (r.right() * ppp).round() as i32,
                (r.bottom() * ppp).round() as i32,
            )
        };
        let mut char_rects = Vec::with_capacity(shown.len());
        for (g, r) in text::graphemes(&shown).iter().zip(&rects) {
            for _ in 0..g.encode_utf16().count() {
                char_rects.push(px(*r));
            }
        }
        let u16len = shown.encode_utf16().count();
        if char_rects.len() != u16len {
            // The layout has not caught up yet (passed in the next frame)
            return false;
        }
        let caret = canvas
            .caret_rect()
            .map(px)
            .unwrap_or(PxRect::new(0, 0, 1, 16));
        self.tsf.set_vertical(canvas.is_vertical());
        self.tsf.set_layout(Layout {
            char_rects,
            caret,
            editor: px(canvas.editor_rect()),
        });
        false
    }
}

/// The characters added in going from `old` to `new`, and where (character number).
fn typed_part(old: &str, new: &str) -> (usize, String) {
    let (a, b) = (text::graphemes(old), text::graphemes(new));
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let max = a.len().min(b.len()) - pre;
    let suf = a.iter().rev().zip(b.iter().rev()).take(max).take_while(|(x, y)| x == y).count();
    (pre, b[pre..b.len() - suf].concat())
}

/// If `new` is just `old` with characters added at position `at`, the added characters.
fn typed_at(old: &str, new: &str, at: usize) -> Option<String> {
    let at = text::byte_offset(old, at)?;
    let typed = new.strip_prefix(&old[..at])?.strip_suffix(&old[at..])?;
    (!typed.is_empty()).then(|| typed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_letters_are_taken_at_the_caret() {
        // The position of the caret decides, even in a run of the same character
        assert_eq!(typed_at("ああい", "あああい", 0).as_deref(), Some("あ"));
        assert_eq!(typed_at("図鑑", "図書館鑑", 1).as_deref(), Some("書館"));
        assert_eq!(typed_at("図鑑", "図巻", 1), None, "元の字が減っている");
        assert_eq!(typed_at("図鑑", "図鑑", 1), None);
    }

    #[test]
    fn utf16_conversion() {
        let s = "a𠮷が\u{3099}b";
        // a=1, 𠮷=2 (surrogate pair), が+゙ = 2, b=1
        assert_eq!(grapheme_to_utf16(s, 2), 3);
        assert_eq!(utf16_to_grapheme(s, 3), 2);
        assert_eq!(utf16_to_grapheme(s, 2), 2); // Inside a surrogate pair, go to the position after it
        assert_eq!(utf16_to_grapheme(s, 6), 4);
    }
}
