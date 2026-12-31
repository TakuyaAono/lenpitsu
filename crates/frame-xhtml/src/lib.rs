//! # frame-xhtml
//!
//! Writes laid-out pages (positioned text, shapes and images) as XHTML for EPUB 3 fixed layout.
//! Characters stay text instead of becoming shapes, so readers can search, select and read them aloud.
//!
//! Independent of the layout engine. The caller repacks its layout result into [`Page`]
//! (Lenpitsu builds it from pw-page, the common page format of its own typesetting).
//!
//! ## How text is placed
//!
//! To hit the baseline exactly, a horizontal text run ([`Text`]) starts its line with an empty inline-block
//! 2em high as a strut and is positioned absolutely with `top = baseline - 2em`. This does not depend on the
//! ascent/descent values of the font. Letter spacing is left to CSS, so the caller must split [`Text`] into
//! runs of "the font's own advances plus a constant letter spacing (`letter_spacing`)" (split before and
//! after characters whose spacing changes, for example by punctuation tightening).
//!
//! Positions are already decided by the layout, so CSS turns off the reader's automatic punctuation
//! tightening (`text-spacing-trim`) and automatic spacing between Japanese and Latin text (`text-autospace`);
//! otherwise tightening would be applied twice.
//!
//! Vertical text placed one character per cell ([`Cell`]) goes into a `writing-mode: vertical-rl` box the
//! size of the cell. The reader picks the vertical glyph forms (、。「」ー and so on) as vertical text.

use std::fmt::Write as _;

/// One page. All coordinates and sizes are CSS px (1pt = 4/3 px). The origin is the top left.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    pub width: f64,
    pub height: f64,
    pub items: Vec<Item>,
    /// IDs of the manuscript blocks on this page (written to the `data-src` attribute).
    pub src_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Text(Text),
    Cell(Cell),
    Path(Path),
    Image(Image),
    Link(Link),
}

/// Area of a link (a transparent rectangle over the text).
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub href: String,
    /// The text to read aloud (`href` if there is none).
    pub label: Option<String>,
}

/// Font reference. `family` must match [`FontFace::family`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontRef {
    pub family: String,
    /// 100 to 900.
    pub weight: u16,
    pub italic: bool,
    /// Let the viewer embolden a font that has no bold face (`font-weight:700` and `font-synthesis`).
    pub synthetic_bold: bool,
    /// Generic family for when `family` is not available (`serif`, `sans-serif` and so on). `None` writes
    /// nothing.
    pub generic: Option<String>,
}

/// A horizontal text run. `x` is the left edge of the first character, `baseline` the y of the baseline.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub x: f64,
    pub baseline: f64,
    pub size: f64,
    pub font: FontRef,
    /// CSS color (for example `#000000`).
    pub color: String,
    pub text: String,
    /// Extra letter spacing (px, CSS `letter-spacing`). Used when every character got the same amount, as in
    /// justification.
    pub letter_spacing: f64,
    /// Total advance (px, including letter spacing). If known, the run is merged into one element with the
    /// next run on the same line. 0 means do not merge.
    pub width: f64,
    /// The line within a paragraph. When known, a paragraph becomes one element and the text inside each line
    /// flows continuously. Even if the reader has a different font, no gaps or overlaps appear inside lines
    /// (line breaks and line spacing do not change).
    pub line: Option<Line>,
}

/// The line a run is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// The number of the paragraph within the page.
    pub para: usize,
    /// The number of the line within the page.
    pub index: usize,
    /// The y of the baseline of the line (before superscripts and subscripts are moved).
    pub baseline: f64,
    /// The number of objects in between (formulas and so on) within the line. Where it changes, the text does
    /// not flow on; its place is set.
    pub part: usize,
}

/// One vertical character (or one tate-chu-yoko group) placed in a cell. `x`, `y` are the top left of the
/// cell.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub x: f64,
    pub y: f64,
    /// Side length of the cell.
    pub size: f64,
    pub font_size: f64,
    pub font: FontRef,
    pub color: String,
    pub text: String,
    /// Tate-chu-yoko (`text-combine-upright: all`).
    pub tcy: bool,
}

/// SVG path (rules, table lines, fraction bars and so on).
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    /// The `d` attribute of SVG (coordinates in px).
    pub d: String,
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub stroke_width: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Path relative to the XHTML of the page.
    pub href: String,
    pub alt: String,
    /// Decorative image (`role="presentation"`. `alt` is empty).
    pub decorative: bool,
}

/// Candidates listed in `src` of `@font-face`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontSource {
    /// A font installed on the reader's device (`local()`. Full name or PostScript name).
    Local(String),
    /// A font file in the EPUB (`url()`. Path relative to the CSS).
    Url(String),
}

/// An `@font-face` declaration. When the font does not go into the EPUB, list only [`FontSource::Local`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFace {
    pub family: String,
    /// Candidates, tried from the first.
    pub sources: Vec<FontSource>,
    /// Value of `font-weight` (a range like `"100 900"` for variable fonts).
    pub weight: String,
    pub italic: bool,
}

/// Settings for writing page XHTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageOptions {
    pub title: String,
    pub lang: String,
    /// Path of the CSS relative to the page XHTML.
    pub css_href: String,
}

/// XML escaping.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Number rounded to two decimals (trailing zeros dropped).
pub fn num(v: f64) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

fn family(f: &FontRef) -> String {
    let mut s = format!("font-family:'{}'", f.family.replace('\'', ""));
    if let Some(g) = &f.generic {
        let _ = write!(s, ",{g}");
    }
    s.push(';');
    s
}

/// The look that differs for only part of a line (only what differs from `base` is written).
fn span_style(g: &Seg, b: &Seg) -> String {
    let (t, base, sp, base_sp) = (g.t, b.t, g.spacing, b.spacing);
    let (f, b) = (&t.font, &base.font);
    let weight = |f: &FontRef| if f.synthetic_bold { 700 } else { f.weight };
    let synth = |f: &FontRef| f.synthetic_bold || f.italic;
    let mut s = String::new();
    if family(f) != family(b) {
        s.push_str(&family(f));
    }
    if weight(f) != weight(b) {
        let _ = write!(s, "font-weight:{};", weight(f));
    }
    if f.italic != b.italic {
        let _ = write!(s, "font-style:{};", if f.italic { "italic" } else { "normal" });
    }
    if synth(f) != synth(b) {
        let _ = write!(s, "font-synthesis:{};", if synth(f) { "weight style" } else { "none" });
    }
    if (t.size - base.size).abs() >= 0.005 {
        let _ = write!(s, "font-size:{}px;", num(t.size));
    }
    if (raise(t) - raise(base)).abs() >= 0.005 {
        let _ = write!(s, "vertical-align:{}px;", num(raise(t) - raise(base)));
    }
    if t.color != base.color {
        let _ = write!(s, "color:{};", t.color);
    }
    if (sp - base_sp).abs() >= 0.005 {
        let _ = write!(s, "letter-spacing:{}px;", num(sp));
    }
    s.pop();
    s
}

fn font_style(f: &FontRef) -> String {
    let mut s = family(f);
    if f.synthetic_bold {
        s.push_str("font-weight:700;");
    } else if f.weight != 400 {
        let _ = write!(s, "font-weight:{};", f.weight);
    }
    if f.italic {
        s.push_str("font-style:italic;");
    }
    // The page CSS turns synthesis off, so allow it only for the text that asked for it
    if f.synthetic_bold || f.italic {
        s.push_str("font-synthesis:weight style;");
    }
    s
}

/// Viewport size (integer px).
pub fn viewport(page: &Page) -> (u32, u32) {
    (page.width.round().max(1.0) as u32, page.height.round().max(1.0) as u32)
}

/// Whether the page contains SVG (the OPF manifest needs `properties="svg"`).
pub fn uses_svg(page: &Page) -> bool {
    page.items.iter().any(|i| matches!(i, Item::Path(_)))
}

/// XHTML of one page.
pub fn page_xhtml(page: &Page, opts: &PageOptions) -> String {
    let (vw, vh) = viewport(page);
    let mut s = String::with_capacity(4096 + page.items.len() * 160);
    s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n");
    let _ = writeln!(
        s,
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{l}\" lang=\"{l}\">",
        l = escape(&opts.lang)
    );
    let _ = writeln!(
        s,
        "<head>\n<meta charset=\"UTF-8\"/>\n<title>{}</title>\n<meta name=\"viewport\" content=\"width={vw}, height={vh}\"/>\n<link rel=\"stylesheet\" type=\"text/css\" href=\"{}\"/>\n</head>",
        escape(&opts.title),
        escape(&opts.css_href)
    );
    let _ = write!(s, "<body style=\"width:{vw}px;height:{vh}px\">\n<div class=\"pg\"");
    if !page.src_ids.is_empty() {
        let _ = write!(s, " data-src=\"{}\"", escape(&page.src_ids.join(" ")));
    }
    s.push_str(">\n");

    // Collect the shapes into one SVG and put it at the very back
    let paths: Vec<&Path> = page
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Path(p) => Some(p),
            _ => None,
        })
        .collect();
    if !paths.is_empty() {
        let _ = writeln!(
            s,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" class=\"g\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" aria-hidden=\"true\">",
            w = num(page.width),
            h = num(page.height)
        );
        for p in paths {
            let _ = write!(s, "<path d=\"{}\"", escape(&p.d));
            match &p.fill {
                Some(f) => {
                    let _ = write!(s, " fill=\"{}\"", escape(f));
                }
                None => s.push_str(" fill=\"none\""),
            }
            if let Some(st) = &p.stroke {
                let _ = write!(s, " stroke=\"{}\" stroke-width=\"{}\"", escape(st), num(p.stroke_width));
            }
            s.push_str("/>\n");
        }
        s.push_str("</svg>\n");
    }

    let mut i = 0;
    while i < page.items.len() {
        let item = &page.items[i];
        i += 1;
        match item {
            Item::Text(t) if t.line.is_some() => {
                // Collect the runs of the same paragraph. Ruby and other things in between go after the
                // paragraph
                let para = |t: &Text| t.line.map(|l| l.para);
                let (mut own, mut rest) = (vec![t], Vec::new());
                while let Some(n) = page.items.get(i) {
                    match n {
                        Item::Text(n) if para(n) == para(t) => own.push(n),
                        Item::Text(n) if n.line.is_none() => rest.push(n),
                        Item::Path(_) => {}
                        _ => break,
                    }
                    i += 1;
                }
                write_paragraph(&mut s, &own);
                for r in rest.chunk_by(|a, b| can_merge(a, b)) {
                    write_text_run(&mut s, r);
                }
            }
            Item::Text(t) => {
                // Merge runs that continue on the same line into one element (so that search, selection and
                // reading aloud do not break the line)
                let mut run = vec![t];
                while let Some(Item::Text(n)) = page.items.get(i) {
                    if !can_merge(run[run.len() - 1], n) {
                        break;
                    }
                    run.push(n);
                    i += 1;
                }
                write_text_run(&mut s, &run);
            }
            Item::Cell(c) => {
                let inner = if c.tcy {
                    format!("<span class=\"tcy\">{}</span>", escape(&c.text))
                } else {
                    escape(&c.text)
                };
                let _ = writeln!(
                    s,
                    "<div class=\"v\" style=\"left:{}px;top:{}px;width:{s_}px;height:{s_}px;line-height:{s_}px;font-size:{}px;{}color:{}\">{inner}</div>",
                    num(c.x),
                    num(c.y),
                    num(c.font_size),
                    escape(&font_style(&c.font)),
                    escape(&c.color),
                    s_ = num(c.size),
                );
            }
            Item::Image(i) => {
                let _ = writeln!(
                    s,
                    "<img class=\"i\" src=\"{}\" alt=\"{}\"{} style=\"left:{}px;top:{}px;width:{}px;height:{}px\"/>",
                    escape(&i.href),
                    if i.decorative { String::new() } else { escape(&i.alt) },
                    if i.decorative { " role=\"presentation\"" } else { "" },
                    num(i.x),
                    num(i.y),
                    num(i.width),
                    num(i.height)
                );
            }
            Item::Link(l) => {
                let _ = writeln!(
                    s,
                    "<a class=\"l\" href=\"{h}\" aria-label=\"{}\" style=\"left:{}px;top:{}px;width:{}px;height:{}px\"></a>",
                    escape(l.label.as_ref().unwrap_or(&l.href)),
                    num(l.x),
                    num(l.y),
                    num(l.width),
                    num(l.height),
                    h = escape(&l.href)
                );
            }
            Item::Path(_) => {}
        }
    }
    s.push_str("</div>\n</body>\n</html>\n");
    s
}

fn can_merge(a: &Text, b: &Text) -> bool {
    if a.line.is_some() || b.line.is_some() || a.width <= 0.0 || a.font != b.font || a.color != b.color {
        return false;
    }
    if (a.size - b.size).abs() > 0.01 || (a.baseline - b.baseline).abs() > 0.01 {
        return false;
    }
    let gap = b.x - (a.x + a.width);
    gap > -0.5 * a.size && gap < 1.5 * a.size
}

/// A sequence of characters with the same look and the same space after them (letter spacing plus the gap to
/// the next run).
struct Seg<'a> {
    t: &'a Text,
    spacing: f64,
    text: String,
}

impl Seg<'_> {
    fn like(&self, o: &Seg) -> bool {
        let (a, b) = (self.t, o.t);
        a.font == b.font && a.color == b.color && (a.size - b.size).abs() < 0.005 && (raise(a) - raise(b)).abs() < 0.005 && (self.spacing - o.spacing).abs() < 0.005
    }
}

/// How much to raise from the baseline of the line.
fn raise(t: &Text) -> f64 {
    t.line.map_or(0.0, |l| l.baseline - t.baseline)
}

/// Splits runs that flow continuously into sequences with the same look.
fn segments<'a>(run: &[&'a Text]) -> Vec<Seg<'a>> {
    let mut segs: Vec<Seg> = Vec::new();
    for (k, t) in run.iter().enumerate() {
        let gap = run.get(k + 1).map(|n| n.x - (t.x + t.width)).unwrap_or(0.0);
        let n = t.text.chars().count();
        for (ci, c) in t.text.chars().enumerate() {
            let one = Seg { t, spacing: t.letter_spacing + if ci + 1 == n { gap } else { 0.0 }, text: c.to_string() };
            match segs.last_mut() {
                Some(l) if l.like(&one) => l.text.push(c),
                _ => segs.push(one),
            }
        }
    }
    segs
}

/// The most common look. Goes on the merged element as a whole.
fn common<'s, 'a>(segs: &[&'s Seg<'a>]) -> &'s Seg<'a> {
    let mut best = (segs[0], 0);
    for (i, a) in segs.iter().enumerate() {
        if segs[..i].iter().any(|b| b.like(a)) {
            continue;
        }
        let n: usize = segs.iter().filter(|b| b.like(a)).map(|b| b.text.chars().count()).sum();
        if n > best.1 {
            best = (a, n);
        }
    }
    best.0
}

/// The look of the whole.
fn base_style(b: &Seg) -> String {
    let spacing = if b.spacing.abs() < 0.005 { String::new() } else { format!("letter-spacing:{}px;", num(b.spacing)) };
    format!("font-size:{}px;{}{spacing}color:{}", num(b.t.size), escape(&font_style(&b.t.font)), escape(&b.t.color))
}

/// The strut that sets the baseline. Its height is written in px. With em, text shifts up on readers that
/// shrink the text (Kindle).
fn strut(size: f64) -> String {
    format!("<span class=\"b\" style=\"height:{}px\"></span>", num(2.0 * size))
}

fn write_segments(s: &mut String, segs: &[Seg], base: &Seg) {
    for g in segs {
        let style = span_style(g, base);
        if style.is_empty() {
            s.push_str(&escape(&g.text));
        } else {
            let _ = write!(s, "<span style=\"{}\">{}</span>", escape(&style), escape(&g.text));
        }
    }
}

/// Writes merged runs.
fn write_text_run(s: &mut String, run: &[&Text]) {
    let segs = segments(run);
    if segs.is_empty() {
        return;
    }
    let base = common(&segs.iter().collect::<Vec<_>>());
    let t = base.t;
    let _ = write!(s, "<div class=\"t\" style=\"left:{}px;top:{}px;{}\">{}", num(run[0].x), num(t.baseline - 2.0 * t.size), base_style(base), strut(t.size));
    write_segments(s, &segs, base);
    s.push_str("</div>\n");
}

/// Writes a paragraph as one element. Each line is a box with a fixed height, and the text inside flows
/// continuously. Only where a formula or something similar is in the middle of a line is the place of the
/// text after it set.
fn write_paragraph(s: &mut String, texts: &[&Text]) {
    // The groups in a line that can flow continuously
    struct Part<'a> {
        x: f64,
        /// The width to justify to (`None` if it cannot be justified because of consecutive spaces).
        width: Option<f64>,
        segs: Vec<Seg<'a>>,
    }
    struct Row<'a> {
        baseline: f64,
        x: f64,
        parts: Vec<Part<'a>>,
    }
    let line = |t: &Text| t.line.map_or((0, t.baseline), |l| (l.index, l.baseline));
    let rows: Vec<Row> = texts
        .chunk_by(|a, b| line(a).0 == line(b).0)
        .map(|r| {
            // Where punctuation follows punctuation, the text goes back only by the space inside the
            // character width. Where there is a large gap, there is a formula or something similar
            let flows = |a: &&Text, b: &&Text| {
                let gap = b.x - (a.x + a.width);
                let em = a.size.max(b.size);
                a.line.map(|l| l.part) == b.line.map(|l| l.part) && a.width > 0.0 && gap > -1.1 * em && gap < 0.75 * em
            };
            let parts = r.chunk_by(flows)
                .map(|p| {
                    let last = p[p.len() - 1];
                    let text: String = p.iter().map(|t| t.text.as_str()).collect();
                    let plain = text.trim_matches([' ', '\t']) == text && !text.contains("  ") && !text.contains(['\t', '\n']);
                    let width = last.x + last.width - last.letter_spacing - p[0].x;
                    Part { x: p[0].x, width: (plain && last.width > 0.0).then_some(width), segs: segments(p) }
                })
                .filter(|p| !p.segs.is_empty())
                .collect();
            Row { baseline: line(r[0]).1, x: r[0].x, parts }
        })
        .filter(|r: &Row| !r.parts.is_empty())
        .collect();
    let all: Vec<&Seg> = rows.iter().flat_map(|r| &r.parts).flat_map(|p| &p.segs).collect();
    if all.is_empty() {
        return;
    }
    let base = common(&all);
    let size = base.t.size;
    let (x0, y0) = (rows[0].x, rows[0].baseline);
    let _ = write!(s, "<p class=\"t\" style=\"left:{}px;top:{}px;{}\">", num(x0), num(y0 - 2.0 * size), base_style(base));
    for (i, r) in rows.iter().enumerate() {
        // The height of a line reaches to the baseline of the next line. It is the difference of rounded
        // values, so that errors do not add up
        let y = |r: &Row| (r.baseline * 100.0).round() / 100.0;
        let height = rows.get(i + 1).map(|n| format!("height:{}px", num(y(n) - y(r))));
        // Lines other than the last of a paragraph are justified to the width they were laid out with. Where
        // the font exists the width is the same, so nothing changes; where the text shrinks, the space
        // between characters widens evenly and the text reaches the right edge
        let last = i + 1 == rows.len();
        let write = |s: &mut String, class: &str, p: &Part, place: Vec<String>| {
            let width = p.width.filter(|_| !last);
            let style = place.into_iter().chain(width.map(|w| format!("width:{}px", num(w)))).collect::<Vec<_>>().join(";");
            let j = if width.is_some() { " j" } else { "" };
            let _ = write!(s, "<span class=\"{class}{j}\"");
            if !style.is_empty() {
                let _ = write!(s, " style=\"{style}\"");
            }
            s.push('>');
            // The strut also counts as a character, and the space next to it widens. It goes at the end so
            // that the start of the line does not shift
            write_segments(s, &p.segs, base);
            s.push_str(&strut(size));
        };
        let indent = ((r.x - x0).abs() >= 0.005).then(|| format!("margin-left:{}px", num(r.x - x0)));
        write(s, "n", &r.parts[0], indent.into_iter().chain(height).collect());
        for p in &r.parts[1..] {
            write(s, "a", p, vec![format!("left:{}px", num(p.x - x0)), format!("top:{}px", num(y(r) - y(&rows[0])))]);
            s.push_str("</span>");
        }
        s.push_str("</span>");
    }
    s.push_str("</p>\n");
}

/// CSS shared by all pages (including the `@font-face` declarations). A [`FontFace`] with an empty `src` is
/// not written.
pub fn page_css(fonts: &[FontFace]) -> String {
    let mut s = String::new();
    for f in fonts.iter().filter(|f| !f.sources.is_empty()) {
        let src: Vec<String> = f
            .sources
            .iter()
            .map(|x| match x {
                FontSource::Local(name) => format!("local('{}')", name.replace('\'', "")),
                FontSource::Url(href) => format!("url('{}')", href.replace('\'', "%27")),
            })
            .collect();
        let _ = writeln!(
            s,
            "@font-face {{ font-family: '{}'; src: {}; font-weight: {}; font-style: {}; }}",
            f.family.replace('\'', ""),
            src.join(", "),
            f.weight,
            if f.italic { "italic" } else { "normal" }
        );
    }
    s.push_str(
        "html, body { margin: 0; padding: 0; }
body { position: relative; overflow: hidden; background: #ffffff; }
.pg { position: absolute; left: 0; top: 0; width: 100%; height: 100%; }
.g { position: absolute; left: 0; top: 0; }
.t { position: absolute; text-indent: 0; text-align: left; white-space: pre; line-height: 0; margin: 0; padding: 0;
     font-kerning: none; font-variant-ligatures: none; font-synthesis: none; letter-spacing: 0;
     text-spacing-trim: space-all; text-autospace: no-autospace; }
.n { display: block; }
.a { position: absolute; display: block; }
.j { white-space: nowrap; text-align: justify; text-align-last: justify; }
.b { display: inline-block; width: 0; vertical-align: baseline; }
.v { position: absolute; writing-mode: vertical-rl; -epub-writing-mode: vertical-rl; -webkit-writing-mode: vertical-rl;
     text-orientation: upright; -epub-text-orientation: upright; -webkit-text-orientation: upright; text-align: center; white-space: pre; margin: 0; padding: 0;
     font-kerning: none; font-synthesis: none; overflow: visible;
     text-spacing-trim: space-all; text-autospace: no-autospace; }
.v > .tcy { text-combine-upright: all; -epub-text-combine: horizontal; -webkit-text-combine: horizontal; }
.i { position: absolute; }
.l { position: absolute; display: block; }
",
    );
    s
}
