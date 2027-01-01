//! The view for writing on the grid of manuscript paper (vertical writing).
//!
//! The places of the sheets, the grid, the characters, the furigana and the 「。」 outside the line come from
//! the same layout ([`pw_export::genko`]) as the page (the author's layout version). As in horizontal
//! writing, text coordinates start at the top left of the contents of the canvas.
//!
//! A position (the number of a grapheme cluster in a paragraph) alone cannot tell the end of a line from the
//! start of the next. Showing it at the end of the line, as after pressing End, is remembered in
//! [`Sheets::at_end`] and forgotten on moving or typing.

use std::collections::HashMap;
use std::ops::Range;

use egui::{Color32, FontId, Mesh, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, accesskit, pos2, vec2};
use genko_grid::geometry::Geometry;
use genko_grid::GridSpec;
use parley::FontData;
use pw_export::genko::{self as gk, GridCell, GridFonts, ParaGrid};
use pw_export::typeset::Typeset;
use pw_model::{BaseFonts, Block, BlockAttrs, BlockId, BlockKind, Document, GridSetup, Mode, PageSetup, Position, Selection, text};

use super::suggest::{AI_BLUE, DELETE_RED, INSERT_GREEN};
use super::{COMPOSING, Canvas, INK, OpenObject, PAPER, SELECTION, SPOT, SPOT_EDGE, inline, heading_ink, shift_marks, step};
use crate::atlas::Synth;
use crate::edit;

/// Length of 1 mm at 100 % (logical coordinates).
const PX_MM: f32 = 96.0 / 25.4;
/// Space at the left and right and at the top and bottom of the sheets, and between sheets.
const EDGE: f32 = 24.0;
const SHEET_GAP: f32 = 20.0;
/// Lower limit of the text size when fitting the window.
const MIN_TEXT: f32 = 14.0;
const DESK: Color32 = Color32::from_rgb(0xDE, 0xDB, 0xD3);
/// Lines of the grid (the same color and width as on the page), and lines in a document where "Show the
/// lines" is not checked.
const GRID: Color32 = Color32::from_rgb(0xC8, 0x55, 0x3D);
const GRID_MM: f32 = 0.45 * 25.4 / 72.0;
const GRID_FAINT: Color32 = Color32::from_rgb(0xE3, 0xE0, 0xD8);
/// Background of the cells of things that are not characters in horizontal writing (tables, math, pictures),
/// and the characters on their tags.
const OTHER: Color32 = Color32::from_rgb(0xEF, 0xED, 0xE7);
const TAG: Color32 = Color32::from_rgb(0x5C, 0x58, 0x50);
/// Backgrounds of the focused clause and the other clauses during conversion.
const CLAUSE: Color32 = Color32::from_rgb(0xC9, 0xD3, 0xF5);
/// Background of characters that an AI proposal deletes.
const STRIKE: Color32 = Color32::from_rgb(0xFB, 0xE6, 0xE3);
/// The text of the footnotes shown after the text (in light ink).
const NOTE_INK: Color32 = Color32::from_rgb(0x75, 0x70, 0x67);
const CLAUSE_SOFT: Color32 = Color32::from_rgb(0xEE, 0xF1, 0xFB);

/// A paragraph that has been laid out.
struct Para {
    /// The paragraph as it was laid out (during conversion, with the characters being converted put in).
    block: Block,
    grid: ParaGrid,
    /// Font number of each character (decided when drawing).
    fonts: Option<Vec<usize>>,
    /// The line and character where typing began with a picture selected (added after the description of the
    /// picture).
    typed: Option<(u32, usize)>,
}

impl Para {
    fn typed(&self) -> (u32, usize) {
        self.typed.unwrap_or_default()
    }

    /// Characters of the text (not the descriptions of pictures).
    fn cells(&self) -> &[GridCell] {
        &self.grid.cells[self.typed().1..]
    }

    /// Number of the character at position `offset` (within [`Para::cells`]).
    fn index(&self, offset: usize) -> usize {
        self.cells().partition_point(|c| c.offset + c.len <= offset)
    }
}

struct Fonts {
    base: BaseFonts,
    /// Makes headings follow the font of the text.
    body_heading: bool,
    /// Number of the typesetting definition.
    typeset: usize,
    grid: GridFonts,
    data: Vec<FontData>,
}

/// State of the manuscript paper view.
pub(super) struct Sheets {
    pub on: bool,
    /// Zoom chosen by the person. `None` fits the width of the window.
    zoom: Option<f32>,
    /// The current zoom, and the length of 1 mm.
    shown: f32,
    scale: f32,
    setup: Option<(PageSetup, GridSetup, usize)>,
    spec: GridSpec,
    geo: Geometry,
    paras: HashMap<BlockId, Para>,
    /// First line of each paragraph, and at the end the number of all lines.
    rows: Vec<u32>,
    /// Number of lines, not counting those skipped by page breaks.
    filled: u32,
    /// Document version at the time of layout, and the space available.
    rev: u64,
    avail: Vec2,
    /// Space to the left of the sheets.
    side: f32,
    /// Shows the caret at the end of the line rather than at the start of the next.
    pub at_end: bool,
    /// Height (cells) kept while pressing ← and →.
    goal: Option<u16>,
    fonts: Option<Fonts>,
    /// The footnotes placed after the text (first line, what was laid out, font of each character), with
    /// their text and the number of lines of the main text.
    notes: Vec<(u32, ParaGrid, Option<Vec<usize>>)>,
    notes_for: (Vec<String>, u32),
    /// The card of the open proposal.
    card: Option<(String, usize)>,
    /// Number of the proposal to open after accepting or rejecting (from 0. If there is none, closes).
    next_card: Option<usize>,
    /// Whether the right edge of the sheet was shown (when it does not fit, starts from the right edge).
    pub placed: bool,
}

impl Sheets {
    pub fn new() -> Self {
        let grid = GridSetup::default();
        Self {
            on: false,
            zoom: None,
            shown: 1.0,
            scale: PX_MM,
            setup: None,
            spec: gk::grid_spec(grid, Typeset::of("ja")),
            geo: gk::geometry(PageSetup::default_for(Mode::Genko), grid),
            paras: HashMap::new(),
            rows: vec![0],
            filled: 0,
            rev: 0,
            avail: Vec2::ZERO,
            side: EDGE,
            at_end: false,
            goal: None,
            fonts: None,
            notes: Vec::new(),
            notes_for: Default::default(),
            card: None,
            next_card: None,
            placed: false,
        }
    }

    pub fn zoom(&self) -> f32 {
        self.shown
    }

    pub fn set_zoom(&mut self, z: f32) {
        self.zoom = Some(z.clamp(0.2, 3.0));
    }

    pub fn has_card(&self) -> bool {
        self.card.is_some()
    }

    /// The caret moved.
    pub fn moved(&mut self) {
        self.at_end = false;
        self.goal = None;
    }

    fn per_sheet(&self) -> u32 {
        u32::from(self.spec.lines_per_page.max(1))
    }

    fn total(&self) -> u32 {
        *self.rows.last().expect("最後に全部の行の数")
    }

    fn count(&self) -> u32 {
        let end = self.notes.last().map_or(self.total(), |n| n.0 + n.1.lines);
        end.div_ceil(self.per_sheet()).max(1)
    }

    fn paper(&self) -> Vec2 {
        vec2(self.geo.paper.width_mm as f32, self.geo.paper.height_mm as f32) * self.scale
    }

    fn cell(&self) -> f32 {
        self.geo.cell_mm as f32 * self.scale
    }

    /// Rectangle of a sheet.
    fn sheet(&self, i: u32) -> Rect {
        let size = self.paper();
        Rect::from_min_size(pos2(self.side, EDGE + i as f32 * (size.y + SHEET_GAP)), size)
    }

    /// The sheet nearest to height `y` in text coordinates.
    fn sheet_at(&self, y: f32) -> u32 {
        let i = ((y - EDGE + SHEET_GAP / 2.0) / (self.paper().y + SHEET_GAP)).floor().max(0.0);
        (i as u32).min(self.count() - 1)
    }

    /// Rectangle of a cell on line `row` (counted from the start of the document).
    fn slot_rect(&self, row: u32, slot: u16) -> Rect {
        let (x, y) = self.geo.cell_origin(row % self.per_sheet(), slot);
        let min = self.sheet(row / self.per_sheet()).min + vec2(x as f32, y as f32) * self.scale;
        Rect::from_min_size(min, Vec2::splat(self.cell()))
    }

    /// Rectangle of the cell of a character, when the paragraph starts at line `first`.
    fn cell_rect(&self, first: u32, c: &GridCell) -> Rect {
        let row = first + c.line;
        let (x, y) = gk::cell_origin(&self.geo, row, c);
        let min = self.sheet(row / self.per_sheet()).min + vec2(x as f32, y as f32) * self.scale;
        Rect::from_min_size(min, Vec2::splat(self.cell()))
    }

    /// Number of the paragraph containing line `row`, and the line within the paragraph.
    fn at_row(&self, row: u32) -> (usize, u32) {
        let i = self.rows.partition_point(|r| *r <= row).saturating_sub(1);
        (i, row - self.rows[i])
    }

    /// Numbers of the paragraphs on `sheets`.
    fn blocks_on(&self, sheets: Range<u32>) -> Range<usize> {
        let n = self.per_sheet();
        let last = self.rows.len() - 1;
        let from = self.at_row(sheets.start * n).0;
        from.min(last)..self.rows[..last].partition_point(|r| *r < sheets.end * n)
    }

    /// Rectangles of the cells of the characters in the text range `r`, joined per line.
    fn runs(&self, first: u32, p: &Para, r: Range<usize>) -> Vec<Rect> {
        let cells = p.cells();
        let from = p.index(r.start);
        let mut out: Vec<(u32, Rect)> = Vec::new();
        for c in cells[from..].iter().take_while(|c| c.offset < r.end) {
            let rect = self.cell_rect(first, c);
            match out.last_mut().filter(|l| l.0 == c.line) {
                Some(l) => l.1 = l.1.union(rect),
                None => out.push((c.line, rect)),
            }
        }
        out.into_iter().map(|l| l.1).collect()
    }
}

/// Where to show the caret.
struct Spot {
    row: u32,
    /// Cell counted from the top (at the end of a line, after the last character).
    slot: u16,
    /// Height at which to draw the line, and the left edge of the cell.
    y: f32,
    x: f32,
}

impl Canvas {
    /// Whether it is writing on the grid of manuscript paper.
    pub fn is_vertical(&self) -> bool {
        self.sheets.on
    }

    /// When writing on manuscript paper, the number of lines with characters, the number of sheets, and the
    /// sheet with the caret (from 1).
    pub fn sheet_counts(&self, doc: &Document) -> Option<(u32, u32, u32)> {
        let s = &self.sheets;
        let at = s.on.then(|| self.spot(doc, &self.sel.focus, s.at_end)).flatten()?;
        Some((s.filled, s.count(), at.row / s.per_sheet() + 1))
    }

    /// Rectangle of sheet `i` (from 0), in screen coordinates.
    pub fn sheet_rect(&self, i: u32) -> Rect {
        self.sheets.sheet(i).translate(self.origin.to_vec2())
    }

    /// Whether to use the manuscript paper view. If there is no usable font, it stays horizontal.
    pub(super) fn begin_genko(&mut self, doc: &Document) -> bool {
        let on = doc.mode == Mode::Genko && self.genko_fonts(doc);
        if on != self.sheets.on {
            self.sheets.on = on;
            self.sheets.placed = false;
            self.sheets.moved();
            self.scroll_to_caret = true;
            self.preferred_x = None;
            if on {
                self.geom.clear();
                self.tables.clear();
                self.bands.clear();
                self.picture_geoms.clear();
                self.ghosts.clear();
                self.resize = None;
            }
        }
        on
    }

    fn genko_fonts(&mut self, doc: &Document) -> bool {
        let body_heading = doc.look.as_ref().is_some_and(|l| l.body_heading);
        if self.sheets.fonts.as_ref().is_some_and(|f| f.base == doc.fonts && f.body_heading == body_heading && f.typeset == self.typeset.index() && f.grid.is_current()) {
            return true;
        }
        self.sheets.fonts = GridFonts::new(doc).ok().map(|grid| Fonts { base: doc.fonts.clone(), body_heading, typeset: self.typeset.index(), grid, data: Vec::new() });
        for p in self.sheets.paras.values_mut() {
            p.fonts = None;
        }
        for n in &mut self.sheets.notes {
            n.2 = None;
        }
        self.sheets.fonts.is_some()
    }

    /// Lays out the changed paragraphs again, and decides the size of the sheets and the lines. Returns the
    /// size of the contents.
    pub(super) fn place_genko(&mut self, doc: &Document, avail: Vec2) -> Vec2 {
        let comp = &self.composition;
        let s = &mut self.sheets;
        let setup = (doc.page_setup(), doc.grid_setup(), self.typeset.index());
        if s.setup != Some(setup) {
            s.setup = Some(setup);
            s.spec = gk::grid_spec(setup.1, self.typeset);
            s.geo = gk::geometry(setup.0, setup.1);
            s.paras.clear();
            s.notes_for = Default::default();
            s.notes.clear();
        }
        s.rev = doc.rev();
        s.avail = avail;
        s.shown = s.zoom.unwrap_or_else(|| {
            let fit = (avail.x - EDGE * 2.0) / (s.geo.paper.width_mm as f32 * PX_MM);
            // A character is 80% of the cell
            let least = MIN_TEXT / (s.geo.cell_mm as f32 * 0.8 * PX_MM);
            fit.min(1.0).max(least)
        });
        s.scale = s.shown * PX_MM;
        s.rows.clear();
        s.filled = 0;
        let mut row = 0;
        for (i, b) in doc.blocks().iter().enumerate() {
            // For a page break, skips the rest of the previous sheet and starts on the next
            row = gk::first_line(doc, i, row, &s.spec);
            s.rows.push(row);
            let now = s.paras.get(&b.id);
            let on = comp.block.as_ref() == Some(&b.id);
            let same = |p: &Para, text: &str, typed: bool| p.typed.is_some() == typed && p.block.text() == text;
            if on {
                let picture = b.is_whole();
                let attrs = if picture { BlockAttrs::new(BlockKind::Paragraph) } else { b.attrs.clone() };
                let made = Block::new(b.id.clone(), attrs, &comp.text).with_marks(shift_marks(b, comp));
                if !now.is_some_and(|p| same(p, made.text(), picture) && p.block.marks() == made.marks() && !p.block.is_whole()) {
                    let mut grid = ParaGrid::new(&made, &s.spec, self.typeset);
                    let mut typed = None;
                    if picture {
                        let mut all = ParaGrid::new(b, &s.spec, self.typeset);
                        typed = Some((all.lines, all.cells.len()));
                        all.append(grid);
                        grid = all;
                    }
                    s.paras.insert(b.id.clone(), Para { block: made, grid, fonts: None, typed });
                }
            } else {
                let alt = |b: &Block| b.picture().map(|p| p.alt.clone());
                if !now.is_some_and(|p| same(p, b.text(), false) && p.block.kind() == b.kind() && p.block.marks() == b.marks() && alt(&p.block) == alt(b)) {
                    s.paras.insert(b.id.clone(), Para { block: b.clone(), grid: ParaGrid::new(b, &s.spec, self.typeset), fonts: None, typed: None });
                }
            }
            row += s.paras[&b.id].grid.lines;
            s.filled += s.paras[&b.id].grid.lines;
        }
        s.rows.push(row);
        let notes: Vec<&str> = doc.blocks().iter().flat_map(Block::footnotes).map(|n| n.1).collect();
        if s.notes_for.1 != row || !s.notes_for.0.iter().eq(&notes) {
            s.notes = gk::note_grids(doc, row, &s.spec, self.typeset).into_iter().map(|(first, g)| (first, g, None)).collect();
            s.notes_for = (notes.into_iter().map(String::from).collect(), row);
        }
        s.filled += s.notes.iter().map(|n| n.1.lines).sum::<u32>();
        if s.paras.len() != doc.blocks().len() {
            let alive: std::collections::HashSet<&BlockId> = doc.blocks().iter().map(|b| &b.id).collect();
            s.paras.retain(|k, _| alive.contains(k));
        }
        let paper = s.paper();
        s.side = ((avail.x - paper.x) / 2.0).max(EDGE);
        let bottom = s.sheet(s.count() - 1).bottom() + EDGE;
        vec2((paper.x + EDGE * 2.0).max(avail.x), bottom.max(avail.y))
    }

    /// Numbers of the proposals (within [`Canvas::suggestions`]), in the order of the document.
    fn suggestion_order(&self, doc: &Document) -> Vec<usize> {
        let mut all: Vec<(usize, usize)> = self.suggestions.iter().enumerate().filter_map(|(i, s)| Some((doc.index_of(&s.block)?, i))).collect();
        all.sort_unstable();
        all.into_iter().map(|a| a.1).collect()
    }

    /// Where the characters of a proposal are (text coordinates).
    fn suggestion_place(&self, doc: &Document, s: &super::Suggestion) -> Option<Rect> {
        if let Some(r) = s.strike.first().and_then(|r| self.genko_runs(doc, &s.block, r.clone()).first().copied()) {
            return Some(r);
        }
        let at = Position::new(s.block.clone(), s.insert.first().copied().unwrap_or(0));
        let c = self.spot(doc, &at, true)?;
        Some(Rect::from_min_size(pos2(c.x, c.y), Vec2::splat(self.sheets.cell())))
    }

    /// The card of the open proposal: number (from 1), number of proposals, where the characters are (screen
    /// coordinates), and the proposal.
    pub fn open_card(&self, doc: &Document) -> Option<(usize, usize, Rect, &super::Suggestion)> {
        let key = self.sheets.card.as_ref().filter(|_| self.sheets.on)?;
        let order = self.suggestion_order(doc);
        let n = order.iter().position(|i| self.suggestions[*i].key == *key)?;
        let s = &self.suggestions[order[n]];
        Some((n + 1, order.len(), self.suggestion_place(doc, s)?.translate(self.origin.to_vec2()), s))
    }

    pub fn close_card(&mut self) {
        self.sheets.card = None;
    }

    /// Opens the card of a proposal for paragraph `id` (when writing on manuscript paper).
    pub fn open_card_at(&mut self, id: &BlockId) {
        self.sheets.card = self.suggestions.iter().find(|s| s.block == *id && self.sheets.on).map(|s| s.key.clone());
    }

    /// The open proposal was decided, so opens the card of the next one. Closes if it was the last.
    pub fn next_card(&mut self, doc: &Document) {
        self.sheets.next_card = self.open_card(doc).map(|c| c.0 - 1);
        self.sheets.card = None;
    }

    /// Decides the card to open next (after the list of proposals changed).
    pub(super) fn update_card(&mut self, doc: &Document) {
        if let Some(n) = self.sheets.next_card.take()
            && let Some(s) = self.suggestion_order(doc).get(n).map(|i| &self.suggestions[*i])
        {
            self.sheets.card = Some(s.key.clone());
            let at = s.strike.first().map(|r| r.start).or(s.insert.first().copied()).unwrap_or(0);
            let at = Position::new(s.block.clone(), at);
            self.reveal(super::Reveal::Near(at));
        }
        if self.sheets.card.as_ref().is_some_and(|k| !self.suggestions.iter().any(|s| s.key == *k)) {
            self.sheets.card = None;
        }
    }

    /// Lines through characters to delete, lines where something is added, and tags above the lines.
    fn paint_marks(&mut self, ui: &mut Ui, doc: &Document, blocks: Range<usize>, o: Vec2, vp: Rect) {
        let painter = ui.painter_at(ui.clip_rect());
        let shown = |r: &Rect| r.bottom() >= vp.top() && r.top() <= vp.bottom();
        // Range of numbers for each paragraph
        let mut tags: Vec<(usize, Range<usize>)> = Vec::new();
        let order = self.suggestion_order(doc);
        for (n, i) in order.iter().enumerate() {
            let s = &self.suggestions[*i];
            let Some(b) = doc.index_of(&s.block).filter(|b| blocks.contains(b)) else { continue };
            match tags.last_mut().filter(|t| t.0 == b) {
                Some(t) => t.1.end = n + 1,
                None => tags.push((b, n..n + 1)),
            }
            for r in s.strike.iter().flat_map(|r| self.genko_runs(doc, &s.block, r.clone())).filter(shown) {
                let r = r.translate(o);
                painter.vline(r.center().x, r.y_range(), Stroke::new(1.5, DELETE_RED));
            }
            for at in &s.insert {
                if let Some(c) = self.spot(doc, &Position::new(s.block.clone(), *at), true) {
                    let r = Rect::from_min_size(pos2(c.x, c.y - 1.5), vec2(self.sheets.cell(), 3.0));
                    painter.rect_filled(r.translate(o), 0.0, INSERT_GREEN);
                }
            }
        }
        // Decide where the "proposal" labels go first
        let tags: Vec<_> = tags
            .into_iter()
            .map(|(b, r)| {
                let square = self.sheets.slot_rect(self.sheets.rows[b], 0);
                let open = r.clone().find(|n| self.sheets.card.as_ref() == Some(&self.suggestions[order[*n]].key));
                let short = if r.len() == 1 { pw_i18n::t!("sheet-suggestion-tag", n = r.start + 1) } else { pw_i18n::t!("sheet-suggestions-tag", from = r.start + 1, to = r.end) };
                let text = self.tag_text(ui, short, if open.is_some() { Color32::WHITE } else { AI_BLUE }, 8.0);
                let kind = doc.blocks()[b].kind();
                // Shown over the tags of tables and pictures
                let up = if kind.cell().is_some() || kind == BlockKind::Picture { 18.0 } else { 3.0 };
                let size = text.size() + vec2(8.0, 3.0);
                let at = Rect::from_min_size(pos2(square.center().x - size.x / 2.0, square.top() - up - size.y), size);
                (b, r, open, text, at)
            })
            .collect();
        // The page break label. If there is a "proposal", "table" or "image" label, it goes to the right of
        // it; if it would hit a label of the neighboring line, it is moved right or up
        let mut taken: Vec<Rect> = tags.iter().map(|t| t.4.translate(o)).collect();
        let table = |i: usize| doc.blocks()[i].kind().cell().map(|c| c.table);
        for i in blocks.clone().filter(|i| doc.blocks()[*i].picture().is_some() || table(*i).is_some_and(|t| *i == 0 || table(i - 1) != Some(t))) {
            let top = self.sheets.slot_rect(self.sheets.rows[i], 0).center_top() - vec2(0.0, 3.0);
            taken.push(Rect::from_min_max(top - vec2(12.0, 14.0), top + vec2(12.0, 0.0)).translate(o));
        }
        for i in blocks.clone() {
            let Some(look) = self.break_look(doc, i) else { continue };
            let b = &doc.blocks()[i];
            let beside = tags.iter().any(|t| t.0 == i) || b.kind().cell().is_some() || b.picture().is_some();
            let square = self.sheets.slot_rect(self.sheets.rows[i], 0);
            if shown(&square.expand(40.0)) {
                self.paint_break_tag(ui, &b.id, square.translate(o), beside, look, &mut taken);
            }
        }
        for (b, r, open, text, at) in tags {
            let full = if r.len() == 1 { pw_i18n::t!("sheet-suggestion", n = r.start + 1) } else { pw_i18n::t!("sheet-suggestions", from = r.start + 1, to = r.end) };
            let (fill, ink) = if open.is_some() { (AI_BLUE, Color32::WHITE) } else { (Color32::WHITE, AI_BLUE) };
            if !shown(&at) {
                continue;
            }
            let at = at.translate(o);
            let id = ui.scope_id().with(("pw-sheet-tag", doc.blocks()[b].id.as_str()));
            let resp = ui.interact(at.expand(2.0), id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &full));
            painter.rect(at, 3.0, fill, Stroke::new(1.0, AI_BLUE), egui::StrokeKind::Inside);
            painter.galley(at.min + vec2(4.0, 1.5), text, ink);
            if resp.has_focus() {
                painter.rect_stroke(at.expand(2.0), 4.0, Stroke::new(2.0, AI_BLUE), egui::StrokeKind::Outside);
            }
            if resp.clicked() {
                // If the same line has several, each press goes to the next
                let to = open.map_or(r.start, |n| if n + 1 < r.end { n + 1 } else { r.start });
                self.sheets.card = Some(self.suggestions[order[to]].key.clone());
                self.request_focus = true;
            }
        }
    }

    /// Characters of a tag. Made smaller if they do not fit the width of the line (cell and line gap).
    fn tag_text(&self, ui: &Ui, t: String, color: Color32, pad: f32) -> std::sync::Arc<egui::Galley> {
        let room = (self.sheets.geo.cell_mm + self.sheets.geo.gap_mm) as f32 * self.sheets.scale - 2.0 - pad;
        let lay = |t: String, size: f32| ui.fonts_mut(|f| f.layout_no_wrap(t, FontId::proportional(size), color));
        let g = lay(t.clone(), 11.0);
        if g.size().x <= room { g } else { lay(t, (11.0 * room / g.size().x).max(8.0)) }
    }

    /// A paragraph and its number.
    fn para(&self, doc: &Document, id: &BlockId) -> Option<(usize, u32, &Para)> {
        let i = doc.index_of(id)?;
        Some((i, *self.sheets.rows.get(i)?, self.sheets.paras.get(id)?))
    }

    /// Where to show the caret of position `p`. If `at_end`, at the end of the line rather than at the start
    /// of the next.
    fn spot(&self, doc: &Document, p: &Position, at_end: bool) -> Option<Spot> {
        let s = &self.sheets;
        let (_, first, para) = self.para(doc, &p.block)?;
        let cells = para.cells();
        let i = para.index(p.offset);
        let before = i.checked_sub(1).and_then(|i| cells.get(i));
        let next = cells.get(i).filter(|c| !(at_end && before.is_some_and(|b| b.line != c.line)));
        Some(match (next, before) {
            (Some(c), _) => {
                let r = s.cell_rect(first, c);
                Spot { row: first + c.line, slot: c.slot, y: r.top(), x: r.left() }
            }
            (None, Some(c)) => {
                let r = s.cell_rect(first, c);
                Spot { row: first + c.line, slot: c.slot + 1, y: r.bottom(), x: r.left() }
            }
            (None, None) => {
                let row = first + para.typed().0;
                let r = s.slot_rect(row, 0);
                Spot { row, slot: 0, y: r.top(), x: r.left() }
            }
        })
    }

    /// Rectangle of the caret (text coordinates).
    pub(super) fn genko_caret(&self, doc: &Document, p: &Position) -> Option<Rect> {
        let end = self.sheets.at_end && *p == self.sel.focus && self.composition.block.is_none();
        let c = self.spot(doc, p, end)?;
        Some(Rect::from_min_size(pos2(c.x - 2.0, c.y - 1.0), vec2(self.sheets.cell() + 4.0, 2.0)))
    }

    /// Before or after the character that `pick` chose on line `line` of paragraph `i`. If after and the line
    /// goes on, also returns true.
    fn on_line(&self, doc: &Document, i: usize, line: u32, pick: impl Fn(&[GridCell], u32) -> (usize, bool)) -> Option<(Position, bool)> {
        let b = doc.blocks().get(i)?;
        let para = self.sheets.paras.get(&b.id)?;
        // Lines skipped by a page break belong to the end of the previous paragraph
        if line >= para.grid.lines {
            if let Some(p) = i.checked_sub(1).filter(|_| doc.is_hidden(i)).map(|j| &doc.blocks()[j]) {
                return Some((Position::new(p.id.clone(), p.len()), false));
            }
            return Some((Position::new(b.id.clone(), if b.picture().is_some() { 0 } else { para.block.len() }), false));
        }
        let range = para.grid.line_cells(line);
        // The description of a picture is one object
        if range.is_empty() || b.picture().is_some() {
            return Some((Position::new(b.id.clone(), 0), false));
        }
        let (at, after) = pick(&para.grid.cells[range.clone()], self.sheets.rows[i]);
        let at = range.start + at;
        let c = &para.grid.cells[at];
        let offset = if after { c.offset + c.len } else { c.offset };
        let more = after && at + 1 == range.end && range.end < para.grid.cells.len();
        Some((Position::new(b.id.clone(), offset), more))
    }

    /// The position nearest to a point in text coordinates. Also returns true if it is shown at the end of
    /// the line.
    pub(super) fn genko_hit(&self, doc: &Document, p: Pos2) -> Option<(Position, bool)> {
        let s = &self.sheets;
        let row = self.row_at(p);
        if row >= s.total() {
            return Some((end_of(doc), false));
        }
        let (i, line) = s.at_row(row);
        self.on_line(doc, i, line, |cells, first| {
            let at = cells.iter().rposition(|c| s.cell_rect(first, c).top() <= p.y).unwrap_or(0);
            // Math is one object however many cells it takes
            let same = |c: &&GridCell| c.offset == cells[at].offset;
            let from = at - cells[..at].iter().rev().take_while(same).count();
            let to = at + cells[at + 1..].iter().take_while(same).count();
            let middle = (s.cell_rect(first, &cells[from]).top() + s.cell_rect(first, &cells[to]).bottom()) / 2.0;
            if p.y > middle { (to, true) } else { (from, false) }
        })
    }

    /// The line nearest to a point (including lines without characters).
    fn row_at(&self, p: Pos2) -> u32 {
        let s = &self.sheets;
        let sheet = s.sheet_at(p.y);
        let g = &s.geo;
        let right = g.origin_x_mm + g.grid_width_mm() - g.gap_mm / 2.0;
        let x = f64::from((p.x - s.side) / s.scale);
        let line = ((right - x) / (g.cell_mm + g.gap_mm)).floor().clamp(0.0, f64::from(s.per_sheet() - 1));
        sheet * s.per_sheet() + line as u32
    }

    /// Position of the cell at `slot` from the top of line `row`. If the line is short, its end.
    fn at_slot(&self, doc: &Document, row: u32, slot: u16) -> Option<(Position, bool)> {
        let (i, line) = self.sheets.at_row(row);
        self.on_line(doc, i, line, |cells, _| match cells.iter().position(|c| c.slot >= slot) {
            Some(at) => (at, false),
            None => (cells.len() - 1, true),
        })
    }

    /// Keys that move the caret. True if handled.
    pub(super) fn genko_key(&mut self, doc: &Document, key: egui::Key, m: egui::Modifiers) -> bool {
        use egui::Key as K;
        // Counts after putting in the characters typed earlier in the same frame
        if self.sheets.rev != doc.rev() {
            self.place_genko(doc, self.sheets.avail);
        }
        let focus = self.sel.focus.clone();
        match key {
            K::ArrowDown | K::ArrowUp => {
                let fwd = key == K::ArrowDown;
                let p = if !m.shift && !self.sel.is_caret() {
                    let (s, e) = edit::ordered(doc, &self.sel);
                    if fwd { e } else { s }
                } else {
                    // Characters set side by side move as one
                    let mut p = step(doc, &focus, fwd, m.command);
                    if let Some(r) = doc.block(&p.block).and_then(|b| b.tcy_ranges().into_iter().find(|r| r.start < p.offset && p.offset < r.end)) {
                        p.offset = if fwd { r.end } else { r.start };
                    }
                    p
                };
                self.move_to(p, m.shift);
            }
            K::ArrowLeft | K::ArrowRight | K::PageDown | K::PageUp => {
                let Some(at) = self.spot(doc, &focus, self.sheets.at_end) else { return true };
                let goal = self.sheets.goal.unwrap_or(at.slot);
                let by = if matches!(key, K::PageDown | K::PageUp) { i64::from(self.sheets.per_sheet()) } else { 1 };
                let by = if matches!(key, K::ArrowLeft | K::PageDown) { by } else { -by };
                let mut row = i64::from(at.row);
                // Inside math or a picture, moves by lines until the position changes
                let to = loop {
                    row += by;
                    if row < 0 {
                        break (Position::new(doc.blocks()[0].id.clone(), 0), false);
                    } else if row >= i64::from(self.sheets.total()) {
                        break (end_of(doc), false);
                    }
                    // When moving line by line, jumps over the lines skipped by page breaks
                    let (i, line) = self.sheets.at_row(row as u32);
                    if by.abs() == 1 && self.sheets.paras.get(&doc.blocks()[i].id).is_some_and(|p| line >= p.grid.lines) {
                        continue;
                    }
                    match self.at_slot(doc, row as u32, goal) {
                        Some(t) if t.0 != focus => break t,
                        Some(_) => {}
                        None => return true,
                    }
                };
                self.move_to(to.0, m.shift);
                self.sheets.at_end = to.1;
                self.sheets.goal = Some(goal);
            }
            K::Home | K::End if !m.command => {
                let Some(at) = self.spot(doc, &focus, self.sheets.at_end) else { return true };
                let slot = if key == K::Home { 0 } else { u16::MAX };
                let Some((p, end)) = self.at_slot(doc, at.row, slot) else { return true };
                self.move_to(p, m.shift);
                self.sheets.at_end = end;
            }
            _ => return false,
        }
        true
    }

    /// Rectangle of each grapheme cluster in the text of paragraph `id` as shown (text coordinates).
    pub(super) fn genko_char_rects(&self, doc: &Document, id: &BlockId) -> Vec<Rect> {
        let Some((_, first, para)) = self.para(doc, id) else { return Vec::new() };
        let txt = self.shown_text(doc, id);
        if para.block.text() != txt {
            return Vec::new();
        }
        let s = &self.sheets;
        let mut last = s.slot_rect(first + para.typed().0, 0);
        last.max.y = last.min.y;
        (0..text::grapheme_len(txt))
            .map(|i| {
                // When one object takes several cells, the part on the first line
                if let Some(r) = s.runs(first, para, i..i + 1).first() {
                    last = *r;
                    return last;
                }
                Rect::from_min_max(last.left_bottom(), last.right_bottom())
            })
            .collect()
    }

    /// Rectangles of a range within a paragraph, joined per line (text coordinates).
    pub(super) fn genko_runs(&self, doc: &Document, id: &BlockId, r: Range<usize>) -> Vec<Rect> {
        self.para(doc, id).map(|(_, first, p)| self.sheets.runs(first, p, r)).unwrap_or_default()
    }

    /// Rectangle of a footnote number (in text coordinates).
    fn note_rect(&self, n: &gk::NoteNumber) -> Rect {
        let s = &self.sheets;
        let at = s.sheet(n.line / s.per_sheet()).min + vec2(n.x as f32, n.y as f32) * s.scale;
        Rect::from_min_size(at, Vec2::splat(n.size as f32 * s.scale))
    }

    /// The footnote under a point (its number in the text, or its text after the main text).
    pub(super) fn genko_note(&self, doc: &Document, p: Pos2) -> Option<(BlockId, usize, Rect)> {
        let s = &self.sheets;
        let sheet = s.sheet_at(p.y);
        for i in s.blocks_on(sheet..sheet + 1) {
            let b = doc.blocks().get(i)?;
            let para = s.paras.get(&b.id)?;
            for n in para.grid.note_numbers(s.rows[i], &s.geo) {
                let r = self.note_rect(&n);
                if r.expand(((inline::NOTE_HIT - r.width()) / 2.0).max(0.0)).contains(p) {
                    return Some((b.id.clone(), n.offset, r));
                }
            }
        }
        let hit = s.notes.iter().enumerate().find_map(|(i, (first, g, _))| {
            let r = g.cells.iter().map(|c| s.cell_rect(*first, c)).find(|r| r.expand2(vec2(s.cell() * 0.2, 0.0)).contains(p))?;
            Some((i, r))
        });
        let (i, r) = hit?;
        let all = doc.blocks().iter().flat_map(|b| b.footnotes().into_iter().map(move |n| (&b.id, n.0)));
        all.into_iter().nth(i).map(|(id, at)| (id.clone(), at, r))
    }

    /// The thing under a point that is edited in a window.
    pub(super) fn genko_object(&self, doc: &Document, p: Pos2) -> Option<OpenObject> {
        let s = &self.sheets;
        let sheet = s.sheet_at(p.y);
        for i in s.blocks_on(sheet..sheet + 1) {
            let b = doc.blocks().get(i)?;
            let para = s.paras.get(&b.id)?;
            let first = s.rows[i];
            if let Some(c) = para.grid.cells.iter().find(|c| s.cell_rect(first, c).contains(p)) {
                if b.picture().is_some() {
                    return Some(OpenObject::Picture(b.id.clone()));
                }
                return b.math_at(c.offset).map(|_| OpenObject::Math(b.id.clone(), c.offset));
            }
            if b.picture().is_some() && para.grid.cells.is_empty() && self.empty_picture(first).contains(p) {
                return Some(OpenObject::Picture(b.id.clone()));
            }
            for r in para.grid.ruby(first, &s.geo) {
                let at = s.sheet(r.line / s.per_sheet()).min + vec2(r.x as f32, r.y as f32) * s.scale;
                if Rect::from_min_size(at, Vec2::splat(r.size as f32 * s.scale)).contains(p) {
                    return Some(OpenObject::Ruby(b.id.clone(), r.base.clone()));
                }
            }
        }
        None
    }

    /// The line of a picture without a description (all of one line).
    fn empty_picture(&self, row: u32) -> Rect {
        let s = &self.sheets;
        s.slot_rect(row, 0).union(s.slot_rect(row, s.spec.chars_per_line.saturating_sub(1)))
    }

    /// The first character of the first sheet in the visible range `vp`.
    pub(super) fn genko_top(&self, doc: &Document, y: f32) -> Option<Position> {
        let s = &self.sheets;
        let mut row = s.sheet_at(y) * s.per_sheet();
        // If only the lower part of the sheet is visible, the next sheet
        let sheet = s.sheet(s.sheet_at(y));
        if y > sheet.bottom() - s.cell() && row + s.per_sheet() < s.total() {
            row += s.per_sheet();
        }
        self.at_slot(doc, row, 0).map(|t| t.0)
    }

    /// Where [`Reveal::Top`](super::Reveal) shows. The top of the sheet if it fits the window, otherwise
    /// around the caret.
    pub(super) fn genko_reveal(&self, doc: &Document, p: &Position) -> Option<(Rect, egui::Align)> {
        let caret = self.genko_caret(doc, p)?;
        let sheet = self.sheets.sheet(self.sheets.sheet_at(caret.center().y));
        // The previous sheet is not shown even with large sheets (if it were, it would become the place being
        // looked at)
        let mut y = sheet.top() - SHEET_GAP / 2.0;
        if sheet.height() > self.view.height() {
            y = y.max(caret.center().y - self.view.height() / 2.0);
        }
        let at = pos2(caret.center().x - self.view.width() / 2.0, y);
        Some((Rect::from_min_size(at, Vec2::splat(1.0)), egui::Align::TOP))
    }

    /// Rectangle of the canvas (text coordinates).
    pub(super) fn genko_area(&self) -> Rect {
        let s = &self.sheets;
        s.sheet(0).union(s.sheet(s.count() - 1))
    }

    /// Draws the visible sheets.
    pub(super) fn paint_genko(&mut self, ui: &mut Ui, doc: &Document, rect: Rect, vp: Rect) {
        let painter = ui.painter_at(ui.clip_rect());
        painter.rect_filled(rect.union(ui.clip_rect()), 0.0, DESK);
        let o = rect.min.to_vec2();
        let ppp = ui.ctx().pixels_per_point();
        let sheets = self.sheets.sheet_at(vp.top())..self.sheets.sheet_at(vp.bottom()) + 1;
        let blocks = self.sheets.blocks_on(sheets.clone());
        let (sel_s, sel_e) = edit::ordered(doc, &self.sel);
        let (i_s, i_e) = (doc.index_of(&sel_s.block).unwrap_or(0), doc.index_of(&sel_e.block).unwrap_or(0));

        for i in sheets.clone() {
            let r = self.sheets.sheet(i).translate(o);
            painter.add(egui::Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(40) }.as_shape(r, 0.0));
            painter.rect_filled(r, 0.0, PAPER);
        }
        // Background color
        let on_sheets = |r: &Rect| r.bottom() >= vp.top() - 200.0 && r.top() <= vp.bottom() + 200.0;
        let fill = |r: Rect, c: Color32| {
            if on_sheets(&r) {
                painter.rect_filled(r.translate(o), 0.0, c);
            }
        };
        let s = &self.sheets;
        for i in blocks.clone() {
            let b = &doc.blocks()[i];
            let (first, para) = (s.rows[i], &s.paras[&b.id]);
            if b.kind().cell().is_some() || b.picture().is_some() {
                let shown = para.typed().1.max(if para.typed.is_some() { 0 } else { para.grid.cells.len() });
                for c in &para.grid.cells[..shown] {
                    fill(s.cell_rect(first, c), OTHER);
                }
                if shown == 0 {
                    fill(if b.picture().is_some() { self.empty_picture(first) } else { s.slot_rect(first, 0) }, OTHER);
                }
            } else {
                for c in para.cells().iter().filter(|c| para.block.math_at(c.offset).is_some()) {
                    fill(s.cell_rect(first, c), OTHER);
                }
            }
        }
        for (i, (id, r)) in self.spots.0.iter().enumerate() {
            if !doc.index_of(id).is_some_and(|n| blocks.contains(&n)) {
                continue;
            }
            let current = self.spots.1 == Some(i);
            for r in self.genko_runs(doc, id, r.clone()) {
                fill(r, if current { SELECTION } else { SPOT });
            }
        }
        for i in blocks.clone().filter(|i| !self.sel.is_caret() && (i_s..=i_e).contains(i)) {
            let b = &doc.blocks()[i];
            let (first, para) = (s.rows[i], &s.paras[&b.id]);
            if b.picture().is_some() {
                for c in &para.grid.cells {
                    fill(s.cell_rect(first, c), SELECTION);
                }
                if para.grid.cells.is_empty() {
                    fill(self.empty_picture(first), SELECTION);
                }
                continue;
            }
            let from = if i == i_s { sel_s.offset } else { 0 };
            let to = if i == i_e { sel_e.offset } else { usize::MAX };
            for r in s.runs(first, para, from..to) {
                fill(r, SELECTION);
            }
            // Show that the end of the paragraph is selected too
            if i < i_e
                && let Some(c) = self.spot(doc, &Position::new(b.id.clone(), b.len()), true)
            {
                fill(Rect::from_min_size(pos2(c.x, c.y), vec2(s.cell(), 6.0 * s.shown)), SELECTION);
            }
        }
        for s in &self.suggestions {
            if doc.index_of(&s.block).is_some_and(|n| blocks.contains(&n)) {
                for r in s.strike.iter().flat_map(|r| self.genko_runs(doc, &s.block, r.clone())) {
                    fill(r, STRIKE);
                }
            }
        }
        let clauses = self.clauses();
        if let Some(id) = &self.composition.block {
            for (r, target) in &clauses {
                for r in self.genko_runs(doc, id, r.clone()) {
                    fill(r, if *target { CLAUSE } else { CLAUSE_SOFT });
                }
            }
        }
        // The grid
        for i in sheets.clone() {
            self.paint_grid(&painter, i, o, vp, ppp, doc.grid_setup().ruled);
        }
        self.paint_cells(ui, doc, blocks.clone(), sheets.clone(), o, vp);
        self.paint_marks(ui, doc, blocks.clone(), o, vp);
        // The frame of the current one of the words found
        if let Some((id, r)) = self.spots.1.and_then(|i| self.spots.0.get(i)) {
            for r in self.genko_runs(doc, id, r.clone()) {
                painter.rect_stroke(r.translate(o), 0.0, Stroke::new(1.0, SPOT_EDGE), egui::StrokeKind::Inside);
            }
        }
        // Lines of the clauses being converted (at the right of the cells, broken between clauses)
        if let Some(id) = &self.composition.block {
            for (i, (r, target)) in clauses.iter().enumerate() {
                let w = if *target { 3.0 } else { 1.0 };
                for (n, r) in self.genko_runs(doc, id, r.clone()).into_iter().enumerate() {
                    let r = r.translate(o);
                    let top = r.top() + if i > 0 && n == 0 { 3.0 } else { 0.0 };
                    painter.vline(r.right() + 1.0 + w / 2.0, top..=r.bottom(), Stroke::new(w, COMPOSING));
                }
            }
        }
        self.paint_genko_caret(ui, &painter, doc, o);
    }

    /// The clauses being converted (if not divided, the whole conversion).
    fn clauses(&self) -> Vec<(Range<usize>, bool)> {
        let c = &self.composition;
        if c.block.is_none() {
            Vec::new()
        } else if c.clauses.is_empty() {
            vec![(c.range.clone(), false)]
        } else {
            c.clauses.clone()
        }
    }

    fn paint_genko_caret(&mut self, ui: &Ui, painter: &egui::Painter, doc: &Document, o: Vec2) {
        self.caret_rect = None;
        let focus = match &self.composition.block {
            Some(b) => Position::new(b.clone(), self.composition.caret),
            None => self.sel.focus.clone(),
        };
        let picture = doc.block(&focus.block).filter(|b| b.picture().is_some() && self.composition.block.is_none());
        if let Some(b) = picture {
            // A picture is selected as one object
            let Some((_, first, para)) = self.para(doc, &b.id) else { return };
            let s = &self.sheets;
            let mut rects: Vec<Rect> = Vec::new();
            let mut line = None;
            for c in &para.grid.cells {
                let r = s.cell_rect(first, c);
                match rects.last_mut().filter(|_| line == Some(c.line)) {
                    Some(l) => *l = l.union(r),
                    None => rects.push(r),
                }
                line = Some(c.line);
            }
            if rects.is_empty() {
                rects.push(self.empty_picture(first));
            }
            self.caret_rect = Some(rects[0].translate(o));
            if self.sel.is_caret() {
                for r in rects {
                    painter.rect_stroke(r.translate(o), 0.0, Stroke::new(2.0, SPOT_EDGE), egui::StrokeKind::Outside);
                }
            }
            return;
        }
        let Some(r) = self.genko_caret(doc, &focus) else { return };
        let r = r.translate(o);
        self.caret_rect = Some(r);
        if (self.focused && (ui.input(|i| i.time) * 2.0) as i64 % 2 == 0 || self.hold_caret) && self.picked_break.is_none() && !self.paint_overwrite(painter, doc) {
            painter.rect_filled(r, 0.0, INK);
        }
    }

    fn paint_grid(&self, painter: &egui::Painter, sheet: u32, o: Vec2, vp: Rect, ppp: f32, ruled: bool) {
        let s = &self.sheets;
        let n = s.per_sheet();
        // Lines are aligned to screen pixels, and drawn lighter when thinner than one pixel
        let px = GRID_MM * s.scale * ppp;
        let (w, color) = if ruled { (px.round().max(1.0) / ppp, GRID.gamma_multiply(px.clamp(0.35, 1.0))) } else { (1.0 / ppp, GRID_FAINT) };
        let snap = |v: f32| (v * ppp).round() / ppp;
        let mut mesh = Mesh::default();
        for line in 0..n {
            let top = s.slot_rect(sheet * n + line, 0).translate(o);
            let (l, r) = (snap(top.left()), snap(top.right()));
            let mut ys: Vec<f32> = Vec::new();
            for slot in 0..=s.spec.chars_per_line {
                ys.push(snap(top.top() + f32::from(slot) * s.cell()));
            }
            let (t, b) = (ys[0], ys[ys.len() - 1]);
            for x in [l, r] {
                mesh.add_colored_rect(Rect::from_min_max(pos2(x, t), pos2(x + w, b + w)), color);
            }
            for y in ys.into_iter().filter(|y| *y >= vp.top() + o.y - 2.0 && *y <= vp.bottom() + o.y + 2.0) {
                mesh.add_colored_rect(Rect::from_min_max(pos2(l + w, y), pos2(r, y + w)), color);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    /// Characters, furigana, and the tags of tables and pictures.
    fn paint_cells(&mut self, ui: &Ui, doc: &Document, blocks: Range<usize>, sheets: Range<u32>, o: Vec2, vp: Rect) {
        let painter = ui.painter_at(ui.clip_rect());
        let ppp = ui.ctx().pixels_per_point();
        let Some(mut fonts) = self.sheets.fonts.take() else { return };
        let mut atlas = std::mem::take(&mut self.atlas);
        let mut mesh = Mesh::default();
        if let Some(t) = atlas.texture_id() {
            mesh.texture_id = t;
        }
        let rows = sheets.start * self.sheets.per_sheet()..sheets.end * self.sheets.per_sheet();
        let body = fonts.grid.body();
        let mut put = |fonts: &mut Fonts, font: usize, r: Rect, size: f32, text: &str, tcy: bool, color: Color32| {
            let made = fonts.grid.cell(font, (r.left(), r.top(), r.width()), size, text, tcy);
            for f in &fonts.grid.fonts()[fonts.data.len()..] {
                fonts.data.push(inline::font_data(&(f.data.clone(), f.index)));
            }
            let synth = Synth { squeeze: if made.run.hscale < 1.0 { (made.run.hscale * 100.0).round() as u8 } else { 0 }, ..Synth::default() };
            for g in &made.run.glyphs {
                atlas.add_glyph(&mut mesh, &fonts.data[font], &[], u32::from(g.id), made.run.size * ppp, synth, pos2(g.x, made.run.baseline), ppp, color);
            }
            made
        };
        // Colors the selected number
        let (from, to) = edit::ordered(doc, &self.sel);
        let ends = (doc.index_of(&from.block).unwrap_or(0), doc.index_of(&to.block).unwrap_or(0));
        let held = |id: &BlockId, at: usize| {
            doc.index_of(id).is_some_and(|i| (ends.0, from.offset) <= (i, at) && (i, at) < (ends.1, to.offset))
        };
        let mut tags = Vec::new();
        let mut links: Vec<([f32; 4], Color32)> = Vec::new();
        let mut table = blocks.start.checked_sub(1).and_then(|i| doc.blocks()[i].kind().cell()).map(|c| c.table);
        for i in blocks {
            let b = &doc.blocks()[i];
            let first = self.sheets.rows[i];
            let ink = match (&doc.look, b.kind()) {
                (Some(l), BlockKind::Heading(n)) => heading_ink(l, n),
                _ => INK,
            };
            // The font for a character is decided when it is first drawn
            let mut para = self.sheets.paras.remove(&b.id).expect("組んだ段落");
            let picked = para.fonts.get_or_insert_with(|| para.grid.cells.iter().map(|c| fonts.grid.pick(&para.grid, c)).collect());
            let s = &self.sheets;
            let size = s.cell() * 0.8;
            let mut last: Option<pw_page::Cell> = None;
            for (c, font) in para.grid.cells.iter().zip(picked.iter()) {
                let r = s.cell_rect(first, c);
                if rows.contains(&(first + c.line)) && r.bottom() > vp.top() - 20.0 && r.top() < vp.bottom() + 20.0 {
                    let made = put(&mut fonts, *font, r.translate(o), size, para.grid.char(c), c.tcy, ink);
                    links.extend(last.and_then(|l| fonts.grid.dash_link(&l, &made)).map(|r| (r, ink)));
                    last = Some(made);
                }
            }
            for r in para.grid.ruby(first, &s.geo).into_iter().filter(|r| rows.contains(&r.line)) {
                let at = s.sheet(r.line / s.per_sheet()).min + vec2(r.x as f32, r.y as f32) * s.scale;
                let side = r.size as f32 * s.scale;
                put(&mut fonts, body, Rect::from_min_size(at, Vec2::splat(side)).translate(o), side, r.text, false, ink);
            }
            let numbers = para.grid.note_numbers(first, &s.geo);
            let before = if numbers.is_empty() { 0 } else { doc.footnotes_before(i) };
            for n in numbers.into_iter().filter(|n| rows.contains(&n.line)) {
                let r = self.note_rect(&n).translate(o);
                if held(&b.id, n.offset) {
                    painter.rect_filled(r, 0.0, SELECTION);
                }
                let struck = self.suggestions.iter().any(|s| s.block == b.id && s.strike.iter().any(|r| r.contains(&n.offset)));
                let color = if struck { DELETE_RED } else { inline::NOTE_COLOR };
                put(&mut fonts, body, r, r.width(), &(before + n.index + 1).to_string(), true, color);
            }
            let cell = b.kind().cell().map(|c| c.table);
            let tag = if b.picture().is_some() {
                if para.grid.cells.len() == para.typed().1 && para.typed().1 == 0 {
                    // If the description is empty, says so faintly, only in the writing view
                    let t = pw_i18n::tr("sheet-picture-no-alt");
                    let n = text::grapheme_len(&t).max(1) as f32;
                    let all = self.empty_picture(first);
                    let step = (all.height() / n).min(s.cell());
                    for (k, g) in text::graphemes(&t).into_iter().enumerate() {
                        let r = Rect::from_min_size(pos2(all.center().x - step / 2.0, all.top() + step * k as f32), Vec2::splat(step));
                        let font = fonts.grid.pick_char(g.chars().next().unwrap_or(' '));
                        put(&mut fonts, font, r.translate(o), step * 0.8, g, false, TAG.gamma_multiply(0.7));
                    }
                }
                Some("sheet-picture")
            } else {
                (cell.is_some() && cell != table).then_some("sheet-table")
            };
            table = cell;
            if let Some(t) = tag.filter(|_| rows.contains(&first)) {
                tags.push((s.slot_rect(first, 0).translate(o).center_top() - vec2(0.0, 3.0), pw_i18n::tr(t)));
            }
            self.sheets.paras.insert(b.id.clone(), para);
        }
        // The text of footnotes. It cannot be typed in here, so it is shown in light ink
        let mut notes = std::mem::take(&mut self.sheets.notes);
        for (first, g, picked) in &mut notes {
            if *first >= rows.end || *first + g.lines <= rows.start {
                continue;
            }
            let picked = picked.get_or_insert_with(|| g.cells.iter().map(|c| fonts.grid.pick(g, c)).collect());
            let s = &self.sheets;
            let mut last: Option<pw_page::Cell> = None;
            for (c, font) in g.cells.iter().zip(picked.iter()).filter(|(c, _)| rows.contains(&(*first + c.line))) {
                let r = s.cell_rect(*first, c);
                if r.bottom() > vp.top() - 20.0 && r.top() < vp.bottom() + 20.0 {
                    let made = put(&mut fonts, *font, r.translate(o), s.cell() * 0.8, g.char(c), c.tcy, NOTE_INK);
                    links.extend(last.and_then(|l| fonts.grid.dash_link(&l, &made)).map(|r| (r, NOTE_INK)));
                    last = Some(made);
                }
            }
        }
        self.sheets.notes = notes;
        painter.add(egui::Shape::mesh(mesh));
        for ([x, y, w, h], color) in links {
            painter.rect_filled(Rect::from_min_size(pos2(x, y), vec2(w, h)), 0.0, color);
        }
        for (at, t) in tags {
            let g = self.tag_text(ui, t, TAG, 0.0);
            painter.galley(at - vec2(g.size().x / 2.0, g.size().y), g, TAG);
        }
        self.atlas = atlas;
        self.sheets.fonts = Some(fonts);
    }

    /// Tells screen readers the text of the visible sheets line by line.
    pub(super) fn genko_accesskit(&self, ui: &mut Ui, id: egui::Id, doc: &Document, vp: Rect) {
        let ctx = ui.ctx().clone();
        let s = &self.sheets;
        let mut blocks: Vec<usize> = s.blocks_on(s.sheet_at(vp.top()).saturating_sub(1)..(s.sheet_at(vp.bottom()) + 2).min(s.count())).collect();
        blocks.extend([&self.sel.anchor, &self.sel.focus].into_iter().filter_map(|p| doc.index_of(&p.block)));
        blocks.sort_unstable();
        blocks.dedup();
        let child = ui.new_child(UiBuilder::new().id_salt("pw-canvas-a11y").accessibility_parent(id));
        // Paragraph, range of the text, and node
        let mut runs: Vec<(usize, Range<usize>, egui::Id)> = Vec::new();
        for i in blocks {
            let b = &doc.blocks()[i];
            let Some((_, first, para)) = self.para(doc, &b.id) else { continue };
            let picture = b.picture().filter(|_| para.typed.is_none());
            let rects = self.genko_char_rects(doc, &b.id);
            let chars = text::graphemes(para.block.text());
            // Position of the start of the line
            let mut starts = vec![0];
            for l in 1..para.grid.lines - para.typed().0 {
                let at = para.grid.line_cells(l + para.typed().0).start;
                let o = para.grid.cells.get(at).map_or(chars.len(), |c| c.offset);
                starts.extend((picture.is_none() && Some(&o) > starts.last()).then_some(o));
            }
            for (n, from) in starts.iter().enumerate() {
                let to = starts.get(n + 1).copied().unwrap_or(chars.len());
                let last = n + 1 == starts.len();
                let mut words: Vec<String> = Vec::new();
                if let Some(p) = picture {
                    words.push(if p.alt.is_empty() || p.decorative { pw_i18n::tr("picture-spoken-none") } else { pw_i18n::t!("picture-spoken", alt = p.alt.as_str()) });
                }
                let notes = para.block.footnotes();
                let before = if notes.is_empty() { 0 } else { doc.footnotes_before(i) };
                words.extend((*from..to).map(|k| match notes.iter().position(|n| n.0 == k) {
                    Some(n) => format!(" {} ", pw_i18n::t!("footnote-a11y", n = before + n + 1, text = notes[n].1)),
                    None => para.block.math_at(k).map_or_else(|| chars[k].to_string(), |m| format!(" {} ", m.0)),
                }));
                // The length of a character is up to 255 bytes
                for w in &mut words {
                    w.truncate(w.floor_char_boundary(255));
                }
                let area = rects.get(*from..to).and_then(|r| r.iter().copied().reduce(|a, b| a.union(b))).unwrap_or(s.slot_rect(first, 0)).translate(self.origin.to_vec2());
                let mut at: Vec<f32> = (*from..to).map(|k| rects.get(k).map_or(0.0, |r| r.top() + self.origin.y - area.top())).collect();
                let mut long: Vec<f32> = (*from..to).map(|k| rects.get(k).map_or(0.0, |r| r.height())).collect();
                if picture.is_some() {
                    at.push(0.0);
                    long.push(area.height());
                }
                if last {
                    words.push("\n".into());
                    at.push(area.height());
                    long.push(0.0);
                }
                let node = id.with(("a11y-genko", b.id.as_str(), n));
                child.interact(area, node, Sense::hover());
                ctx.accesskit_node_builder(node, |a| {
                    a.set_role(accesskit::Role::TextRun);
                    a.set_text_direction(accesskit::TextDirection::TopToBottom);
                    a.set_bounds(accesskit::Rect { x0: area.min.x.into(), y0: area.min.y.into(), x1: area.max.x.into(), y1: area.max.y.into() });
                    a.set_character_lengths(words.iter().map(|w| w.len() as u8).collect::<Vec<_>>());
                    a.set_character_positions(at);
                    a.set_character_widths(long);
                    a.set_value(words.concat());
                });
                runs.push((i, *from..to, node));
            }
        }
        let place = |p: &Position| {
            let i = doc.index_of(&p.block)?;
            let mut mine = runs.iter().filter(|r| r.0 == i);
            let r = mine.clone().find(|r| p.offset < r.1.end).or_else(|| mine.next_back())?;
            Some(accesskit::TextPosition { node: r.2.accesskit_id(), character_index: p.offset.saturating_sub(r.1.start).min(r.1.len()) })
        };
        if let (Some(anchor), Some(focus)) = (place(&self.sel.anchor), place(&self.sel.focus)) {
            ctx.accesskit_node_builder(id, |a| a.set_text_selection(accesskit::TextSelection { anchor, focus }));
        }
    }

    /// Tab in a table cell. Selects the characters of the next (or previous, if `back`) cell. Does not move
    /// in the cells at the ends (no row is added).
    pub(super) fn genko_tab(&mut self, doc: &Document, back: bool) {
        let cell = |i: usize| doc.blocks().get(i).and_then(|b| b.kind().cell());
        let Some(i) = doc.index_of(&self.sel.focus.block) else { return };
        let Some(here) = cell(i) else { return };
        let beside = |i: usize| if back { i.checked_sub(1) } else { Some(i + 1) };
        let mut at = beside(i);
        while let Some(j) = at.filter(|j| cell(*j).is_some_and(|c| c.same_cell(here))) {
            at = beside(j);
        }
        let Some((j, to)) = at.and_then(|j| Some((j, cell(j)?))).filter(|(_, c)| c.table == here.table) else { return };
        let inside = |i: &usize| cell(*i).is_some_and(|c| c.same_cell(to));
        let (a, z) = if back { ((0..=j).rev().take_while(inside).last(), Some(j)) } else { (Some(j), (j..doc.blocks().len()).take_while(inside).last()) };
        if let (Some(a), Some(z)) = (a, z) {
            let (a, z) = (&doc.blocks()[a], &doc.blocks()[z]);
            self.set_selection(doc, Selection { anchor: Position::new(a.id.clone(), 0), focus: Position::new(z.id.clone(), z.len()) });
        }
    }
}

fn end_of(doc: &Document) -> Position {
    let b = doc.blocks().last().expect("段落は 1 つ以上ある");
    Position::new(b.id.clone(), b.len())
}
