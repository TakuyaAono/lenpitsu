//! The canvas widget. Lays out the blocks of the document with parley, draws them with the glyph atlas, and
//! handles the caret, selection and input.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use egui::{Color32, Mesh, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use parley::{
    Affinity, Cursor, FontContext, FontFamily, FontStyle, FontWeight, Layout, LayoutContext,
    LineHeight, PositionedLayoutItem, StyleProperty, VerticalAlign,
};
use pw_export::typeset::Typeset;
use pw_model::{Block, BlockId, BlockKind, BodyText, Colors, Document, Grid, Look, Mark, MarkKind, Position, Selection, Session, table_range, text};

mod a11y;
mod genko;
mod inline;
mod page_break;
mod picture;
mod suggest;
mod toc;

pub use inline::{CanvasFonts, MathView, OpenObject};
pub use suggest::{Suggestion, SuggestionAction, keep_underlines};

use crate::atlas::GlyphAtlas;
use crate::{edit, table};

/// Color of the text.
pub const INK: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x1A);
const LINK: Color32 = Color32::from_rgb(0x2F, 0x43, 0xA3);
const SELECTION: Color32 = Color32::from_rgb(0xC8, 0xD3, 0xF5);
/// Background of shown places, and the frame of the one being viewed (indigo).
const SPOT: Color32 = Color32::from_rgb(0xE6, 0xEB, 0xFA);
const SPOT_EDGE: Color32 = Color32::from_rgb(0x2F, 0x43, 0xA3);
const COMPOSING: Color32 = Color32::from_rgb(0x2F, 0x43, 0xA3);
const PAPER: Color32 = Color32::WHITE;
/// Table rules, and the background of heading cells.
const TABLE_RULE: Color32 = Color32::from_rgb(0xC9, 0xC5, 0xBB);
const TABLE_HEAD: Color32 = Color32::from_rgb(0xF4, 0xF2, 0xEE);
/// Padding inside cells (horizontal, vertical), and the space before and after a table.
const CELL_PAD: Vec2 = vec2(10.0, 6.0);
const TABLE_GAP: f32 = 10.0;
const DESK: Color32 = Color32::from_rgb(0xEE, 0xEC, 0xE7);

/// Look of a paragraph (for the writing view; separate from the theme of the page view).
#[derive(Clone, Copy, Debug, PartialEq)]
struct BlockStyle {
    size: f32,
    weight: f32,
    line_height: f32,
    space_before: f32,
    space_after: f32,
    indent: f32,
    /// The color of the text.
    ink: Color32,
    center: bool,
}

impl BlockStyle {
    /// The form for a document whose text size is decided. Sizes and spaces are in proportion to the text as
    /// on paper, and the line spacing changes only the lines of the text.
    fn scaled(self, t: BodyText) -> Self {
        let std = BodyText::default();
        let k = f32::from(t.size) / f32::from(std.size);
        let pitch = if self.line_height == BODY_LINE { t.ratio() / std.ratio() } else { 1.0 };
        Self {
            size: self.size * k,
            line_height: self.line_height * pitch,
            space_before: self.space_before * k,
            space_after: self.space_after * k,
            indent: self.indent * k,
            ..self
        }
    }
}

/// The line height of the text (as a multiple of the size of the text).
const BODY_LINE: f32 = 1.8;

fn block_style(kind: BlockKind) -> BlockStyle {
    let body = BlockStyle {
        size: 16.0,
        weight: 400.0,
        line_height: BODY_LINE,
        space_before: 0.0,
        space_after: 8.0,
        indent: 0.0,
        ink: INK,
        center: false,
    };
    match kind {
        BlockKind::Paragraph => body,
        BlockKind::Heading(l) => {
            let size = match l {
                1 => 26.0,
                2 => 21.0,
                3 => 18.0,
                _ => 16.0,
            };
            BlockStyle {
                size,
                weight: 700.0,
                line_height: 1.5,
                space_before: size * 0.9,
                space_after: size * 0.4,
                ..body
            }
        }
        BlockKind::ListItem { depth, .. } => BlockStyle {
            indent: 28.0 * (depth as f32 + 1.0),
            space_after: 2.0,
            ..body
        },
        BlockKind::Picture => BlockStyle { space_before: 8.0, space_after: 16.0, ..body },
        // One line of the table of contents (`depth` is the level of its heading)
        BlockKind::Toc(t) if t.title => block_style(BlockKind::Heading(2)),
        BlockKind::Toc(t) => BlockStyle { weight: if t.depth == 1 { 700.0 } else { 400.0 }, space_after: 0.0, indent: 16.0 * 1.2 * f32::from(t.depth.saturating_sub(1)), ..body },
        // The table layout decides the space before and after
        BlockKind::Cell(c) => BlockStyle {
            weight: if c.header { 700.0 } else { 400.0 },
            line_height: 1.5,
            space_after: 0.0,
            ..body
        },
    }
}

/// The form with the look applied. The sizes and spaces of this view differ a little from the ratios on
/// paper, so they are multiplied by the change from standard (so that the size does not jump when a value
/// close to standard is chosen).
fn styled(kind: BlockKind, look: Option<&Look>) -> BlockStyle {
    let mut st = block_style(kind);
    let Some(l) = look else { return st };
    let std = Look::default();
    let times = |now: u16, was: u16| f32::from(now) / f32::from(was);
    // The title of the table of contents has the form of a medium heading. It gets no color, and is not
    // centered
    let level = match kind {
        BlockKind::Heading(n) => Some(n),
        BlockKind::Toc(t) if t.title => Some(2),
        _ => None,
    };
    if let Some(n) = level {
        let (h, was) = (l.head(n), std.head(n));
        st.size *= times(h.size, was.size);
        st.space_before *= times(h.before, was.before);
        st.space_after *= times(h.after, was.after);
        st.weight = if h.bold { 700.0 } else { 400.0 };
        if kind.toc().is_none() {
            st.center = h.center;
            st.ink = heading_ink(l, n);
        }
    } else if kind == BlockKind::Paragraph {
        st.space_after *= times(l.gap, std.gap);
    }
    st
}

/// The color of the text of a heading. Black is the color of the text in this view.
fn heading_ink(l: &Look, level: u8) -> Color32 {
    match l.color(level) {
        [0, 0, 0] => INK,
        [r, g, b] => Color32::from_rgb(r, g, b),
    }
}

#[derive(Clone, PartialEq)]
struct LayoutKey {
    text: String,
    marks: Vec<Mark>,
    kind: BlockKind,
    width: u32,
    zoom: u32,
}

type Built = (Layout<Color32>, Vec<inline::Object>, Vec<inline::Reading>);

struct Cached {
    key: LayoutKey,
    layout: Layout<Color32>,
    /// Objects placed in the line (in the order of [`parley::InlineBox`] IDs).
    objects: Vec<inline::Object>,
    readings: Vec<inline::Reading>,
    /// Rectangles per grapheme (the origin is the top left of the character area of the block). Computed only
    /// once, when needed for the IME or screen readers.
    rects: std::cell::OnceCell<Vec<Rect>>,
}

impl Cached {
    fn new(key: LayoutKey, (layout, objects, readings): Built) -> Self {
        Self {
            key,
            layout,
            objects,
            readings,
            rects: std::cell::OnceCell::new(),
        }
    }

    fn grapheme_rects(&self) -> &[Rect] {
        self.rects.get_or_init(|| {
            let txt = self.key.text.as_str();
            let n = text::grapheme_len(txt);
            let mut out = Vec::with_capacity(n);
            let mut prev = Cursor::from_byte_index(&self.layout, 0, Affinity::Downstream);
            for i in 1..=n {
                let b = text::byte_offset(txt, i).unwrap_or(txt.len());
                let cur = Cursor::from_byte_index(&self.layout, b, Affinity::Upstream);
                let r = parley::Selection::new(prev, cur)
                    .geometry(&self.layout)
                    .first()
                    .map(|(bb, _)| {
                        Rect::from_min_max(
                            pos2(bb.x0 as f32, bb.y0 as f32),
                            pos2(bb.x1 as f32, bb.y1 as f32),
                        )
                    })
                    .unwrap_or(Rect::from_min_size(Pos2::ZERO, Vec2::ZERO));
                out.push(r);
                prev = Cursor::from_byte_index(&self.layout, b, Affinity::Downstream);
            }
            out
        })
    }
}

/// Position of a block laid out in the previous frame (text coordinates; the origin is the top left of the
/// text).
#[derive(Clone, Debug)]
struct Geom {
    id: BlockId,
    /// Top left of the area where characters go.
    x: f32,
    top: f32,
    height: f32,
}

/// Tables laid out in the previous frame (text coordinates).
#[derive(Clone, Debug)]
struct TableGeom {
    rect: Rect,
    /// Rectangle of the cell, whether it is a heading, and the numbers of the blocks in it (within the
    /// document).
    cells: Vec<(Rect, bool, Range<usize>)>,
}

/// Information within the screen used for showing the composition.
#[derive(Clone, Debug, Default)]
pub struct Composition {
    /// The block being composed in.
    pub block: Option<BlockId>,
    /// The text being composed (the string of the IME document).
    pub text: String,
    /// The range being composed (graphemes).
    pub range: Range<usize>,
    /// Clauses (grapheme range, whether it is the target clause).
    pub clauses: Vec<(Range<usize>, bool)>,
    /// Caret (grapheme).
    pub caret: usize,
}

/// Space left above the line for [`Reveal::Top`].
const TOP_GAP: f32 = 12.0;

/// Where in the text to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reveal {
    /// The line with the caret, around the middle of the window.
    Caret,
    /// The line with this position, at the top of the window.
    Top(Position),
    /// If this position is not visible, to about the middle of the window.
    Near(Position),
}

/// The landmark that keeps the place from being lost in a new layout ([`Canvas::landmark`]).
enum Landmark {
    /// The distance of the line of the cursor from the upper edge of the window.
    Caret(f32),
    /// A paragraph, and where in its height the upper edge of the window is (0 to 1).
    Block(BlockId, f32),
}

/// The canvas.
pub struct Canvas {
    fcx: FontContext,
    lcx: LayoutContext<Color32>,
    atlas: GlyphAtlas,
    cache: HashMap<BlockId, Cached>,
    geom: Vec<Geom>,
    tables: Vec<TableGeom>,
    /// Bands of page breaks (the paragraph after each, and text coordinates).
    bands: Vec<(BlockId, Rect)>,
    /// The selected page break, and the page break whose "Remove" was pressed (both as the paragraph after
    /// it).
    picked_break: Option<BlockId>,
    drop_break: Option<BlockId>,
    /// Origin of the text (screen coordinates).
    origin: Pos2,
    zoom: f32,
    sel: Selection,
    /// When a mark is toggled with only a caret, the marks of the next typed characters are held here.
    pending_marks: Option<Vec<MarkKind>>,
    /// Overwrite (typed characters replace the ones after).
    overwrite: bool,
    /// Places shown with a light background, and the one of them being viewed.
    spots: (Vec<(BlockId, std::ops::Range<usize>)>, Option<usize>),
    /// When the cursor is at a wrap, show it at the end of the line before, not at the start of the next line
    /// (End key, or clicking the end of a line).
    at_end: bool,
    preferred_x: Option<f32>,
    drag_anchor: Option<Position>,
    /// The vertical scroll position.
    scroll_y: f32,
    /// Line width and zoom of the previous layout.
    laid: (u32, u32),
    /// The scroll position to set next, and the number of tries left.
    keep: Option<(f32, u8)>,
    /// The height scrolled to follow the notices above the text.
    lift: f32,
    scroll_to_caret: bool,
    /// Waiting for the wheel momentum to stop in order to adjust again.
    chasing: bool,
    /// Where to show on the next draw (takes precedence over `scroll_to_caret`). The scroll widget clamps the
    /// position to the content size of the previous frame, so keep asking for a few frames.
    reveal: Option<(Reveal, u8)>,
    /// The range visible in the previous frame (content coordinates).
    seen: Rect,
    focused: bool,
    request_focus: bool,
    /// A window is on top, so no input is taken.
    suspended: bool,
    /// The latest caret rectangle (screen coordinates).
    caret_rect: Option<Rect>,
    /// Display of the IME composition (set by the ime module every frame).
    pub(crate) composition: Composition,
    viewport_h: f32,
    /// A click happened while composing (ask the IME to commit).
    pub(crate) commit_requested: bool,
    /// Mouse operation on the text being composed (passed to the IME).
    pub(crate) ime_mouse: Vec<ImeMouse>,
    /// A press of the left button was passed to the IME (pass the release too).
    ime_mouse_down: bool,
    /// AI proposals drawn over the text.
    suggestions: Vec<Suggestion>,
    /// Proposal frames (laid out in this frame).
    ghosts: Vec<suggest::Ghost>,
    fonts: CanvasFonts,
    /// The look of the document.
    look: Option<Look>,
    /// The size of the text and the line spacing (`None` if not decided; also `None` on manuscript paper).
    body_text: Option<BodyText>,
    /// Typesetting definition for the language of the document.
    typeset: &'static Typeset,
    math: Option<inline::MathFonts>,
    /// An object to edit was chosen (goes into the result of this frame).
    open: Option<OpenObject>,
    note_removed: bool,
    /// Keeps showing the caret even while typing elsewhere (while the small window is open).
    hold_caret: bool,
    /// The text last copied. If the pasted text is the same, marks and math are inserted too.
    copied: Option<Copied>,
    /// The way to copy to and from Lenpitsu in another window.
    clip: Option<ClipLink>,
    /// The table of contents in horizontal writing.
    toc: toc::TocView,
    pictures: picture::Pictures,
    picture_geoms: Vec<picture::PictureGeom>,
    resize: Option<picture::Resize>,
    width_preview: Option<(BlockId, u16)>,
    /// State for writing on the grid of manuscript paper.
    sheets: genko::Sheets,
    /// Pointer position while something is being dragged (screen coordinates).
    dropping: Option<Pos2>,
    warn_mark: Option<fn(&Ui, Rect)>,
    /// The visible range of the canvas (screen coordinates).
    view: Rect,
}

/// Mouse operation on the text being composed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ImeMouse {
    /// The character under the pointer (grapheme position within the paragraph being composed in).
    pub grapheme: usize,
    /// Which quarter of the character it is, from the left (from the top in vertical writing), 0 to 3.
    pub quarter: u32,
    pub pressed: bool,
}

/// Result of one frame.
#[derive(Clone, Debug, Default)]
pub struct CanvasOutput {
    /// The document changed.
    pub changed: bool,
    /// The canvas has the focus.
    pub focused: bool,
    /// Button pressed in a proposal frame in the text.
    pub suggestion: Option<SuggestionAction>,
    /// How pasted text was treated (made into a table, or inserted as text because it could not be).
    pub pasted: Option<Pasted>,
    /// The object whose edit window opens (by double-click, or Enter with math selected).
    pub open: Option<OpenObject>,
    /// A footnote number was removed with Backspace or Delete.
    pub note_removed: bool,
    /// It was not cut, because it could not be put on the clipboard.
    pub cut_failed: bool,
    /// Insert and overwrite were switched with the Insert key.
    pub overwrite_key: bool,
    /// An image was pasted (the pixels of the copied image).
    pub image: Option<std::sync::Arc<egui::ColorImage>>,
}

/// What was copied (the text put on the clipboard, and the paragraphs with marks and pictures).
pub type Copied = (String, Vec<pw_model::Block>);

/// The way to copy to and from other Lenpitsu windows including formatting and footnotes (without it, only
/// the text is passed).
#[derive(Clone, Copy)]
pub struct ClipLink {
    /// Puts the text and the paragraphs on the clipboard. False if that is not possible (only the text is
    /// then given to egui).
    pub write: fn(&egui::Context, &str, &[pw_model::Block]) -> bool,
    /// The paragraphs that are on the clipboard together with the text to paste.
    pub read: fn(&str) -> Option<Vec<pw_model::Block>>,
}

/// How pasted text was treated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pasted {
    /// Made into a table (the original text).
    Table(String),
    TooBig,
    Broken,
}

fn quant(f: f32) -> u32 {
    (f * 100.0).round() as u32
}

impl Canvas {
    pub fn new(doc: &Document) -> Self {
        let first = doc.blocks()[0].id.clone();
        Self {
            fcx: FontContext::new(),
            lcx: LayoutContext::new(),
            atlas: GlyphAtlas::new(),
            cache: HashMap::new(),
            geom: Vec::new(),
            tables: Vec::new(),
            bands: Vec::new(),
            picked_break: None,
            drop_break: None,
            origin: Pos2::ZERO,
            zoom: 1.0,
            sel: Selection::caret(Position::new(first, 0)),
            pending_marks: None,
            overwrite: false,
            spots: Default::default(),
            at_end: false,
            preferred_x: None,
            drag_anchor: None,
            scroll_y: 0.0,
            laid: (0, 0),
            keep: None,
            lift: 0.0,
            scroll_to_caret: false,
            chasing: false,
            reveal: None,
            seen: Rect::NOTHING,
            focused: false,
            request_focus: true,
            suspended: false,
            caret_rect: None,
            composition: Composition::default(),
            viewport_h: 400.0,
            commit_requested: false,
            ime_mouse: Vec::new(),
            ime_mouse_down: false,
            suggestions: Vec::new(),
            ghosts: Vec::new(),
            fonts: CanvasFonts::default(),
            look: doc.look.clone(),
            body_text: doc.horizontal_text(),
            typeset: Typeset::of_doc(doc),
            math: None,
            open: None,
            note_removed: false,
            hold_caret: false,
            copied: None,
            clip: None,
            toc: Default::default(),
            pictures: picture::Pictures::new(),
            picture_geoms: Vec::new(),
            resize: None,
            width_preview: None,
            sheets: genko::Sheets::new(),
            dropping: None,
            warn_mark: None,
            view: Rect::NOTHING,
        }
    }

    pub fn selection(&self) -> &Selection {
        &self.sel
    }

    /// Sets the selection (positions outside the document are brought inside).
    pub fn set_selection(&mut self, doc: &Document, sel: Selection) {
        self.sel = edit::clamp_sel(doc, &sel);
        self.picked_break = None;
        self.pending_marks = None;
        self.preferred_x = None;
        self.moved();
        self.scroll_to_caret = true;
        self.reveal = None;
    }

    /// Places shown with a light indigo background (from the list of fonts in use and so on). `current` gets
    /// a frame too.
    pub fn set_spots(&mut self, places: Vec<(BlockId, std::ops::Range<usize>)>, current: Option<usize>) {
        self.spots = (places, current);
    }

    /// The current zoom (kept separately for horizontal and manuscript paper).
    pub fn zoom(&self) -> f32 {
        if self.sheets.on { self.sheets.zoom() } else { self.zoom }
    }

    pub fn set_zoom(&mut self, z: f32) {
        if self.sheets.on {
            return self.sheets.set_zoom(z);
        }
        self.zoom = z.clamp(0.5, 3.0);
    }

    pub fn focus(&mut self) {
        self.request_focus = true;
    }

    /// The top of the text area moved down by `down` (up if negative). Scrolls so that the visible text does
    /// not move. Does not scroll when the document has just been opened and its beginning is shown (so that
    /// the first line is not hidden).
    pub fn keep_place(&mut self, doc: &Document, down: f32) {
        let start = doc.blocks().first().is_some_and(|b| self.sel == Selection::caret(Position::new(b.id.clone(), 0)));
        if down > 0.0 && self.scroll_y == 0.0 && start {
            return;
        }
        self.lift = (self.lift + down).max(0.0);
        let from = self.keep.map_or(self.scroll_y, |k| k.0);
        self.keep = Some(((from + down).max(0.0), 3));
    }

    /// Cancels the request of [`Canvas::focus`] when moving to another text box.
    pub fn yield_focus(&mut self) {
        self.request_focus = false;
    }

    /// Set to true while a window is on top. Gives up the focus and takes neither text nor clicks. Setting it
    /// back to false takes the focus again.
    pub fn set_suspended(&mut self, on: bool) {
        if on != self.suspended {
            self.suspended = on;
            self.request_focus = true;
        }
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Call while the canvas is not shown (in page view). It then counts as not taking input.
    pub fn rest(&mut self) {
        self.focused = false;
        self.request_focus = true;
    }

    /// Shows `r` on the next draw.
    pub fn reveal(&mut self, r: Reveal) {
        self.reveal = Some((r, 3));
    }

    /// The place being viewed. The caret position if the caret is visible, otherwise the line at the top of
    /// the screen. For a line in the middle of a paragraph, use a character near its end (since the start of
    /// the line may be on the previous page of the laid-out pages).
    pub fn place_in_view(&self, doc: &Document) -> Position {
        if self.caret_rect.is_some_and(|r| self.view.intersects(r)) {
            return self.sel.focus.clone();
        }
        self.top_in_view(doc)
    }

    /// The line at the top of the view.
    pub fn top_in_view(&self, doc: &Document) -> Position {
        // Look slightly lower, so that the line placed at the top by `Reveal::Top` is not mistaken for the
        // one before it (egui leaves about 4 extra)
        let y = self.seen.top() + TOP_GAP + 10.0;
        if self.sheets.on {
            return self.genko_top(doc, y).unwrap_or_else(|| self.sel.focus.clone());
        }
        let top = self.geom.iter().find(|g| g.top + g.height > y).filter(|g| doc.block(&g.id).is_some());
        let Some(g) = top else { return self.sel.focus.clone() };
        let start = Position::new(g.id.clone(), 0);
        if g.top >= self.seen.top() {
            return start;
        }
        match self.hit(doc, pos2(f32::MAX, y)).filter(|p| p.block == g.id) {
            Some(p) => Position::new(p.block, p.offset.saturating_sub(1)),
            None => start,
        }
    }

    /// Display of the composition (`block` is `None` when not composing).
    pub fn composition(&self) -> &Composition {
        &self.composition
    }

    /// Places the display of the composition string. When the composition string or the caret moves, scrolls
    /// until it can be seen.
    pub fn set_composition(&mut self, c: Composition) {
        let old = &self.composition;
        self.scroll_to_caret |= c.block.is_some() && (&c.block, &c.text, c.caret) != (&old.block, &old.text, old.caret);
        self.composition = c;
    }

    /// The latest caret rectangle (screen coordinates).
    pub fn caret_rect(&self) -> Option<Rect> {
        self.caret_rect
    }

    /// Marks of the next typed characters.
    pub fn typing_marks(&self, doc: &Document) -> Vec<MarkKind> {
        self.pending_marks
            .clone()
            .unwrap_or_else(|| edit::marks_at(doc, &self.sel.focus))
    }

    /// Whether it is overwrite (insert if false).
    pub fn overwrite(&self) -> bool {
        self.overwrite
    }

    pub fn set_overwrite(&mut self, on: bool) {
        self.overwrite = on;
    }

    /// Puts typed characters at `sel` (insert or overwrite).
    pub(crate) fn type_text(&self, session: &mut Session, sel: &Selection, s: &str, marks: &[MarkKind], now_ms: u64) -> Result<Selection, pw_model::ModelError> {
        if self.overwrite {
            edit::overwrite_text(session, sel, s, marks, now_ms)
        } else {
            edit::insert_text(session, sel, s, marks, now_ms)
        }
    }

    /// Position of the character that overwrite will replace next (`None` in insert, with a selection, during
    /// conversion, at the end of a paragraph and so on).
    fn next_overwritten(&self, doc: &Document) -> Option<usize> {
        let at = &self.sel.focus;
        (self.overwrite && self.sel.is_caret() && self.composition.block.is_none() && edit::overwrites_at(doc, at)).then_some(at.offset)
    }

    /// Rectangle (screen coordinates) and line width of the overwrite caret (a frame around the character to
    /// be replaced next).
    pub fn overwrite_box(&self, doc: &Document) -> Option<(Rect, f32)> {
        let i = self.next_overwritten(doc)?;
        let r = *self.char_rects(doc, &self.sel.focus.block).get(i)?;
        if self.sheets.on {
            return Some((r, 2.0));
        }
        // Surrounds the size of the character, not the height of the line. Characters without width (tabs and
        // so on) are made visible too
        let size = self.style(doc.block(&self.sel.focus.block)?.kind()).size * self.zoom * 1.2;
        let h = size.min(r.height());
        Some((Rect::from_min_size(pos2(r.left(), r.center().y - h / 2.0), vec2(r.width().max(4.0), h)), 1.5))
    }

    /// Marks toggled with only a caret (they apply to the next typed characters).
    pub fn toggle_pending_mark(&mut self, doc: &Document, kind: MarkKind) {
        let mut m = self.typing_marks(doc);
        if let Some(i) = m.iter().position(|k| *k == kind) {
            m.remove(i);
        } else {
            m.push(kind);
        }
        self.pending_marks = Some(m);
    }

    /// The font set with only a caret (applies to the next typed characters).
    pub fn set_pending_font(&mut self, doc: &Document, font: Option<&str>) {
        let mut m = self.typing_marks(doc);
        m.retain(|k| !matches!(k, MarkKind::Font(_)));
        m.extend(font.map(|f| MarkKind::Font(f.into())));
        self.pending_marks = Some(m);
    }

    /// Whether mark `kind` is active at the caret (for showing ribbon buttons as pressed).
    pub fn mark_active(&self, doc: &Document, kind: &MarkKind) -> bool {
        if self.sel.is_caret() {
            self.typing_marks(doc).contains(kind)
        } else {
            edit::has_mark(doc, &self.sel, kind)
        }
    }

    /// Draws. Also handles key input and the mouse.
    pub fn show(&mut self, ui: &mut Ui, session: &mut Session, now_ms: u64) -> CanvasOutput {
        let mut out = CanvasOutput::default();
        self.atlas.begin_frame(ui.ctx());
        self.begin_pictures(ui.ctx());
        let was = std::mem::replace(&mut self.view, ui.available_rect_before_wrap());
        self.sel = edit::clamp_sel(session.doc(), &self.sel);
        self.check_picked_break(session.doc());
        let avail = ui.available_size();
        self.viewport_h = avail.y;
        let z = self.zoom;
        let column_w = (760.0 * z).min(avail.x - 24.0).max(200.0);
        let pad = 56.0 * z;
        let text_w = (column_w - pad * 2.0).max(80.0);
        let side = ((avail.x - column_w) / 2.0).max(0.0);

        // Layout (only changed blocks are laid out again)
        let seen = self.landmark(was);
        let laid = (quant(text_w), quant(z));
        let refit = std::mem::replace(&mut self.laid, laid) != laid;
        let restyled = self.follow_language(session.doc()) || refit;
        let genko = self.begin_genko(session.doc());
        let mut grown = 0.0;
        let size = if genko {
            self.toc.clear();
            self.update_card(session.doc());
            let before = self.sheets.zoom();
            let size = self.place_genko(session.doc(), avail);
            // Does not lose sight of a visible caret when the window or the zoom changes
            if (was.size() != self.view.size() || before != self.sheets.zoom()) && self.caret_rect.is_some_and(|r| was.intersects(r)) {
                self.scroll_to_caret = true;
            }
            size
        } else {
            self.build_ghosts(ui, text_w);
            let y = self.place(session.doc(), text_w, side, pad);
            grown = self.toc_growth(session.doc(), text_w);
            // Stays at the place in view even if the size of the text, the form of the headings, the line
            // width or the zoom changes
            if self.scroll_y > 0.0
                && let Some(y) = seen.filter(|_| restyled).and_then(|m| self.landmark_scroll(session.doc(), &m))
            {
                self.keep = Some((y.max(0.0), 3));
                grown = 0.0;
            }
            vec2(avail.x, (y + pad).max(avail.y))
        };
        // Even a short document can be scrolled by the height of the notices
        let size = vec2(size.x, size.y.max(avail.y + self.lift));
        let place = |c: &mut Self, doc: &Document| {
            if genko {
                c.place_genko(doc, avail);
            } else {
                c.place(doc, text_w, side, pad);
            }
        };

        let id = ui.make_persistent_id("pw-canvas");
        let mut area = egui::ScrollArea::new([genko, true]);
        if genko && !std::mem::replace(&mut self.sheets.placed, true) {
            // When the sheet does not fit, starts from the right edge, where writing begins
            area = area.horizontal_scroll_offset(size.x - avail.x);
        }
        if grown != 0.0 {
            // A button or the like changed a heading, and the table of contents grew or shrank. Scroll so
            // that the line being written does not move
            self.keep = Some(((self.keep.map_or(self.scroll_y, |k| k.0) + grown).max(0.0), 3));
        }
        if let Some((y, _)) = self.keep {
            area = area.vertical_scroll_offset(y);
        }
        let shown = area.id_salt(if genko { "pw-canvas-sheets" } else { "pw-canvas-scroll" })
            .auto_shrink(false)
            .show_viewport(ui, |ui, vp| {
                let (mut rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let mut vp = vp;
                let resp = ui.interact(rect, id, Sense::click_and_drag());
                self.origin = rect.min;
                if self.suspended {
                    resp.surrender_focus();
                } else if self.request_focus && !self.focused && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)) {
                    // When coming back after pressing a button with a key. Takes the focus in the next frame,
                    // so that the text does not receive that key too
                    ui.ctx().request_repaint();
                } else if self.request_focus {
                    resp.request_focus();
                    self.request_focus = false;
                } else if ui.memory(|m| m.focused().is_none()) {
                    // When a ribbon tab or blank space is pressed, egui takes the focus from the text. Unless
                    // it moved to an input box, take it back within the same frame so that typing can
                    // continue (as in Word). Text being composed is committed here
                    if self.focused {
                        self.commit_requested = true;
                        resp.request_focus();
                    } else {
                        // An input box was left with Enter or Esc. Take the focus in the next frame, so that
                        // the text does not receive that key too
                        self.request_focus = true;
                    }
                    ui.ctx().request_repaint();
                }
                self.focused = resp.has_focus();
                if self.focused {
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            id,
                            egui::EventFilter {
                                tab: true,
                                horizontal_arrows: true,
                                vertical_arrows: true,
                                // Do not let Esc take the focus from the text (as in Word)
                                escape: true,
                            },
                        )
                    });
                }
                let mut resized = false;
                if self.suspended {
                    self.resize = None;
                } else if genko || self.composition.block.is_some() || !self.handle_resize(ui, &resp, session, text_w, now_ms, &mut resized) {
                    self.handle_pointer(ui, &resp, session.doc());
                }
                if resized || self.resize.is_some() {
                    out.changed |= resized;
                    place(self, session.doc());
                }
                if self.focused && self.composition.block.is_none() {
                    out.changed |= self.handle_keys(ui, session, now_ms, &mut out, place);
                    if out.changed {
                        // Paragraphs were added or removed, so lay out again before drawing
                        self.sel = edit::clamp_sel(session.doc(), &self.sel);
                        place(self, session.doc());
                    }
                }
                if !genko {
                    // What the table of contents grew or shrank by typing is drawn shifted in this frame, and
                    // scrolled in the next
                    grown = self.toc_growth(session.doc(), text_w).max(-vp.top());
                    rect = rect.translate(vec2(0.0, -grown));
                    vp = vp.translate(vec2(0.0, grown));
                    self.origin = rect.min;
                }
                if genko {
                    self.paint_genko(ui, session.doc(), rect, vp);
                } else {
                    self.paint(ui, session.doc(), rect, vp, column_w, side);
                    self.paint_drop(ui, session.doc(), side + pad, text_w);
                    self.paint_bands(ui, session.doc(), rect.min.to_vec2(), vp);
                    self.paint_toc(ui, session.doc(), rect.min.to_vec2(), vp);
                    out.suggestion = self.paint_suggestions(ui, session.doc(), rect.min.to_vec2(), vp);
                }
                self.hover_note(ui, &resp, session.doc());
                if let Some(id) = self.drop_break.take() {
                    out.changed |= self.remove_break(session, &id, now_ms);
                    ui.ctx().request_repaint();
                }
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, pw_i18n::tr("canvas-name"))
                });
                self.update_accesskit(ui, id, session.doc(), vp);
                self.seen = vp;
                if let Some((r, left)) = self.reveal.take() {
                    if left > 1 {
                        self.reveal = Some((r.clone(), left - 1));
                        ui.ctx().request_repaint();
                    }
                    self.scroll_to_caret = false;
                    let at = match &r {
                        Reveal::Caret => self.caret_rect.map(|r| (r, egui::Align::Center)),
                        Reveal::Top(p) if genko => self.genko_reveal(session.doc(), p).map(|(r, a)| (r.translate(rect.min.to_vec2()), a)),
                        Reveal::Top(p) => self.caret_box(session.doc(), p).map(|b| {
                            let top = rect.top() + b.top() - TOP_GAP;
                            (Rect::from_min_size(pos2(rect.left(), top), vec2(1.0, 1.0)), egui::Align::TOP)
                        }),
                        Reveal::Near(p) => {
                            let at = self.caret_box(session.doc(), p).map(|b| b.translate(rect.min.to_vec2()));
                            at.filter(|r| !self.view.contains_rect(*r)).map(|r| (r, egui::Align::Center))
                        }
                    };
                    if let Some((r, align)) = at {
                        ui.scroll_to_rect_animation(r, Some(align), egui::style::ScrollAnimation::none());
                    }
                }
                // With wheel momentum left, egui cancels the move to the cursor. Keep adjusting until it
                // stops. If the wheel is turned again, follow that
                let (rolling, turned) = ui.input(|i| {
                    (i.smooth_scroll_delta().y != 0.0, i.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. })))
                });
                if turned && self.chasing {
                    self.scroll_to_caret = false;
                }
                self.chasing = self.scroll_to_caret && rolling;
                if self.scroll_to_caret {
                    if let Some(r) = self.caret_rect {
                        // Move to distant places at once without showing the way (pressing PageDown
                        // repeatedly does not lag)
                        let away = (self.view.top() - r.top()).max(r.bottom() - self.view.bottom()).max(self.view.left() - r.left()).max(r.right() - self.view.right());
                        if rolling || away > avail.y / 4.0 || grown != 0.0 {
                            ui.scroll_to_rect_animation(r.expand(24.0), None, egui::style::ScrollAnimation::none());
                        } else {
                            ui.scroll_to_rect(r.expand(24.0), None);
                        }
                    }
                    self.scroll_to_caret = self.chasing;
                    if self.chasing {
                        ui.ctx().request_repaint();
                    }
                }
            });
        self.scroll_y = shown.state.clamped_offset().y;
        if grown != 0.0 {
            self.keep = Some((self.scroll_y + grown, 3));
        }
        // The scroll widget clamps the position to the content size of the previous frame, so if it falls
        // short, adjust again next time
        self.keep = self.keep.take().filter(|(y, left)| *left > 0 && (y - self.scroll_y).abs() > 0.5).map(|(y, left)| (y, left - 1));
        if self.keep.is_some() {
            ui.ctx().request_repaint();
        }
        if self.atlas.wants_again() {
            ui.ctx().request_repaint();
        }
        out.focused = self.focused;
        out.open = self.open.take();
        out.note_removed = std::mem::take(&mut self.note_removed);
        if self.focused {
            // Blinking of the caret
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(500));
        }
        out
    }

    /// Lays out again and decides the position of each block. Returns the bottom of the text.
    fn place(&mut self, doc: &Document, text_w: f32, side: f32, pad: f32) -> f32 {
        let z = self.zoom;
        self.relayout(doc, text_w);
        let mut y = pad;
        self.geom.clear();
        self.tables.clear();
        self.bands.clear();
        self.picture_geoms.clear();
        self.toc.clear();
        let mut in_table = 0;
        for (i, b) in doc.blocks().iter().enumerate() {
            if i < in_table {
                continue;
            }
            if self.break_look(doc, i).is_some() {
                let h = page_break::BAND * z;
                self.bands.push((b.id.clone(), Rect::from_min_size(pos2(side + pad, y), vec2(text_w, h))));
                y += h;
            }
            // The card for a page break proposal goes just below the band (before the paragraph)
            y = self.place_ghosts(y, side + pad, text_w, |s| s.page_break.is_some() && s.block == b.id);
            if let Some(r) = table_range(doc.blocks(), i) {
                in_table = r.end;
                y = self.place_table(doc, r.clone(), side + pad, y + TABLE_GAP * z, text_w) + TABLE_GAP * z;
                // Proposals for paragraphs in a table are gathered below the table
                y = self.place_ghosts(y, side + pad, text_w, |s| s.page_break.is_none() && doc.blocks()[r.clone()].iter().any(|b| s.block == b.id));
                continue;
            }
            let st = self.style(shown_kind(b));
            let h = self.cache.get(&b.id).map(|c| c.layout.height()).unwrap_or(0.0);
            y += st.space_before * z;
            let mut geom = Geom { id: b.id.clone(), x: side + pad + st.indent * z, top: y, height: h };
            let whole = if let Some(p) = b.picture() {
                let rect = self.picture_box(&b.id, p, side + pad, y, text_w);
                self.picture_geoms.push(picture::PictureGeom { id: b.id.clone(), rect });
                Some(rect)
            } else {
                b.kind().toc().map(|t| self.place_toc(doc, b, t, side + pad, y, text_w))
            };
            if let Some(rect) = whole {
                if self.composition.block.as_ref() == Some(&b.id) {
                    // Text typed while a picture or the table of contents is selected appears below it (once
                    // confirmed, it goes into the paragraph below)
                    geom.top = rect.bottom() + st.space_before * z;
                } else {
                    geom.height = rect.height();
                }
            }
            y = geom.top + geom.height + st.space_after * z;
            self.geom.push(geom);
            // Insert the frames of proposals for this paragraph below it
            y = self.place_ghosts(y, side + pad, text_w, |s| s.page_break.is_none() && s.block == b.id);
        }
        y
    }

    /// Lines up the cards of the proposals that `pick` chose, downward from `y`. Returns the bottom.
    fn place_ghosts(&mut self, mut y: f32, x: f32, width: f32, pick: impl Fn(&Suggestion) -> bool) -> f32 {
        for gh in &mut self.ghosts {
            if pick(&self.suggestions[gh.index]) {
                let h = gh.height();
                gh.rect = Rect::from_min_size(pos2(x, y), vec2(width, h));
                y += h + suggest::GAP;
            }
        }
        y
    }

    /// Decides the positions of the cells of one table and the paragraphs in them (equal column widths).
    /// Returns the bottom of the table.
    fn place_table(&mut self, doc: &Document, range: Range<usize>, x: f32, top: f32, width: f32) -> f32 {
        let z = self.zoom;
        let pad = CELL_PAD * z;
        let blocks = &doc.blocks()[range.clone()];
        let grid = Grid::of(blocks);
        let numeric = grid.numeric_cols(blocks);
        let col_w = width / f32::from(grid.cols.max(1));
        let height = |i: usize| {
            let min = self.style(blocks[i].kind());
            let h = self.cache.get(&blocks[i].id).map_or(0.0, |c| c.layout.height());
            h.max(min.size * min.line_height * z)
        };
        let content = |r: &Range<usize>| r.clone().map(height).sum::<f32>() + pad.y * 2.0;
        let mut heights = vec![0.0f32; usize::from(grid.rows)];
        for c in grid.cells.iter().filter(|c| c.cell.rows == 1) {
            let h = &mut heights[usize::from(c.cell.row)];
            *h = h.max(content(&c.blocks));
        }
        // If a cell spanning rows does not fit, make the last row taller
        for c in grid.cells.iter().filter(|c| c.cell.rows > 1) {
            let rows = usize::from(c.cell.row)..usize::from(c.cell.row + c.cell.rows);
            let short = content(&c.blocks) - heights[rows.clone()].iter().sum::<f32>();
            heights[rows.end - 1] += short.max(0.0);
        }
        let mut tops = vec![top];
        for h in &heights {
            tops.push(tops.last().expect("先頭") + h);
        }
        let mut cells = Vec::new();
        let mut at: Vec<Option<Geom>> = vec![None; blocks.len()];
        for c in &grid.cells {
            let rect = Rect::from_min_max(
                pos2(x + col_w * f32::from(c.cell.col), tops[usize::from(c.cell.row)]),
                pos2(x + col_w * f32::from(c.cell.col + c.cell.cols), tops[usize::from(c.cell.row + c.cell.rows)]),
            );
            let mut y = rect.top() + pad.y;
            for i in c.blocks.clone() {
                let mut left = rect.left() + pad.x;
                if numeric[usize::from(c.cell.col)] && c.cell.cols == 1 {
                    let w = self.cache.get(&blocks[i].id).map_or(0.0, |c| c.layout.width());
                    left = left.max(rect.right() - pad.x - w);
                }
                at[i] = Some(Geom { id: blocks[i].id.clone(), x: left, top: y, height: height(i) });
                y += height(i);
            }
            cells.push((rect, c.cell.header, range.start + c.blocks.start..range.start + c.blocks.end));
        }
        self.geom.extend(at.into_iter().map(|g| g.expect("どの段落もセルの中")));
        let bottom = *tops.last().expect("先頭");
        self.tables.push(TableGeom { rect: Rect::from_min_max(pos2(x, top), pos2(x + width, bottom)), cells });
        bottom
    }

    /// Rectangle of the table that has the cursor (screen coordinates). `None` if not in a table.
    pub fn table_rect(&self, doc: &Document) -> Option<Rect> {
        let i = doc.index_of(&self.sel.focus.block)?;
        let t = self.tables.iter().find(|t| t.cells.iter().any(|c| c.2.contains(&i)))?;
        Some(t.rect.translate(self.origin.to_vec2()))
    }

    fn relayout(&mut self, doc: &Document, width: f32) {
        // Width of the paragraphs in cells
        let mut cell_w: HashMap<u32, f32> = HashMap::new();
        for c in doc.blocks().iter().filter_map(|b| b.kind().cell()) {
            let n = cell_w.entry(c.table).or_default();
            *n = n.max(f32::from(c.col + c.cols));
        }
        let z = self.zoom;
        let comp = self.composition.clone();
        // Number of footnotes up to here
        let mut notes = 0;
        let mut alive = std::collections::HashSet::new();
        for b in doc.blocks() {
            alive.insert(&b.id);
            let width = match b.kind().cell() {
                Some(c) => (width / cell_w[&c.table] * f32::from(c.cols) - CELL_PAD.x * 2.0 * z).max(16.0 * z),
                None => width,
            };
            let kind = shown_kind(b);
            let (quant_w, zoom) = (quant(width - self.style(kind).indent * z), quant(z));
            let key = |text: String, marks| LayoutKey { text, marks, kind, width: quant_w, zoom };
            let now = self.cache.get(&b.id).map(|c| &c.key);
            let first = notes;
            let noted = b.footnotes().len();
            notes += noted;
            let key = if comp.block.as_ref() == Some(&b.id) {
                let key = key(comp.text.clone(), numbered(shift_marks(b, &comp), first));
                if now == Some(&key) {
                    continue;
                }
                key
            } else if noted > 0 {
                let key = key(b.text().to_string(), numbered(b.marks().iter().cloned().collect(), first));
                if now == Some(&key) {
                    continue;
                }
                key
            } else {
                // Most paragraphs are unchanged, so compare without making copies
                if now.is_some_and(|k| (k.kind, k.width, k.zoom) == (kind, quant_w, zoom) && k.text == b.text() && k.marks.iter().eq(b.marks().iter())) {
                    continue;
                }
                key(b.text().to_string(), b.marks().iter().cloned().collect())
            };
            let made = self.build_layout(&key, width);
            self.cache.insert(b.id.clone(), Cached::new(key, made));
        }
        if self.cache.len() != alive.len() {
            self.cache.retain(|k, _| alive.contains(k));
        }
    }

    fn style(&self, kind: BlockKind) -> BlockStyle {
        let st = styled(kind, self.look.as_ref());
        self.body_text.map_or(st, |t| st.scaled(t))
    }

    /// If the language or the look of the document changed, lays it out again.
    /// True if changed.
    fn follow_language(&mut self, doc: &Document) -> bool {
        let t = Typeset::of_doc(doc);
        let changed = t.index() != self.typeset.index() || doc.look != self.look || doc.horizontal_text() != self.body_text;
        if changed {
            self.typeset = t;
            self.look = doc.look.clone();
            self.body_text = doc.horizontal_text();
            self.cache.clear();
            self.toc.forget();
        }
        changed
    }

    /// The landmark of the place in view. The line of the cursor if it is visible, otherwise the paragraph at
    /// the upper edge of the window (how much of it has gone by).
    fn landmark(&self, was: Rect) -> Option<Landmark> {
        if let Some(r) = self.caret_rect.filter(|r| was.contains(r.center())) {
            return Some(Landmark::Caret(r.top() - was.top()));
        }
        let g = self.geom.iter().find(|g| g.top + g.height > self.scroll_y)?;
        Some(Landmark::Block(g.id.clone(), (self.scroll_y - g.top) / g.height.max(1.0)))
    }

    /// The scroll offset at which the landmark appears at the same place after a new layout.
    fn landmark_scroll(&self, doc: &Document, m: &Landmark) -> Option<f32> {
        match m {
            Landmark::Caret(y) => Some(self.caret_box(doc, &self.sel.focus)?.top() - y),
            Landmark::Block(id, part) => {
                let g = self.geom_of(id)?;
                Some(g.top + g.height.max(1.0) * part)
            }
        }
    }

    fn build_layout(&mut self, key: &LayoutKey, width: f32) -> Built {
        let z = self.zoom;
        let st = self.style(key.kind);
        let text = &key.text;
        let width = (width - st.indent * z).max(if key.kind.cell().is_some() { 8.0 } else { 40.0 });
        let family = self.family(key.kind);
        let objects = self.objects(key, width);
        let spacing = self.ruby_spacing(key);
        let mut gaps = spacing.clone();
        for (i, g) in text::graphemes(text).iter().enumerate() {
            if *g == "\t" {
                *gaps.entry(i).or_default() += st.size * z * inline::TAB;
            }
        }
        self.tighten(key, &mut gaps);
        let mut b = self.lcx.ranged_builder(&mut self.fcx, text, 1.0, false);
        b.push_default(StyleProperty::FontFamily(FontFamily::Source(Cow::Borrowed(
            &family,
        ))));
        b.push_default(inline::locale(self.typeset));
        b.push_default(StyleProperty::FontSize(st.size * z));
        b.push_default(StyleProperty::FontWeight(FontWeight::new(st.weight)));
        b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
            st.line_height,
        )));
        b.push_default(StyleProperty::Brush(st.ink));
        for m in &key.marks {
            let Some(r) = text::byte_range(text, m.range.clone()) else {
                continue;
            };
            match &m.kind {
                MarkKind::Bold => b.push(StyleProperty::FontWeight(FontWeight::new(700.0)), r),
                MarkKind::Italic => b.push(StyleProperty::FontStyle(FontStyle::Italic), r),
                MarkKind::Underline => b.push(StyleProperty::Underline(true), r),
                MarkKind::Strike => b.push(StyleProperty::Strikethrough(true), r),
                MarkKind::Superscript => {
                    b.push(StyleProperty::FontSize(st.size * z * 0.7), r.clone());
                    b.push(StyleProperty::VerticalAlign(VerticalAlign::SUPER), r);
                }
                MarkKind::Subscript => {
                    b.push(StyleProperty::FontSize(st.size * z * 0.7), r.clone());
                    b.push(StyleProperty::VerticalAlign(VerticalAlign::SUB), r);
                }
                MarkKind::Link(_) => {
                    b.push(StyleProperty::Brush(LINK), r.clone());
                    b.push(StyleProperty::Underline(true), r);
                }
                // Append the body font for fonts that lack characters
                MarkKind::Font(f) => b.push(
                    StyleProperty::FontFamily(FontFamily::Source(Cow::Owned(format!("{}, {family}", inline::quote(f))))),
                    r,
                ),
                MarkKind::Ruby { .. } | MarkKind::Math { .. } | MarkKind::Footnote(_) | MarkKind::Tcy(_) => {}
            }
        }
        for (&i, &w) in &gaps {
            if let Some(r) = text::byte_range(text, i..i + 1) {
                b.push(StyleProperty::LetterSpacing(w), r);
            }
        }
        for (i, (at, o)) in objects.iter().enumerate() {
            b.push_inline_box(inline::inline_box(i, *at, o));
        }
        let mut layout = b.build(inline::shown(text));
        // Display math is centered horizontally
        if st.center || text.chars().eq([pw_model::OBJECT]) && key.marks.iter().any(|m| matches!(m.kind, MarkKind::Math { display: true, .. })) {
            layout.set_alignment(parley::Alignment::Center, Default::default());
        }
        layout.break_all_lines(Some(width));
        let readings = self.readings(key, &layout, &spacing);
        (layout, objects.into_iter().map(|o| o.1).collect(), readings)
    }

    fn geom_of(&self, id: &BlockId) -> Option<&Geom> {
        self.geom.iter().find(|g| &g.id == id)
    }

    /// The text being shown (the string of the IME while composing).
    fn shown_text<'a>(&'a self, doc: &'a Document, id: &BlockId) -> &'a str {
        if self.composition.block.as_ref() == Some(id) {
            &self.composition.text
        } else {
            doc.block(id).map(|b| b.text()).unwrap_or("")
        }
    }

    /// The caret rectangle of a position (grapheme within the block) (text coordinates).
    fn caret_box(&self, doc: &Document, p: &Position) -> Option<Rect> {
        self.caret_box_at(doc, p, self.at_end && *p == self.sel.focus && self.composition.block.is_none())
    }

    /// With `end`, at a wrap it is the rectangle at the end of the line before.
    fn caret_box_at(&self, doc: &Document, p: &Position, end: bool) -> Option<Rect> {
        if self.sheets.on {
            return self.genko_caret(doc, p);
        }
        let g = self.geom_of(&p.block)?;
        let c = self.cache.get(&p.block)?;
        if c.key.kind == BlockKind::Picture && self.composition.block.as_ref() != Some(&p.block) {
            return self.toc.rect_of(&p.block).or_else(|| self.picture_geoms.iter().find(|x| x.id == p.block).map(|x| x.rect));
        }
        let txt = self.shown_text(doc, &p.block);
        let byte = text::byte_offset(txt, p.offset).unwrap_or(txt.len());
        let bb = Cursor::from_byte_index(&c.layout, byte, if end { Affinity::Upstream } else { Affinity::Downstream })
            .geometry(&c.layout, 1.5 * self.zoom.max(1.0));
        let st = self.style(c.key.kind);
        // An empty paragraph can have height 0, so fall back to the character size
        let h = (bb.y1 - bb.y0).max((st.size * self.zoom * st.line_height) as f64);
        Some(Rect::from_min_size(
            pos2(g.x + bb.x0 as f32, g.top + bb.y0 as f32),
            vec2((bb.x1 - bb.x0) as f32, h as f32),
        ))
    }

    /// The position closest to a point in text coordinates.
    fn hit(&self, doc: &Document, p: Pos2) -> Option<Position> {
        self.hit_at(doc, p).map(|h| h.0)
    }

    /// The position closest to a point in body coordinates, and whether it is the end of a line that wraps
    /// there.
    fn hit_at(&self, doc: &Document, mut p: Pos2) -> Option<(Position, bool)> {
        // Over the band of a page break counts as the height of the start of the paragraph after it (the 1st
        // row for a table)
        if let Some(g) = self.bands.iter().find(|b| b.1.y_range().contains(p.y)).and_then(|b| self.geom_of(&b.0)) {
            p.y = g.top + 1.0;
        }
        let table = self.tables.iter().find(|t| t.rect.y_range().contains(p.y));
        let g = match table {
            // Within the height of a table, the closest cell (even on a rule, one is chosen)
            Some(t) => {
                let (_, _, blocks) = t.cells.iter().min_by(|a, b| {
                    a.0.distance_sq_to_pos(p).total_cmp(&b.0.distance_sq_to_pos(p))
                })?;
                let inside = &self.geom[blocks.clone()];
                inside.iter().find(|g| p.y < g.top + g.height).or(inside.last())?
            }
            None => self.geom.iter().find(|g| p.y < g.top + g.height).or(self.geom.last())?,
        };
        let c = self.cache.get(&g.id)?;
        let y = (p.y - g.top).clamp(0.0, (g.height - 1.0).max(0.0));
        let cur = Cursor::from_point(&c.layout, p.x - g.x, y);
        let txt = self.shown_text(doc, &g.id);
        Some((Position::new(g.id.clone(), text::grapheme_index(txt, cur.index())), cur.affinity() == Affinity::Upstream))
    }

    /// The cursor moved. At a wrap it is shown at the start of the next line.
    fn moved(&mut self) {
        self.sheets.moved();
        self.at_end = false;
    }

    /// The position that was pressed. On manuscript paper, also remembers whether to show it at the end of
    /// the line.
    fn point(&mut self, doc: &Document, p: Pos2) -> Option<Position> {
        if !self.sheets.on {
            let (p, end) = self.hit_at(doc, p)?;
            self.at_end = end;
            return Some(p);
        }
        let (p, end) = self.genko_hit(doc, p)?;
        self.sheets.moved();
        self.sheets.at_end = end;
        Some(p)
    }

    fn handle_pointer(&mut self, ui: &Ui, resp: &egui::Response, doc: &Document) {
        if let Some(block) = self.composition.block.clone() {
            // If it is on the text being composed, pass it to the IME (for choosing a clause and so on). If
            // the IME does not take it, or it is outside the text being composed, commit the composition (as
            // Word does). Positioning is left to a click after the commit
            let (pressed, released) = ui.input(|i| {
                (
                    i.pointer.button_pressed(egui::PointerButton::Primary),
                    i.pointer.button_released(egui::PointerButton::Primary),
                )
            });
            if pressed && resp.hovered() {
                let pos = ui.input(|i| i.pointer.interact_pos());
                match pos.and_then(|p| self.composition_hit(doc, &block, p)) {
                    Some((grapheme, quarter)) => {
                        self.ime_mouse.push(ImeMouse { grapheme, quarter, pressed: true });
                        self.ime_mouse_down = true;
                    }
                    None => self.commit_requested = true,
                }
                ui.ctx().request_repaint();
            } else if released && self.ime_mouse_down {
                let pos = ui.input(|i| i.pointer.interact_pos());
                let (grapheme, quarter) = pos
                    .and_then(|p| self.composition_hit(doc, &block, p))
                    .unwrap_or((self.composition.range.start, 0));
                self.ime_mouse.push(ImeMouse { grapheme, quarter, pressed: false });
                self.ime_mouse_down = false;
                ui.ctx().request_repaint();
            }
            return;
        }
        self.ime_mouse_down = false;
        let origin = self.origin.to_vec2();
        let to_content = |p: Pos2| p - origin;
        let shift = ui.input(|i| i.modifiers.shift);
        if resp.drag_started() || resp.clicked() {
            self.picked_break = None;
        }
        if resp.drag_started() || (resp.clicked() && !resp.dragged()) {
            // A drag is recognized only after some movement, so start the selection from where the button was
            // pressed, not from the current position
            let at = if resp.drag_started() { ui.input(|i| i.pointer.press_origin()) } else { None };
            if let Some(p) = at
                .or(resp.interact_pointer_pos())
                .and_then(|p| self.point(doc, to_content(p)))
            {
                if shift {
                    self.sel.focus = p.clone();
                } else {
                    self.sel = Selection::caret(p.clone());
                }
                self.drag_anchor = Some(self.sel.anchor.clone());
                self.pending_marks = None;
                self.preferred_x = None;
            }
            resp.request_focus();
        }
        let on_picture = resp.hover_pos().or(resp.interact_pointer_pos()).and_then(|p| self.picture_hit(to_content(p))).cloned();
        let note = resp.interact_pointer_pos().filter(|_| resp.clicked() && !shift).and_then(|p| self.note_at(doc, to_content(p)));
        if let Some((block, at, _)) = note {
            self.open = Some(OpenObject::Footnote(block, at));
        } else if let Some(id) = on_picture.clone().filter(|_| resp.double_clicked()) {
            self.sel = Selection::caret(Position::new(id.clone(), 0));
            self.open = Some(OpenObject::Picture(id));
        } else if resp.double_clicked()
            && let Some(p) = resp.interact_pointer_pos().and_then(|p| self.point(doc, to_content(p)))
        {
            let object = resp.interact_pointer_pos().and_then(|p| self.object_at(doc, to_content(p)));
            self.sel = match &object {
                Some(OpenObject::Math(b, at)) => Selection {
                    anchor: Position::new(b.clone(), *at),
                    focus: Position::new(b.clone(), at + 1),
                },
                Some(OpenObject::Picture(b)) => Selection::caret(Position::new(b.clone(), 0)),
                _ => word_at(doc, &p),
            };
            self.open = object;
        }
        // In the frame of the release too, select up to the last movement
        if (resp.dragged() || resp.drag_stopped())
            && let (Some(a), Some(p)) = (
                self.drag_anchor.clone(),
                resp.interact_pointer_pos().and_then(|p| self.point(doc, to_content(p))),
            )
        {
            self.sel = Selection {
                anchor: a,
                focus: p,
            };
        }
        if resp.dragged() && self.sheets.on && let Some(p) = resp.interact_pointer_pos() {
            // Dragging to the edge of the window moves in that direction
            let v = self.view.shrink(8.0);
            let by = vec2(p.x - p.x.clamp(v.left(), v.right()), p.y - p.y.clamp(v.top(), v.bottom()));
            if by != Vec2::ZERO {
                ui.scroll_with_delta_animation(-by.clamp(Vec2::splat(-60.0), Vec2::splat(60.0)) * 0.5, egui::style::ScrollAnimation::none());
                ui.ctx().request_repaint();
            }
        }
        if resp.drag_stopped() {
            self.drag_anchor = None;
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(if on_picture.is_some() { egui::CursorIcon::Default } else { egui::CursorIcon::Text });
        }
    }

    /// Editing keys. True if the document changed.
    fn handle_keys(&mut self, ui: &Ui, session: &mut Session, now_ms: u64, out: &mut CanvasOutput, place: impl Fn(&mut Self, &Document)) -> bool {
        use egui::Key as K;
        let events = ui.input(|i| i.events.clone());
        // The revision of the document in the typesetting that is placed
        let mut laid = session.doc().rev();
        let mut changed = false;
        for ev in events {
            self.sel = edit::clamp_sel(session.doc(), &self.sel);
            match ev {
                egui::Event::Text(t) => {
                    if t.chars().all(|c| c.is_control()) {
                        continue;
                    }
                    self.picked_break = None;
                    let marks = self.typing_marks(session.doc());
                    if let Ok(s) = self.type_text(session, &self.sel, &t, &marks, now_ms) {
                        self.after_edit(s);
                        changed = true;
                    }
                }
                egui::Event::Key { key: egui::Key::Insert, pressed: true, repeat: false, modifiers, .. } if modifiers.is_none() => {
                    self.overwrite = !self.overwrite;
                    out.overwrite_key = true;
                }
                egui::Event::Paste(t) => {
                    // If it was copied in Lenpitsu, insert marks, math and furigana too
                    let same = |a: &str, b: &str| a.replace("\r\n", "\n") == b.replace("\r\n", "\n");
                    // Copied in another window. Even if the text is the same as what was copied in this
                    // window before, the later one is used
                    if let Some(blocks) = self.clip.and_then(|c| (c.read)(&t)) {
                        self.copied = Some((t.clone(), blocks));
                    }
                    if let Some((_, blocks)) = self.copied.as_ref().filter(|c| same(&c.0, &t) && !c.1.is_empty())
                        && let Ok(s) = edit::insert_blocks(session, &self.sel, blocks, now_ms)
                    {
                        self.after_edit(s);
                        changed = true;
                        continue;
                    }
                    // Outside a table, in a horizontal document, tables from Excel and the like become tables
                    let read = if session.doc().mode == pw_model::Mode::Yokogaki
                        && table::cell_at(session.doc(), &self.sel).is_none()
                    {
                        table::read_pasted(&t)
                    } else {
                        table::Pasted::Text
                    };
                    match read {
                        table::Pasted::Table(rows) => {
                            if let Ok(s) = table::insert_table(session, &self.sel, &rows, true, now_ms) {
                                self.after_edit(s);
                                changed = true;
                                out.pasted = Some(Pasted::Table(t));
                                continue;
                            }
                        }
                        table::Pasted::TooBig => out.pasted = Some(Pasted::TooBig),
                        table::Pasted::Broken => out.pasted = Some(Pasted::Broken),
                        table::Pasted::Text => {}
                    }
                    let marks = self.typing_marks(session.doc());
                    if let Ok(s) = edit::insert_text(session, &self.sel, &t, &marks, now_ms) {
                        self.after_edit(s);
                        changed = true;
                    }
                }
                egui::Event::PasteImage(image) => out.image = Some(image),
                egui::Event::Copy => {
                    if self.has_selection(session.doc()) {
                        self.copy(ui.ctx(), session.doc());
                    }
                }
                egui::Event::Cut => {
                    if self.has_selection(session.doc()) {
                        if !self.copy(ui.ctx(), session.doc()) {
                            out.cut_failed = true;
                        } else if let Ok(s) = edit::backspace(session, &self.sel, now_ms) {
                            self.after_edit(s);
                            changed = true;
                        }
                    }
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    // Keys that move by looking at the typeset shape. If an earlier key or character in the
                    // same frame changed the document, typeset it again first (looking at the place of a
                    // paragraph that is gone would make the cursor jump to the start of the document)
                    if matches!(key, K::ArrowUp | K::ArrowDown | K::ArrowLeft | K::ArrowRight | K::PageUp | K::PageDown | K::Home | K::End) && session.doc().rev() != laid {
                        place(self, session.doc());
                        laid = session.doc().rev();
                    }
                    changed |= self.key(key, modifiers, session, now_ms);
                }
                _ => {}
            }
        }
        changed
    }

    /// Whether something that can be copied or cut is selected (including a single picture and the table of
    /// contents).
    pub fn has_selection(&self, doc: &Document) -> bool {
        !self.sel.is_caret() || edit::whole_at(doc, &self.sel).is_some()
    }

    /// Removes a page break. The caret does not move, and the view does not scroll.
    fn remove_break(&mut self, session: &mut Session, id: &BlockId, now_ms: u64) -> bool {
        self.picked_break = None;
        let Ok(s) = edit::remove_page_break(session, &self.sel, id, now_ms) else { return false };
        self.sel = s;
        true
    }

    fn after_edit(&mut self, s: Selection) {
        self.sel = s;
        self.picked_break = None;
        self.moved();
        self.pending_marks = None;
        self.preferred_x = None;
        self.scroll_to_caret = true;
    }

    fn key(
        &mut self,
        key: egui::Key,
        m: egui::Modifiers,
        session: &mut Session,
        now_ms: u64,
    ) -> bool {
        use egui::Key as K;
        if let Some(id) = self.picked_break.take() {
            match key {
                K::Backspace | K::Delete => return self.remove_break(session, &id, now_ms),
                // Only deselects
                K::Escape | K::ArrowLeft | K::ArrowRight | K::ArrowUp | K::ArrowDown => return false,
                _ => {}
            }
        }
        let doc = session.doc();
        let ext = m.shift;
        let word = m.command;
        let on_picture = self.selected_picture(doc).map(|b| b.id.clone());
        if self.selected_toc(doc).is_some() {
            match key {
                K::Tab if !m.command && !m.alt => {
                    self.next_toc_row(m.shift);
                    return false;
                }
                K::Enter if !m.command && !m.shift && let Some(id) = self.picked_toc_row() => {
                    self.go_to_heading(id);
                    return false;
                }
                _ => {}
            }
        }
        if self.sheets.on {
            let in_cell = table::cell_at(doc, &self.sel).is_some();
            match key {
                K::Enter if !m.command && !m.shift && on_picture.is_some() => {
                    self.open = on_picture.map(OpenObject::Picture);
                    return false;
                }
                // Cells are not split and rows are not added (do that in horizontal writing)
                K::Enter if !m.command && in_cell && self.selected_math(doc).is_none() => return false,
                K::Tab if !m.command && !m.alt && in_cell => {
                    self.genko_tab(doc, m.shift);
                    return false;
                }
                _ if self.genko_key(doc, key, m) => return false,
                _ => {}
            }
        }
        let on_whole = edit::whole_at(doc, &self.sel).is_some();
        let r = match key {
            K::Escape if self.sheets.on && self.sheets.has_card() => {
                self.close_card();
                return false;
            }
            // Stops selecting the picture or the table of contents, and goes to the paragraph below (or the
            // end of the paragraph above if there is none)
            K::Escape if on_whole => {
                let is_text = |p: &Position| doc.block(&p.block).is_some_and(|b| !b.is_whole());
                let near = [true, false].map(|fwd| step(doc, &self.sel.focus, fwd, false));
                if let Some(p) = near.into_iter().find(is_text) {
                    self.move_to(p, false);
                }
                self.preferred_x = None;
                return false;
            }
            K::ArrowUp | K::ArrowDown if on_whole && !ext => {
                let x = *self.preferred_x.get_or_insert(self.geom_of(&self.sel.focus.block).map_or(0.0, |g| g.x));
                if let Some((p, end)) = self.beyond(doc, &self.sel.focus, x, key == K::ArrowDown) {
                    self.move_to(p, false);
                    self.at_end = end;
                }
                return false;
            }
            K::Home | K::End if on_whole && !m.command => return false,
            // Do not type an indent below the picture
            K::Tab if on_whole => return false,
            K::Backspace | K::Delete => {
                let count = |s: &Session| s.doc().footnotes_before(s.doc().blocks().len());
                let before = if self.sel.is_caret() { count(session) } else { 0 };
                let r = if key == K::Backspace { edit::backspace(session, &self.sel, now_ms) } else { edit::delete_forward(session, &self.sel, now_ms) };
                self.note_removed |= count(session) < before;
                Some(r)
            }
            K::Enter if !m.command && !m.shift && self.selected_math(doc).is_some() => {
                self.open = self.selected_math(doc).map(|(b, at)| OpenObject::Math(b, at));
                return false;
            }
            K::Enter if !m.command => Some(edit::split(session, &self.sel, now_ms)),
            K::Tab if !m.command && !m.alt && table::cell_at(doc, &self.sel).is_some() => {
                Some(table::next_cell(session, &self.sel, m.shift, now_ms))
            }
            K::Tab if !m.command && !m.alt => {
                let in_list = edit::selected_blocks(doc, &self.sel)
                    .iter()
                    .any(|id| matches!(doc.block(id).map(|b| b.kind()), Some(BlockKind::ListItem { .. })));
                if in_list {
                    Some(edit::indent(session, &self.sel, if m.shift { -1 } else { 1 }, now_ms))
                } else if !m.shift {
                    let marks = self.typing_marks(doc);
                    Some(edit::insert_text(session, &self.sel, &self.typeset.paragraph.tab, &marks, now_ms))
                } else {
                    None
                }
            }
            K::ArrowLeft | K::ArrowRight => {
                let fwd = key == K::ArrowRight;
                let p = if !ext && !self.sel.is_caret() {
                    let (s, e) = edit::ordered(doc, &self.sel);
                    if fwd { e } else { s }
                } else {
                    step(doc, &self.sel.focus, fwd, word)
                };
                self.move_to(p, ext);
                self.preferred_x = None;
                return false;
            }
            K::ArrowUp | K::ArrowDown | K::PageUp | K::PageDown => {
                let Some(cr) = self.caret_box(doc, &self.sel.focus) else {
                    return false;
                };
                let x = *self.preferred_x.get_or_insert(cr.left());
                // Do not take the height of a picture as one line
                let line = cr.height().min(48.0 * self.zoom);
                let dy = match key {
                    K::ArrowUp => -(line * 0.5 + 2.0),
                    K::ArrowDown => cr.height() + line * 0.5 + 2.0,
                    K::PageUp => -self.viewport_h * 0.9,
                    _ => self.viewport_h * 0.9,
                };
                let ty = cr.top() + dy;
                let first = self.geom.first().map(|g| g.top).unwrap_or(0.0);
                let (p, end) = if ty < first {
                    (Position::new(doc.blocks()[0].id.clone(), 0), false)
                } else {
                    match self.hit_at(doc, pos2(x, ty)) {
                        Some(p) => p,
                        None => return false,
                    }
                };
                // If it hit the padding of a table or the space between paragraphs and the line did not
                // change, go to the neighboring paragraph or cell
                let stuck = self.caret_box_at(doc, &p, end).is_some_and(|b| (b.top() - cr.top()).abs() < 1.0);
                let next = if stuck { self.beyond(doc, &p, x, dy > 0.0) } else { None };
                // If there is no line below, go to the end of the document (not back into the middle of the
                // line). If a neighbor is found, go there
                let last_line = dy > 0.0 && next.is_none() && (stuck || p == self.sel.focus && end == self.at_end);
                let (p, end) = next.unwrap_or((p, end));
                let p = if last_line {
                    // In a document that ends with a table, go to the end of the current cell, not to the
                    // cell next to it
                    let cell = doc.index_of(&p.block).and_then(|i| self.tables.iter().flat_map(|t| &t.cells).find(|c| c.2.contains(&i)));
                    let last = cell.and_then(|c| doc.blocks().get(c.2.end - 1)).or(doc.blocks().last()).expect("ブロック");
                    Position::new(last.id.clone(), last.len())
                } else {
                    p
                };
                self.move_to(p, ext);
                self.at_end = end && !last_line;
                return false;
            }
            K::Home | K::End => {
                let home = key == K::Home;
                let p = if m.command {
                    if home {
                        Position::new(doc.blocks()[0].id.clone(), 0)
                    } else {
                        let last = doc.blocks().last().expect("ブロック");
                        Position::new(last.id.clone(), last.len())
                    }
                } else {
                    self.line_edge(doc, &self.sel.focus, home)
                        .unwrap_or_else(|| self.sel.focus.clone())
                };
                self.move_to(p, ext);
                self.at_end = !home;
                self.preferred_x = None;
                return false;
            }
            _ => None,
        };
        match r {
            Some(Ok(s)) => {
                self.after_edit(s);
                true
            }
            _ => false,
        }
    }

    /// Where the math is, if exactly one is selected.
    pub fn selected_math(&self, doc: &Document) -> Option<(BlockId, usize)> {
        let (s, e) = edit::ordered(doc, &self.sel);
        let one = s.block == e.block && e.offset == s.offset + 1 && doc.block(&s.block)?.math_at(s.offset).is_some();
        one.then_some((s.block, s.offset))
    }

    /// Whether to show the caret even while not typing in the text.
    pub fn hold_caret(&mut self, on: bool) {
        self.hold_caret = on;
    }

    /// Copies the selection (pasting it inside Lenpitsu also brings formatting, math and furigana).
    /// False if it cannot be put on the clipboard (so that cutting does not remove what was not copied).
    pub fn copy(&mut self, ctx: &egui::Context, doc: &Document) -> bool {
        let blocks = edit::copy_blocks(doc, &self.sel);
        let mut t = edit::selected_text(doc, &self.sel);
        if t.is_empty() {
            // When only the number of a footnote is copied. With empty text the paste would not arrive, so
            // the text of the footnote is used
            t = blocks.iter().flat_map(|b| b.footnotes()).map(|n| n.1).collect::<Vec<_>>().join("\n");
        }
        if t.is_empty() && blocks.iter().any(|b| !b.is_blank()) {
            t = " ".into();
        }
        let done = match self.clip {
            Some(c) => (c.write)(ctx, &t, &blocks),
            None => {
                ctx.copy_text(t.clone());
                true
            }
        };
        if done {
            self.copied = Some((t, blocks));
        }
        done
    }

    /// Takes out and puts back what was copied (when the document is replaced).
    pub fn take_copied(&mut self) -> Option<Copied> {
        self.copied.take()
    }

    pub fn set_copied(&mut self, copied: Option<Copied>) {
        self.copied = copied;
    }

    /// The way to copy to and from other windows.
    pub fn clip_link(&self) -> Option<ClipLink> {
        self.clip
    }

    pub fn set_clip_link(&mut self, clip: Option<ClipLink>) {
        self.clip = clip;
    }

    /// In the paragraph right below or above the paragraph (cell) with position `p`, the place closest to
    /// horizontal position `x`.
    fn beyond(&self, doc: &Document, p: &Position, x: f32, down: bool) -> Option<(Position, bool)> {
        let i = doc.index_of(&p.block)?;
        let table = self.tables.iter().find(|t| t.cells.iter().any(|c| c.2.contains(&i)));
        let edge = match table {
            Some(t) => {
                let (rect, _, blocks) = t.cells.iter().find(|c| c.2.contains(&i))?;
                // If the cell has a next paragraph, go there
                let inner = if down { i + 1 < blocks.end } else { i > blocks.start };
                match (inner, down) {
                    (true, _) => None,
                    (false, true) if rect.bottom() + 1.0 < t.rect.bottom() => {
                        return self.hit_at(doc, pos2(x, rect.bottom() + CELL_PAD.y * self.zoom + 1.0));
                    }
                    (false, false) if rect.top() - 1.0 > t.rect.top() => {
                        return self.hit_at(doc, pos2(x, rect.top() - CELL_PAD.y * self.zoom - 1.0));
                    }
                    _ => Some(if down { t.cells.iter().map(|c| c.2.end).max()? } else { t.cells.iter().map(|c| c.2.start).min()? }),
                }
            }
            None => None,
        };
        let j = match (edge, down) {
            (Some(end), true) => end,
            (None, true) => i + 1,
            (Some(start), false) => start.checked_sub(1)?,
            (None, false) => i.checked_sub(1)?,
        };
        let g = self.geom.get(j)?;
        self.hit_at(doc, pos2(x, if down { g.top + 1.0 } else { g.top + g.height - 1.0 }))
    }

    fn move_to(&mut self, p: Position, extend: bool) {
        if extend {
            self.sel.focus = p;
        } else {
            self.sel = Selection::caret(p);
        }
        self.pending_marks = None;
        self.moved();
        self.scroll_to_caret = true;
    }

    /// Position of the start or end of the line.
    fn line_edge(&self, doc: &Document, p: &Position, home: bool) -> Option<Position> {
        let c = self.cache.get(&p.block)?;
        let txt = self.shown_text(doc, &p.block);
        let byte = text::byte_offset(txt, p.offset)?;
        let end = self.at_end && *p == self.sel.focus;
        let s = parley::Selection::from_byte_index(&c.layout, byte, if end { Affinity::Upstream } else { Affinity::Downstream });
        let s = if home {
            s.line_start(&c.layout, false)
        } else {
            s.line_end(&c.layout, false)
        };
        Some(Position::new(
            p.block.clone(),
            text::grapheme_index(txt, s.focus().index()),
        ))
    }

    fn paint(&mut self, ui: &Ui, doc: &Document, rect: Rect, vp: Rect, column_w: f32, side: f32) {
        let painter = ui.painter_at(ui.clip_rect());
        let ppp = ui.ctx().pixels_per_point();
        // Desk and paper
        painter.rect_filled(rect, 0.0, DESK);
        let paper = Rect::from_min_size(
            rect.min + vec2(side, 0.0),
            vec2(column_w, rect.height()),
        );
        painter.rect_filled(paper, 0.0, PAPER);
        painter.vline(paper.left(), paper.y_range(), Stroke::new(1.0, Color32::from_rgb(0xDD, 0xDA, 0xD2)));
        painter.vline(paper.right(), paper.y_range(), Stroke::new(1.0, Color32::from_rgb(0xDD, 0xDA, 0xD2)));

        let o = rect.min.to_vec2();
        let (s, e) = edit::ordered(doc, &self.sel);
        let i_s = doc.index_of(&s.block).unwrap_or(0);
        let i_e = doc.index_of(&e.block).unwrap_or(0);
        let mut atlas = std::mem::take(&mut self.atlas);
        let mut mesh = Mesh::default();
        if let Some(t) = atlas.texture_id() {
            mesh.texture_id = t;
        }
        // Background and rules of tables
        let (rule, ground) = match &self.look {
            Some(l) if (l.colors.line, l.colors.ground) != (Colors::default().line, Colors::default().ground) => {
                let c = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
                (c(l.colors.line), c(l.colors.ground))
            }
            _ => (TABLE_RULE, TABLE_HEAD),
        };
        for t in &self.tables {
            if t.rect.bottom() < vp.top() || t.rect.top() > vp.bottom() {
                continue;
            }
            for (r, header, _) in &t.cells {
                let r = r.translate(o);
                if *header {
                    painter.rect_filled(r, 0.0, ground);
                }
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, rule), egui::StrokeKind::Middle);
            }
        }
        if !self.sel.is_caret() {
            self.paint_band_selection(&painter, doc, o, i_s..=i_e);
        }
        let ends = self.sel.clone();
        self.paint_pictures(ui, doc, vp, |id| !ends.is_caret() && doc.index_of(id).is_some_and(|i| (i_s..=i_e).contains(&i)));
        let mut numbering: Vec<u32> = Vec::new();
        for (bi, g) in self.geom.iter().enumerate() {
            let block = &doc.blocks()[bi];
            // Numbers of ordered lists count invisible places too
            let label = list_label(block.kind(), &mut numbering, self.typeset);
            if g.top + g.height < vp.top() - 50.0 || g.top > vp.bottom() + 50.0 {
                continue;
            }
            if block.is_whole() && self.composition.block.as_ref() != Some(&g.id) {
                continue;
            }
            let Some(c) = self.cache.get(&g.id) else {
                continue;
            };
            let base = o + vec2(g.x, g.top);
            let txt = self.shown_text(doc, &g.id);
            let rects = |from: usize, to: usize| -> Vec<Rect> {
                let fb = text::byte_offset(txt, from).unwrap_or(txt.len());
                let tb = text::byte_offset(txt, to).unwrap_or(txt.len());
                let range = parley::Selection::new(
                    Cursor::from_byte_index(&c.layout, fb, Affinity::Downstream),
                    Cursor::from_byte_index(&c.layout, tb, Affinity::Upstream),
                );
                let at = |x: f64, y: f64| base.to_pos2() + vec2(x as f32, y as f32);
                range.geometry(&c.layout).iter().map(|(b, _)| Rect::from_min_max(at(b.x0, b.y0), at(b.x1, b.y1))).collect()
            };
            for (i, (_, r)) in self.spots.0.iter().enumerate().filter(|(_, s)| s.0 == g.id) {
                let current = self.spots.1 == Some(i);
                for r in rects(r.start, r.end) {
                    painter.rect_filled(r, 0.0, if current { SELECTION } else { SPOT });
                    if current {
                        painter.rect_stroke(r, 0.0, Stroke::new(1.0, SPOT_EDGE), egui::StrokeKind::Inside);
                    }
                }
            }
            // Selection
            if !self.sel.is_caret() && bi >= i_s && bi <= i_e {
                let from = if bi == i_s { s.offset } else { 0 };
                let to = if bi == i_e { e.offset } else { usize::MAX };
                for r in rects(from, to) {
                    painter.rect_filled(r, 0.0, SELECTION);
                }
                if bi < i_e {
                    // Show that the end of the paragraph is selected too
                    let end = Cursor::from_byte_index(&c.layout, txt.len(), Affinity::Upstream)
                        .geometry(&c.layout, 1.0);
                    painter.rect_filled(
                        Rect::from_min_size(
                            base.to_pos2() + vec2(end.x0 as f32, end.y0 as f32),
                            vec2(6.0 * self.zoom, (end.y1 - end.y0) as f32),
                        ),
                        0.0,
                        SELECTION,
                    );
                }
            }
            // List bullets and numbers
            if let Some(label) = label {
                let st = self.style(block.kind());
                let first_line_h = c
                    .layout
                    .lines()
                    .next()
                    .map(|l| l.metrics().baseline)
                    .unwrap_or(st.size * self.zoom);
                painter.text(
                    base.to_pos2() + vec2(-6.0 * self.zoom, first_line_h),
                    egui::Align2::RIGHT_BOTTOM,
                    label,
                    egui::FontId::proportional(st.size * self.zoom * 0.9),
                    INK,
                );
            }
            // Glyphs
            let mut pen = inline::Pen { atlas: &mut atlas, mesh: &mut mesh, painter: &painter, ppp };
            pen.text(&c.layout, base.to_pos2(), 0.0);
            for r in &c.readings {
                pen.reading(r, base.to_pos2());
            }
            for line in c.layout.lines() {
                for item in line.items() {
                    let run = match item {
                        PositionedLayoutItem::GlyphRun(run) => run,
                        PositionedLayoutItem::InlineBox(b) => {
                            let at = base.to_pos2() + vec2(b.x, b.y + b.baseline.unwrap_or(b.height));
                            pen.object(&c.objects[b.id as usize], self.math.as_ref(), at, self.style(c.key.kind).ink);
                            continue;
                        }
                    };
                    let style = run.style();
                    let size = run.run().font_size();
                    let x0 = base.x + run.offset();
                    let x1 = x0 + run.advance();
                    let by = base.y + run.baseline();
                    let th = (size * 0.06).max(1.0 / ppp);
                    if let Some(d) = &style.underline {
                        let y = by + size * 0.12;
                        painter.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(th, d.brush));
                    }
                    if let Some(d) = &style.strikethrough {
                        let y = by - size * 0.32;
                        painter.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(th, d.brush));
                    }
                }
            }
            // Underlines of the clauses being composed
            if self.composition.block.as_ref() == Some(&g.id) {
                self.paint_composition(&painter, c, txt, base.to_pos2());
            }
        }
        painter.add(egui::Shape::mesh(mesh));
        self.atlas = atlas;

        // Caret
        self.caret_rect = None;
        let focus = if self.composition.block.is_some() {
            Position::new(
                self.composition.block.clone().expect("変換中のブロック"),
                self.composition.caret,
            )
        } else {
            self.sel.focus.clone()
        };
        if let Some(cr) = self.caret_box(doc, &focus) {
            let r = cr.translate(o);
            self.caret_rect = Some(r);
            let t = ui.input(|i| i.time);
            let on_picture = self.composition.block.is_none() && doc.block(&focus.block).is_some_and(Block::is_whole);
            if (self.focused && (t * 2.0) as i64 % 2 == 0 || self.hold_caret) && self.picked_break.is_none() && !on_picture && !self.paint_overwrite(&painter, doc) {
                painter.rect_filled(
                    Rect::from_min_size(r.min, vec2((1.5 * self.zoom).max(1.0), r.height())),
                    0.0,
                    INK,
                );
            }
        }
    }

    /// Draws the overwrite caret. False if there is nowhere to draw it.
    fn paint_overwrite(&self, painter: &egui::Painter, doc: &Document) -> bool {
        let Some((r, w)) = self.overwrite_box(doc) else { return false };
        painter.rect_stroke(r, 2.0, Stroke::new(w, INK), egui::StrokeKind::Outside);
        true
    }

    fn paint_composition(&self, painter: &egui::Painter, c: &Cached, txt: &str, base: Pos2) {
        let comp = &self.composition;
        let clauses: Vec<(Range<usize>, bool)> = if comp.clauses.is_empty() {
            vec![(comp.range.clone(), false)]
        } else {
            comp.clauses.clone()
        };
        for (i, (r, target)) in clauses.iter().enumerate() {
            let fb = text::byte_offset(txt, r.start).unwrap_or(txt.len());
            let tb = text::byte_offset(txt, r.end).unwrap_or(txt.len());
            let ps = parley::Selection::new(
                Cursor::from_byte_index(&c.layout, fb, Affinity::Downstream),
                Cursor::from_byte_index(&c.layout, tb, Affinity::Upstream),
            );
            for (bb, _) in ps.geometry(&c.layout) {
                let gap = if i > 0 { 3.0 } else { 0.0 };
                let y = base.y + bb.y1 as f32 - 3.0;
                let x0 = base.x + bb.x0 as f32 + gap;
                let x1 = base.x + bb.x1 as f32;
                let w = if *target { 3.0 } else { 1.0 };
                painter.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(w, COMPOSING));
            }
        }
    }

    /// Character rectangles passed to the IME (screen coordinates; per grapheme of the shown text of block
    /// `id`).
    pub(crate) fn char_rects(&self, doc: &Document, id: &BlockId) -> Vec<Rect> {
        if self.sheets.on {
            let o = self.origin.to_vec2();
            return self.genko_char_rects(doc, id).into_iter().map(|r| r.translate(o)).collect();
        }
        let (Some(g), Some(c)) = (self.geom_of(id), self.cache.get(id)) else {
            return Vec::new();
        };
        // If the laid-out string differs from the one shown (before relayout), returns an empty result
        if c.key.text != self.shown_text(doc, id) {
            return Vec::new();
        }
        let base = (self.origin + vec2(g.x, g.top)).to_vec2();
        c.grapheme_rects().iter().map(|r| r.translate(base)).collect()
    }

    /// Rectangle of a range within a paragraph (screen coordinates). If it spans lines, surrounds the whole.
    pub fn range_rect(&self, doc: &Document, id: &BlockId, r: std::ops::Range<usize>) -> Option<Rect> {
        self.char_rects(doc, id).get(r)?.iter().copied().reduce(|a, b| a.union(b))
    }

    /// The character of the composition string under the point `p` on the screen, and which quarter of it
    /// that is, from the left (from the top in vertical writing).
    fn composition_hit(&self, doc: &Document, block: &BlockId, p: Pos2) -> Option<(usize, u32)> {
        let rects = self.char_rects(doc, block);
        self.composition.range.clone().find_map(|gi| {
            let r = rects.get(gi)?;
            if !r.contains(p) || r.width() <= 0.0 {
                return None;
            }
            let part = if self.sheets.on { (p.y - r.top()) / r.height().max(1.0) } else { (p.x - r.left()) / r.width() };
            let q = (part * 4.0).floor().clamp(0.0, 3.0) as u32;
            Some((gi, q))
        })
    }

    /// The rectangle of the canvas (screen coordinates).
    pub(crate) fn editor_rect(&self) -> Rect {
        if self.sheets.on {
            return self.genko_area().translate(self.origin.to_vec2());
        }
        let h = self.geom.last().map(|g| g.top + g.height).unwrap_or(0.0);
        Rect::from_min_size(self.origin, vec2(2000.0, h))
    }

    pub(crate) fn after_external_edit(&mut self, s: Selection) {
        self.after_edit(s);
    }
}

/// The kind of thing to place for a paragraph. A picture and the table of contents are each placed as one
/// whole object.
fn shown_kind(b: &Block) -> BlockKind {
    if b.is_whole() { BlockKind::Picture } else { b.kind() }
}

/// Shifts the marks to match the text being composed (everything after the composed range moves by the number
/// of characters added).
fn shift_marks(b: &pw_model::Block, comp: &Composition) -> Vec<Mark> {
    let delta = text::grapheme_len(&comp.text) as isize - b.len() as isize;
    let at = comp.range.start;
    b.marks()
        .iter()
        .map(|m| {
            let mv = |p: usize| {
                if p <= at {
                    p
                } else {
                    (p as isize + delta).max(at as isize) as usize
                }
            };
            Mark::new(m.kind.clone(), mv(m.range.start)..mv(m.range.end))
        })
        .filter(|m| !m.range.is_empty())
        .collect()
}

/// Replaces the text of footnote marks with the characters of the number (`first` is the number of footnotes
/// up to the previous paragraph). The number is put in the key used for layout, so that only the paragraphs
/// whose numbers changed are laid out again.
fn numbered(marks: Vec<Mark>, first: usize) -> Vec<Mark> {
    let (notes, mut out): (Vec<Mark>, Vec<Mark>) = marks.into_iter().partition(|m| matches!(m.kind, MarkKind::Footnote(_)));
    let mut at: Vec<usize> = notes.into_iter().flat_map(|m| m.range).collect();
    at.sort_unstable();
    out.extend(at.into_iter().enumerate().map(|(i, p)| Mark::new(MarkKind::Footnote((first + i + 1).to_string()), p..p + 1)));
    out
}

/// List bullets and numbers. `counters` are the numbers per depth.
fn list_label(kind: BlockKind, counters: &mut Vec<u32>, t: &Typeset) -> Option<String> {
    match kind {
        BlockKind::ListItem { ordered, depth } => {
            let d = depth as usize;
            counters.truncate(d + 1);
            while counters.len() <= d {
                counters.push(0);
            }
            if ordered {
                counters[d] += 1;
                Some(format!("{}.", counters[d]))
            } else {
                counters[d] = 0;
                let dots = &t.paragraph.bullets_editor;
                Some(dots[d % dots.len()].clone())
            }
        }
        _ => {
            counters.clear();
            None
        }
    }
}

/// Kind of character (used for moving by word and for selecting by double-click).
fn char_class(c: char) -> u8 {
    match c {
        '\u{3041}'..='\u{309F}' => 1,                          // Hiragana
        '\u{30A0}'..='\u{30FF}' | '\u{FF66}'..='\u{FF9F}' => 2, // Katakana
        '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '々' => 3, // Kanji
        c if c.is_alphanumeric() => 4,
        pw_model::OBJECT => 0,                                 // Math and other objects always go one at a time
        c if c.is_whitespace() => 5,
        _ => 6,
    }
}

fn class_at(s: &str, g: usize) -> u8 {
    text::slice(s, g..g + 1)
        .and_then(|x| x.chars().next())
        .map(char_class)
        .unwrap_or(0)
}

/// Moves forward or back by one character (with `word`, to where the kind of character changes). At the edge
/// of a block, goes to the neighboring block.
fn step(doc: &Document, p: &Position, fwd: bool, word: bool) -> Position {
    let Some(i) = doc.index_of(&p.block) else {
        return p.clone();
    };
    let b = &doc.blocks()[i];
    let len = b.len();
    // Skips a table of contents that is not visible
    let seen = |j: &usize| !doc.is_hidden(*j);
    if fwd {
        if p.offset >= len {
            return (i + 1..doc.blocks().len())
                .find(seen)
                .map(|j| Position::new(doc.blocks()[j].id.clone(), 0))
                .unwrap_or_else(|| p.clone());
        }
        let mut o = p.offset + 1;
        if word {
            let c = class_at(b.text(), p.offset);
            while c != 0 && o < len && class_at(b.text(), o) == c {
                o += 1;
            }
        }
        Position::new(p.block.clone(), o)
    } else {
        if p.offset == 0 {
            return (0..i)
                .rev()
                .find(seen)
                .map(|j| {
                    let pb = &doc.blocks()[j];
                    Position::new(pb.id.clone(), pb.len())
                })
                .unwrap_or_else(|| p.clone());
        }
        let mut o = p.offset - 1;
        if word {
            let c = class_at(b.text(), o);
            while c != 0 && o > 0 && class_at(b.text(), o - 1) == c {
                o -= 1;
            }
        }
        Position::new(p.block.clone(), o)
    }
}

/// Selects the run of characters of the same kind as the one at the position.
fn word_at(doc: &Document, p: &Position) -> Selection {
    let Some(b) = doc.block(&p.block) else {
        return Selection::caret(p.clone());
    };
    let len = b.len();
    if len == 0 {
        return Selection::caret(p.clone());
    }
    let at = p.offset.min(len - 1);
    let c = class_at(b.text(), at);
    let mut s = at;
    while c != 0 && s > 0 && class_at(b.text(), s - 1) == c {
        s -= 1;
    }
    let mut e = at + 1;
    while c != 0 && e < len && class_at(b.text(), e) == c {
        e += 1;
    }
    Selection {
        anchor: Position::new(p.block.clone(), s),
        focus: Position::new(p.block.clone(), e),
    }
}

/// For looking at the laid out paragraphs in tests of the look.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// The size and weight of the text for each paragraph.
    pub fn styles(doc: &Document) -> Vec<(f32, f32)> {
        let mut c = Canvas::new(doc);
        c.follow_language(doc);
        doc.blocks().iter().map(|b| c.style(b.kind())).map(|s| (s.size, s.weight)).collect()
    }

    /// For each paragraph with text, the color of the text and of the ruby (the color of the text if there is
    /// no ruby).
    pub fn inks(doc: &Document) -> Vec<[Color32; 2]> {
        let mut c = Canvas::new(doc);
        c.follow_language(doc);
        c.relayout(doc, 500.0);
        let first = |l: &Layout<Color32>| {
            l.lines().flat_map(|l| l.items().collect::<Vec<_>>()).find_map(|i| if let PositionedLayoutItem::GlyphRun(r) = i { Some(r.style().brush) } else { None })
        };
        doc.blocks()
            .iter()
            .filter(|b| !b.is_empty())
            .map(|b| {
                let made = &c.cache[&b.id];
                let ink = first(&made.layout).expect("字");
                [ink, made.readings.first().map_or(ink, |r| first(r.layout()).expect("読み"))]
            })
            .collect()
    }
}
