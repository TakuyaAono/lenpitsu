//! "See as pages". Shows the same layout result as the author's layout version, PDF and printing, as images
//! in place of the text (it cannot be edited there).
//!
//! Layout and rendering run on other threads and never block the UI. When the text changes the pages are
//! rebuilt, and the previous ones stay on screen until then.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, Key, Modifiers, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use pw_i18n::t;
use pw_model::{BaseFonts, BlockId, BlockKind, BodyText, Document, GridSetup, Look, Mode, PageSetup, Position, Selection};
use pw_ui::widgets::{self, Icon};
use pw_ui::theme;

use super::App;
use super::doc_settings::Lost;
use crate::settings::PagePrefs;

/// Color around the paper.
pub(super) const DESK: Color32 = Color32::from_rgb(0xDE, 0xDB, 0xD3);
/// Size of 1pt at 100% (logical pixels).
const POINT: f32 = 96.0 / 72.0;
/// Space above and below the paper, between sheets, and between the 2 pages of a spread.
const MARGIN: f32 = 16.0;
const GAP: f32 = 20.0;
const FOLD: f32 = 2.0;
/// Height of the top bar.
const BAR: f32 = 48.0;
/// Limit of enlargement for "Fit width".
const FIT_MAX: f32 = 1.5;
/// Limit of the long side of one image (pixels).
const MAX_SIDE: f32 = 6000.0;
/// Seconds to show "You cannot write here".
const TOAST: f64 = 4.0;

/// The laid-out pages.
#[derive(Clone)]
pub(super) struct Book {
    /// Fonts and pictures (without the pages).
    pub(super) head: Arc<pw_page::Document>,
    pub(super) pages: Vec<Arc<pw_page::Page>>,
    pub(super) vertical: bool,
    /// How many times layout had been run.
    pub(super) turn: u64,
    /// The pages replaced after the numbers were put into the table of contents.
    numbered: Vec<usize>,
    /// Number of pictures that cannot be shown, and the first page with one.
    holes: (usize, usize),
    /// All pages are ready.
    done: bool,
}

/// What determines how the pages look. Rebuilt when it changes.
#[derive(Clone)]
struct Source {
    rev: u64,
    mode: Mode,
    page: Option<PageSetup>,
    grid: Option<GridSetup>,
    text: Option<BodyText>,
    fonts: BaseFonts,
    look: Option<Look>,
    language: String,
    book: Arc<pw_export::fonts::FontBook>,
}

impl Source {
    fn of(doc: &Document) -> Self {
        Self { rev: doc.rev(), mode: doc.mode, page: doc.page, grid: doc.grid, text: doc.body_text, fonts: doc.fonts.clone(), look: doc.look.clone(), language: doc.meta.language.clone(), book: pw_export::fonts::book() }
    }

    fn same(&self, o: &Self) -> bool {
        self.rev == o.rev && self.mode == o.mode && self.page == o.page && self.grid == o.grid && self.text == o.text && self.fonts == o.fonts && self.look == o.look && self.language == o.language && Arc::ptr_eq(&self.book, &o.book)
    }
}

enum Msg {
    Start(pw_page::Document),
    /// A page, and how far the whole has come (0 to 1).
    Page(pw_page::Page, f32),
    /// The pages with the numbers put into the table of contents.
    Numbered(usize, pw_page::Page),
    Done,
    Failed(String),
}

/// A layout in progress.
pub(super) struct Making {
    rx: Receiver<Msg>,
    pub(super) book: Option<Book>,
    since: Instant,
    pub(super) progress: f32,
}

/// A rendering job.
pub(super) struct Job {
    pub(super) head: Arc<pw_page::Document>,
    pub(super) page: Arc<pw_page::Page>,
    pub(super) key: PicKey,
}

/// Which image it is (the page, the layout run, the resolution, and whether the numbers of the table of
/// contents are in it).
#[derive(Clone, Copy, PartialEq)]
pub(super) struct PicKey {
    pub(super) page: usize,
    pub(super) turn: u64,
    pub(super) dpi: f32,
    pub(super) numbered: bool,
}

/// The rendered image (`None` if it cannot be made).
pub(super) type Drawn = (PicKey, Option<egui::ColorImage>);

/// How the zoom is decided.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Zoom {
    Width,
    Whole,
    Free(f32),
}

/// Where to show next.
#[derive(Clone, Debug)]
enum Target {
    /// From the top of this page.
    Page(usize),
    /// From the top of the page with this character. If `true` and the character would then be outside the
    /// view, so that the character comes to the middle.
    Place(Position, bool),
    /// A page and a relative position in it, at the center of the screen.
    Keep(usize, Vec2),
    /// Scroll position (remaining attempts).
    Offset(Vec2, u8),
}

/// State of the "See as pages".
pub(super) struct PageView {
    prefs: PagePrefs,
    zoom: Zoom,
    /// Current zoom (1 is 100%).
    scale: f32,
    source: Option<Source>,
    turn: u64,
    book: Option<Book>,
    making: Option<Making>,
    /// The height to scroll at the next drawing.
    shift: f32,
    failed: Option<String>,
    target: Option<Target>,
    /// Current page (from 0. In a spread, the lower number of the pair).
    current: usize,
    /// From the previous frame: the page and ratio at the center of the screen, the scroll position, and the
    /// arrangement (zoom, window size, layout run).
    anchor: (usize, Vec2),
    offset: Vec2,
    shape: Option<(f32, Vec2, u64)>,
    pictures: HashMap<usize, (egui::TextureHandle, PicKey)>,
    /// The image being rendered.
    drawing: Option<PicKey>,
    jobs: Sender<Job>,
    drawn: Receiver<Drawn>,
    /// Text of the page number box (only while typing).
    number: Option<String>,
    number_focus: bool,
    toast: Option<Instant>,
    /// Places to show in color (range in each paragraph, and whether it is the current one).
    marks: HashMap<String, Vec<(std::ops::Range<usize>, bool)>>,
    /// What is shown as text only on manuscript paper.
    lost: Lost,
}

/// What happened in the page view.
#[derive(Debug, PartialEq)]
pub(super) enum PageAction {
    /// Go back to the writing view.
    Back,
    /// Go to the writing view and put the cursor here.
    Edit(Position),
    ShowProposals,
    DocSettings,
    /// The way of viewing changed (remembered on the PC).
    Prefs(PagePrefs),
}

/// The notice bar at the top.
#[derive(Debug, PartialEq)]
enum Notice {
    Holes(usize, usize),
    /// Number of places shown as text only on manuscript paper.
    AsText(usize),
    Making(usize, f32),
    Waiting(usize),
    Reflow,
}

/// Facts about the document, passed from outside.
pub(super) struct Around {
    /// Number of pending proposals.
    pub waiting: usize,
    pub reflow_only: bool,
    /// Another notice bar is shown (do not stack them).
    pub noticed: bool,
    /// Key input may be taken.
    pub active: bool,
}

/// Places of the pages stacked vertically (the center of the paper column is x = 0, the top of the first
/// sheet y = 0).
fn arrange(pages: &[Arc<pw_page::Page>], spread: bool, vertical: bool, k: f32) -> Vec<Rect> {
    let mut out = Vec::with_capacity(pages.len());
    let mut y = 0.0;
    let mut i = 0;
    while i < pages.len() {
        let n = row_len(i, spread, pages.len());
        let mut h: f32 = 0.0;
        for (j, p) in pages[i..i + n].iter().enumerate() {
            let size = vec2(p.width, p.height) * k;
            // Whether it is the left of a spread. A single first page is on the right for horizontal writing,
            // on the left for vertical writing
            let first = i + j == 0 || j == 1;
            let left = match (spread, first) {
                (false, _) => -size.x / 2.0,
                (true, first) if first == vertical => -size.x - FOLD / 2.0,
                _ => FOLD / 2.0,
            };
            out.push(Rect::from_min_size(pos2(left, y), size));
            h = h.max(size.y);
        }
        y += h + GAP;
        i += n;
    }
    out
}

/// Number of pages in the group that starts at `first`.
fn row_len(first: usize, spread: bool, total: usize) -> usize {
    if spread && first > 0 { 2.min(total - first) } else { 1 }
}

/// The lower page number of the group that contains page `i`.
fn row_start(i: usize, spread: bool) -> usize {
    if spread && i > 0 { (i - 1) / 2 * 2 + 1 } else { i }
}

impl Book {
    /// The mark for making an image of this page at this resolution.
    pub(super) fn key(&self, page: usize, dpi: f32) -> PicKey {
        PicKey { page, turn: self.turn, dpi, numbered: self.numbered.contains(&page) }
    }

    /// The page with the character at that position of paragraph `at`.
    pub(super) fn page_of(&self, at: &Position) -> Option<usize> {
        let mut found = None;
        for (i, p) in self.pages.iter().enumerate() {
            // In tables and so on, the same paragraph can appear twice, apart from each other
            let has = |b: usize| p.block_ids[b] == at.block.as_str();
            if !(0..p.block_ids.len()).any(has) {
                if found.is_some() {
                    break;
                }
                continue;
            }
            let from = p.spots.iter().filter(|s| has(s.block as usize)).map(|s| s.offset as usize).min();
            if found.is_none() || from.is_some_and(|f| f <= at.offset) {
                found = Some(i);
            }
        }
        found
    }

    /// Rectangle of the character within the page (points from the top left of the sheet).
    fn spot(&self, page: usize, at: &Position) -> Option<Rect> {
        let p = self.pages.get(page)?;
        let here = |s: &&pw_page::Spot| p.block_ids.get(s.block as usize).is_some_and(|b| b == at.block.as_str()) && s.offset as usize <= at.offset;
        let s = p.spots.iter().filter(here).max_by_key(|s| s.offset)?;
        Some(Rect::from_min_size(pos2(s.x, s.y), vec2(s.w, s.h)))
    }

    /// On the page with the character, the position of the first character.
    fn first_place(&self, page: usize) -> Option<Position> {
        let p = self.pages.get(page)?;
        let s = p.spots.first()?;
        Some(Position::new(BlockId::new(p.block_ids[s.block as usize].clone())?, s.offset as usize))
    }
}

/// Starts the layout.
pub(super) fn make(doc: Document, title: String, ctx: egui::Context) -> Making {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let total = doc.blocks().len().max(1);
        let mut at = 0;
        let send = |m: Msg| {
            let ok = tx.send(m).is_ok();
            ctx.request_repaint();
            ok
        };
        let r = pw_export::layout::layout_each(&doc, &title, &mut |s| match s {
            pw_export::layout::Step::Start(d) => send(Msg::Start(d)),
            pw_export::layout::Step::Page(p) => {
                if let Some(last) = p.block_ids.last() {
                    at += doc.blocks()[at..].iter().position(|b| b.id.as_str() == last).unwrap_or(0);
                }
                send(Msg::Page(p, (at + 1) as f32 / total as f32))
            }
            pw_export::layout::Step::Numbered(i, p) => send(Msg::Numbered(i, p)),
        });
        send(match r {
            Ok(()) => Msg::Done,
            Err(e) => Msg::Failed(e),
        });
    });
    Making { rx, book: None, since: Instant::now(), progress: 0.0 }
}

impl Making {
    /// Receives what arrived from the layout thread. When it is finished, returns the result.
    pub(super) fn receive(&mut self, vertical: bool, turn: u64) -> Option<Result<(), String>> {
        loop {
            match self.rx.try_recv() {
                Ok(Msg::Start(d)) => {
                    self.book = Some(Book { head: Arc::new(d), pages: Vec::new(), vertical, turn, numbered: Vec::new(), holes: (0, 0), done: false });
                }
                Ok(Msg::Page(p, part)) => {
                    self.progress = part;
                    if let Some(b) = &mut self.book {
                        let bad = |i: &&pw_page::Item| matches!(i, pw_page::Item::Image { image, .. } if b.head.images[*image].data.size().is_none());
                        let n = p.items.iter().filter(bad).count();
                        if b.holes.0 == 0 {
                            b.holes.1 = b.pages.len();
                        }
                        b.holes.0 += n;
                        b.pages.push(Arc::new(p));
                    }
                }
                Ok(Msg::Numbered(i, p)) => {
                    if let Some(b) = self.book.as_mut().filter(|b| i < b.pages.len()) {
                        b.pages[i] = Arc::new(p);
                        b.numbered.push(i);
                    }
                }
                Ok(Msg::Done) => {
                    if let Some(b) = &mut self.book {
                        b.done = true;
                    }
                    return Some(Ok(()));
                }
                Ok(Msg::Failed(e)) => return Some(Err(e)),
                Err(TryRecvError::Empty) => return None,
                // The layout thread ended partway
                Err(TryRecvError::Disconnected) => return Some(Err(String::new())),
            }
        }
    }
}

/// The thread that renders requested pages one at a time.
pub(super) fn painter(ctx: egui::Context) -> (Sender<Job>, Receiver<Drawn>) {
    let (jobs, todo) = channel::<Job>();
    let (out, drawn) = channel();
    std::thread::spawn(move || {
        for j in todo {
            let pic = pw_page::render_one(&j.head, &j.page, j.key.dpi)
                .map(|p| egui::ColorImage::from_rgba_premultiplied([p.width() as usize, p.height() as usize], p.data()));
            if out.send((j.key, pic)).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
    (jobs, drawn)
}

impl PageView {
    /// The top of the area of the pages moved down by `down` (up if negative). Scrolls so that what is
    /// visible does not move.
    pub(super) fn keep_place(&mut self, down: f32) {
        if self.offset.y > 0.0 {
            self.shift += down;
        }
    }

    pub(super) fn new(ctx: &egui::Context, prefs: PagePrefs, at: Position) -> Self {
        let (jobs, drawn) = painter(ctx.clone());
        Self {
            prefs,
            zoom: if prefs.whole { Zoom::Whole } else { Zoom::Width },
            scale: 1.0,
            source: None,
            turn: 0,
            book: None,
            making: None,
            shift: 0.0,
            failed: None,
            target: Some(Target::Place(at, false)),
            current: 0,
            anchor: (0, Vec2::ZERO),
            offset: Vec2::ZERO,
            shape: None,
            pictures: HashMap::new(),
            drawing: None,
            jobs,
            drawn,
            number: None,
            number_focus: false,
            toast: None,
            marks: HashMap::new(),
            lost: Lost::default(),
        }
    }

    pub(super) fn zoom(&self) -> f32 {
        self.scale
    }

    pub(super) fn set_zoom(&mut self, z: f32) {
        self.zoom = Zoom::Free(z.clamp(0.25, 3.0));
    }

    /// Moves to the page with this paragraph. Makes the start of the paragraph visible.
    pub(super) fn go_to(&mut self, block: BlockId) {
        self.show_place(Position::new(block, 0));
    }

    /// Moves to the page with this character and makes the character visible (once it is ready, if it is not
    /// yet).
    pub(super) fn show_place(&mut self, at: Position) {
        self.target = Some(Target::Place(at, true));
    }

    /// Moves to the top of the page with this character (once it is ready, if it is not yet).
    pub(super) fn go_to_place(&mut self, at: Position) {
        self.target = Some(Target::Place(at, false));
    }

    /// Places to show in color. `current` is the one being looked at.
    pub(super) fn set_marks(&mut self, places: Vec<(BlockId, std::ops::Range<usize>)>, current: Option<usize>) {
        self.marks.clear();
        for (i, (id, r)) in places.into_iter().enumerate() {
            self.marks.entry(id.as_str().to_string()).or_default().push((r, current == Some(i)));
        }
    }

    /// Places to color within a page (points from the top left of the sheet). Each line becomes one
    /// rectangle.
    fn marked(&self, page: &pw_page::Page, vertical: bool) -> Vec<(Rect, bool)> {
        let mut out: Vec<(Rect, bool)> = Vec::new();
        // The previous character, its paragraph, and the number of the place
        let mut last: Option<(u32, usize)> = None;
        for s in &page.spots {
            let marks = page.block_ids.get(s.block as usize).and_then(|id| self.marks.get(id));
            let at = s.offset as usize;
            let hit = marks.and_then(|m| m.iter().position(|(r, _)| r.contains(&at)).map(|i| (i, m[i].1)));
            let Some((i, current)) = hit else {
                last = None;
                continue;
            };
            let r = Rect::from_min_size(pos2(s.x, s.y), vec2(s.w, s.h));
            match out.last_mut().filter(|_| last == Some((s.block, i))) {
                Some((o, _)) if (if vertical { (o.left() - r.left()).abs() < 0.5 && r.top() >= o.top() } else { (o.top() - r.top()).abs() < 0.5 && r.left() >= o.left() }) => *o = o.union(r),
                _ => out.push((r, current)),
            }
            last = Some((s.block, i));
        }
        out
    }

    /// The pages being shown (the previous ones while rebuilding).
    fn shown(&self) -> Option<&Book> {
        self.book.as_ref().or(self.making.as_ref().and_then(|m| m.book.as_ref()))
    }

    /// The finished layout (only when it matches the current document). Printing uses it instead of laying
    /// out again.
    pub(super) fn finished(&self, doc: &Document) -> Option<Book> {
        let same = self.source.as_ref().is_some_and(|s| s.same(&Source::of(doc)));
        self.book.clone().filter(|b| same && self.making.is_none() && b.done)
    }

    /// The current page and the total number of pages (`None` if no page is ready).
    pub(super) fn position(&self) -> Option<(usize, usize)> {
        let n = self.shown()?.pages.len();
        (n > 0).then_some((self.current, n))
    }

    /// Whether all pages are ready and the images of the visible pages are complete.
    pub(super) fn is_ready(&self) -> bool {
        self.making.is_none() && self.drawing.is_none() && self.target.is_none() && (self.failed.is_some() || self.pictures.contains_key(&self.current))
    }

    /// Where to go on returning to the writing view. `None` if the cursor is on the current page, otherwise
    /// the first character of the current page.
    pub(super) fn leave_at(&self, caret: &Position) -> Option<Position> {
        let b = self.shown()?;
        let row = self.current..self.current + row_len(self.current, self.prefs.spread, b.pages.len());
        if b.page_of(caret).is_some_and(|p| row.contains(&p)) {
            return None;
        }
        row.into_iter().find_map(|p| b.first_place(p))
    }

    /// Heading of the current page. If the page has none, the last heading before it.
    pub(super) fn heading(&self, doc: &Document) -> Option<BlockId> {
        let b = self.shown()?;
        let first = doc.index_of(&b.first_place(self.current)?.block)?;
        let is = |i: &usize| matches!(doc.blocks()[*i].kind(), BlockKind::Heading(_));
        let n = b.pages.get(self.current)?.block_ids.len();
        let on_page = (first..(first + n).min(doc.blocks().len())).find(is);
        on_page.or_else(|| (0..first).rev().find(is)).map(|i| doc.blocks()[i].id.clone())
    }

    /// Receives what arrived from the layout thread, and lays out again if the document changed.
    fn update(&mut self, ctx: &egui::Context, doc: &Document, title: &str) {
        let vertical = self.source.as_ref().is_some_and(|s| s.mode == Mode::Genko);
        let end = self.making.as_mut().and_then(|m| m.receive(vertical, self.turn));
        if let Some(r) = &end {
            self.failed = r.as_ref().err().cloned();
        }
        if end.is_some() {
            let made = self.making.take().and_then(|m| m.book).filter(|_| self.failed.is_none());
            if let (Some(old), Some(new)) = (&self.book, &made) {
                // Stay on the page with the paragraph that was in view
                if self.target.is_none() {
                    let ids = old.pages.get(self.anchor.0).map(|p| p.block_ids.as_slice()).unwrap_or_default();
                    let same = old.first_place(self.anchor.0).filter(|p| doc.block(&p.block).is_some());
                    let near = || ids.iter().filter_map(|i| BlockId::new(i.clone())).find(|i| doc.block(i).is_some()).map(|i| Position::new(i, 0));
                    let page = same.or_else(near).and_then(|p| new.page_of(&p)).unwrap_or(self.anchor.0);
                    let page = page.min(new.pages.len().saturating_sub(1));
                    self.current = row_start(page, self.prefs.spread);
                    self.target = Some(if self.zoom == Zoom::Whole { Target::Page(page) } else { Target::Keep(page, self.anchor.1) });
                }
            }
            if self.failed.is_some() {
                self.book = None;
            } else if made.is_some() {
                self.book = made;
            }
        }
        // Let one in progress finish before starting the next (so that continuous changes do not keep it from
        // ever finishing)
        let first = self.book.is_none() && self.failed.is_none();
        if self.making.is_none() || first {
            let now = Source::of(doc);
            if !self.source.as_ref().is_some_and(|s| s.same(&now)) {
                self.source = Some(now);
                self.lost = if doc.mode == Mode::Genko { Lost::of(doc) } else { Lost::default() };
                self.turn += 1;
                self.failed = None;
                self.making = Some(make(doc.clone(), title.to_string(), ctx.clone()));
            }
        }
        while let Ok((key, pic)) = self.drawn.try_recv() {
            self.drawing = None;
            let pic = pic.unwrap_or_else(|| egui::ColorImage::filled([1, 1], Color32::WHITE));
            let tex = ctx.load_texture("pw-page", pic, egui::TextureOptions::LINEAR);
            self.pictures.insert(key.page, (tex, key));
        }
    }

    fn notice(&self, a: &Around) -> Option<Notice> {
        if a.noticed {
            return None;
        }
        if let Some((n, page)) = self.shown().map(|b| b.holes).filter(|h| h.0 > 0) {
            return Some(Notice::Holes(n, page));
        }
        if self.lost.count() > 0 {
            return Some(Notice::AsText(self.lost.count()));
        }
        if let Some(m) = self.making.as_ref().filter(|m| m.since.elapsed() > Duration::from_millis(500)) {
            return Some(Notice::Making(m.book.as_ref().map_or(0, |b| b.pages.len()), m.progress));
        }
        if a.waiting > 0 {
            return Some(Notice::Waiting(a.waiting));
        }
        if a.reflow_only {
            return Some(Notice::Reflow);
        }
        None
    }

    /// One frame.
    pub(super) fn show(&mut self, ui: &mut Ui, doc: &Document, title: &str, around: &Around) -> Option<PageAction> {
        self.update(ui.ctx(), doc, title);
        if let Some(m) = &self.making {
            // Show the notice after 0.5 seconds
            let wait = Duration::from_millis(520).saturating_sub(m.since.elapsed());
            ui.ctx().request_repaint_after(wait.max(Duration::from_millis(50)));
        }
        let area = ui.available_rect_before_wrap();
        let mut action = None;
        let bar = Rect::from_min_size(area.min, vec2(area.width(), BAR));
        // While the focus is in the number box, the box takes the keys
        let typing = ui.ctx().text_edit_focused() || self.number.is_some();
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
            theme::apply_dialog(ui.style_mut());
            self.bar(ui, bar, doc, &mut action);
        });
        let mut top = bar.bottom();
        if let Some(n) = self.notice(around) {
            let r = Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), 44.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                theme::apply_dialog(ui.style_mut());
                self.notice_bar(ui, r, &n, &mut action);
            });
            top = r.bottom();
        }
        let view = Rect::from_min_max(pos2(area.left(), top), area.max);
        if around.active && !typing {
            self.keys(ui, &mut action);
        }
        if around.active && ui.rect_contains_pointer(view) {
            let z = ui.input(|i| i.zoom_delta());
            if z != 1.0 {
                self.set_zoom(self.scale * z);
            }
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(view), |ui| self.pages(ui, view, &mut action));
        self.toast(ui, view);
        action
    }

    /// The top bar.
    fn bar(&mut self, ui: &mut Ui, bar: Rect, doc: &Document, action: &mut Option<PageAction>) {
        ui.painter().rect_filled(bar, 0, theme::FOOTER);
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, theme::RULE));
        let (n, vertical) = self.shown().map_or((0, false), |b| (b.pages.len(), b.vertical));
        let spread = self.prefs.spread;
        let len = row_len(self.current, spread, n.max(self.current + 1));
        let label = if len == 2 { format!("{}-{}", self.current + 1, self.current + 2) } else { (self.current + 1).to_string() };
        let label = if n == 0 { String::new() } else { label };

        let back = t!("page-view-back");
        let p = doc.page_setup();
        let side = if p.is_landscape() { "landscape" } else { "portrait" };
        let paper = t!("page-view-paper", name = p.paper_name().map_or_else(|| t!("page-paper-custom"), str::to_string), side = side);
        let of = t!("page-view-of", count = n);
        let (one, two) = (t!("page-view-one"), t!("page-view-two"));
        let (fit, whole) = (t!("page-view-fit"), t!("page-view-whole"));
        let measure = |ui: &Ui, s: &str, size: f32| ui.painter().layout_no_wrap(s.to_string(), egui::FontId::proportional(size), theme::INK).size().x.ceil();
        let number_w = (measure(ui, &format!("{n}{}", if spread { format!("-{n}") } else { String::new() }), 14.0) + 22.0).max(46.0);
        let widths = [
            measure(ui, &paper, 13.0) + 12.0,
            widgets::segmented_fit_width(ui, &[&fit, &whole]) + 12.0,
            measure(ui, &of, 13.0) + 8.0,
            widgets::segmented_fit_width(ui, &[&one, &two]),
            widgets::small_icon_button_width(ui, &back) - theme::CONTROL_HEIGHT,
        ];
        // If it does not fit, hide the paper name first, then fit width / whole page. If it is still too
        // narrow, hide the rest in order too
        let least = theme::CONTROL_HEIGHT + 32.0 * 2.0 + number_w + 8.0 + 24.0 + 24.0;
        let room = bar.width();
        let hide = (0..=widths.len()).find(|h| least + widths[*h..].iter().sum::<f32>() <= room).unwrap_or(widths.len());
        let shown = |i: usize| i >= hide;

        let inner = bar.shrink2(vec2(12.0, 0.0));
        let row = |ui: &mut Ui, r: Rect, layout: egui::Layout, add: &mut dyn FnMut(&mut Ui)| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(r).layout(layout), |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                add(ui);
            });
        };
        let left_w = theme::CONTROL_HEIGHT + if shown(4) { widths[4] } else { 0.0 } + if shown(0) { widths[0] } else { 0.0 };
        let right_w = if shown(3) { widths[3] } else { 0.0 } + if shown(1) { widths[1] } else { 0.0 };
        let mid_w = 32.0 * 2.0 + number_w + 8.0 + if shown(2) { widths[2] } else { 0.0 };
        let mid_x = (bar.center().x - mid_w / 2.0).min(inner.right() - right_w - 12.0 - mid_w).max(inner.left() + left_w + 12.0);

        let middle = egui::Layout::left_to_right(egui::Align::Center);
        row(ui, inner, middle, &mut |ui| {
            if widgets::small_icon_button(ui, Icon::Left, shown(4).then_some(back.as_str()), &back).clicked() {
                *action = Some(PageAction::Back);
            }
            if shown(0) {
                ui.add_space(12.0);
                ui.label(theme::note(paper.as_str()));
            }
        });
        let mut step = 0;
        row(ui, Rect::from_min_size(pos2(mid_x, bar.top()), vec2(mid_w, bar.height())), middle, &mut |ui| {
            let (prev, next) = (t!("page-view-prev"), t!("page-view-next"));
            let end = self.current + len >= n;
            // Vertical writing goes from right to left
            let (a, b) = if vertical { ((next.as_str(), !end, 1), (prev.as_str(), self.current > 0, -1)) } else { ((prev.as_str(), self.current > 0, -1), (next.as_str(), !end, 1)) };
            if widgets::icon_button_enabled(ui, a.1, Icon::Left, a.0).on_hover_text(a.0).clicked() {
                step = a.2;
            }
            ui.add_space(4.0);
            let mut text = self.number.clone().unwrap_or_else(|| label.clone());
            let name = t!("page-view-go");
            let r = widgets::center_field(ui, number_w, &mut text, &name);
            if std::mem::take(&mut self.number_focus) {
                r.request_focus();
                select_all(ui.ctx(), r.id, &text);
            }
            if r.gained_focus() {
                select_all(ui.ctx(), r.id, &text);
            }
            if r.has_focus() {
                self.number = Some(text);
            } else if r.lost_focus() {
                if ui.input(|i| i.key_pressed(Key::Enter))
                    && let Some(p) = page_number(&text).filter(|_| n > 0)
                {
                    self.go_page(p.clamp(1, n) - 1);
                }
                self.number = None;
            } else {
                self.number = None;
            }
            if shown(2) {
                ui.add_space(8.0);
                ui.label(theme::note(of.as_str()));
            }
            ui.add_space(4.0);
            if widgets::icon_button_enabled(ui, b.1, Icon::Right, b.0).on_hover_text(b.0).clicked() {
                step = b.2;
            }
        });
        if step != 0 {
            self.step(step);
        }
        let mut prefs = self.prefs;
        row(ui, inner, egui::Layout::right_to_left(egui::Align::Center), &mut |ui| {
            if shown(1) {
                let on = match self.zoom {
                    Zoom::Width => 0,
                    Zoom::Whole => 1,
                    Zoom::Free(_) => usize::MAX,
                };
                if let Some(i) = widgets::segmented_fit(ui, on, &[&fit, &whole]) {
                    prefs.whole = i == 1;
                    self.zoom = if prefs.whole { Zoom::Whole } else { Zoom::Width };
                    self.target = Some(Target::Page(self.current));
                }
                ui.add_space(12.0);
            }
            if shown(3)
                && let Some(i) = widgets::segmented_fit(ui, usize::from(spread), &[&one, &two])
            {
                prefs.spread = i == 1;
            }
        });
        if prefs != self.prefs {
            if prefs.spread != self.prefs.spread {
                self.current = row_start(self.current, prefs.spread);
                self.target = Some(Target::Page(self.current));
            }
            self.prefs = prefs;
            *action = Some(PageAction::Prefs(prefs));
        }
    }

    /// The notice bar.
    fn notice_bar(&mut self, ui: &mut Ui, r: Rect, n: &Notice, action: &mut Option<PageAction>) {
        let warn = matches!(n, Notice::Holes(..) | Notice::AsText(_));
        let (fill, mark, ink) = if warn { (theme::WARN_TINT, theme::WARN, theme::WARN_INK) } else { (theme::AI_TINT, theme::AI_BLUE, theme::INK) };
        ui.painter().rect_filled(r, 0, fill);
        let icon = if warn { Icon::Warn } else { Icon::Info };
        let (text, button) = match n {
            Notice::Holes(c, p) => (t!("page-view-holes", count = *c, page = p + 1), Some(t!("page-view-holes-go"))),
            Notice::AsText(c) => (t!("page-view-as-text", count = *c), self.lost.first.as_ref().map(|_| t!("page-view-as-text-go"))),
            Notice::Making(c, _) => (t!("page-view-making", count = *c), None),
            Notice::Waiting(c) => (t!("page-view-waiting", count = *c), Some(t!("page-view-waiting-go"))),
            Notice::Reflow => (t!("page-view-reflow"), Some(t!("page-view-reflow-go"))),
        };
        let inner = r.shrink2(vec2(12.0, 0.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            if let Notice::Making(_, part) = n {
                let (b, _) = ui.allocate_exact_size(vec2(84.0, 4.0), Sense::hover());
                ui.painter().rect_filled(b, CornerRadius::same(2), theme::PAPER);
                let done = Rect::from_min_size(b.min, vec2(b.width() * part.clamp(0.0, 1.0), b.height()));
                ui.painter().rect_filled(done, CornerRadius::same(2), theme::AI_BLUE);
            }
            if let Some(b) = &button
                && widgets::small_button(ui, b).clicked()
            {
                match n {
                    Notice::Holes(_, p) => self.go_page(*p),
                    Notice::AsText(_) => *action = self.lost.first.clone().map(PageAction::Edit),
                    Notice::Waiting(_) => *action = Some(PageAction::ShowProposals),
                    _ => *action = Some(PageAction::DocSettings),
                }
            }
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let (i, _) = ui.allocate_exact_size(icon.size(), Sense::hover());
                icon.paint(ui.painter(), i.min, mark);
                ui.add(egui::Label::new(theme::note(text).color(ink)).truncate());
            });
        });
    }

    /// Keys that move between pages, and attempts to type.
    fn keys(&mut self, ui: &mut Ui, action: &mut Option<PageAction>) {
        let vertical = self.shown().is_some_and(|b| b.vertical);
        let last = self.shown().map_or(0, |b| b.pages.len().saturating_sub(1));
        // Enter belongs to a button while that button is focused
        let on_part = ui.memory(|m| m.focused().is_some());
        let (mut step, mut to, mut wrote, mut scroll) = (0, None, false, 0.0);
        ui.input_mut(|i| {
            let mut hit = |k: Key| i.consume_key(Modifiers::NONE, k);
            if hit(Key::Escape) {
                *action = Some(PageAction::Back);
            }
            let (back, on) = if vertical { (Key::ArrowRight, Key::ArrowLeft) } else { (Key::ArrowLeft, Key::ArrowRight) };
            for (k, d) in [(Key::PageUp, -1), (back, -1), (Key::PageDown, 1), (on, 1)] {
                step += if hit(k) { d } else { 0 };
            }
            for (k, p) in [(Key::Home, 0), (Key::End, last)] {
                if hit(k) {
                    to = Some(p);
                }
            }
            for (k, d) in [(Key::ArrowUp, 60.0), (Key::ArrowDown, -60.0)] {
                scroll += if hit(k) { d } else { 0.0 };
            }
            wrote |= hit(Key::Backspace) | hit(Key::Delete) | (!on_part && hit(Key::Enter));
            if i.consume_key(Modifiers::COMMAND, Key::G) {
                self.number_focus = true;
            }
            i.events.retain(|e| {
                let w = match e {
                    egui::Event::Text(s) => !(s.is_empty() || on_part && s == " "),
                    egui::Event::Paste(_) | egui::Event::PasteImage(_) | egui::Event::Cut | egui::Event::Ime(_) => true,
                    _ => false,
                };
                wrote |= w;
                !w
            });
        });
        if scroll != 0.0 {
            ui.input_mut(|i| i.smooth_scroll_delta.y += scroll);
        }
        if step != 0 {
            self.step(step);
        }
        if let Some(p) = to {
            self.go_page(p);
        }
        if wrote {
            self.toast = Some(Instant::now());
        }
    }

    /// Shows the notice about an attempt to type (also when a file is dropped).
    pub(super) fn refuse(&mut self) {
        self.toast = Some(Instant::now());
    }

    fn go_page(&mut self, p: usize) {
        self.current = row_start(p, self.prefs.spread);
        self.target = Some(Target::Page(self.current));
    }

    /// To the previous or next group.
    fn step(&mut self, by: i32) {
        let n = self.shown().map_or(0, |b| b.pages.len());
        let spread = self.prefs.spread;
        for _ in 0..by.abs() {
            if by > 0 {
                let next = self.current + row_len(self.current, spread, n.max(self.current + 1));
                if next < n {
                    self.go_page(next);
                }
            } else if self.current > 0 {
                self.go_page(self.current - 1);
            }
        }
    }

    /// The pages.
    fn pages(&mut self, ui: &mut Ui, view: Rect, action: &mut Option<PageAction>) {
        ui.painter().rect_filled(view, 0, DESK);
        if let Some(e) = &self.failed {
            let text = if e.is_empty() { t!("page-view-failed") } else { format!("{}\n{e}", t!("page-view-failed")) };
            let g = ui.painter().layout(text, egui::FontId::proportional(14.0), theme::INK, (view.width() - 48.0).max(100.0));
            ui.painter().galley(view.center() - g.size() / 2.0, g, theme::INK);
            return;
        }
        let Some(book) = self.shown().filter(|b| !b.pages.is_empty()) else { return };
        let (n, turn, done, vertical) = (book.pages.len(), book.turn, book.done, book.vertical);
        let book = book.clone();
        let pages = &book.pages;
        let spread = self.prefs.spread;
        // The zoom at which the widest group and the tallest page fit
        let widest = pages.iter().map(|p| p.width).fold(1.0, f32::max) * if spread { 2.0 } else { 1.0 };
        let highest = pages.iter().map(|p| p.height).fold(1.0, f32::max);
        let bar = ui.spacing().scroll.allocated_width();
        let fit_w = (view.width() - bar - 48.0 - if spread { FOLD } else { 0.0 }) / (widest * POINT);
        let fit_h = (view.height() - MARGIN * 2.0) / (highest * POINT);
        self.scale = match self.zoom {
            Zoom::Width => fit_w.min(FIT_MAX),
            Zoom::Whole => fit_w.min(fit_h).min(3.0),
            Zoom::Free(z) => z,
        }
        .max(0.05);
        let k = self.scale * POINT;
        let rects = arrange(pages, spread, vertical, k);
        let bottom = rects.iter().map(|r| r.bottom()).fold(0.0, f32::max);
        let content = vec2((widest * k + FOLD + 48.0).max(view.width() - bar), bottom + MARGIN * 2.0);
        // Place of a page in content coordinates
        let place = |i: usize| rects[i].translate(vec2(content.x / 2.0, MARGIN));

        // When the zoom or window size changes, stay at the place in view
        let shape = (k, view.size(), turn);
        if self.target.is_none() && self.shape.is_some_and(|s| s != shape) {
            self.target = Some(match self.zoom {
                Zoom::Whole => Target::Page(self.current),
                _ => Target::Keep(self.anchor.0.min(n - 1), self.anchor.1),
            });
        }
        // Do not use the scroll position from the last time it was viewed
        let fresh = self.shape.is_none();
        self.shape = Some(shape);
        let limit = (content - view.size()).max(Vec2::ZERO);
        let middle = limit.x / 2.0;
        let (mut jump, mut tries) = (None, 5);
        match self.target.take() {
            Some(Target::Page(p)) if p < n => jump = Some(vec2(middle, place(p).top() - MARGIN)),
            Some(Target::Keep(p, f)) if p < n => {
                let r = place(p);
                jump = Some(r.min.to_vec2() + r.size() * f - view.size() / 2.0);
            }
            Some(Target::Offset(to, left)) => {
                jump = Some(to);
                tries = left;
            }
            Some(Target::Place(at, show)) => {
                // More is still coming for pages in the middle of layout
                match self.shown().and_then(|b| b.page_of(&at)).filter(|p| done || p + 1 < n) {
                    Some(p) => {
                        self.current = row_start(p, spread);
                        let mut j = vec2(middle, place(self.current).top() - MARGIN);
                        if let Some(r) = self.shown().filter(|_| show).and_then(|b| b.spot(p, &at)) {
                            let r = Rect::from_min_size(place(p).min + r.min.to_vec2() * k, r.size() * k);
                            let seen = vec2(view.width() - bar, view.height() - bar);
                            for d in 0..2 {
                                if r.min[d] < j[d] || r.max[d] > j[d] + seen[d] - MARGIN {
                                    j[d] = r.center()[d] - seen[d] / 2.0;
                                }
                            }
                        }
                        jump = Some(j);
                    }
                    None if !done || self.source.as_ref().is_some_and(|_| self.making.is_some()) => self.target = Some(Target::Place(at, show)),
                    None => {}
                }
            }
            Some(t) if !done => self.target = Some(t),
            _ => {}
        }
        // Scroll only by the height of the notices that appeared or went away, so that what is visible does
        // not move
        let shift = std::mem::take(&mut self.shift);
        if jump.is_none() && !fresh && shift != 0.0 {
            jump = Some(self.offset + vec2(0.0, shift));
        }
        // If there are not yet pages below to scroll its top up, adjust again once more pages are there
        if !done && self.target.is_none() && jump.is_some_and(|j| j.y > limit.y) {
            self.target = Some(Target::Page(self.current));
        }
        let jump = jump.or(fresh.then_some(Vec2::ZERO)).map(|j| j.max(Vec2::ZERO).min(limit));
        let mut scroll = egui::ScrollArea::both().id_salt("pw-pages").auto_shrink(false);
        if let Some(j) = jump {
            scroll = scroll.scroll_offset(j);
            ui.ctx().request_repaint();
        }
        let ppp = ui.ctx().pixels_per_point();
        let dpi = (72.0 * k * ppp).min(MAX_SIDE / highest.max(widest) * 72.0);
        let mut visible = Vec::new();
        // Do not blur the edges (the paper color would look different)
        ui.spacing_mut().scroll.fade.strength = 0.0;
        let out = scroll.show_viewport(ui, |ui, vp| {
            let (all, _) = ui.allocate_exact_size(content, Sense::hover());
            for (i, page) in pages.iter().enumerate() {
                let r = place(i);
                if !r.expand(8.0).intersects(vp) {
                    continue;
                }
                visible.push(i);
                // Align image pixels with screen pixels
                let r = r.translate(all.min.to_vec2());
                let min = pos2((r.left() * ppp).round() / ppp, (r.top() * ppp).round() / ppp);
                let r = Rect::from_min_size(min, r.size());
                let shadow = egui::Shadow { offset: [0, 1], blur: 6, spread: 0, color: Color32::from_black_alpha(46) };
                ui.painter().add(shadow.as_shape(r, 0));
                ui.painter().rect_filled(r, 0, Color32::WHITE);
                if let Some((tex, key)) = self.pictures.get(&i) {
                    let fresh = *key == book.key(i, dpi);
                    let to = if fresh { Rect::from_min_size(min, tex.resolution_vec2() / ppp * (72.0 * k * ppp / dpi)) } else { r };
                    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                    ui.painter().image(tex.id(), to, uv, Color32::WHITE);
                }
                if !self.marks.is_empty() {
                    for (m, current) in self.marked(page, vertical) {
                        let m = Rect::from_min_size(min + m.min.to_vec2() * k, m.size() * k);
                        // It goes over the picture, so it is light enough for the characters to show through
                        // (on white paper it is the same color as in the writing view)
                        let blue = theme::AI_BLUE.gamma_multiply(if current { 0.27 } else { 0.12 });
                        ui.painter().rect_filled(m, 0, blue);
                        if current {
                            ui.painter().rect_stroke(m, 0, Stroke::new(1.0, theme::AI_BLUE), egui::StrokeKind::Inside);
                        }
                    }
                }
                let resp = ui.interact(r, egui::Id::unique(("pw-page", i)), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, t!("page-view-page", page = i + 1)));
                if resp.double_clicked()
                    && let Some(p) = resp.interact_pointer_pos()
                {
                    let at = (p - r.min) / k;
                    let hit = page.hit(at.x, at.y, vertical).and_then(|(b, o)| Some(Position::new(BlockId::new(b)?, o)));
                    if let Some(p) = hit {
                        *action = Some(PageAction::Edit(p));
                    }
                }
            }
        });
        let offset = out.state.clamped_offset();
        // After manual scrolling, make the page at the center of the screen the current page
        let centre = (offset + view.size() / 2.0).to_pos2();
        let near = |i: &usize| {
            let r = place(*i);
            let away = vec2((r.left() - centre.x).max(centre.x - r.right()).max(0.0), (r.top() - centre.y).max(centre.y - r.bottom()).max(0.0));
            (away.y * 10_000.0 + away.x) as i64
        };
        let mid = visible.iter().copied().min_by_key(near).unwrap_or(self.current.min(n - 1));
        if jump.is_none() && (offset - self.offset).length() > 0.5 {
            // If the user moved while waiting for the layout to finish, do not jump to the awaited place
            self.target = None;
            let at = if offset.y <= 1.0 {
                0
            } else if done && offset.y >= limit.y - 1.0 {
                n - 1
            } else {
                mid
            };
            self.current = row_start(at, spread);
        }
        self.current = self.current.min(row_start(n - 1, spread));
        self.offset = offset;
        // The scroll widget clamps the position to the content size of the previous frame. If it falls short
        // right after pages were added, adjust again next time
        if let Some(j) = jump.filter(|j| self.target.is_none() && tries > 0 && (*j - offset).length() > 1.0) {
            self.target = Some(Target::Offset(j, tries - 1));
        }
        let r = place(mid);
        self.anchor = (mid, (centre - r.min) / r.size());
        self.draw_missing(&book, &visible, dpi);
    }

    /// Requests one missing image (visible pages first, then those around them). Drops the images of distant
    /// pages.
    fn draw_missing(&mut self, book: &Book, visible: &[usize], dpi: f32) {
        let (Some(&a), Some(&z)) = (visible.first(), visible.last()) else { return };
        let around = if self.prefs.spread { 2 } else { 1 };
        let near = a.saturating_sub(around)..(z + around + 1).min(book.pages.len());
        self.pictures.retain(|i, _| near.contains(i));
        if self.drawing.is_some() {
            return;
        }
        let have = |i: usize| self.pictures.get(&i).is_some_and(|p| p.1 == book.key(i, dpi));
        let next = (a..=z).chain(z + 1..near.end).chain(near.start..a).find(|i| !have(*i));
        if let Some(page) = next {
            let key = book.key(page, dpi);
            if self.jobs.send(Job { head: book.head.clone(), page: book.pages[page].clone(), key }).is_ok() {
                self.drawing = Some(key);
            }
        }
    }

    /// "You cannot write here".
    fn toast(&mut self, ui: &Ui, view: Rect) {
        let Some(since) = self.toast else { return };
        let left = TOAST - since.elapsed().as_secs_f64();
        if left <= 0.0 {
            self.toast = None;
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_secs_f64(left));
        egui::Area::new(egui::Id::unique("pw-page-toast"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(pos2(view.center().x, view.bottom() - 24.0))
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(theme::PAPER)
                    .corner_radius(CornerRadius::same(theme::RADIUS))
                    .shadow(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(50) })
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width((view.width() - 60.0).max(160.0));
                        ui.horizontal_top(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::hover());
                            Icon::Info.paint(ui.painter(), r.center() - Icon::Info.size() / 2.0, theme::AI_BLUE);
                            ui.add(egui::Label::new(theme::body(t!("page-view-read-only"))).wrap());
                        });
                    });
            });
    }
}

/// Selects all text in the box (typing then replaces it).
pub(super) fn select_all(ctx: &egui::Context, id: egui::Id, text: &str) {
    use egui::text::{CCursor, CCursorRange};
    if let Some(mut s) = egui::TextEdit::load_state(ctx, id) {
        s.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()))));
        s.store(ctx, id);
    }
}

/// The number typed (2 for "2-3". Full-width digits are accepted too).
fn page_number(s: &str) -> Option<usize> {
    let s = pw_core::command::normalize_for_search(s);
    let digits: String = s.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
    // A number with too many digits is treated as out of range too
    (!digits.is_empty()).then(|| digits.parse().unwrap_or(usize::MAX))
}

impl App {
    /// Switches to "See as pages".
    pub(super) fn open_page_view(&mut self, ctx: &egui::Context) {
        if self.page_view.is_some() {
            return;
        }
        self.commit_ime();
        self.ruby = None;
        self.close_footnote();
        self.picture_note = None;
        self.table_picker = None;
        self.font_picker = None;
        self.close_look_list();
        let at = self.canvas.place_in_view(self.session.doc());
        self.page_view = Some(PageView::new(ctx, self.page_prefs, at));
        if self.find_shown() {
            self.show_marks();
        }
        self.canvas.rest();
    }

    /// Go back to the writing view. If there is an `edit`, put the cursor there.
    pub(super) fn close_page_view(&mut self, edit: Option<Position>) {
        let Some(v) = self.page_view.take() else { return };
        let doc = self.session.doc();
        match edit.filter(|p| doc.block(&p.block).is_some()) {
            Some(p) => {
                self.canvas.set_selection(doc, Selection::caret(p));
                self.canvas.reveal(pw_canvas::Reveal::Caret);
            }
            None => self.canvas.reveal(match v.leave_at(&self.canvas.selection().focus) {
                Some(p) => pw_canvas::Reveal::Top(p),
                None => pw_canvas::Reveal::Caret,
            }),
        }
        self.canvas.focus();
    }

    /// The page screen (shown in place of the text).
    pub(super) fn page_view_body(&mut self, ui: &mut Ui) {
        let Some(mut v) = self.page_view.take() else { return };
        self.canvas.rest();
        let around = Around {
            waiting: self.ai.queue.pending_count(),
            reflow_only: self.reflow_only,
            noticed: self.font_notice.is_some() || self.tells_no_mincho(),
            active: !self.dialog_open() && !self.popup_open(),
        };
        let action = v.show(ui, self.session.doc(), &self.title, &around);
        self.page_view = Some(v);
        match action {
            Some(PageAction::Back) => self.close_page_view(None),
            Some(PageAction::Edit(p)) => self.close_page_view(Some(p)),
            Some(PageAction::ShowProposals) => {
                self.close_find(false);
                self.show_fonts(false);
                self.show_history(false);
                self.show_proposals = true;
            }
            Some(PageAction::DocSettings) => self.open_doc_settings(super::doc_settings::Tab::Form),
            Some(PageAction::Prefs(p)) => {
                self.page_prefs = p;
                self.save_page_prefs();
            }
            None => {}
        }
    }

    /// Whether "See as pages" is active.
    pub fn page_view_open(&self) -> bool {
        self.page_view.is_some()
    }

    /// The page in view (from 0) and the total number of pages (for tests and screenshots).
    pub fn page_position(&self) -> Option<(usize, usize)> {
        self.page_view.as_ref()?.position()
    }

    /// Whether all pages are ready and the visible images are complete (for tests and screenshots).
    pub fn pages_ready(&self) -> bool {
        self.page_view.as_ref().is_some_and(|v| v.is_ready())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheets(n: usize) -> Vec<Arc<pw_page::Page>> {
        (0..n).map(|_| Arc::new(pw_page::Page { width: 100.0, height: 200.0, ..Default::default() })).collect()
    }

    #[test]
    fn spreads_follow_the_direction_of_the_book() {
        // Horizontal writing: 1 on the right, then 2 on the left and 3 on the right in the next row
        let r = arrange(&sheets(4), true, false, 1.0);
        assert!(r[0].left() > 0.0 && r[1].right() < 0.0 && r[2].left() > 0.0 && r[3].right() < 0.0);
        assert_eq!((r[1].top(), r[2].top(), r[3].top()), (220.0, 220.0, 440.0));
        assert_eq!(r[2].left() - r[1].right(), FOLD);
        // Vertical writing: 1 on the left, then 2 on the right and 3 on the left in the next row
        let r = arrange(&sheets(3), true, true, 1.0);
        assert!(r[0].right() < 0.0 && r[1].left() > 0.0 && r[2].right() < 0.0);
        let r = arrange(&sheets(2), false, true, 1.0);
        assert_eq!((r[0].left(), r[1].top()), (-50.0, 220.0));
    }

    /// A page with the numbers put into the table of contents is drawn again even if the image without the
    /// numbers is done (even at the same size).
    #[test]
    fn numbered_pages_are_drawn_again() {
        let (tx, rx) = channel();
        let mut m = Making { rx, book: None, since: Instant::now(), progress: 0.0 };
        tx.send(Msg::Start(pw_page::Document::default())).unwrap();
        for _ in 0..3 {
            tx.send(Msg::Page(pw_page::Page::default(), 0.5)).unwrap();
        }
        assert!(m.receive(false, 1).is_none());
        let before: Vec<PicKey> = (0..3).map(|i| m.book.as_ref().unwrap().key(i, 96.0)).collect();
        tx.send(Msg::Numbered(1, pw_page::Page::default())).unwrap();
        tx.send(Msg::Done).unwrap();
        assert!(m.receive(false, 1).is_some());
        let same: Vec<bool> = (0..3).map(|i| m.book.as_ref().unwrap().key(i, 96.0) == before[i]).collect();
        assert_eq!(same, [true, false, true]);
    }

    #[test]
    fn page_numbers_are_read_loosely() {
        assert_eq!(page_number(" １２ "), Some(12));
        assert_eq!(page_number("2-3"), Some(2));
        assert_eq!(page_number("p. 4"), Some(4));
        assert_eq!(page_number("99999999999999999999999"), Some(usize::MAX));
        assert_eq!(page_number("あ"), None);
    }
}
