//! Connects the input method (outside Windows) and the editing canvas. Uses the IME notices that winit passes
//! to egui ([`egui::ImeEvent`]). On Linux, the conversions of IBus or Fcitx arrive through XIM of X11 and
//! text-input of Wayland.
//!
//! The composition string is not put into the document; the canvas only shows it. Committed characters go
//! into the document by the same route as typed ones.
//!
//! It is used in the same way as `ImeBridge` of Windows: every frame, call [`ImeBridge::before`] before
//! drawing the canvas and [`ImeBridge::after`] after drawing it.
//!
//! Compared with Windows (TSF), what the notices of winit do not tell or allow:
//!
//! - The clause boundaries. Only the caret or the selected range within the composition string is known
//! - Telling the IME that the writing is vertical, converting committed characters again, and selecting
//!   characters being composed with the mouse

use std::ops::Range;

use egui::{Event, ImeEvent, Rect, pos2};
use pw_model::{Selection, Session, text};

use crate::canvas::{Canvas, Composition};
use crate::edit;

/// The composition string.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Preedit {
    text: String,
    /// The caret, or the selected range (character index, counted in `char`).
    active: Option<Range<usize>>,
}

/// Connects the IME and the editing canvas.
#[derive(Default)]
pub struct ImeBridge {
    preedit: Option<Preedit>,
    /// It was committed on this side, so make the IME stop composing too.
    interrupt: bool,
}

impl ImeBridge {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether it is composing.
    pub fn is_composing(&self) -> bool {
        self.preedit.is_some()
    }

    /// During composition, commits the string shown now and puts it into the document (when a shortcut is
    /// pressed during composition and so on). True if the document changed.
    pub fn commit_now(&mut self, canvas: &mut Canvas, session: &mut Session, now_ms: u64) -> bool {
        canvas.set_composition(Composition::default());
        let Some(p) = self.preedit.take() else { return false };
        self.interrupt = true;
        insert(canvas, session, &p.text, now_ms)
    }

    /// Call before drawing the canvas. Puts text committed by the IME into the document and passes the
    /// composition to the canvas for display. True if the document changed.
    pub fn before(&mut self, ctx: &egui::Context, canvas: &mut Canvas, session: &mut Session, now_ms: u64) -> bool {
        // A click on the characters being composed cannot be passed to the IME, so commit, as when clicking
        // outside them
        let pressed = std::mem::take(&mut canvas.ime_mouse).iter().any(|m| m.pressed);
        let commit = std::mem::take(&mut canvas.commit_requested) || pressed;
        let mut changed = commit && self.commit_now(canvas, session, now_ms);
        if !canvas.is_focused() {
            // Notices for other input fields are not touched
            return changed;
        }
        let events = ctx.input_mut(|i| self.take(&mut i.events));
        for t in events {
            changed |= insert(canvas, session, &t, now_ms);
        }
        self.show(canvas, session);
        changed
    }

    /// Takes out the IME notices. If composition has ended, the committed characters are turned into text
    /// input on the spot so that the order of typing does not change. If the next composition has already
    /// started (the canvas accepts no keys during composition), returns the characters to put in here.
    fn take(&mut self, events: &mut Vec<Event>) -> Vec<String> {
        let mut last = self.preedit.clone();
        for e in events.iter() {
            match e {
                Event::Ime(ImeEvent::Preedit { text, active_range_chars }) => {
                    last = (!text.is_empty()).then(|| Preedit { text: text.clone(), active: active_range_chars.clone() });
                }
                Event::Ime(ImeEvent::Commit(_)) => last = None,
                _ => {}
            }
        }
        let composing = last.is_some();
        self.preedit = last;
        let mut typed = Vec::new();
        events.retain_mut(|e| match e {
            Event::Ime(ImeEvent::Commit(t)) => {
                let t = std::mem::take(t);
                if composing {
                    typed.push(t);
                    return false;
                }
                *e = Event::Text(t);
                true
            }
            Event::Ime(_) => false,
            // Text that arrives during a composition without going through the IME is also inserted here (the
            // canvas takes no keys during a composition)
            Event::Text(t) if composing => {
                typed.push(std::mem::take(t));
                false
            }
            _ => true,
        });
        typed
    }

    /// Passes the display of the composition to the canvas. If characters are selected, shows them replaced,
    /// the same as when committed.
    fn show(&self, canvas: &mut Canvas, session: &Session) {
        let Some(p) = &self.preedit else {
            canvas.set_composition(Composition::default());
            return;
        };
        let doc = session.doc();
        let (from, to) = edit::ordered(doc, canvas.selection());
        // When the selection crosses paragraphs, the replaced look is not shown
        let (at, end) = if from.block == to.block { (from.offset, to.offset) } else { (canvas.selection().focus.offset, canvas.selection().focus.offset) };
        let block = canvas.selection().focus.block.clone();
        let Some(b) = doc.block(&block) else { return };
        let body = b.text();
        let byte = |g: usize| text::byte_offset(body, g).unwrap_or(body.len());
        let (head, tail) = (&body[..byte(at)], &body[byte(end)..]);
        let shown = format!("{head}{}{tail}", p.text);
        // The position in the paragraph of character `n` of the composition string
        let place = |n: usize| {
            let len: usize = p.text.chars().take(n).map(char::len_utf8).sum();
            text::grapheme_index(&shown, head.len() + len)
        };
        let count = p.text.chars().count();
        let range = place(0)..place(count);
        let active = p.active.clone().map_or(count..count, |r| r.start.min(count)..r.end.min(count));
        let target = place(active.start)..place(active.end);
        let clauses = if target.is_empty() {
            vec![(range.clone(), false)]
        } else {
            [(range.start..target.start, false), (target.clone(), true), (target.end..range.end, false)].into_iter().filter(|c| !c.0.is_empty()).collect()
        };
        canvas.set_composition(Composition { block: Some(block), text: shown, range, clauses, caret: target.end });
    }

    /// Call after drawing the canvas, and after drawing the windows too. Tells the IME that input is accepted
    /// and where to show the candidate window. `text_field` says whether an input field other than the canvas
    /// has focus.
    ///
    /// If it returns true, characters being composed were put into the document. Draw one more frame.
    #[must_use]
    pub fn after(&mut self, ctx: &egui::Context, canvas: &mut Canvas, session: &mut Session, text_field: bool, now_ms: u64) -> bool {
        // When moving elsewhere during composition, commit before leaving (when the ribbon is pressed or a
        // window is opened)
        let changed = !canvas.is_focused() && self.commit_now(canvas, session, now_ms);
        let interrupt = std::mem::take(&mut self.interrupt);
        if canvas.is_focused() {
            let cursor_rect = self.candidate_place(canvas, session);
            ctx.output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    purpose: egui::IMEPurpose::Normal,
                    rect: canvas.editor_rect(),
                    cursor_rect,
                    should_interrupt_composition: interrupt,
                });
            });
        } else if text_field && interrupt {
            ctx.output_mut(|o| {
                if let Some(ime) = &mut o.ime {
                    ime.should_interrupt_composition = true;
                }
            });
        }
        changed
    }

    /// Where to show the candidate window. The IME shows it right below this rectangle, so it is placed where
    /// the characters being composed are not covered. So that it does not move with every key, it follows the
    /// start of the characters being composed (or of the selected range, if any), not the caret.
    fn candidate_place(&self, canvas: &Canvas, session: &Session) -> Rect {
        let caret = canvas.caret_rect().unwrap_or(Rect::from_min_size(canvas.editor_rect().min, egui::vec2(1.0, 16.0)));
        let c = canvas.composition();
        let under = match &c.block {
            Some(block) => {
                let rects = canvas.char_rects(session.doc(), block);
                let start = c.clauses.iter().find(|c| c.1).map_or(c.range.start, |c| c.0.start);
                let Some(first) = rects.get(start) else { return under(caret) };
                if canvas.is_vertical() {
                    // Below the end of the characters being composed in the same column
                    let column = rects[c.range.clone()].iter().filter(|r| (r.center().x - first.center().x).abs() < 1.0);
                    column.fold(*first, |a, b| a.union(*b))
                } else {
                    *first
                }
            }
            None => caret,
        };
        self::under(under)
    }
}

/// The bottom edge of `r`. An X11 IME is told only a point (the top left of the rectangle), and the candidate
/// window appears below that point.
fn under(r: Rect) -> Rect {
    Rect::from_min_max(pos2(r.left(), r.bottom()), r.max)
}

/// Removes committed text that consists only of control characters. On X11, for example, the Esc pressed
/// after cancelling a conversion with Esc arrives as committed text ([`insert`] also drops it for the body
/// text, but the text fields of egui take it as it is).
pub fn drop_control_commits(events: &mut Vec<Event>) {
    events.retain(|e| !matches!(e, Event::Ime(ImeEvent::Commit(s)) if !s.is_empty() && s.chars().all(char::is_control)));
}

/// Puts the committed characters where the selection is.
fn insert(canvas: &mut Canvas, session: &mut Session, s: &str, now_ms: u64) -> bool {
    if s.chars().all(char::is_control) {
        return false;
    }
    let sel: Selection = edit::clamp_sel(session.doc(), canvas.selection());
    let marks = canvas.typing_marks(session.doc());
    match canvas.type_text(session, &sel, s, &marks, now_ms) {
        Ok(s) => {
            canvas.after_external_edit(s);
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_are_not_text() {
        let commit = |s: &str| Event::Ime(ImeEvent::Commit(s.into()));
        let mut e = vec![commit("\u{1b}"), commit("字"), commit(""), Event::Text("a".into())];
        drop_control_commits(&mut e);
        assert_eq!(e, [commit("字"), commit(""), Event::Text("a".into())]);
    }

    fn preedit(t: &str) -> Event {
        Event::Ime(ImeEvent::Preedit { text: t.into(), active_range_chars: None })
    }
    fn commit(t: &str) -> Event {
        Event::Ime(ImeEvent::Commit(t.into()))
    }
    fn text(t: &str) -> Event {
        Event::Text(t.into())
    }

    #[test]
    fn typed_order_is_kept() {
        let mut b = ImeBridge::new();
        // If composition has ended, the committed characters become text input on the spot
        let mut e = vec![text("a"), preedit(""), commit("花"), text("b")];
        assert!(b.take(&mut e).is_empty() && !b.is_composing());
        assert_eq!(e, [text("a"), text("花"), text("b")]);
        // If the next composition starts right after committing, they are put in here
        let mut e = vec![text("a"), commit("花"), preedit("k")];
        assert_eq!(b.take(&mut e), ["a", "花"]);
        assert!(e.is_empty() && b.is_composing());
        // Text that arrives during a composition is not lost either
        let mut e = vec![text("目")];
        assert_eq!(b.take(&mut e), ["目"]);
        assert!(e.is_empty() && b.is_composing());
        // Nothing is entered when it is canceled
        let mut e = vec![preedit("")];
        assert!(b.take(&mut e).is_empty() && e.is_empty() && !b.is_composing());
    }
}
