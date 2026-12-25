//! Printing: choosing pages and laying them out on paper. Communication with the printer is in `win`
//! (Windows) and `portal` (Linux).
//!
//! Lengths are in pt. The origin of the paper is the top left, and y points down.

#[cfg(target_os = "linux")]
pub mod portal;
#[cfg(windows)]
pub mod win;

use std::sync::Arc;

/// 0.1mm to pt.
pub fn dmm(v: f32) -> f32 {
    v * 72.0 / 254.0
}

/// Placement on paper that differs from that of the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placing {
    /// Put 2 pages side by side on one sheet (original size).
    TwoUp,
    /// Enlarge or shrink to fit the paper.
    Fit,
    /// Center at the original size.
    Actual,
}

impl Placing {
    pub fn name(self) -> &'static str {
        match self {
            Placing::TwoUp => "two_up",
            Placing::Fit => "fit",
            Placing::Actual => "actual",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        [Placing::TwoUp, Placing::Fit, Placing::Actual].into_iter().find(|p| p.name() == s)
    }
}

/// Size difference treated as equal (1mm. For example, two A5 side by side are 1mm narrower than A4).
const SLACK: f32 = 72.0 / 25.4;

/// A page placed on the paper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Page of the document (from 0).
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

/// One sheet to print (one side).
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub width: f32,
    pub height: f32,
    pub spots: Vec<Spot>,
}

/// The pages of the document and the paper to print on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    /// Width and height of a document page.
    pub page: (f32, f32),
    /// Width and height of the paper ([`Sizes::sheet`] decides the orientation).
    pub paper: (f32, f32),
    /// Vertical writing (placed from the right).
    pub vertical: bool,
}

fn fits(w: f32, h: f32, sheet: (f32, f32)) -> bool {
    w <= sheet.0 + SLACK && h <= sheet.1 + SLACK
}

impl Sizes {
    fn turned(&self, landscape: bool) -> (f32, f32) {
        let (a, b) = (self.paper.0.min(self.paper.1), self.paper.0.max(self.paper.1));
        if landscape { (b, a) } else { (a, b) }
    }

    /// The paper when 2 pages are placed together, and the offset of the 2nd page. `None` if they do not fit.
    fn two(&self) -> Option<((f32, f32), (f32, f32))> {
        let (w, h) = self.page;
        // Portrait pages go left and right, landscape pages above and below
        let (block, step) = if w <= h { ((w * 2.0, h), (w, 0.0)) } else { ((w, h * 2.0), (0.0, h)) };
        let sheet = self.turned(block.0 > block.1);
        fits(block.0, block.1, sheet).then_some((sheet, step))
    }

    /// Width and height of the paper for each placement (the orientation follows the document).
    pub fn sheet(&self, p: Placing) -> (f32, f32) {
        match (p, self.two()) {
            (Placing::TwoUp, Some((s, _))) => s,
            _ => self.turned(self.page.0 > self.page.1),
        }
    }

    /// Whether this placement is possible.
    pub fn can(&self, p: Placing) -> bool {
        match p {
            Placing::TwoUp => self.two().is_some(),
            Placing::Fit => true,
            Placing::Actual => fits(self.page.0, self.page.1, self.sheet(p)),
        }
    }

    /// The scale of "Fit to paper".
    pub fn fit(&self) -> f32 {
        let s = self.sheet(Placing::Fit);
        (s.0 / self.page.0).min(s.1 / self.page.1)
    }

    /// The placement selected at first.
    pub fn first(&self) -> Placing {
        if self.can(Placing::TwoUp) { Placing::TwoUp } else { Placing::Fit }
    }

    /// Lays the pages out on paper. If the placement is not possible, shrinks each page to fit one sheet.
    pub fn sheets(&self, pages: &[usize], p: Placing) -> Vec<Sheet> {
        let p = if self.can(p) { p } else { Placing::Fit };
        let (width, height) = self.sheet(p);
        self.place(pages, p, width, height)
    }

    /// Lays out with a given paper width and height (when the paper or orientation was changed in the printer
    /// dialog).
    pub fn sheets_on(&self, pages: &[usize], p: Placing, width: f32, height: f32) -> Vec<Sheet> {
        let own = Self { paper: (width, height), ..*self };
        let ok = match p {
            Placing::TwoUp => own.two().is_some_and(|(s, _)| (s.0 > s.1) == (width > height) || width == height),
            Placing::Fit => true,
            Placing::Actual => fits(self.page.0, self.page.1, (width, height)),
        };
        own.place(pages, if ok { p } else { Placing::Fit }, width, height)
    }

    fn place(&self, pages: &[usize], p: Placing, width: f32, height: f32) -> Vec<Sheet> {
        let (w, h) = self.page;
        let one = |page: usize, scale: f32| Spot { page, x: (width - w * scale) / 2.0, y: (height - h * scale) / 2.0, scale };
        match (p, self.two()) {
            (Placing::TwoUp, Some((_, step))) => {
                let left = ((width - w - step.0) / 2.0, (height - h - step.1) / 2.0);
                let right = (left.0 + step.0, left.1 + step.1);
                // Vertical writing goes from the right. Above and below always starts from the top
                let order = if self.vertical && step.0 > 0.0 { [right, left] } else { [left, right] };
                let spots = |two: &[usize]| two.iter().zip(order).map(|(page, at)| Spot { page: *page, x: at.0, y: at.1, scale: 1.0 }).collect();
                pages.chunks(2).map(|two| Sheet { width, height, spots: spots(two) }).collect()
            }
            (Placing::Actual, _) => pages.iter().map(|i| Sheet { width, height, spots: vec![one(*i, 1.0)] }).collect(),
            _ => {
                let s = (width / w).min(height / h);
                pages.iter().map(|i| Sheet { width, height, spots: vec![one(*i, s)] }).collect()
            }
        }
    }
}

/// Width at the paper edges that the printer cannot print (left, top, right, bottom).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Edges {
    pub fn widest(&self) -> f32 {
        self.left.max(self.top).max(self.right).max(self.bottom)
    }
}

impl Sheet {
    /// Whether the inked area `ink` (per page) reaches into the unprintable edges.
    pub fn is_cut(&self, e: &Edges, mut ink: impl FnMut(usize) -> Option<[f32; 4]>) -> bool {
        // Ignore hairline differences (0.2mm)
        let t = dmm(2.0);
        self.spots.iter().any(|s| {
            ink(s.page).is_some_and(|b| {
                let at = |v: f32, o: f32| o + v * s.scale;
                at(b[0], s.x) < e.left - t || at(b[1], s.y) < e.top - t || at(b[2], s.x) > self.width - e.right + t || at(b[3], s.y) > self.height - e.bottom + t
            })
        })
    }

    /// Shrinks the whole sheet to fit the printable area.
    pub fn shrunk(&self, e: &Edges) -> Self {
        let (w, h) = (self.width - e.left - e.right, self.height - e.top - e.bottom);
        let k = (w / self.width).min(h / self.height).clamp(0.05, 1.0);
        let (x, y) = (e.left + (w - self.width * k) / 2.0, e.top + (h - self.height * k) / 2.0);
        let spots = self.spots.iter().map(|s| Spot { x: x + s.x * k, y: y + s.y * k, scale: s.scale * k, ..*s }).collect();
        Self { spots, ..*self }
    }
}

/// Turns "1-3, 5" into a sequence of pages (from 0, in the order written, duplicates only once). `None` if it
/// cannot be read.
pub fn parse_pages(s: &str, total: usize) -> Option<Vec<usize>> {
    let s: String = s
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '、' | '，' | '､' | ';' | '；' => ',',
            '〜' | '～' | '－' | '−' | '–' | '—' | '‐' | 'ー' | '~' => '-',
            '　' => ' ',
            _ => c,
        })
        .collect();
    let mut out: Vec<usize> = Vec::new();
    let number = |t: &str| t.trim().parse::<usize>().ok().filter(|n| (1..=total).contains(n));
    for part in s.split(',').map(str::trim) {
        // Allow a trailing "," as still being typed
        if part.is_empty() {
            continue;
        }
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (number(a)?, number(b)?),
            None => (number(part)?, number(part)?),
        };
        if a > b {
            return None;
        }
        for n in a - 1..b {
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

/// What to print (the laid-out document and its layout on paper).
#[derive(Clone)]
pub struct Work {
    pub title: String,
    /// Fonts and pictures.
    pub head: Arc<pw_page::Document>,
    pub pages: Vec<Arc<pw_page::Page>>,
    pub sheets: Vec<Sheet>,
}

/// The chosen printer.
pub trait Printer: Send {
    /// Width and height of the paper, and the unprintable edges.
    fn paper(&self) -> Result<(f32, f32, Edges), String>;
    /// Starts printing. Printers that ask for a destination (PDF and so on) do so here. `Ok(false)` if
    /// cancelled. Call on the UI thread.
    fn start(&mut self, title: &str) -> Result<bool, String>;
    /// Sends the contents of the started job. Prints while calling `step(sheets printed)` for every sheet. If
    /// `step` returns false, stops without sending the rest (`Ok(false)`).
    fn print(&mut self, work: &Work, step: &mut dyn FnMut(usize) -> bool) -> Result<bool, String>;
}

/// Result of choosing a printer.
pub enum Picked {
    Printer(Box<dyn Printer>),
    /// Cancelled.
    Cancelled,
    /// No printer is available.
    NoPrinter,
    Failed(String),
}

/// What is passed to the printer dialog.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask {
    /// Width and height of the paper (including orientation, pt).
    pub sheet: (f32, f32),
    pub hwnd: Option<isize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mm(w: f32, h: f32) -> (f32, f32) {
        (dmm(w * 10.0), dmm(h * 10.0))
    }

    const A5: (f32, f32) = (148.0, 210.0);

    fn sizes(page: (f32, f32), paper: (f32, f32), vertical: bool) -> Sizes {
        Sizes { page: mm(page.0, page.1), paper: mm(paper.0, paper.1), vertical }
    }

    #[test]
    fn two_a5_pages_go_on_one_a4_sheet() {
        let s = sizes(A5, (210.0, 297.0), false);
        assert_eq!(s.first(), Placing::TwoUp);
        let all = s.sheets(&[0, 1, 2], Placing::TwoUp);
        assert_eq!(all.len(), 2);
        assert!(all[0].width > all[0].height, "紙は横");
        let [a, b] = all[0].spots[..] else { panic!() };
        assert!(a.page == 0 && a.x < b.x && (b.x - a.x - s.page.0).abs() < 0.01 && a.scale == 1.0);
        // If odd, the last half stays empty
        assert_eq!(all[1].spots.len(), 1);
        assert_eq!(all[1].spots[0].x, a.x);
        // Vertical writing goes from the right
        let v = Sizes { vertical: true, ..s }.sheets(&[0, 1, 2], Placing::TwoUp);
        assert!(v[0].spots[0].x > v[0].spots[1].x && v[1].spots[0].x == v[0].spots[0].x);
        // Landscape pages go above and below, on portrait paper
        let l = sizes((210.0, 148.0), (210.0, 297.0), true).sheets(&[0, 1], Placing::TwoUp);
        assert!(l[0].width < l[0].height && l[0].spots[0].y < l[0].spots[1].y);
    }

    #[test]
    fn enlarging_shrinking_and_centring() {
        let s = sizes(A5, (210.0, 297.0), false);
        assert_eq!((s.fit() * 100.0) as i32, 141);
        let c = &s.sheets(&[4], Placing::Actual)[0];
        assert!((c.spots[0].x - dmm(310.0)).abs() < 0.01 && c.spots[0].page == 4);
        // Manuscript paper, B4 landscape → A4
        let g = sizes((364.0, 257.0), (210.0, 297.0), true);
        assert_eq!((g.first(), (g.fit() * 100.0) as i32), (Placing::Fit, 81));
        assert!(!g.can(Placing::Actual) && !g.can(Placing::TwoUp));
        let f = &g.sheets(&[0], Placing::Actual)[0];
        assert!(f.width > f.height && f.spots[0].scale < 1.0, "成り立たなければ縮める");
        // Other cases of 2 on one sheet
        assert!(sizes((210.0, 297.0), (297.0, 420.0), false).can(Placing::TwoUp));
        assert!(sizes((182.0, 257.0), (257.0, 364.0), false).can(Placing::TwoUp));
        assert!(!sizes((182.0, 257.0), (210.0, 297.0), false).can(Placing::TwoUp));
    }

    #[test]
    fn the_sheet_follows_what_was_chosen_in_the_printer_window() {
        let s = sizes(A5, A5, false);
        let (w, h) = mm(210.0, 297.0);
        assert_eq!(s.sheets_on(&[0], Placing::Actual, w, h)[0].spots[0].scale, 1.0);
        let (w, h) = mm(105.0, 148.0);
        let small = s.sheets_on(&[0], Placing::Actual, w, h);
        assert!(small[0].spots[0].scale < 0.75);
        // 2 on one sheet shrinks if the orientation does not match
        let (w, h) = mm(210.0, 297.0);
        assert_eq!(s.sheets_on(&[0, 1], Placing::TwoUp, w, h).len(), 2);
        assert_eq!(s.sheets_on(&[0, 1], Placing::TwoUp, h, w).len(), 1);
    }

    #[test]
    fn unprintable_edges() {
        let s = sizes(A5, A5, false).sheets(&[0], Placing::Actual).remove(0);
        let e = Edges { left: dmm(42.0), top: dmm(42.0), right: dmm(42.0), bottom: dmm(42.0) };
        let (w, h) = (s.width, s.height);
        assert!(!s.is_cut(&e, |_| Some([dmm(100.0), dmm(100.0), w - dmm(100.0), h - dmm(100.0)])));
        assert!(!s.is_cut(&e, |_| None));
        let wide = |_| Some([dmm(10.0), dmm(100.0), w - dmm(100.0), h - dmm(100.0)]);
        assert!(s.is_cut(&e, wide));
        assert!(!s.shrunk(&e).is_cut(&e, wide));
    }

    #[test]
    fn page_lists() {
        assert_eq!(parse_pages("1-3, 5", 6), Some(vec![0, 1, 2, 4]));
        assert_eq!(parse_pages("１〜３、５", 6), Some(vec![0, 1, 2, 4]));
        assert_eq!(parse_pages("2,", 6), Some(vec![1]));
        assert_eq!(parse_pages("5, 1-2, 2", 6), Some(vec![4, 0, 1]));
        for bad in ["", " ", "0", "7", "3-1", "1-9", "a", "1-", "-2", "1 2", "1-2-3"] {
            assert_eq!(parse_pages(bad, 6), None, "{bad}");
        }
    }
}
