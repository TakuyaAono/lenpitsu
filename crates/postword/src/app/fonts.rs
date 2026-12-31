//! Fonts of the canvas (chooses the same ones as the layout).

use std::sync::Arc;

use pw_canvas::CanvasFonts;
use pw_export::fonts::{self, FontBook, Loaded};
use pw_export::typeset::Typeset;
use pw_model::{BaseFonts, Document};

use super::App;

/// What the fonts last passed to the canvas were based on.
pub(super) type Used = (Arc<FontBook>, BaseFonts, bool, usize);

impl App {
    /// When the base fonts or the language of the document or the available fonts change, passes them to the
    /// canvas again.
    pub(super) fn update_canvas_fonts(&mut self) {
        let book = fonts::book();
        let doc = self.session.doc();
        let base = &doc.fonts;
        let as_body = doc.look.as_ref().is_some_and(|l| l.body_heading);
        let t = Typeset::of_doc(doc);
        if self.canvas_fonts.as_ref().is_some_and(|(b, f, h, i)| Arc::ptr_eq(b, &book) && f == base && *h == as_body && *i == t.index()) {
            return;
        }
        // Only for Japanese and Chinese documents (English documents can be typeset on any PC)
        self.no_mincho = !t.fonts.coverage.is_ascii() && !book.has_serif(t, base);
        let f = canvas_fonts(&book, t, doc);
        self.canvas_fonts = Some((book, base.clone(), as_body, t.index()));
        self.math_view.set_fonts(&f);
        self.canvas.set_fonts(f);
    }
}

/// The same set of fonts as the layout uses.
pub(crate) fn canvas_fonts(book: &FontBook, t: &'static Typeset, doc: &Document) -> CanvasFonts {
    let base = &doc.fonts;
    let data = |l: Arc<Loaded>| (l.data.clone(), l.font.index);
    CanvasFonts {
        body: book.body(t, base, 400).map(|f| f.0.font.family.clone()),
        heading: book.heading_of(t, doc, 700).map(|f| f.0.font.family.clone()),
        math: book.math(base).map(data),
        math_text: book.math_text(t, base).map(data),
        added: book.added_files(),
    }
}

/// Location of added fonts (`%APPDATA%\PostWord\fonts`).
pub fn added_dir() -> Option<std::path::PathBuf> {
    pw_dirs::config().map(|d| d.join("fonts"))
}

/// Makes added fonts available, and looks up the font list in the background (so that opening the list does
/// not make the user wait).
pub fn prepare() {
    if let Some(d) = added_dir() {
        crate::font_store::clean(&d);
    }
    fonts::set_added_dir(added_dir());
    std::thread::spawn(|| {
        fonts::book().families();
    });
}
