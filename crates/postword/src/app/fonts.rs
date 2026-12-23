//! Fonts of the canvas (chooses the same ones as the layout).

use std::sync::Arc;

use pw_canvas::CanvasFonts;
use pw_export::fonts::{self, FontBook, Loaded};
use pw_model::BaseFonts;

use super::App;

/// What the fonts last passed to the canvas were based on.
pub(super) type Used = (Arc<FontBook>, BaseFonts);

impl App {
    /// If the base fonts of the document or the available fonts changed, passes them to the canvas again.
    pub(super) fn update_canvas_fonts(&mut self) {
        let book = fonts::book();
        let base = &self.session.doc().fonts;
        if self.canvas_fonts.as_ref().is_some_and(|(b, f)| Arc::ptr_eq(b, &book) && f == base) {
            return;
        }
        let f = canvas_fonts(&book, base);
        self.canvas_fonts = Some((book, base.clone()));
        self.math_view.set_fonts(&f);
        self.canvas.set_fonts(f);
    }
}

/// The same set of fonts as the layout uses.
pub(crate) fn canvas_fonts(book: &FontBook, base: &BaseFonts) -> CanvasFonts {
    let data = |l: Arc<Loaded>| (l.data.clone(), l.font.index);
    CanvasFonts {
        body: book.body(base, 400).map(|f| f.0.font.family.clone()),
        heading: book.heading(base).map(|f| f.0.font.family.clone()),
        math: book.math(base).map(data),
        math_text: book.body(base, 400).map(|f| data(f.0)),
        added: book.added_files(),
    }
}
