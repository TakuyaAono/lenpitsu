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

fn font_style(f: &FontRef) -> String {
    let mut s = format!("font-family:'{}'", f.family.replace('\'', ""));
    if let Some(g) = &f.generic {
        let _ = write!(s, ",{g}");
    }
    s.push(';');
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
    if a.width <= 0.0 || a.font != b.font || a.color != b.color {
        return false;
    }
    if (a.size - b.size).abs() > 0.01 || (a.baseline - b.baseline).abs() > 0.01 {
        return false;
    }
    let gap = b.x - (a.x + a.width);
    gap > -0.5 * a.size && gap < 1.5 * a.size
}

/// Writes merged runs. The space after each character (letter spacing plus the gap to the next run) is
/// expressed with `letter-spacing`.
fn write_text_run(s: &mut String, run: &[&Text]) {
    let t0 = run[0];
    let mut chars: Vec<(char, f64)> = Vec::new();
    for (k, t) in run.iter().enumerate() {
        let gap = run.get(k + 1).map(|n| n.x - (t.x + t.width)).unwrap_or(0.0);
        let n = t.text.chars().count();
        for (ci, c) in t.text.chars().enumerate() {
            let extra = if ci + 1 == n { gap } else { 0.0 };
            chars.push((c, t.letter_spacing + extra));
        }
    }
    // The most common letter spacing goes on the merged element as a whole. Only lines without any text
    // placed directly looked shifted down on Kindle (2026-12-31)
    let same = |a: f64, b: f64| (a - b).abs() < 0.005;
    let count = |sp: f64| chars.iter().filter(|c| same(c.1, sp)).count();
    let mut base = chars.first().map_or(0.0, |c| c.1);
    let mut most = count(base);
    let mut last = base;
    for &(_, sp) in &chars {
        if !same(sp, last) && !same(sp, base) && count(sp) > most {
            (base, most) = (sp, count(sp));
        }
        last = sp;
    }
    let spacing = if same(base, 0.0) { String::new() } else { format!("letter-spacing:{}px;", num(base)) };
    let _ = write!(
        s,
        "<div class=\"t\" style=\"left:{}px;top:{}px;font-size:{}px;{}{spacing}color:{}\"><span class=\"b\"></span>",
        num(t0.x),
        num(t0.baseline - 2.0 * t0.size),
        num(t0.size),
        escape(&font_style(&t0.font)),
        escape(&t0.color),
    );
    let mut k = 0;
    while k < chars.len() {
        let sp = chars[k].1;
        let mut e = k + 1;
        while e < chars.len() && (chars[e].1 - sp).abs() < 0.005 {
            e += 1;
        }
        let text: String = chars[k..e].iter().map(|c| c.0).collect();
        if same(sp, base) {
            s.push_str(&escape(&text));
        } else {
            let _ = write!(s, "<span style=\"letter-spacing:{}px\">{}</span>", num(sp), escape(&text));
        }
        k = e;
    }
    s.push_str("</div>\n");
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
.t { position: absolute; white-space: pre; line-height: 0; margin: 0; padding: 0;
     font-kerning: none; font-variant-ligatures: none; font-synthesis: none; letter-spacing: 0;
     text-spacing-trim: space-all; text-autospace: no-autospace; }
.t > .b { display: inline-block; width: 0; height: 2em; vertical-align: baseline; }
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
