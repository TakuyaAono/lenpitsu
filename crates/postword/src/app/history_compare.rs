//! The "Compare versions" window: the selected version on the left, the current document on the right.
//!
//! Paragraphs (rows for tables) are matched first, and only paired paragraphs are compared inside, with
//! `ja-diff`. The comparison runs in another thread, and only the visible part is laid out.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use egui::text::LayoutJob;
use egui::{Key, Modifiers, Rect, Sense, Stroke, TextFormat, Ui, UiBuilder, pos2, vec2};
use pw_export::typeset::Typeset;
use pw_history::{Entry, History};
use pw_i18n::t;
use pw_model::{BlockId, Document, Mode, PageSetup, Source, text};
use pw_ui::dialog::{Dialog, FooterButton, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;
use super::doc_settings::DocFormat;
use super::history::{Clock, looks};

/// Left and right margins.
const PAD: f32 = 24.0;
/// Margins above and below a paragraph.
const GAP: f32 = 7.0;
/// Height of an "unchanged paragraphs" row.
const FOLD: f32 = 32.0;
/// Number of paragraphs whose pairings are examined at once.
const WINDOW: usize = 200;

/// The unit of comparison: one paragraph, or one table row.
struct Unit {
    id: BlockId,
    /// The characters in the form shown to people.
    text: String,
    /// The contents other than characters.
    looks: String,
}

/// The characters of one side, and the ranges to color (in characters).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Side {
    text: String,
    marks: Vec<Range<usize>>,
}

/// One row with a change.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pair {
    old: Option<Side>,
    new: Option<Side>,
    /// Only the formatting differs.
    looks_only: bool,
    /// The index of the first change, and the number of changes.
    first: usize,
    count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    /// Consecutive unchanged paragraphs (unit numbers of the current document).
    Same { units: Range<usize>, open: bool },
    /// One paragraph inside an opened "unchanged paragraphs" row.
    Plain(usize),
    Pair(Pair),
}

/// The result of the comparison.
struct Compared {
    old: Box<Document>,
    old_reflow: bool,
    /// The characters of the units of the current document (to show unchanged paragraphs).
    texts: Vec<String>,
    rows: Vec<Row>,
    changes: usize,
}

/// How things are written in the UI language. The contents go where `{}` is.
struct Words {
    note: String,
    picture: String,
    no_picture_note: String,
    toc: String,
    table: String,
    separator: String,
}

/// Where the contents go in [`Words`].
const HOLE: &str = "\u{1}";

impl Words {
    fn here() -> Self {
        Self {
            note: t!("footnote-in-proposal", text = HOLE),
            picture: t!("history-picture", text = t!("picture-spoken", alt = HOLE)),
            no_picture_note: t!("history-picture", text = t!("picture-spoken-none")),
            toc: t!("history-toc"),
            table: t!("history-table-row", cells = HOLE),
            separator: t!("history-cell-separator"),
        }
    }
}

/// State of the window.
pub(super) struct Compare {
    entry: Entry,
    thread: Option<JoinHandle<Option<Compared>>>,
    stop: Arc<AtomicBool>,
    done: Option<Compared>,
    /// Could not be read.
    failed: bool,
    /// Settings of the current document.
    now: DocFormat,
    /// The current change.
    at: usize,
    /// Shows `at`.
    go: bool,
    top: f32,
    /// Row heights (those laid out), and the width when laid out.
    heights: Vec<Option<f32>>,
    width: f32,
}

impl Drop for Compare {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Compare {
    pub(super) fn start(history: History, entry: Entry, doc: &Document, now: DocFormat, ctx: Option<egui::Context>) -> Self {
        let file = entry.info.as_ref().map(|i| i.file.clone()).unwrap_or_default();
        let (id, doc, words) = (entry.id.clone(), doc.clone(), Words::here());
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            let read = || {
                let mut l = pw_export::load(&history.read(&id).ok()?).ok()?;
                let from_file = super::files::title_is_from_file(&l.doc.meta.title, l.manifest.as_ref(), Some(file.as_ref()));
                l.doc = super::files::with_language(l.doc);
                l.doc.meta.title_from_file = from_file;
                let old_reflow = l.manifest.as_ref().is_some_and(|m| m.reflow_only);
                let (rows, changes, texts) = compare(&l.doc, &doc, &words, &stopped)?;
                Some(Compared { old: Box::new(l.doc), old_reflow, texts, rows, changes })
            };
            let done = read();
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
            done
        });
        Self { entry, thread: Some(thread), stop, done: None, failed: false, now, at: 0, go: true, top: 0.0, heights: Vec::new(), width: 0.0 }
    }

    /// Waits for it to finish and takes the result.
    pub(super) fn finish(&mut self) {
        if let Some(t) = self.thread.take() {
            self.done = t.join().ok().flatten();
            self.failed = self.done.is_none();
        }
    }

    fn poll(&mut self) {
        if self.thread.as_ref().is_some_and(JoinHandle::is_finished) {
            self.finish();
        }
    }

    /// To the previous or next change. After the last one comes the other end.
    fn step(&mut self, on: bool) {
        let n = self.done.as_ref().map_or(0, |d| d.changes);
        if n > 0 {
            self.at = if on { (self.at + 1) % n } else { (self.at + n - 1) % n };
            self.go = true;
        }
    }
}

/// Splits a document into units of comparison.
fn units(doc: &Document, words: &Words) -> Vec<Unit> {
    let note = |s: &str| words.note.replace(HOLE, s);
    let blocks = doc.blocks();
    let mut out = Vec::new();
    let mut i = 0;
    while i < blocks.len() {
        let b = &blocks[i];
        if let Some(c) = b.kind().cell() {
            // A table row
            let mut cells: Vec<String> = Vec::new();
            let mut look = String::new();
            let mut last = None;
            let start = i;
            while let Some(d) = blocks.get(i).and_then(|b| b.kind().cell()).filter(|d| (d.table, d.row) == (c.table, c.row)) {
                let t = Source::shown(&blocks[i], &note).text;
                match cells.last_mut().filter(|_| last == Some(d.col)) {
                    Some(cell) => {
                        cell.push(' ');
                        cell.push_str(&t);
                    }
                    None => cells.push(t),
                }
                last = Some(d.col);
                // Counts as the same row even if rows before it were added or removed
                look.push_str(looks(doc, i).replacen(&format!("Cell {} ", d.row), "Cell ", 1).as_str());
                look.push('\n');
                i += 1;
            }
            out.push(Unit { id: blocks[start].id.clone(), text: words.table.replace(HOLE, &cells.join(&words.separator)), looks: look });
            continue;
        }
        let text = match b.picture() {
            Some(p) if p.alt.is_empty() => words.no_picture_note.clone(),
            Some(p) => words.picture.replace(HOLE, &p.alt),
            None if b.kind().toc().is_some() => words.toc.clone(),
            None => Source::shown(b, &note).text,
        };
        out.push(Unit { id: b.id.clone(), text, looks: looks(doc, i) });
        i += 1;
    }
    out
}

/// Compares two documents. `None` if stopped on the way.
fn compare(old: &Document, new: &Document, words: &Words, stop: &AtomicBool) -> Option<(Vec<Row>, usize, Vec<String>)> {
    let (a, b) = (units(old, words), units(new, words));
    let key = |u: &Unit| {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        (&u.text, &u.looks).hash(&mut h);
        h.finish()
    };
    let (ka, kb): (Vec<u64>, Vec<u64>) = (a.iter().map(key).collect(), b.iter().map(key).collect());
    let expand = Typeset::of_doc(new).diff_expand();
    let mut out = Rows { rows: Vec::new(), changes: 0 };
    let (mut i, mut j) = (0, 0);
    let ops = similar::capture_diff_slices(similar::Algorithm::Patience, &ka, &kb);
    let equal = ops.iter().filter(|o| o.tag() == similar::DiffTag::Equal).map(|o| (o.old_range(), o.new_range()));
    for (x, y) in equal.chain([(a.len()..a.len(), b.len()..b.len())]) {
        for (p, q) in match_up(&a[i..x.start], &b[j..y.start], stop)? {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            out.pair(p.map(|p| &a[i + p]), q.map(|q| &b[j + q]), expand);
        }
        if !y.is_empty() {
            out.rows.push(Row::Same { units: y.clone(), open: false });
        }
        (i, j) = (x.end, y.end);
    }
    Some((out.rows, out.changes, b.into_iter().map(|u| u.text).collect()))
}

struct Rows {
    rows: Vec<Row>,
    changes: usize,
}

impl Rows {
    fn pair(&mut self, old: Option<&Unit>, new: Option<&Unit>, expand: usize) {
        let all = |u: &Unit| Side { marks: std::iter::once(0..text::grapheme_len(&u.text)).collect(), text: u.text.clone() };
        let first = self.changes;
        let pair = match (old, new) {
            (Some(o), Some(n)) if o.text == n.text => Pair { old: Some(all(o)), new: Some(all(n)), looks_only: true, first, count: 1 },
            (Some(o), Some(n)) => {
                let d = ja_diff::diff_by(&o.text, &n.text, expand);
                // If less than 40% of the characters of the shorter side remain, shows it as rewritten as a
                // whole (where text was only added, only the added part, however long)
                let (all_old, all_new) = (text::grapheme_len(&o.text), text::grapheme_len(&n.text));
                let kept = all_old - d.hunks.iter().map(|h| h.old.len()).sum::<usize>();
                if d.hunks.is_empty() || kept * 10 < all_old.min(all_new) * 4 {
                    Pair { old: Some(all(o)), new: Some(all(n)), looks_only: false, first, count: 1 }
                } else {
                    let side = |u: &Unit, marks| Side { text: u.text.clone(), marks };
                    Pair {
                        old: Some(side(o, d.hunks.iter().map(|h| h.old.clone()).collect())),
                        new: Some(side(n, d.hunks.iter().map(|h| h.new.clone()).collect())),
                        looks_only: false,
                        first,
                        count: d.hunks.len(),
                    }
                }
            }
            (o, n) => Pair { old: o.map(all), new: n.map(all), looks_only: false, first, count: 1 },
        };
        self.changes += pair.count;
        self.rows.push(Row::Pair(pair));
    }
}

/// Pairs up paragraphs that are not the same, without changing their order. Paragraphs with the same name or
/// similar text are paired, and the rest are on one side only.
type Matched = Vec<(Option<usize>, Option<usize>)>;

fn match_up(a: &[Unit], b: &[Unit], stop: &AtomicBool) -> Option<Matched> {
    let mut out = Vec::new();
    // Long stretches are divided at the same ratio on both sides and examined
    let parts = a.len().max(b.len()).div_ceil(WINDOW).max(1);
    let cut = |n: usize, k: usize| n * k / parts;
    for k in 0..parts {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let (i, j) = (cut(a.len(), k), cut(b.len(), k));
        let part = match_part(&a[i..cut(a.len(), k + 1)], &b[j..cut(b.len(), k + 1)]);
        out.extend(part.into_iter().map(|(p, q)| (p.map(|p| p + i), q.map(|q| q + j))));
    }
    Some(out)
}

fn match_part(a: &[Unit], b: &[Unit]) -> Matched {
    let (n, m) = (a.len(), b.len());
    let pairs = |u: &Unit| {
        let cs: Vec<char> = u.text.chars().take(400).collect();
        let mut v: Vec<(char, char)> = cs.windows(2).map(|w| (w[0], w[1])).collect();
        v.sort_unstable();
        v
    };
    let (pa, pb): (Vec<_>, Vec<_>) = (a.iter().map(pairs).collect(), b.iter().map(pairs).collect());
    // The score for pairing. 0 means they are not paired
    let score = |i: usize, j: usize| {
        let like = likeness(&pa[i], &pb[j]);
        if a[i].id == b[j].id {
            1.0 + like
        } else if like >= 0.35 {
            like
        } else {
            0.0
        }
    };
    // best[i][j]: the highest score for a[i..] and b[j..]
    let at = |i: usize, j: usize| i * (m + 1) + j;
    let mut best = vec![0.0f32; (n + 1) * (m + 1)];
    let mut own = vec![0.0f32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let s = score(i, j);
            own[at(i, j)] = s;
            let both = if s > 0.0 { s + best[at(i + 1, j + 1)] } else { 0.0 };
            best[at(i, j)] = both.max(best[at(i + 1, j)]).max(best[at(i, j + 1)]);
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        let here = best[at(i, j)];
        if i < n && j < m && own[at(i, j)] > 0.0 && here == own[at(i, j)] + best[at(i + 1, j + 1)] {
            out.push((Some(i), Some(j)));
            i += 1;
            j += 1;
        } else if i < n && (j == m || here == best[at(i + 1, j)]) {
            out.push((Some(i), None));
            i += 1;
        } else {
            out.push((None, Some(j)));
            j += 1;
        }
    }
    out
}

/// How much the pairs of 2 consecutive characters overlap (0 to 1).
fn likeness(a: &[(char, char)], b: &[(char, char)]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let (mut i, mut j, mut same) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                same += 1;
                i += 1;
                j += 1;
            }
        }
    }
    2.0 * same as f32 / (a.len() + b.len()) as f32
}

/// The settings that differ (name, before, now).
fn settings(old: &Document, old_reflow: bool, new: &Document, now: &DocFormat) -> Vec<(String, String, String)> {
    let mut v: Vec<(String, String, String)> = Vec::new();
    let mut add = |name: String, a: String, b: String| {
        if a != b {
            v.push((name, a, b));
        }
    };
    let on = |b: bool| if b { t!("history-on") } else { t!("history-off") };
    let or_none = |s: &str| if s.is_empty() { t!("history-none") } else { s.to_string() };
    let points = |n: u16| format!("{} pt", f32::from(n) / 10.0);
    let mode = |m| if m == Mode::Genko { t!("layout-manuscript") } else { t!("layout-horizontal") };
    add(t!("doc-settings-layout"), mode(old.mode), mode(new.mode));
    for m in [new.mode, if new.mode == Mode::Genko { Mode::Yokogaki } else { Mode::Genko }] {
        let (a, b) = (old.page_for(m), new.page_for(m));
        // For a setting of a writing mode not in use now, add the name of the mode
        let name = |s: String| if m == new.mode { s } else { format!("{} {s}", mode(m)) };
        add(name(t!("page-paper")), paper(a), paper(b));
        add(name(t!("page-margins")), margins(a), margins(b));
    }
    let (a, b) = (old.body_text.unwrap_or_default(), new.body_text.unwrap_or_default());
    add(t!("page-text"), points(a.size), points(b.size));
    add(t!("page-text-pitch"), points(a.pitch), points(b.pitch));
    let (a, b) = (old.grid_setup(), new.grid_setup());
    let cells = |g: pw_model::GridSetup| t!("grid-preset", count = usize::from(g.chars) * usize::from(g.lines), chars = g.chars, lines = g.lines);
    add(t!("grid-title"), cells(a), cells(b));
    let size = |s: Option<u16>| s.map_or_else(|| t!("grid-fit"), points);
    add(t!("grid-size"), size(a.size), size(b.size));
    add(t!("grid-ruled"), on(a.ruled), on(b.ruled));
    add(t!("grid-hang"), on(a.hang), on(b.hang));
    add(t!("grid-strict"), on(a.strict), on(b.strict));
    let font = |f: &Option<String>| f.as_deref().map_or_else(|| t!("font-auto"), super::font_list::shown_name);
    let (a, b) = (&old.fonts, &new.fonts);
    let fonts = t!("doc-settings-fonts");
    add(format!("{fonts} {}", t!("doc-fonts-body")), font(&a.body), font(&b.body));
    add(format!("{fonts} {}", t!("doc-fonts-heading")), font(&a.heading), font(&b.heading));
    let look = |d: &Document| d.look.clone().unwrap_or_default();
    let (a, b) = (look(old), look(new));
    add(t!("look-theme"), super::look::theme_name(&a), super::look::theme_name(&b));
    add(t!("look-colors"), super::look::color_name(&a), super::look::color_name(&b));
    for (i, name) in super::look::KINDS.iter().enumerate() {
        // If only the theme was changed, the name of the theme tells it
        if a.theme == b.theme || a.restyled(i) || b.restyled(i) {
            add(format!("{} {}", t!("look-styles"), pw_i18n::tr(name)), super::look::shape_text(&a, i), super::look::shape_text(&b, i));
        }
    }
    let (a, b) = (&old.fonts, &new.fonts);
    add(format!("{fonts} {}", t!("group-insert-math")), font(&a.math), font(&b.math));
    let names = |v: &[String]| or_none(&v.iter().map(|n| super::font_list::shown_name(n)).collect::<Vec<_>>().join(&t!("list-separator")));
    let how = |d: &Document| match d.embedding {
        pw_model::FontEmbedding::Auto => t!("embed-auto"),
        pw_model::FontEmbedding::Chosen => names(&d.embed_fonts),
        pw_model::FontEmbedding::Never => t!("embed-none"),
    };
    add(t!("history-embedded"), how(old), how(new));
    let title = |d: &Document| if d.meta.title_from_file { t!("history-title-as-file") } else { d.meta.title.clone() };
    add(t!("doc-settings-doc-title"), title(old), title(new));
    add(t!("doc-settings-author"), or_none(&old.meta.author), or_none(&new.meta.author));
    let language = |d: &Document| {
        let tag = &d.meta.language;
        crate::lang::DOCUMENT_LANGUAGES.iter().find(|(t, _)| t == tag).map_or_else(|| or_none(tag), |l| l.1.to_string())
    };
    add(t!("doc-settings-language"), language(old), language(new));
    let form = |r: bool| if r { t!("doc-settings-reflow") } else { t!("doc-settings-fixed") };
    add(t!("doc-settings-saved-form"), form(old_reflow), form(now.reflow_only));
    v
}

fn paper(p: PageSetup) -> String {
    let size = || t!("history-millimeters", size = format!("{} × {}", p.width, p.height));
    let name = p.paper_name().map_or_else(size, str::to_string);
    if p.is_landscape() && p.paper_name().is_some() { format!("{name} {}", t!("page-landscape")) } else { name }
}

fn margins(p: PageSetup) -> String {
    let all = [p.top, p.bottom, p.left, p.right];
    if all.iter().all(|m| *m == p.top) {
        return t!("history-millimeters", size = p.top.to_string());
    }
    let sides = [t!("page-top"), t!("page-bottom"), t!("page-left"), t!("page-right")];
    let each: Vec<String> = sides.iter().zip(all).map(|(n, m)| format!("{n} {m}")).collect();
    t!("history-millimeters", size = each.join(" "))
}

/// Lays out one side.
fn job(side: &Side, looks_only: bool, old: bool, width: f32) -> LayoutJob {
    let f = crate::ai::CompareFormats::default();
    let mark = if looks_only { TextFormat { background: theme::AI_TINT, ..f.plain.clone() } } else if old { f.delete } else { f.insert };
    // An empty paragraph has no characters to color
    let text = if side.text.is_empty() { "　" } else { &side.text };
    let marks = if side.text.is_empty() { std::iter::once(0..1).collect() } else { side.marks.clone() };
    crate::ai::marked_job(text, &marks, &f.plain, &mark, width)
}

fn plain_job(text: &str, width: f32) -> LayoutJob {
    let f = crate::ai::CompareFormats::default();
    crate::ai::marked_job(text, &[], &f.plain, &f.plain, width)
}

/// The approximate height before layout.
fn guess(row: &Row, texts: &[String], width: f32) -> f32 {
    let lines = |s: &str| (s.chars().map(|c| if c.is_ascii() { 8.0 } else { 16.0 }).sum::<f32>() / width).ceil().max(1.0);
    let n = match row {
        Row::Same { .. } => return FOLD,
        Row::Plain(i) => lines(&texts[*i]),
        Row::Pair(p) => [&p.old, &p.new].into_iter().flatten().map(|s| lines(&s.text)).fold(1.0, f32::max),
    };
    n * 31.0 + GAP * 2.0
}

fn measure(ui: &Ui, row: &Row, texts: &[String], width: f32) -> f32 {
    let height = |j: LayoutJob| ui.painter().layout_job(j).size().y;
    let h = match row {
        Row::Same { .. } => return FOLD,
        Row::Plain(i) => height(plain_job(&texts[*i], width)),
        Row::Pair(p) => {
            let one = |s: &Option<Side>, old| s.as_ref().map_or(0.0, |s| height(job(s, p.looks_only, old, width)));
            one(&p.old, true).max(one(&p.new, false))
        }
    };
    h.ceil() + GAP * 2.0
}

impl App {
    /// The "Compare versions" window.
    pub(super) fn history_compare_window(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() || self.versions.compare.is_none() {
            return;
        }
        let (busy, warning) = (self.history_busy(), self.pending_note());
        let Some(c) = &mut self.versions.compare else { return };
        c.poll();
        if c.failed {
            let id = c.entry.id.clone();
            return self.version_unreadable(id);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F3)) {
            c.step(false);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F3)) {
            c.step(true);
        }
        let (title, close, back) = (t!("history-compare-title"), t!("dialog-close"), t!("history-back"));
        let note = warning.unwrap_or_else(|| t!("history-keeps-current"));
        let width = 960.0_f32.min(ctx.content_rect().width() - 32.0);
        let d = Dialog {
            id: egui::Id::unique("pw-history-compare"),
            title: &title,
            header: Header::Closable(&close),
            width,
            body: Some(600.0 - 56.0 - 60.0),
            note: &note,
            left_button: Some(FooterButton { kind: ButtonKind::Normal, text: &back, enabled: !busy }),
            buttons: &[FooterButton { kind: ButtonKind::Primary, text: &close, enabled: true }],
            focus_button: Some(0),
        };
        let doc = self.session.doc();
        let out = show(ctx, &d, |ui, _| c.body(ui, doc));
        if out.left {
            let id = c.entry.id.clone();
            self.close_compare();
            self.go_back(id);
        } else if out.cancelled || out.button.is_some() {
            self.close_compare();
        }
    }
}

impl Compare {
    fn body(&mut self, ui: &mut Ui, doc: &Document) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let full = ui.max_rect();
        let line = |ui: &Ui, y: f32| {
            ui.painter().hline(full.x_range(), y, Stroke::new(1.0, theme::RULE));
        };
        let changes = self.done.as_ref().map(|d| d.changes);
        let mut step = None;
        let bar = egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 8));
        bar.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let on = changes.is_some_and(|n| n > 0);
                if widgets::step_button(ui, on, Icon::Up, &t!("history-prev-change")).clicked() {
                    step = Some(false);
                }
                if widgets::step_button(ui, on, Icon::Down, &t!("history-next-change")).clicked() {
                    step = Some(true);
                }
                ui.add_space(8.0);
                let text = match changes {
                    None => t!("history-comparing"),
                    Some(0) => t!("history-no-text-change"),
                    Some(n) => t!("history-change-at", total = n, n = self.at + 1),
                };
                ui.label(theme::body(text));
            });
        });
        line(ui, ui.cursor().top());
        if let Some(on) = step {
            self.step(on);
        }
        let Some(done) = &mut self.done else {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            return;
        };
        let changed = settings(&done.old, done.old_reflow, doc, &self.now);
        if !changed.is_empty() {
            let each: Vec<String> = changed.iter().map(|(n, a, b)| t!("history-setting", name = n.as_str(), old = a.as_str(), new = b.as_str())).collect();
            let text = t!("history-settings-changed", list = each.join(&t!("list-separator")));
            egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 8)).show(ui, |ui| {
                // Leaves room for the text even with many differences
                egui::ScrollArea::vertical().id_salt("pw-history-settings").max_height(64.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.add(egui::Label::new(theme::note(text)).wrap());
                });
            });
            line(ui, ui.cursor().top());
        }

        let half = full.width() / 2.0;
        // The names on the left and right
        let head = Rect::from_min_size(pos2(full.left(), ui.cursor().top()), vec2(full.width(), 40.0));
        ui.painter().rect_filled(head.with_max_x(full.left() + half), 0, theme::KINARI);
        let info = self.entry.info.clone().unwrap_or_default();
        let names = [
            (t!("history-version-of", when = Clock::now().when(self.entry.at)), info.chars, info.note),
            (t!("history-current"), super::status::count_chars(doc), String::new()),
        ];
        for (k, (name, chars, note)) in names.into_iter().enumerate() {
            let at = Rect::from_min_size(head.min + vec2(half * k as f32 + PAD, 0.0), vec2(half - PAD * 2.0, head.height()));
            let mut ui = ui.new_child(UiBuilder::new().id_salt(k).max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)));
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(theme::heading(name));
            ui.label(theme::note(t!("history-chars", count = chars)));
            if !note.is_empty() {
                ui.add(egui::Label::new(theme::note(note)).truncate());
            }
        }
        line(ui, head.bottom());
        let area = Rect::from_min_max(pos2(full.left(), head.bottom() + 1.0), full.max);
        ui.painter().rect_filled(area.with_max_x(full.left() + half), 0, theme::KINARI);

        // Row heights. The visible part is laid out first, and the rest little by little
        let text_w = half - PAD * 2.0;
        if self.width != text_w || self.heights.len() != done.rows.len() {
            if self.width != text_w {
                self.heights.clear();
            }
            self.width = text_w;
            self.heights.resize(done.rows.len(), None);
        }
        let mut heights: Vec<f32> = done.rows.iter().zip(&self.heights).map(|(r, h)| h.unwrap_or_else(|| guess(r, &done.texts, text_w))).collect();
        let mut top = self.top;
        if self.go
            && let Some(k) = done.rows.iter().position(|r| matches!(r, Row::Pair(p) if (p.first..p.first + p.count).contains(&self.at)))
        {
            let Row::Pair(p) = &done.rows[k] else { unreachable!() };
            // In a long paragraph, scrolls to the change inside it
            let y = [(&p.old, true), (&p.new, false)].into_iter().filter_map(|(s, old)| {
                let s = s.as_ref()?;
                let r = s.marks.get(self.at - p.first)?;
                let chars = text::graphemes(&s.text)[..r.start].concat().chars().count();
                let g = ui.painter().layout_job(job(s, p.looks_only, old, text_w));
                Some(g.pos_from_cursor(egui::text::CCursor::new(chars)).center().y)
            });
            let y = y.fold(0.0, f32::max);
            top = heights[..k].iter().sum::<f32>() + GAP + y - area.height() / 3.0;
        }
        top = top.max(0.0);
        let started = std::time::Instant::now();
        let mut y = 0.0;
        let mut later = Vec::new();
        for (k, height) in heights.iter_mut().enumerate() {
            let seen = y + *height >= top - 50.0 && y <= top + area.height() + 50.0;
            if self.heights[k].is_none() {
                if seen {
                    let h = measure(ui, &done.rows[k], &done.texts, text_w);
                    // When heights above the visible part change, corrects the scroll so that the visible
                    // text does not move
                    if y + *height <= top {
                        top += h - *height;
                    }
                    self.heights[k] = Some(h);
                    *height = h;
                } else {
                    later.push((k, y < top));
                }
            }
            y += *height;
        }
        for (k, above) in later {
            if started.elapsed().as_millis() >= 4 {
                ui.ctx().request_repaint();
                break;
            }
            let h = measure(ui, &done.rows[k], &done.texts, text_w);
            if above {
                top += h - heights[k];
            }
            self.heights[k] = Some(h);
            heights[k] = h;
        }

        let mut toggle = None;
        let mut inner = ui.new_child(UiBuilder::new().max_rect(area));
        inner.set_clip_rect(area.intersect(ui.clip_rect()));
        let mut scroll = egui::ScrollArea::vertical().id_salt("pw-history-compare").auto_shrink([false, false]);
        if top != self.top || self.go {
            scroll = scroll.vertical_scroll_offset(top);
        }
        self.go = false;
        let total = heights.iter().sum::<f32>() + 16.0;
        let out = scroll.show_viewport(&mut inner, |ui, view| {
            ui.set_height(total);
            let left = ui.max_rect().left();
            let zero = ui.max_rect().top();
            let mut y = 0.0;
            for (k, (row, h)) in done.rows.iter().zip(&heights).enumerate() {
                let r = Rect::from_min_size(pos2(left, zero + y), vec2(full.width(), *h));
                y += h;
                if y < view.top() || y - h > view.bottom() {
                    continue;
                }
                match row {
                    Row::Same { units, open } => {
                        let name = t!("history-same-paragraphs", count = units.len());
                        if fold_row(ui, r, k, &name, *open) {
                            toggle = Some(k);
                        }
                    }
                    Row::Plain(i) => {
                        for n in 0..2 {
                            text_at(ui, r, half * n as f32, (k, n), plain_job(&done.texts[*i], text_w));
                        }
                    }
                    Row::Pair(p) => {
                        if (p.first..p.first + p.count).contains(&self.at) {
                            ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0, theme::AI_BLUE);
                        }
                        for (n, side) in [&p.old, &p.new].into_iter().enumerate() {
                            if let Some(s) = side {
                                text_at(ui, r, half * n as f32, (k, n), job(s, p.looks_only, n == 0, text_w));
                            }
                        }
                    }
                }
            }
        });
        self.top = out.state.clamped_offset().y;
        if let Some(k) = toggle {
            let Row::Same { units, open } = &mut done.rows[k] else { return };
            *open = !*open;
            let (n, plain) = (units.len(), units.clone().map(Row::Plain));
            if *open {
                let plain: Vec<Row> = plain.collect();
                done.rows.splice(k + 1..k + 1, plain);
                self.heights.splice(k + 1..k + 1, std::iter::repeat_n(None, n));
            } else {
                done.rows.drain(k + 1..k + 1 + n);
                self.heights.drain(k + 1..k + 1 + n);
            }
            ui.ctx().request_repaint();
        }
    }
}

/// The row "41 unchanged paragraphs". True if clicked.
fn fold_row(ui: &mut Ui, r: Rect, k: usize, name: &str, open: bool) -> bool {
    let p = ui.painter();
    p.rect_filled(r, 0, theme::FOOTER);
    for y in [r.top(), r.bottom()] {
        p.hline(r.x_range(), y, Stroke::new(1.0, theme::RULE));
    }
    let resp = ui.interact(r, ui.scope_id().with(("pw-history-fold", k)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::DisclosureTriangle, true, open, name));
    let g = ui.painter().layout_no_wrap(name.to_string(), egui::FontId::proportional(13.0), theme::AI_BLUE);
    let icon = if open { Icon::Up } else { Icon::Down };
    let w = g.size().x + 8.0 + icon.size().x;
    let at = pos2(r.center().x - w / 2.0, r.center().y);
    let gw = g.size().x;
    if resp.hovered() {
        ui.painter().hline(at.x..=at.x + gw, at.y + g.size().y / 2.0, Stroke::new(1.0, theme::AI_BLUE));
    }
    ui.painter().galley(pos2(at.x, at.y - g.size().y / 2.0), g, theme::AI_BLUE);
    icon.paint(ui.painter(), pos2(at.x + gw + 8.0, at.y - icon.size().y / 2.0), theme::AI_BLUE);
    if resp.has_focus() {
        widgets::focus_ring(ui, r.shrink(4.0));
    }
    resp.clicked()
}

fn text_at(ui: &mut Ui, row: Rect, x: f32, id: (usize, usize), job: LayoutJob) {
    // A Label decides its wrapping again by the width where it is placed
    let at = Rect::from_min_size(pos2(row.left() + x + PAD, row.top() + GAP), vec2(job.wrap.max_width, row.height()));
    let mut ui = ui.new_child(UiBuilder::new().id_salt(id).max_rect(at));
    ui.add(egui::Label::new(job));
}

/// Compares lists of paragraphs in a form that is easy to test.
#[cfg(test)]
mod tests {
    use super::*;
    use pw_model::{BlockAttrs, BlockKind, Cell, IdGen, Mark, MarkKind};

    fn words() -> Words {
        Words {
            note: format!("（脚注: {HOLE}）"),
            picture: format!("［画像: {HOLE}］"),
            no_picture_note: "［画像（説明なし）］".into(),
            toc: "［目次］".into(),
            table: format!("表: {HOLE}"),
            separator: " ｜ ".into(),
        }
    }

    /// Makes them from a list of `name=text`.
    fn doc(lines: &[&str]) -> Document {
        let blocks = lines.iter().map(|l| {
            let (id, s) = l.split_once('=').unwrap();
            let (t, m) = pw_model::read_source(s);
            pw_model::Block::new(BlockId::new(id).unwrap(), BlockAttrs::new(BlockKind::Paragraph), &t).with_marks(m)
        });
        Document::from_blocks(blocks.collect(), IdGen::fixed(1)).unwrap()
    }

    fn told(a: &Document, b: &Document) -> (Vec<String>, usize) {
        let (rows, n, _) = compare(a, b, &words(), &AtomicBool::new(false)).unwrap();
        let side = |s: &Option<Side>| {
            s.as_ref().map_or("-".into(), |s| {
                let g = text::graphemes(&s.text);
                let marks: Vec<String> = s.marks.iter().filter(|r| !r.is_empty()).map(|r| g[r.clone()].concat()).collect();
                marks.join("/")
            })
        };
        let row = |r: &Row| match r {
            Row::Same { units, .. } => format!("同じ {}", units.len()),
            Row::Plain(_) => unreachable!(),
            Row::Pair(p) => format!("{}{}→{}", if p.looks_only { "飾り " } else { "" }, side(&p.old), side(&p.new)),
        };
        (rows.iter().map(row).collect(), n)
    }

    #[test]
    fn like_the_design() {
        let a = doc(&[
            "a=夏の図書室だより",
            "b=夏休みのあいだも、図書館は開いています。",
            "c=夏休みの前には、一人五冊まで本を借りられます。図鑑と冒険の本から先になくなります。",
            "d=返す日",
            "e=おすすめの本は、来週の号でお知らせします。",
            "f=返す日は八月三十一日の五時までです。",
        ]);
        let b = doc(&[
            "a=夏の図書室だより",
            "b=夏休みのあいだも、図書館は開いています。",
            "c=夏休みの前には、一人十冊まで本を借りられます。図鑑と冒険の本から先になくなります。詩集は最後まで残っていました。",
            "d=返す日",
            "f=返す日は八月三十一日の夕方までです。返却箱は正面玄関の横にあります。",
        ]);
        let (rows, n) = told(&a, &b);
        assert_eq!(n, 5, "{rows:?}");
        assert_eq!((rows[0].as_str(), rows[2].as_str(), rows.len()), ("同じ 2", "同じ 1", 5));
        assert_eq!(rows[3], "おすすめの本は、来週の号でお知らせします。→-");
    }

    #[test]
    fn matches_without_names() {
        // Similar paragraphs are paired even with different names. Those not similar are on one side only
        let a = doc(&["a=図書室は二階にあります。", "b=貸し出しは昼休みだけです。"]);
        let b = doc(&["x=まったく別のことを書いた長めの一文。", "y=貸し出しは朝と昼休みです。"]);
        let (rows, _) = told(&a, &b);
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert!(rows[2].contains('→') && !rows[2].contains('-'), "{rows:?}");
        // With the same name, they are put side by side even if completely rewritten
        let b = doc(&["a=まったく別のことを書いた長めの一文。", "b=貸し出しは昼休みだけです。"]);
        assert_eq!(told(&a, &b), (vec!["図書室は二階にあります。→まったく別のことを書いた長めの一文。".into(), "同じ 1".into()], 1));
        assert_eq!(told(&a, &a), (vec!["同じ 2".into()], 0));
    }

    #[test]
    fn looks_notes_and_tables() {
        let a = doc(&["a=本を読む", "b=借りられます。"]);
        let b = doc(&["a=本を読む", "b=借りられます。<footnote>図鑑は五冊まで。</footnote>"]);
        let op = b.set_mark_op(&BlockId::new("a").unwrap(), 0..1, MarkKind::Bold, true).unwrap();
        let mut s = pw_model::Session::new(b);
        s.commit(pw_model::Transaction { ops: vec![op], origin: pw_model::Origin::User, selection_before: None, selection_after: None }, pw_model::Coalesce::Never, 0).unwrap();
        assert_eq!(told(&a, s.doc()), (vec!["飾り 本を読む→本を読む".into(), "→（脚注: 図鑑は五冊まで。）".into()], 2));

        let table = |cells: &[&str]| {
            let block = |(i, t): (usize, &&str)| {
                let c = Cell::new(7, (i / 2) as u16, (i % 2) as u16, false);
                pw_model::Block::new(BlockId::new(format!("c{t}")).unwrap(), BlockAttrs::new(BlockKind::Cell(c)), t).with_marks(Vec::<Mark>::new())
            };
            Document::from_blocks(cells.iter().enumerate().map(block).collect(), IdGen::fixed(1)).unwrap()
        };
        let (a, b) = (table(&["x1", "x38", "x2", "x40"]), table(&["x1", "x42", "x2", "x40"]));
        let (rows, n) = told(&a, &b);
        assert_eq!((rows.len(), rows[1].as_str(), n), (2, "同じ 1", 1), "{rows:?}");
    }

    /// Even a long document where everything changed does not keep the user waiting.
    #[test]
    fn long_documents() {
        let many = |s: &str| {
            let v: Vec<String> = (0..3000).map(|i| format!("p{i}{s}={i} 番目の段落。{s}{}", "本を読む。".repeat(18))).collect();
            doc(&v.iter().map(String::as_str).collect::<Vec<_>>())
        };
        let t = std::time::Instant::now();
        let (rows, n) = told(&many("a"), &many("b"));
        assert!(rows.len() >= 3000 && n >= 3000);
        eprintln!("{:?}", t.elapsed());
    }

    #[test]
    fn settings_in_words() {
        let _g = pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja"));
        let (a, mut b) = (doc(&["a=字"]), doc(&["a=字"]));
        let now = DocFormat { reflow_only: true, ..Default::default() };
        assert_eq!(settings(&a, true, &b, &now), []);
        b.page = Some(PageSetup { top: 10, ..a.page_setup().with_paper("A4") });
        b.body_text = Some(pw_model::BodyText { size: 110, pitch: 175 });
        b.meta.author = "夏目".into();
        let got: Vec<String> = settings(&a, false, &b, &now).into_iter().map(|(n, a, b)| format!("{n} {a} → {b}")).collect();
        assert_eq!(got[0], "用紙 A5 → A4");
        assert!(got[1].starts_with("余白 ") && got[1].contains("上 10"), "{got:?}");
        assert_eq!(got[2..], ["本文の文字 10 pt → 11 pt", "作者 なし → 夏目", "保存の形 固定 → リフロー"]);
    }
}
