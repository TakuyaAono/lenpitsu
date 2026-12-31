//! Footnotes: places the text of a note at the bottom of the same page as the line with its number.
//!
//! A line is placed on the page when both the line and the footnotes in it fit. A footnote too long to fit
//! even from the top of a page is placed on up to two thirds of the page, and the rest continues at the
//! bottom of the next page.

use std::collections::VecDeque;

use crate::{FontSet, Line, Options, Page, PageSpec, Paragraph, layout_paragraph, place_line};

/// The footnotes, in order. The number is put in [`Paragraph::marker`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notes {
    pub paragraphs: Vec<Paragraph>,
    /// Between the text and the separator line, and between the line and the first footnote (pt).
    pub gap: (f32, f32),
}

/// The footnote numbers in `lines` (lines of paragraph `p`).
pub(crate) fn refs(p: &Paragraph, lines: &[Line]) -> Vec<usize> {
    let spans = p.spans.iter().filter_map(|s| s.note.map(|n| (s.range.start, n)));
    spans.filter(|(at, _)| lines.iter().any(|l| l.stops.iter().any(|s| s.at == *at))).map(|x| x.1).collect()
}

/// The place for footnotes at the bottom of a page.
pub(crate) struct Foot<'a> {
    fonts: &'a FontSet,
    notes: &'a Notes,
    page: &'a PageSpec,
    opts: &'a Options,
    /// The laid-out lines (laid out when needed).
    lines: Vec<std::cell::OnceCell<Vec<Line>>>,
    /// The lines to place on the current page (footnote, line number).
    on: Vec<(usize, usize)>,
    /// The lines to continue on the next page.
    rest: VecDeque<(usize, usize)>,
}

impl<'a> Foot<'a> {
    pub fn new(fonts: &'a FontSet, notes: &'a Notes, page: &'a PageSpec, opts: &'a Options) -> Self {
        Self { fonts, notes, page, opts, lines: vec![Default::default(); notes.paragraphs.len()], on: Vec::new(), rest: VecDeque::new() }
    }

    fn lines(&self, n: usize) -> &[Line] {
        self.lines[n].get_or_init(|| {
            let p = &self.notes.paragraphs[n];
            layout_paragraph(self.fonts, p, self.page.measure() - p.style.left_indent, self.opts)
        })
    }

    fn height_of(&self, all: impl Iterator<Item = (usize, usize)>) -> f32 {
        let h: f32 = all.map(|(n, _)| self.notes.paragraphs[n].style.line_height).sum();
        if h > 0.0 { h + self.notes.gap.0 + self.notes.gap.1 } else { 0.0 }
    }

    fn rows(&self, new: &[usize]) -> Vec<(usize, usize)> {
        new.iter().filter(|n| **n < self.lines.len()).flat_map(|&n| (0..self.lines(n).len()).map(move |l| (n, l))).collect()
    }

    /// Upper limit of the place for footnotes (two thirds of the height of the text area).
    pub fn limit(&self) -> f32 {
        (self.page.height - self.page.margin_top - self.page.margin_bottom) * 2.0 / 3.0
    }

    /// The height of the place for footnotes when footnotes `new` are added. If something continued from the
    /// previous page is still left, it does not change, because they go after that.
    pub fn grown(&self, new: &[usize]) -> f32 {
        let new = if self.rest.is_empty() { self.rows(new) } else { Vec::new() };
        self.height_of(self.on.iter().copied().chain(new))
    }

    /// The height of the place for footnotes needed to place a line of height `line`. Usually all of it. If
    /// it is too long to fit even on a new page, moving to the next page would only leave white space, so it
    /// is enough for the first 2 lines to fit.
    pub fn wanted(&self, new: &[usize], line: f32) -> f32 {
        let body = self.page.height - self.page.margin_top - self.page.margin_bottom;
        let all = self.grown(new);
        if new.is_empty() || self.height_of(self.rows(new).into_iter()) + line <= body {
            return all;
        }
        all.min(self.height_of(self.on.iter().copied().chain(self.rows(new).into_iter().take(2))))
    }

    /// Adds footnotes. `room` is the height left below the text. What does not fit continues on the next
    /// page.
    pub fn add(&mut self, new: &[usize], room: f32) {
        let rows = self.rows(new);
        if rows.is_empty() {
            return;
        }
        if self.rest.is_empty() && self.grown(new) <= room + 0.01 {
            self.on.extend(rows);
            return;
        }
        let started = self.rest.is_empty();
        self.rest.extend(rows);
        if started {
            self.fill(room.min(self.limit()));
        }
    }

    /// Places the continued lines, up to the height `room`.
    fn fill(&mut self, room: f32) {
        while let Some(r) = self.rest.front().copied() {
            if self.height_of(self.on.iter().copied().chain([r])) > room + 0.01 {
                break;
            }
            self.on.push(r);
            self.rest.pop_front();
        }
    }

    fn new_page(&self) -> Page {
        Page { width: self.page.width, height: self.page.height, ..Page::default() }
    }

    pub fn first_page(&self) -> Page {
        self.new_page()
    }

    /// Places the footnotes on the current page and adds the next page.
    pub fn turn(&mut self, pages: &mut Vec<Page>) {
        self.put(pages.last_mut().expect("ページ"));
        pages.push(self.new_page());
        if let Some(r) = self.rest.front().copied() {
            // Moves on even on paper so small that not one line fits
            self.fill(self.limit().max(self.height_of([r].into_iter())));
        }
    }

    /// Places the footnotes on the last page. Adds pages if there is more.
    pub fn finish(&mut self, pages: &mut Vec<Page>) {
        while !self.rest.is_empty() {
            self.turn(pages);
        }
        self.put(pages.last_mut().expect("ページ"));
    }

    fn put(&mut self, pg: &mut Page) {
        let on = std::mem::take(&mut self.on);
        if on.is_empty() {
            return;
        }
        let bottom = self.page.height - self.page.margin_bottom;
        let mut y = bottom - self.height_of(on.iter().copied()) + self.notes.gap.0;
        pg.note_rule = Some((self.page.margin_left, y, self.page.measure() / 3.0));
        y += self.notes.gap.1;
        let mut prev = None;
        for (n, l) in on {
            let p = &self.notes.paragraphs[n];
            let st = &p.style;
            let x = self.page.margin_left + st.left_indent;
            if let Some(m) = p.marker.as_ref().filter(|_| l == 0) {
                let mp = Paragraph { text: m.clone(), spans: vec![], ruby: vec![], objects: vec![], marker: None, id: None, style: st.clone() };
                for ml in layout_paragraph(self.fonts, &mp, f32::MAX / 4.0, self.opts).iter().take(1) {
                    let mx = x - ml.width - st.text.size * 0.5;
                    pg.push_line(place_line(self.fonts, ml, st, self.opts, mx, y, false), true);
                }
            }
            pg.push_line(place_line(self.fonts, &self.lines(n)[l], st, self.opts, x, y, false), prev != Some(n));
            prev = Some(n);
            y += st.line_height;
        }
    }
}
