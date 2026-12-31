//! The "Print" window: chooses the pages, paper and placement, and previews the result.
//! The printer, copies, duplex and color are chosen in the Windows dialog that follows.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use egui::{Align2, Color32, CornerRadius, FontId, Key, Modifiers, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use pw_i18n::t;
use pw_model::{Mode, PAPERS, PageSetup, Position};
use pw_ui::dialog::{Dialog, FooterButton, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;
use super::page_view::{self, Book, DESK, Drawn, Job, Making, PicKey};
use crate::print::{Ask, Edges, Picked, Placing, Printer, Sheet, Sizes, Work, dmm, parse_pages};
use crate::settings::PrintPref;

/// Width of the right column.
const SIDE: f32 = 368.0;
/// If it takes longer than this, show the progress window.
const PATIENCE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq)]
enum Range {
    All,
    Current,
    Choose,
}

/// A job being sent.
struct Sending {
    rx: Receiver<Result<bool, String>>,
    /// Number of pages sent.
    done: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    total: usize,
    since: Instant,
}

/// A job ready to print.
struct Ready {
    printer: Box<dyn Printer>,
    work: Work,
    edges: Edges,
    /// The edge of the paper cuts something off.
    cut: bool,
}

enum Stage {
    Choose,
    NoPrinter,
    Failed(String),
    /// Checking whether the edge of the paper cuts something off.
    Checking(Receiver<Ready>),
    Cut(Ready),
    Sending(Sending),
}

pub(super) struct Print {
    title: String,
    setup: PageSetup,
    vertical: bool,
    making: Option<Making>,
    book: Option<Book>,
    failed: Option<String>,
    /// The cursor position (when opened from the writing view).
    caret: Option<Position>,
    /// The current page (from 0).
    current: Option<usize>,
    range: Range,
    choose: String,
    choose_focus: bool,
    /// Number in [`PAPERS`]. `None` is the same as the document.
    paper: Option<usize>,
    placing: Placing,
    /// The sheet shown in the preview (from 0).
    sheet: usize,
    pictures: HashMap<usize, (egui::TextureHandle, PicKey)>,
    drawing: Option<PicKey>,
    jobs: Sender<Job>,
    drawn: Receiver<Drawn>,
    stage: Stage,
}

/// The name used to remember the paper of the document.
fn paper_key(p: &PageSetup) -> String {
    p.paper_name().map_or_else(|| format!("{}x{}", p.width.min(p.height), p.width.max(p.height)), str::to_string)
}

fn side(landscape: bool) -> &'static str {
    if landscape { "landscape" } else { "portrait" }
}

impl Print {
    fn is_sending(&self) -> bool {
        matches!(self.stage, Stage::Sending(_))
    }

    fn total(&self) -> usize {
        self.book.as_ref().map_or(0, |b| b.pages.len())
    }

    fn sizes_for(&self, paper: Option<usize>) -> Sizes {
        let first = self.book.as_ref().and_then(|b| b.pages.first());
        let page = first.map_or_else(|| (dmm(self.setup.width.into()), dmm(self.setup.height.into())), |p| (p.width, p.height));
        let paper = paper.map_or(page, |i| (dmm(PAPERS[i].1.into()), dmm(PAPERS[i].2.into())));
        Sizes { page, paper, vertical: self.vertical }
    }

    fn sizes(&self) -> Sizes {
        self.sizes_for(self.paper)
    }

    fn placing(&self) -> Placing {
        if self.paper.is_none() { Placing::Actual } else { self.placing }
    }

    /// Pages to print. `None` if not decided.
    fn pages(&self) -> Option<Vec<usize>> {
        let n = self.total();
        match self.range {
            Range::All => (n > 0).then(|| (0..n).collect()),
            Range::Current => self.current.map(|c| vec![c]),
            Range::Choose => parse_pages(&self.choose, n),
        }
    }

    /// Uses the remembered paper and placement.
    fn recall(&mut self, pref: Option<&PrintPref>) {
        self.paper = pref.and_then(|p| PAPERS.iter().position(|x| x.0 == p.paper));
        let s = self.sizes();
        self.placing = pref.and_then(|p| p.placing).filter(|p| s.can(*p)).unwrap_or_else(|| s.first());
    }

    /// Receives what arrived from the layout and drawing threads.
    fn update(&mut self, ctx: &egui::Context) {
        if let Some(r) = self.making.as_mut().and_then(|m| m.receive(self.vertical, 1)) {
            let book = self.making.take().and_then(|m| m.book);
            match r {
                Ok(()) => self.book = book,
                Err(e) => self.failed = Some(e),
            }
        }
        if self.current.is_none()
            && let (Some(b), Some(at)) = (&self.book, &self.caret)
        {
            self.current = Some(b.page_of(at).unwrap_or(0));
        }
        if self.making.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        while let Ok((key, pic)) = self.drawn.try_recv() {
            self.drawing = None;
            let pic = pic.unwrap_or_else(|| egui::ColorImage::filled([1, 1], Color32::WHITE));
            self.pictures.insert(key.page, (ctx.load_texture("pw-print", pic, egui::TextureOptions::LINEAR), key));
        }
    }

    /// On the left, how the printed sheet will look.
    fn preview(&mut self, ui: &mut Ui, area: Rect, sheets: Option<&[Sheet]>) {
        ui.painter().rect_filled(area, 0, DESK);
        let Some(sheets) = sheets else {
            let text = match &self.failed {
                Some(e) if e.is_empty() => t!("page-view-failed"),
                Some(e) => format!("{}\n{e}", t!("page-view-failed")),
                None if self.book.is_none() => t!("page-view-making", count = self.making.as_ref().and_then(|m| m.book.as_ref()).map_or(0, |b| b.pages.len())),
                None => return,
            };
            ui.put(area.shrink(24.0), egui::Label::new(theme::body(text)).wrap());
            return;
        };
        self.sheet = self.sheet.min(sheets.len() - 1);
        let s = &sheets[self.sheet];
        let nav = area.with_min_y(area.bottom() - 46.0);
        let room = Rect::from_min_max(area.min + vec2(24.0, 20.0), pos2(area.right() - 24.0, nav.top() - 6.0));
        let k = (room.width() / s.width).min(room.height() / s.height);
        let ppp = ui.ctx().pixels_per_point();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let size = vec2(snap(s.width * k), snap(s.height * k));
        let min = room.center() - size / 2.0;
        let paper = Rect::from_min_size(pos2(snap(min.x), snap(min.y)), size);
        let paint = ui.painter().with_clip_rect(area);
        let shadow = |y, blur, a| egui::Shadow { offset: [0, y], blur, spread: 0, color: Color32::from_black_alpha(a) };
        paint.add(shadow(3, 10, 40).as_shape(paper, 0));
        paint.rect_filled(paper, 0, theme::PAPER);
        let paint = paint.with_clip_rect(paper.expand(0.5));
        let book = self.book.as_ref();
        let mut want = None;
        for at in &s.spots {
            let Some(b) = book else { break };
            let p = &b.pages[at.page];
            let r = Rect::from_min_size(paper.min + vec2(at.x, at.y) * k, vec2(p.width, p.height) * at.scale * k);
            // Align image pixels with screen pixels
            let r = Rect::from_min_max(pos2(snap(r.left()), snap(r.top())), pos2(snap(r.right()), snap(r.bottom())));
            let key = PicKey { page: at.page, turn: b.turn, dpi: at.scale * k * ppp * 72.0 };
            let have = self.pictures.get(&at.page);
            if let Some((t, _)) = have {
                paint.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            if have.is_none_or(|h| h.1 != key) && want.is_none() {
                want = Some(Job { head: b.head.clone(), page: p.clone(), key });
            }
            // When placed at the original size, show where the page ends (a line that is not printed)
            if self.paper.is_some() && self.placing() != Placing::Fit {
                let c = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                paint.extend(egui::Shape::dashed_line(&c, Stroke::new(1.0, theme::RULE_STRONG), 3.0, 3.0));
            }
        }
        if self.drawing.is_none()
            && let Some(j) = want
        {
            // Drop the images of distant sheets
            if self.pictures.len() > 12 {
                self.pictures.retain(|i, _| s.spots.iter().any(|x| x.page == *i));
            }
            let key = j.key;
            if self.jobs.send(j).is_ok() {
                self.drawing = Some(key);
            }
        }
        let text = t!("print-sheet-of", sheet = self.sheet + 1, count = sheets.len());
        let g = ui.painter().layout_no_wrap(text.clone(), FontId::proportional(14.0), theme::INK);
        let w = g.size().x + 2.0 * 44.0;
        let row = Rect::from_center_size(pos2(area.center().x, nav.top() + 20.0), vec2(w, 32.0));
        let mut r = ui.new_child(UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
        r.spacing_mut().item_spacing.x = 0.0;
        if widgets::icon_button_enabled(&mut r, self.sheet > 0, Icon::Left, &t!("print-prev")).clicked() {
            self.sheet -= 1;
        }
        let (label, resp) = r.allocate_exact_size(vec2(row.right() - 32.0 - r.cursor().left(), 32.0), Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
        r.painter().galley(label.center() - g.size() / 2.0, g, theme::INK);
        if widgets::icon_button_enabled(&mut r, self.sheet + 1 < sheets.len(), Icon::Right, &t!("print-next")).clicked() {
            self.sheet += 1;
        }
    }

    /// The right column.
    fn side(&mut self, ui: &mut Ui, waiting: usize) {
        let w = ui.available_width();
        let total = self.total();
        ui.label(theme::heading(t!("print-range")));
        ui.add_space(2.0);
        if widgets::radio(ui, self.range == Range::All, &t!("print-all", count = total)).clicked() {
            self.range = Range::All;
        }
        let page = self.current.map_or(0, |c| c + 1);
        if widgets::radio(ui, self.range == Range::Current, &t!("print-current", page = page)).clicked() {
            self.range = Range::Current;
        }
        let bad = self.range == Range::Choose && total > 0 && !self.choose.trim().is_empty() && self.pages().is_none();
        ui.horizontal(|ui| {
            let name = t!("print-choose");
            if widgets::radio(ui, self.range == Range::Choose, &name).clicked() {
                self.range = Range::Choose;
                self.choose_focus = true;
            }
            let left = (w * 0.32).max(ui.min_rect().width() + 12.0);
            ui.add_space((left - ui.min_rect().width() - ui.spacing().item_spacing.x).max(0.0));
            let field = ui.available_width();
            let r = widgets::text_field(ui, field, &mut self.choose, &t!("print-choose-hint"), &t!("print-choose-name"), bad);
            if std::mem::take(&mut self.choose_focus) {
                r.request_focus();
            }
            if r.gained_focus() || r.changed() {
                self.range = Range::Choose;
            }
        });
        if bad {
            ui.add_space(6.0);
            widgets::icon_text(ui, Icon::Error, theme::DELETE_RED, theme::note(t!("print-choose-bad", count = total)));
        }
        ui.add_space(20.0);
        ui.label(theme::heading(t!("print-paper")));
        ui.add_space(8.0);
        let own = self.setup.paper_name().map_or_else(|| t!("page-paper-custom"), str::to_string);
        let same = t!("print-same", paper = t!("page-view-paper", name = own, side = side(self.setup.is_landscape())));
        let rest: Vec<usize> = (0..PAPERS.len()).filter(|i| Some(PAPERS[*i].0) != self.setup.paper_name()).collect();
        let mut items = vec![(self.paper.is_none(), same)];
        items.extend(rest.iter().map(|i| {
            let (n, w, h) = PAPERS[*i];
            (self.paper == Some(*i), t!("page-paper-item", name = n, width = f64::from(w) / 10.0, height = f64::from(h) / 10.0))
        }));
        // Only the name while closed
        let shown = self.paper.map_or_else(|| items[0].1.clone(), |i| PAPERS[i].0.to_string());
        if let Some(i) = widgets::select(ui, "pw-print-paper", w, &shown, &t!("print-paper-name"), &items) {
            self.paper = i.checked_sub(1).map(|i| rest[i]);
            self.placing = self.sizes().first();
            self.sheet = 0;
        }
        ui.add_space(8.0);
        match self.paper {
            None => {
                ui.add(egui::Label::new(theme::note(t!("print-actual-note")).color(theme::INK_SOFT)).wrap());
            }
            Some(i) => self.placings(ui, PAPERS[i].0),
        }
        if waiting > 0 {
            ui.add_space(16.0);
            egui::Frame::new().fill(theme::AI_TINT).corner_radius(CornerRadius::same(theme::RADIUS)).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (r, _) = ui.allocate_exact_size(vec2(Icon::Info.size().x, 18.0), Sense::hover());
                    Icon::Info.paint(ui.painter(), r.center() - Icon::Info.size() / 2.0, theme::AI_BLUE);
                    ui.add(egui::Label::new(theme::note(t!("print-waiting", count = waiting)).color(theme::INK)).wrap());
                });
            });
        }
    }

    /// Placement on paper that differs from the document.
    fn placings(&mut self, ui: &mut Ui, paper: &str) {
        let s = self.sizes();
        let sub = |ui: &mut Ui, text: String| {
            ui.horizontal_top(|ui| {
                ui.add_space(26.0);
                ui.add(egui::Label::new(theme::note(text).color(theme::INK_SOFT)).wrap());
            });
            ui.add_space(4.0);
        };
        if s.can(Placing::TwoUp) {
            if widgets::radio(ui, self.placing == Placing::TwoUp, &t!("print-two")).clicked() {
                self.placing = Placing::TwoUp;
            }
            let (w, h) = s.sheet(Placing::TwoUp);
            sub(ui, t!("print-two-note", paper = t!("page-view-paper", name = paper, side = side(w > h))));
        }
        let fit = s.fit();
        let text = if fit > 1.0 { t!("print-larger") } else { t!("print-smaller") };
        if widgets::radio(ui, self.placing == Placing::Fit, &text).clicked() {
            self.placing = Placing::Fit;
        }
        sub(ui, t!("print-percent", percent = (fit * 100.0).floor() as i64));
        let can = s.can(Placing::Actual);
        if widgets::radio_enabled(ui, can, self.placing == Placing::Actual, &t!("print-centre")).clicked() {
            self.placing = Placing::Actual;
        }
        if !can {
            sub(ui, t!("print-too-big"));
        }
    }
}

/// A small message window. The number of the button pressed, and whether it was closed.
fn small(ctx: &egui::Context, icon: Icon, color: Color32, text: &str, buttons: &[(ButtonKind, &str)]) -> (Option<usize>, bool) {
    let (title, close) = (t!("print-title"), t!("dialog-close"));
    let buttons: Vec<FooterButton<'_>> = buttons.iter().map(|b| FooterButton { kind: b.0, text: b.1, enabled: true }).collect();
    let d = Dialog {
        id: egui::Id::unique("pw-print-small"),
        title: &title,
        header: Header::Closable(&close),
        body: None,
        width: 460.0,
        note: "",
        left_button: None,
        buttons: &buttons,
        focus_button: Some(0),
    };
    let out = show(ctx, &d, |ui, _| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (r, _) = ui.allocate_exact_size(vec2(icon.size().x, 20.0), Sense::hover());
            icon.paint(ui.painter(), r.center() - icon.size() / 2.0, color);
            ui.add(egui::Label::new(theme::body(text)).wrap());
        });
    });
    (out.button, out.cancelled)
}

/// Starts sending (printers that ask for a destination do so here).
fn send(ctx: &egui::Context, mut printer: Box<dyn Printer>, work: Work) -> Stage {
    match printer.start(&work.title) {
        Ok(true) => {}
        Ok(false) => return Stage::Choose,
        Err(e) => return Stage::Failed(e),
    }
    let (tx, rx) = channel();
    let (done, stop) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
    let total = work.sheets.iter().map(|s| s.spots.len()).sum();
    let (d, s, ctx) = (done.clone(), stop.clone(), ctx.clone());
    std::thread::spawn(move || {
        let r = printer.print(&work, &mut |sheets| {
            d.store(work.sheets[..sheets].iter().map(|s| s.spots.len()).sum(), Ordering::Relaxed);
            ctx.request_repaint();
            !s.load(Ordering::Relaxed)
        });
        // If the receiver is gone, there is nothing to do
        let _ = tx.send(r);
        ctx.request_repaint();
    });
    Stage::Sending(Sending { rx, done, stop, total, since: Instant::now() })
}

impl App {
    /// "Print".
    pub(super) fn open_print(&mut self, ctx: &egui::Context) {
        self.commit_ime();
        self.ruby = None;
        self.close_footnote();
        self.picture_note = None;
        self.table_picker = None;
        self.font_picker = None;
        self.close_look_list();
        let doc = self.session.doc();
        let (jobs, drawn) = page_view::painter(ctx.clone());
        let book = self.page_view.as_ref().and_then(|v| v.finished(doc));
        let making = book.is_none().then(|| page_view::make(doc.clone(), self.title.clone(), ctx.clone()));
        let seen = self.page_view.as_ref().and_then(|v| v.position()).map(|p| p.0);
        let setup = doc.page_setup();
        let mut p = Print {
            title: self.title.clone(),
            setup,
            vertical: doc.mode == Mode::Genko,
            making,
            book,
            failed: None,
            caret: seen.is_none().then(|| self.canvas.selection().focus.clone()),
            current: seen,
            range: Range::All,
            choose: String::new(),
            choose_focus: false,
            paper: None,
            placing: Placing::Actual,
            sheet: 0,
            pictures: HashMap::new(),
            drawing: None,
            jobs,
            drawn,
            stage: Stage::Choose,
        };
        p.recall(self.print_prefs.get(&paper_key(&setup)));
        self.print = Some(p);
    }

    pub(super) fn print_window(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.print.take() else { return };
        p.update(ctx);
        // When the remembered placement is not possible with the size of the laid-out pages
        if !p.sizes().can(p.placing()) {
            p.placing = Placing::Fit;
        }
        let next = match std::mem::replace(&mut p.stage, Stage::Choose) {
            Stage::Choose => self.print_choose(ctx, &mut p, true),
            Stage::NoPrinter => {
                let (pdf, no) = (t!("print-pdf"), t!("print-cancel"));
                let none = if cfg!(windows) { t!("print-no-printer") } else { t!("print-no-printer-system") };
                match small(ctx, Icon::Warn, theme::WARN, &none, &[(ButtonKind::Primary, &pdf), (ButtonKind::Normal, &no)]) {
                    (Some(0), _) => {
                        self.run(pw_core::ids::EXPORT_PDF, ctx);
                        None
                    }
                    (Some(_), _) | (_, true) => None,
                    _ => Some(Stage::NoPrinter),
                }
            }
            Stage::Failed(why) => {
                let text = if why.is_empty() { t!("print-failed") } else { format!("{}\n{why}", t!("print-failed")) };
                let ok = t!("print-back");
                match small(ctx, Icon::Error, theme::DELETE_RED, &text, &[(ButtonKind::Primary, &ok)]) {
                    (None, false) => Some(Stage::Failed(why)),
                    _ => Some(Stage::Choose),
                }
            }
            Stage::Checking(rx) => match rx.try_recv() {
                Ok(r) if r.cut => Some(Stage::Cut(r)),
                Ok(r) => Some(send(ctx, r.printer, r.work)),
                Err(TryRecvError::Disconnected) => Some(Stage::Failed(String::new())),
                Err(TryRecvError::Empty) => {
                    self.print_choose(ctx, &mut p, false);
                    Some(Stage::Checking(rx))
                }
            },
            Stage::Cut(mut r) => {
                let mm = (r.edges.widest() * 25.4 / 72.0).ceil() as i64;
                let (small_, as_is, no) = (t!("print-cut-smaller"), t!("print-cut-anyway"), t!("print-cancel"));
                let buttons = [(ButtonKind::Primary, small_.as_str()), (ButtonKind::Normal, &as_is), (ButtonKind::Normal, &no)];
                match small(ctx, Icon::Warn, theme::WARN, &t!("print-cut", mm = mm), &buttons) {
                    (Some(0), _) => {
                        r.work.sheets = r.work.sheets.iter().map(|s| s.shrunk(&r.edges)).collect();
                        Some(send(ctx, r.printer, r.work))
                    }
                    (Some(1), _) => Some(send(ctx, r.printer, r.work)),
                    (Some(_), _) | (_, true) => Some(Stage::Choose),
                    _ => Some(Stage::Cut(r)),
                }
            }
            Stage::Sending(s) => self.print_sending(ctx, &mut p, s),
        };
        match next {
            Some(stage) => {
                p.stage = stage;
                self.print = Some(p);
                if !matches!(self.print.as_ref().map(|p| &p.stage), Some(Stage::Choose)) {
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
            None => self.canvas.focus(),
        }
    }

    /// Body of the window. `None` to close. While `active` is false the buttons cannot be pressed (waiting
    /// for printing to start).
    fn print_choose(&mut self, ctx: &egui::Context, p: &mut Print, active: bool) -> Option<Stage> {
        let pages = p.pages();
        let sheets = pages.as_ref().map(|i| p.sizes().sheets(i, p.placing()));
        let (title, close, go, cancel, note) = (t!("print-title"), t!("dialog-close"), t!("print-go"), t!("print-cancel"), t!("print-next-note"));
        let d = Dialog {
            id: egui::Id::unique("pw-print"),
            title: &title,
            header: Header::Closable(&close),
            width: 880.0,
            body: Some(484.0),
            note: &note,
            left_button: None,
            buttons: &[
                FooterButton { kind: ButtonKind::Primary, text: &go, enabled: active && sheets.is_some() },
                FooterButton { kind: ButtonKind::Normal, text: &cancel, enabled: active },
            ],
            focus_button: Some(0),
        };
        if let Some(s) = &sheets
            && !egui::Popup::is_any_open(ctx)
        {
            let (up, down) = ctx.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::PageUp), i.consume_key(Modifiers::NONE, Key::PageDown)));
            p.sheet = (p.sheet + usize::from(down)).min(s.len() - 1).saturating_sub(usize::from(up));
        }
        let waiting = self.ai.queue.pending_count();
        let out = show(ctx, &d, |ui, _| {
            let area = ui.max_rect();
            let split = area.right() - SIDE.min(area.width() * 0.56);
            let (left, right) = area.split_left_right_at_x(split);
            // Draw into a separate container so that the IDs of the widgets in the right column do not change
            // when the number of items in the preview changes (otherwise input boxes lose their selection)
            p.preview(&mut ui.new_child(UiBuilder::new().max_rect(left)), left, sheets.as_deref());
            ui.painter().vline(split, area.y_range(), Stroke::new(1.0, theme::RULE));
            widgets::padded(&mut ui.new_child(UiBuilder::new().max_rect(right)), "pw-print-side", |ui| p.side(ui, waiting));
        });
        if active && out.button == Some(0) {
            return Some(self.print_pick(ctx, p));
        }
        if active && (out.cancelled || out.button == Some(1)) { None } else { Some(Stage::Choose) }
    }

    /// Shows the print dialog of the OS and prepares to print to suit the chosen printer.
    fn print_pick(&mut self, ctx: &egui::Context, p: &mut Print) -> Stage {
        // Print with what was just edited in the window
        let (Some(book), Some(pages)) = (p.book.clone(), p.pages()) else { return Stage::Choose };
        let (sizes, placing) = (p.sizes(), p.placing());
        self.save_print_pref(&p.setup, p.paper.map(|i| PrintPref { paper: PAPERS[i].0.to_string(), placing: Some(placing) }));
        let sheet = sizes.sheet(placing);
        let hwnd = self.hwnd;
        let printer = match (self.pick_printer)(Ask { sheet, hwnd }) {
            Picked::Printer(x) => x,
            Picked::Cancelled => return Stage::Choose,
            Picked::NoPrinter => return Stage::NoPrinter,
            Picked::Failed(e) => return Stage::Failed(e),
        };
        let (w, h, edges) = match printer.paper() {
            Ok(x) => x,
            Err(e) => return Stage::Failed(e),
        };
        // If the requested paper was kept, print as in the preview; if it was changed, fit again
        let near = |a: f32, b: f32| (a - b).abs() < dmm(10.0);
        let sheets = if near(w, sheet.0) && near(h, sheet.1) { sizes.sheets(&pages, placing) } else { sizes.sheets_on(&pages, placing, w, h) };
        let work = Work { title: p.title.clone(), head: book.head, pages: book.pages, sheets };
        if edges.widest() <= 0.0 {
            return send(ctx, printer, work);
        }
        // This checks the glyph shapes too, so it takes time for long documents
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut drawer = pw_page::vector::Drawer::default();
            let cut = work.sheets.iter().any(|s| s.is_cut(&edges, |i| drawer.ink(&work.head, &work.pages[i])));
            // If the receiver is gone, there is nothing to do
            let _ = tx.send(Ready { printer, work, edges, cut });
            ctx.request_repaint();
        });
        Stage::Checking(rx)
    }

    /// While sending. Reports and closes when finished.
    fn print_sending(&mut self, ctx: &egui::Context, p: &mut Print, s: Sending) -> Option<Stage> {
        match s.rx.try_recv() {
            Ok(Ok(true)) => {
                self.notify(t!("print-sent", count = s.total));
                return None;
            }
            Ok(Ok(false)) => {
                self.notify(t!("print-stopped"));
                return None;
            }
            Ok(Err(e)) => return Some(Stage::Failed(e)),
            Err(TryRecvError::Disconnected) => return Some(Stage::Failed(String::new())),
            Err(TryRecvError::Empty) => {}
        }
        if s.since.elapsed() < PATIENCE {
            self.print_choose(ctx, p, false);
            return Some(Stage::Sending(s));
        }
        let (title, stop) = (t!("print-title"), t!("print-stop"));
        let stopping = s.stop.load(Ordering::Relaxed);
        let d = Dialog {
            id: egui::Id::unique("pw-print-sending"),
            title: &title,
            header: Header::Bar,
            body: None,
            width: 460.0,
            note: "",
            left_button: None,
            buttons: &[FooterButton { kind: ButtonKind::Normal, text: &stop, enabled: !stopping }],
            focus_button: None,
        };
        let done = s.done.load(Ordering::Relaxed);
        let out = show(ctx, &d, |ui, _| {
            let text = t!("print-sending", done = done, count = s.total);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, &text));
            ui.painter().text(r.left_top(), Align2::LEFT_TOP, &text, FontId::proportional(14.0), theme::INK);
            let track = Rect::from_min_size(pos2(r.left(), r.bottom() - 4.0), vec2(r.width(), 4.0));
            ui.painter().rect_filled(track, 2, theme::RULE);
            let part = done as f32 / s.total.max(1) as f32;
            ui.painter().rect_filled(track.with_max_x(track.left() + track.width() * part), 2, theme::AI_BLUE);
        });
        if out.button == Some(0) || out.cancelled {
            s.stop.store(true, Ordering::Relaxed);
        }
        Some(Stage::Sending(s))
    }

    /// Whether a print job is being sent (do not close the application meanwhile).
    pub(super) fn is_printing(&self) -> bool {
        self.print.as_ref().is_some_and(Print::is_sending)
    }

    /// Whether the "Print" window is shown and its preview complete (for tests and screenshots).
    pub fn print_ready(&self) -> bool {
        self.print.as_ref().is_some_and(|p| {
            let at = p.pages().map(|i| p.sizes().sheets(&i, p.placing()));
            let shown = at.as_ref().and_then(|s| s.get(p.sheet));
            p.making.is_none() && p.drawing.is_none() && shown.is_none_or(|s| s.spots.iter().all(|x| p.pictures.contains_key(&x.page)))
        })
    }

    /// Replaces the printer dialog (for tests and screenshots; does not touch a real printer).
    pub fn set_printer_picker(&mut self, f: impl FnMut(Ask) -> Picked + 'static) {
        self.pick_printer = Box::new(f);
    }

    fn save_print_pref(&mut self, setup: &PageSetup, pref: Option<PrintPref>) {
        let key = paper_key(setup);
        if self.print_prefs.get(&key) == pref.as_ref() {
            return;
        }
        match pref {
            Some(p) => self.print_prefs.insert(key, p),
            None => self.print_prefs.remove(&key),
        };
        self.save_print_prefs();
    }
}

/// The real printer dialog.
pub(super) fn picker() -> Box<dyn FnMut(Ask) -> Picked> {
    #[cfg(windows)]
    return Box::new(crate::print::win::pick);
    #[cfg(target_os = "linux")]
    return Box::new(crate::print::portal::pick);
    #[cfg(not(any(windows, target_os = "linux")))]
    Box::new(|_| Picked::NoPrinter)
}
