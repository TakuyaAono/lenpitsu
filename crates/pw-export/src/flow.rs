//! Goes between the XHTML of the reflowable version (the manuscript) and the document model.
//!
//! Writing: divided into a chapter file at each level 1 heading. A block is one element (`h1` to `h6`, `p`,
//! `li` of `ul`/`ol`, `td`/`th` of a table), the block ID is `id`, and the style name is `class`. One with a
//! page break before it also gets `pw-break` in its `class` (for a table, on `table`). Marks are `strong`,
//! `em`, `u`, `s`, `sup`, `sub` and `a`, and fonts are `font-family` of a `span`. The table of contents is a
//! `nav` (its `class` is `pw-toc`; its contents are made from the headings each time it is written, and
//! dropped when read), ruby is `ruby`, and math is `math` (the original LaTeX stays in `annotation`).
//! Reading: reads the elements above, and keeps only the text inside unknown elements. Math without the LaTeX
//! annotation cannot be read.

use std::collections::{HashMap, HashSet};

use epub_multi::escape;
use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Cell, Document, Grid, IdGen, ImageData, Mark, MarkKind, Mode, OBJECT, Picture, Toc, text};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::images::Images;

/// One chapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chapter {
    /// Path relative to the package, such as `text/ch-001.xhtml`.
    pub href: String,
    /// Name shown in the table of contents (the first heading of the chapter, or else the document title).
    pub label: String,
    pub xhtml: String,
}

/// The blocks of each chapter.
fn groups(doc: &Document) -> Vec<Vec<&Block>> {
    let mut groups: Vec<Vec<&Block>> = Vec::new();
    for b in doc.blocks() {
        if groups.is_empty() || (b.kind() == BlockKind::Heading(1) && !groups.last().is_some_and(|g| g.is_empty())) {
            groups.push(Vec::new());
        }
        groups.last_mut().expect("直前に足した").push(b);
    }
    groups
}

/// The names of the chapters shown in the table of contents.
fn group_label(g: &[&Block], title: &str) -> String {
    let head = g.iter().find(|b| matches!(b.kind(), BlockKind::Heading(_)) && !b.is_empty());
    head.map_or_else(|| title.to_string(), |b| b.label())
}

/// The names that appear in the table of contents after saving (in the order of the chapters).
pub(crate) fn labels(doc: &Document, title: &str) -> Vec<String> {
    groups(doc).iter().map(|g| group_label(g, title)).collect()
}

/// Splits a document into chapters and turns them into XHTML.
pub fn chapters(doc: &Document, title: &str) -> Vec<Chapter> {
    let images = Images::of(doc);
    let groups = groups(doc);
    let toc = toc_xhtml(doc, &groups);
    let mut from = 0;
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let first = from;
            from += g.len();
            let label = group_label(g, title);
            Chapter {
                href: format!("text/ch-{:03}.xhtml", i + 1),
                xhtml: chapter_xhtml(doc, &label, g, first, &images, &toc),
                label,
            }
        })
        .collect()
}

/// The class of the element of the table of contents.
const TOC: &str = "pw-toc";

/// The contents of the table of contents (the title, and a list of links to the headings). Empty if there are
/// no headings to list, and on manuscript paper.
fn toc_xhtml(doc: &Document, groups: &[Vec<&Block>]) -> String {
    let Some((_, toc)) = doc.toc().filter(|_| doc.mode == Mode::Yokogaki) else { return String::new() };
    let lines = doc.toc_lines(toc.depth);
    if lines.is_empty() {
        return String::new();
    }
    // The chapters with the headings (in the order of their numbers)
    let ends: Vec<usize> = groups.iter().scan(0, |n, g| { *n += g.len(); Some(*n) }).collect();
    let chapter = |i: usize| ends.partition_point(|e| *e <= i);
    let home = chapter(doc.toc().expect("上で確かめた").0);
    let mut s = String::new();
    if toc.title {
        s.push_str(&format!("<p class=\"pw-toc-title\">{}</p>\n", escape(doc.toc_title())));
    }
    // Whether an li of an item is open in the open lists
    let mut open: Vec<bool> = Vec::new();
    for l in &lines {
        while open.len() > usize::from(l.level) {
            s.push_str(if open.pop() == Some(true) { "</li>\n</ol>\n" } else { "</ol>\n" });
        }
        if open.len() == usize::from(l.level) && open.pop() == Some(true) {
            s.push_str("</li>\n");
            open.push(false);
        }
        while open.len() < usize::from(l.level) {
            // If a level is skipped, wraps it in an item without contents
            if let Some(li) = open.last_mut().filter(|li| !**li) {
                s.push_str("<li class=\"pw-wrap\">\n");
                *li = true;
            }
            s.push_str("<ol>\n");
            open.push(false);
        }
        let to = chapter(l.block);
        let file = if to == home { String::new() } else { format!("ch-{:03}.xhtml", to + 1) };
        s.push_str(&format!("<li><a href=\"{file}#{}\">{}</a>", escape(doc.blocks()[l.block].id.as_str()), escape(&l.text)));
        *open.last_mut().expect("上で開いた") = true;
    }
    while let Some(li) = open.pop() {
        s.push_str(if li { "</li>\n</ol>\n" } else { "</ol>\n" });
    }
    s
}

/// Class put on elements with a page break before them.
pub(crate) const BREAK: &str = "pw-break";

/// XHTML of a chapter. `from` is the number of its first block in the document.
fn chapter_xhtml(doc: &Document, label: &str, blocks: &[&Block], from: usize, images: &Images, toc: &str) -> String {
    let lang = if doc.meta.language.is_empty() { "ja" } else { doc.meta.language.as_str() };
    let mut s = String::new();
    s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n");
    s.push_str(&format!(
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{l}\" lang=\"{l}\">\n",
        l = escape(lang)
    ));
    s.push_str(&format!(
        "<head>\n<meta charset=\"UTF-8\"/>\n<title>{}</title>\n<link rel=\"stylesheet\" type=\"text/css\" href=\"../css/theme.css\"/>\n</head>\n",
        escape(label)
    ));
    let body_class = if doc.mode == Mode::Genko { " class=\"genko\"" } else { "" };
    s.push_str(&format!("<body{body_class}>\n"));
    let mut notes = NoteList { before: doc.footnotes_before(from), texts: Vec::new() };
    // Open lists: (whether numbered, whether the li of the item is open)
    let mut lists: Vec<(bool, bool)> = Vec::new();
    let close_all = |s: &mut String, lists: &mut Vec<(bool, bool)>| {
        while let Some((ordered, li)) = lists.pop() {
            if li {
                s.push_str("</li>\n");
            }
            s.push_str(if ordered { "</ol>\n" } else { "</ul>\n" });
        }
    };
    let mut in_table = 0;
    for (i, b) in blocks.iter().enumerate() {
        if i < in_table {
            continue;
        }
        let page = doc.page_break_at(from + i);
        let attrs = attrs_with(b, page);
        match b.kind() {
            BlockKind::ListItem { ordered, depth } => {
                let d = depth as usize;
                while lists.len() > d + 1 {
                    let (o, li) = lists.pop().expect("長さを確かめた");
                    if li {
                        s.push_str("</li>\n");
                    }
                    s.push_str(if o { "</ol>\n" } else { "</ul>\n" });
                }
                if lists.len() == d + 1 {
                    let top = lists.last_mut().expect("長さを確かめた");
                    if top.1 {
                        s.push_str("</li>\n");
                        top.1 = false;
                    }
                    if top.0 != ordered {
                        let (o, _) = lists.pop().expect("長さを確かめた");
                        s.push_str(if o { "</ol>\n" } else { "</ul>\n" });
                    }
                }
                while lists.len() < d + 1 {
                    // When the depth skips levels, wrap in items without contents (reading does not turn them
                    // into paragraphs)
                    if let Some(top) = lists.last_mut()
                        && !top.1
                    {
                        s.push_str("<li class=\"pw-wrap\">\n");
                        top.1 = true;
                    }
                    s.push_str(if ordered { "<ol>\n" } else { "<ul>\n" });
                    lists.push((ordered, false));
                }
                s.push_str(&format!("<li{attrs}>"));
                inline(&mut s, b, &mut notes);
                lists.last_mut().expect("開いた").1 = true;
                // Close it at the next item or at the end of the list (so that nested lists go inside)
            }
            BlockKind::Cell(c) => {
                close_all(&mut s, &mut lists);
                let same = |b: &&Block| b.kind().cell().is_some_and(|x| x.table == c.table);
                in_table = i + blocks[i..].iter().copied().take_while(same).count();
                table(&mut s, &blocks[i..in_table], page, &mut notes);
            }
            BlockKind::Heading(l) => {
                close_all(&mut s, &mut lists);
                s.push_str(&format!("<h{l}{attrs}>"));
                inline(&mut s, b, &mut notes);
                s.push_str(&format!("</h{l}>\n"));
            }
            BlockKind::Paragraph => {
                close_all(&mut s, &mut lists);
                s.push_str(&format!("<p{attrs}>"));
                inline(&mut s, b, &mut notes);
                s.push_str("</p>\n");
            }
            BlockKind::Toc(t) => {
                close_all(&mut s, &mut lists);
                let class = if page { format!("{TOC} {BREAK}") } else { TOC.into() };
                let title = if t.title { "" } else { " data-title=\"no\"" };
                s.push_str(&format!(
                    "<nav id=\"{}\" class=\"{class}\" role=\"doc-toc\" data-depth=\"{}\"{title}>\n{toc}</nav>\n",
                    escape(b.id.as_str()),
                    t.depth
                ));
            }
            BlockKind::Picture => {
                close_all(&mut s, &mut lists);
                if let Some(p) = b.picture() {
                    // The description that was written is kept even if the picture is "Decorative" (it is not
                    // used for reading aloud)
                    let (alt, role) = match (p.decorative, p.alt.as_str()) {
                        (false, alt) => (alt, String::new()),
                        (true, "") => ("", " role=\"presentation\"".to_string()),
                        (true, kept) => ("", format!(" role=\"presentation\" data-alt=\"{}\"", escape(kept))),
                    };
                    s.push_str(&format!(
                        "<figure{attrs}><img src=\"{}\" alt=\"{}\"{role} style=\"width: {}%\"/></figure>\n",
                        escape(&images.href(&p.image, "../../")),
                        escape(alt),
                        f32::from(p.width) / 10.0
                    ));
                }
            }
        }
    }
    close_all(&mut s, &mut lists);
    for (i, t) in notes.texts.iter().enumerate() {
        let n = notes.before + i + 1;
        s.push_str(&format!(
            "<aside epub:type=\"footnote\" role=\"doc-footnote\" id=\"{NOTE_ID}{n}\"><p><a role=\"doc-backlink\" href=\"#{REF_ID}{n}\">{n}</a> {}</p></aside>\n",
            escape(t)
        ));
    }
    s.push_str("</body>\n</html>\n");
    s
}

/// The footnotes in a chapter. `before` is how many there are up to the previous chapter.
struct NoteList<'a> {
    before: usize,
    texts: Vec<&'a str>,
}

/// The `id` given to the text of a footnote and to its number in the text (followed by the number).
const NOTE_ID: &str = "pw-fn-";
const REF_ID: &str = "pw-fnref-";

/// One table. A cell with one paragraph is written directly in `td` or `th`; with 2 or more, `p` elements go
/// inside.
fn table<'a>(s: &mut String, refs: &[&'a Block], page: bool, notes: &mut NoteList<'a>) {
    let blocks: Vec<Block> = refs.iter().map(|b| (*b).clone()).collect();
    let grid = Grid::of(&blocks);
    let numeric = grid.numeric_cols(&blocks);
    let plain_row = |r: u16| grid.cells.iter().any(|c| c.cell.row == r && !c.cell.header);
    // Make the leading rows that contain only headings the thead (if a cell continues into a lower row, do
    // not extend it that far)
    let mut head = (0..grid.rows).take_while(|r| !plain_row(*r)).count() as u16;
    while grid.cells.iter().any(|c| c.cell.row < head && c.cell.row + c.cell.rows > head) {
        head -= 1;
    }
    s.push_str(&if page { format!("<table class=\"{BREAK}\">\n") } else { "<table>\n".into() });
    let mut cells = grid.cells.iter().peekable();
    for r in 0..grid.rows {
        if r == 0 {
            s.push_str(if head > 0 { "<thead>\n" } else { "<tbody>\n" });
        } else if r == head {
            s.push_str("</thead>\n<tbody>\n");
        }
        s.push_str("<tr>");
        while let Some(c) = cells.next_if(|c| c.cell.row == r) {
            let part = &refs[c.blocks.clone()];
            let tag = if c.cell.header { "th" } else { "td" };
            s.push_str(&format!("<{tag}"));
            if let [b] = part {
                s.push_str(&block_attrs(b));
            }
            if c.cell.cols > 1 {
                s.push_str(&format!(" colspan=\"{}\"", c.cell.cols));
            }
            if c.cell.rows > 1 {
                s.push_str(&format!(" rowspan=\"{}\"", c.cell.rows));
            }
            if c.cell.cols == 1 && numeric[usize::from(c.cell.col)] {
                s.push_str(" style=\"text-align: right\"");
            }
            s.push('>');
            for b in part {
                if part.len() > 1 {
                    s.push_str(&format!("<p{}>", block_attrs(b)));
                }
                inline(s, b, notes);
                if part.len() > 1 {
                    s.push_str("</p>");
                }
            }
            s.push_str(&format!("</{tag}>"));
        }
        s.push_str("</tr>\n");
    }
    s.push_str(if head == grid.rows { "</thead>\n</table>\n" } else { "</tbody>\n</table>\n" });
}

fn block_attrs(b: &Block) -> String {
    attrs_with(b, false)
}

/// If `page`, also adds the mark that breaks the page before it.
fn attrs_with(b: &Block, page: bool) -> String {
    let mut a = format!(" id=\"{}\"", escape(b.id.as_str()));
    let class = match (page, &b.attrs.style) {
        (true, Some(c)) => format!("{BREAK} {c}"),
        (true, None) => BREAK.into(),
        (false, c) => c.clone().unwrap_or_default(),
    };
    if !class.is_empty() {
        a.push_str(&format!(" class=\"{}\"", escape(&class)));
    }
    a
}

/// Nesting order of marks (from the outside).
fn order(k: &MarkKind) -> u8 {
    match k {
        MarkKind::Link(_) => 0,
        MarkKind::Font(_) => 1,
        MarkKind::Bold => 1,
        MarkKind::Italic => 2,
        MarkKind::Underline => 3,
        MarkKind::Strike => 4,
        MarkKind::Superscript => 5,
        MarkKind::Subscript => 6,
        // Does not appear in the styles of a segment ([`Segment::ruby`], [`Segment::math`], [`inline`])
        MarkKind::Ruby { .. } | MarkKind::Math { .. } | MarkKind::Footnote(_) | MarkKind::Tcy(_) => 7,
    }
}

fn open_tag(k: &MarkKind) -> String {
    match k {
        MarkKind::Link(href) => format!("<a href=\"{}\">", escape(href)),
        MarkKind::Bold => "<strong>".into(),
        MarkKind::Italic => "<em>".into(),
        MarkKind::Underline => "<u>".into(),
        MarkKind::Strike => "<s>".into(),
        MarkKind::Superscript => "<sup>".into(),
        MarkKind::Subscript => "<sub>".into(),
        MarkKind::Font(f) => format!("<span style=\"font-family: {}\">", escape(&css_family(f))),
        MarkKind::Ruby { .. } | MarkKind::Math { .. } | MarkKind::Footnote(_) | MarkKind::Tcy(_) => String::new(),
    }
}

fn close_tag(k: &MarkKind) -> &'static str {
    match k {
        MarkKind::Link(_) => "</a>",
        MarkKind::Bold => "</strong>",
        MarkKind::Italic => "</em>",
        MarkKind::Underline => "</u>",
        MarkKind::Strike => "</s>",
        MarkKind::Superscript => "</sup>",
        MarkKind::Subscript => "</sub>",
        MarkKind::Font(_) => "</span>",
        MarkKind::Ruby { .. } | MarkKind::Math { .. } | MarkKind::Footnote(_) | MarkKind::Tcy(_) => "",
    }
}

/// Font name written in CSS (in quotes).
pub(crate) fn css_family(name: &str) -> String {
    format!("'{}'", name.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// The first name in `font-family` of `style` (generic names such as `serif` are not read).
fn first_family(style: &str) -> Option<String> {
    let v = style.split(';').find_map(|d| {
        let (k, v) = d.split_once(':')?;
        k.trim().eq_ignore_ascii_case("font-family").then_some(v.trim())
    })?;
    let name = match v.chars().next()? {
        q @ ('"' | '\'') => {
            let mut out = String::new();
            let mut cs = v[1..].chars();
            while let Some(c) = cs.next().filter(|c| *c != q) {
                out.push(if c == '\\' { cs.next()? } else { c });
            }
            out
        }
        _ => v.split(',').next()?.trim().to_string(),
    };
    let generic = ["serif", "sans-serif", "monospace", "cursive", "fantasy", "system-ui", "inherit", "initial", "unset", "math"];
    (!name.is_empty() && !generic.contains(&name.to_ascii_lowercase().as_str())).then_some(name)
}

/// A run of characters with the same marks.
pub(crate) struct Segment<'a> {
    /// Starting position (grapheme number).
    pub at: usize,
    pub text: String,
    /// The marks applied (from the outside, in the order of [`order`]). Does not include furigana and math.
    pub kinds: Vec<&'a MarkKind>,
    /// For math, the LaTeX and whether it is display math. `text` is one [`OBJECT`] character.
    pub math: Option<(&'a str, bool)>,
    /// The text, if it is a footnote. `text` is one [`OBJECT`] character.
    pub note: Option<&'a str>,
    /// The reading, if within a furigana range.
    pub ruby: Option<&'a str>,
    /// Whether it is the first or the last segment of a furigana range.
    pub ruby_start: bool,
    pub ruby_end: bool,
}

impl Segment<'_> {
    /// Whether the segment has no characters (an empty paragraph, a U+FFFC without contents).
    pub fn is_blank(&self) -> bool {
        self.math.is_none() && self.note.is_none() && self.text.chars().all(|c| c == OBJECT)
    }
}

/// Splits the text of a block where the formatting changes. Each formula and footnote is separate.
pub(crate) fn segments(b: &Block) -> Vec<Segment<'_>> {
    segments_cut(b, &[])
}

/// Divides [`segments`] at the ends of the ranges in `also` too.
fn segments_cut<'a>(b: &'a Block, also: &[std::ops::Range<usize>]) -> Vec<Segment<'a>> {
    let g = text::graphemes(b.text());
    let mut cuts: Vec<usize> = vec![0, g.len()];
    cuts.extend(also.iter().flat_map(|r| [r.start, r.end]));
    let shown = |m: &&Mark| !matches!(m.kind, MarkKind::Tcy(_));
    for m in b.marks().iter().filter(shown) {
        cuts.push(m.range.start.min(g.len()));
        cuts.push(m.range.end.min(g.len()));
    }
    for (i, _) in g.iter().enumerate().filter(|(_, c)| c.starts_with(OBJECT)) {
        cuts.extend([i, i + 1]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .map(|w| {
            let (a, z) = (w[0], w[1]);
            let over = || b.marks().iter().filter(shown).filter(|m| m.range.start <= a && z <= m.range.end);
            let mut kinds: Vec<&MarkKind> = over().map(|m| &m.kind).filter(|k| !k.is_content()).collect();
            kinds.sort_by_key(|k| order(k));
            let ruby = over().find_map(|m| match &m.kind {
                MarkKind::Ruby { text, .. } => Some((text.as_str(), m.range.clone())),
                _ => None,
            });
            Segment {
                at: a,
                text: g[a..z].concat(),
                kinds,
                math: if g[a].starts_with(OBJECT) { b.math_at(a) } else { None },
                note: if g[a].starts_with(OBJECT) { b.footnote_at(a) } else { None },
                ruby_start: ruby.as_ref().is_some_and(|r| r.1.start == a),
                ruby_end: ruby.as_ref().is_some_and(|r| r.1.end == z),
                ruby: ruby.map(|r| r.0),
            }
        })
        .collect()
}

/// Text and marks of a block. Elements are opened and closed for each segment. The `ruby` of furigana goes
/// outside the marks.
fn inline<'a>(s: &mut String, b: &'a Block, notes: &mut NoteList<'a>) {
    // Characters set side by side in one cell go outside the styles and inside the furigana
    let tcy = b.tcy_ranges();
    let segs = segments_cut(b, &tcy);
    for (i, seg) in segs.iter().enumerate() {
        // Adjacent furigana are put side by side in one ruby
        if seg.ruby_start && !i.checked_sub(1).is_some_and(|p| segs[p].ruby.is_some()) {
            s.push_str("<ruby>");
        }
        if tcy.iter().any(|r| r.start == seg.at) {
            s.push_str("<span class=\"tcy\">");
        }
        if !seg.is_blank() {
            // The number itself is a link, in superscript
            let kinds: Vec<_> = seg.kinds.iter().filter(|k| seg.note.is_none() || !matches!(k, MarkKind::Link(_) | MarkKind::Superscript)).collect();
            for k in &kinds {
                s.push_str(&open_tag(k));
            }
            if let Some(t) = seg.note {
                notes.texts.push(t);
                let n = notes.before + notes.texts.len();
                s.push_str(&format!(
                    "<sup><a epub:type=\"noteref\" role=\"doc-noteref\" href=\"#{NOTE_ID}{n}\" id=\"{REF_ID}{n}\">{n}</a></sup>"
                ));
            }
            match seg.math {
                _ if seg.note.is_some() => {}
                Some((latex, display)) => s.push_str(&crate::math::mathml(latex, display)),
                None => s.push_str(&escape(&seg.text)),
            }
            for k in kinds.iter().rev() {
                s.push_str(close_tag(k));
            }
        }
        let end = segs.get(i + 1).map_or(b.len(), |n| n.at);
        if tcy.iter().any(|r| r.end == end) {
            s.push_str("</span>");
        }
        if let Some(rt) = seg.ruby.filter(|_| seg.ruby_end) {
            s.push_str(&format!("<rt>{}</rt>", escape(rt)));
            if segs.get(i + 1).is_none_or(|n| n.ruby.is_none()) {
                s.push_str("</ruby>");
            }
        }
    }
}

/// What could not be handled on reading (reported to the user).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadNotes {
    /// Names of elements of which only the text inside was kept (no duplicates).
    pub flattened: Vec<String>,
    /// Names of elements that were skipped (tables, figures, math and so on).
    pub skipped: Vec<String>,
    /// What lies outside the text and would be lost on saving again (no duplicates; empty for files Lenpitsu
    /// wrote).
    pub package: Vec<PackagePart>,
    /// Part or all of the record by Lenpitsu (paper, protection, permission and so on) could not be read.
    pub settings_lost: bool,
    /// A picture paragraph that was read (the contents of the file are filled in by whoever reads the
    /// chapter).
    pub(crate) pictures: Vec<PictureRef>,
    /// The language of the document (the side that reads a chapter puts it in before reading, and empties it
    /// afterwards). If an element has another language, that is reported.
    pub(crate) language: String,
}

impl ReadNotes {
    pub(crate) fn lose(&mut self, p: PackagePart) {
        if !self.package.contains(&p) {
            self.package.push(p);
        }
    }
}

/// One picture found in a chapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PictureRef {
    pub block: BlockId,
    pub src: String,
    pub width: Option<Width>,
}

/// Specification of the picture width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Width {
    /// Ratio to the width of the text (in units of 0.1 %).
    Part(u16),
    /// CSS px.
    Px(u32),
}

impl Width {
    fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let num = |t: &str| t.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0);
        match s.strip_suffix('%') {
            Some(p) => num(p).map(|v| Self::Part((v * 10.0).round().min(1000.0) as u16)),
            None => num(s.strip_suffix("px").unwrap_or(s)).map(|v| Self::Px(v.round() as u32)),
        }
    }
}

/// Value of one item in `style`.
fn css_value(style: &str, name: &str) -> Option<String> {
    style.split(';').find_map(|d| {
        let (k, v) = d.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_string())
    })
}

/// Page breaks before and after, written directly on the element.
fn page_breaks(e: &BytesStart) -> (bool, bool) {
    let style = attr(e, "style").unwrap_or_default();
    let on = |side: &str| {
        let value = css_value(&style, &format!("break-{side}")).or_else(|| css_value(&style, &format!("page-break-{side}")));
        value.is_some_and(|v| {
            is_page(&v.trim_end_matches("!important").trim().to_ascii_lowercase())
        })
    };
    (on("before") || attr(e, "class").is_some_and(|c| c.split_whitespace().any(|c| c == BREAK)), on("after"))
}

/// The style name in `class` (without the page break mark).
fn style_class(e: &BytesStart) -> Option<String> {
    let c = attr(e, "class")?;
    if !c.contains(BREAK) {
        return Some(c);
    }
    let c: Vec<&str> = c.split_whitespace().filter(|c| *c != BREAK).collect();
    (!c.is_empty()).then(|| c.join(" "))
}

/// The open `figure`.
struct Figure {
    id: Option<String>,
    class: Option<String>,
    style: String,
}

/// Reads one `img`. A picture in the middle of a line of text, or inside a heading, list or table, cannot be
/// placed, so it is reported and skipped.
#[allow(clippy::too_many_arguments)]
fn picture(
    e: &BytesStart,
    figure: &mut Option<Figure>,
    cur: &mut Option<Building>,
    in_table: bool,
    out: &mut Vec<Block>,
    ids: &mut IdGen,
    taken: &mut HashSet<BlockId>,
    notes: &mut ReadNotes,
) {
    let alone = cur.as_ref().is_none_or(|b| b.kind == BlockKind::Paragraph && b.text.trim().is_empty());
    let src = attr(e, "src").filter(|s| !s.is_empty() && !s.starts_with("data:"));
    let Some(src) = src.filter(|_| alone && !in_table) else {
        push_unique(&mut notes.skipped, "img");
        return;
    };
    let style = attr(e, "style").unwrap_or_default();
    let outer = figure.as_ref().map(|f| f.style.clone()).unwrap_or_default();
    // Floats are not supported
    if [&style, &outer].iter().any(|s| css_value(s, "float").is_some_and(|v| v != "none")) {
        push_unique(&mut notes.skipped, "img");
    }
    let width = css_value(&style, "width").or_else(|| attr(e, "width")).or_else(|| css_value(&outer, "width")).and_then(|w| Width::parse(&w));
    let (mut id, mut class) = figure.as_mut().map(|f| (f.id.take(), f.class.clone())).unwrap_or_default();
    if let Some(b) = cur.as_mut() {
        if b.open.iter().any(|o| matches!(o.0, Some(MarkKind::Link(_)))) {
            push_unique(&mut notes.flattened, "a");
        }
        b.after_picture = true;
        id = id.or_else(|| b.id.take());
        class = class.or_else(|| b.class.clone());
    }
    let id = id.or_else(|| attr(e, "id")).and_then(BlockId::new).filter(|i| !taken.contains(i));
    let id = id.unwrap_or_else(|| ids.next(BlockKind::Picture, |i| taken.contains(i)));
    taken.insert(id.clone());
    notes.pictures.push(PictureRef { block: id.clone(), src: src.clone(), width });
    let mut p = Picture::new(ImageData::new(src, "", Vec::new(), None), 600);
    p.alt = Picture::clean_alt(&attr(e, "alt").unwrap_or_default());
    p.decorative = p.alt.is_empty() && matches!(attr(e, "role").as_deref(), Some("presentation" | "none"));
    if p.decorative {
        p.alt = Picture::clean_alt(&attr(e, "data-alt").unwrap_or_default());
    }
    let attrs = BlockAttrs { style: class.filter(|c| !c.is_empty()), ..BlockAttrs::picture(p) };
    out.push(Block::new(id, attrs, ""));
}

/// Reads the element of the table of contents (not its contents).
fn toc_block(e: &BytesStart, ids: &mut IdGen, taken: &mut HashSet<BlockId>) -> Block {
    let depth = attr(e, "data-depth").and_then(|d| d.trim().parse().ok()).filter(|d| (1..=3).contains(d)).unwrap_or(3);
    let kind = BlockKind::Toc(Toc { depth, title: attr(e, "data-title").as_deref() != Some("no") });
    let id = attr(e, "id").and_then(BlockId::new).filter(|i| !taken.contains(i));
    let id = id.unwrap_or_else(|| ids.next(kind, |i| taken.contains(i)));
    taken.insert(id.clone());
    Block::new(id, BlockAttrs::new(kind), "")
}

/// The parts of an EPUB that Lenpitsu does not write back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PackagePart {
    /// Settings of the look (CSS, and colors and positions written directly on elements), and fonts inside
    /// the file.
    Style,
    /// Images such as the cover, audio and video.
    Media,
    /// Information such as publisher, date and series.
    Metadata,
    /// Vertical writing.
    Vertical,
    /// Chapters that are not XHTML.
    Chapters,
    /// Links between chapters.
    Links,
    /// Pages and files that are not in the reading order.
    Files,
    /// Other versions (renditions), and the layout of fixed pages.
    Rendition,
    /// A table of contents that changes when it is made again from the headings.
    Toc,
    /// Detailed settings on elements (the language of a part, the first number of a list, descriptions,
    /// `epub:type` and so on).
    Details,
    /// Made by a newer Lenpitsu (it may contain things this version cannot read).
    Newer,
}

/// The table being read.
struct TableRead {
    number: u32,
    /// Number of its first cell in the output.
    start: usize,
    /// The current row (`None` if there has been no `tr` yet).
    row: Option<u16>,
    /// How many more rows the cells continuing from the row above take up (per column).
    below: Vec<u16>,
    /// Columns already placed in the current row.
    used: Vec<bool>,
    /// The open cell (position, `id`, `class`, number of paragraphs in the output).
    cell: Option<(Cell, Option<String>, Option<String>, usize)>,
    in_head: bool,
}

impl TableRead {
    fn new(out: &[Block]) -> Self {
        let number = out.iter().filter_map(|b| b.kind().cell()).map(|c| c.table + 1).max().unwrap_or(1);
        Self { number, start: out.len(), row: None, below: Vec::new(), used: Vec::new(), cell: None, in_head: false }
    }

    fn next_row(&mut self) {
        self.row = Some(self.row.map_or(0, |r| r.saturating_add(1)));
        self.used = self.below.iter().map(|n| *n > 0).collect();
        for n in &mut self.below {
            *n = n.saturating_sub(1);
        }
    }

    /// Places a cell in the next free column.
    fn place(&mut self, header: bool, cols: u16, rows: u16) -> Cell {
        if self.row.is_none() {
            self.next_row();
        }
        let col = self.used.iter().position(|u| !u).unwrap_or(self.used.len());
        // If a cell continuing from above is within the columns to be taken, only up to just before it
        let free = self.used[col..].iter().position(|u| *u).unwrap_or(usize::MAX);
        let cols = usize::from(cols.clamp(1, MAX_SPAN)).min(free);
        let end = col + cols;
        if self.used.len() < end {
            self.used.resize(end, false);
            self.below.resize(end, 0);
        }
        self.used[col..end].fill(true);
        self.below[col..end].fill(rows.max(1) - 1);
        let mut c = Cell::new(self.number, self.row.unwrap_or(0), col as u16, header);
        (c.cols, c.rows) = (cols as u16, rows.max(1));
        c
    }

    /// End of the table. Shrinks merges that stick out of the rows, fills missing squares with empty cells,
    /// and puts them in the order row, then column.
    fn close(self, out: &mut Vec<Block>, ids: &mut IdGen, taken: &mut HashSet<BlockId>) {
        let mut blocks = out.split_off(self.start);
        let rows = self.row.map_or(0, |r| usize::from(r) + 1);
        let cols = self.below.len();
        let fill = rows * cols <= MAX_FILL;
        let mut used = vec![false; if fill { rows * cols } else { 0 }];
        for b in &mut blocks {
            let BlockKind::Cell(c) = &mut b.attrs.kind else { continue };
            c.rows = c.rows.min((rows - usize::from(c.row)) as u16);
            if fill {
                for r in c.row..c.row + c.rows {
                    let at = usize::from(r) * cols + usize::from(c.col);
                    used[at..at + usize::from(c.cols)].fill(true);
                }
            }
        }
        for i in (0..used.len()).filter(|i| !used[*i]) {
            let kind = BlockKind::Cell(Cell::new(self.number, (i / cols) as u16, (i % cols) as u16, false));
            let id = ids.next(kind, |id| taken.contains(id));
            taken.insert(id.clone());
            blocks.push(Block::new(id, BlockAttrs::new(kind), ""));
        }
        blocks.sort_by_key(|b| b.kind().cell().map(|c| (c.row, c.col)));
        out.append(&mut blocks);
    }
}

/// Upper limit on merged columns (the same as the HTML rule), and on the size of a table filled with empty
/// cells.
const MAX_SPAN: u16 = 1000;
const MAX_FILL: usize = 200_000;

struct Building {
    id: Option<String>,
    class: Option<String>,
    kind: BlockKind,
    text: String,
    marks: Vec<Mark>,
    /// Open marks (kind, start).
    open: Vec<(Option<MarkKind>, usize)>,
    /// In the open `ruby`, the start of the base characters without a reading yet.
    ruby: Option<usize>,
    /// The ranges of `rb` without a reading yet.
    rb: std::collections::VecDeque<std::ops::Range<usize>>,
    /// Whether the trailing space came from a line break (indentation by formatting).
    soft_end: bool,
    /// A footnote that was inside `ruby` (placed after the `ruby`).
    notes: Vec<MarkKind>,
    /// A picture in this paragraph was output as the preceding paragraph (without text, this paragraph is not
    /// made).
    after_picture: bool,
}

/// An element of which only the text inside is taken (its other contents are skipped).
struct Capture {
    /// For math, whether it is display math. `None` for a furigana reading.
    math: Option<bool>,
    text: String,
    /// Depth of the element whose text is being taken (counted by the skip depth).
    at: Option<usize>,
}

/// One footnote in a chapter.
struct NoteText {
    text: String,
    /// The `id` on the number (the destination of the link back).
    from: Vec<String>,
    /// Besides the text, there is something that cannot be placed (formatting, pictures, a second paragraph
    /// and so on).
    lossy: bool,
    used: bool,
}

/// Reports the settings written directly on an element that are not read.
fn lost_attrs(e: &BytesStart, name: &str, in_table: bool, exact: bool, notes: &mut ReadNotes) {
    let cell = matches!(name, "td" | "th");
    for a in e.attributes().flatten().filter(|a| a.key.as_namespace_binding().is_none()) {
        let key = a.key.local_name().as_ref().to_string();
        let value = attr(e, &key).unwrap_or_default();
        match key.as_str() {
            "id" | "class" => {}
            // The place where it is used is looked at instead
            "prefix" | "version" if name == "html" => {}
            "lang" => {
                let l = value.trim();
                if !l.is_empty() && !notes.language.is_empty() && !l.eq_ignore_ascii_case(&notes.language) {
                    notes.lose(PackagePart::Details);
                }
            }
            "href" if name == "a" => {}
            "src" | "alt" | "width" if name == "img" => {}
            "data-alt" if name == "img" && exact => {}
            "role" if name == "img" && matches!(value.as_str(), "presentation" | "none") => {}
            "colspan" | "rowspan" if cell => {}
            "style" => lost_styles(&value, name, in_table, exact, notes),
            "align" | "valign" | "bgcolor" | "color" | "face" | "size" | "border" | "width" | "height" | "background" | "text" | "cellpadding"
            | "cellspacing" | "rules" | "frame" | "hspace" | "vspace" => notes.lose(PackagePart::Style),
            k if k.starts_with("on") => push_unique(&mut notes.skipped, "script"),
            _ => notes.lose(PackagePart::Details),
        }
    }
}

/// Of the `style` of an element, only page breaks, the typeface and the width of pictures are read.
fn lost_styles(style: &str, name: &str, in_table: bool, exact: bool, notes: &mut ReadNotes) {
    for (k, v) in style.split(';').filter_map(|d| d.split_once(':')) {
        let v = v.trim().trim_end_matches("!important").trim().to_ascii_lowercase();
        let kept = match k.trim().to_ascii_lowercase().as_str() {
            "break-before" | "break-after" | "page-break-before" | "page-break-after" => v == "auto" || (!in_table && is_page(&v)),
            "font-family" => name == "span" && first_family(style).is_some(),
            "width" => matches!(name, "img" | "figure") && (v == "auto" || Width::parse(&v).is_some()),
            "float" => v == "none",
            // Columns of numbers are aligned to the right again each time they are written
            "text-align" => exact && matches!(name, "td" | "th") && v == "right",
            "writing-mode" | "-epub-writing-mode" | "-webkit-writing-mode" => {
                if v.starts_with("vertical") {
                    notes.lose(PackagePart::Vertical);
                }
                v == "horizontal-tb"
            }
            _ => false,
        };
        if !kept {
            notes.lose(PackagePart::Style);
        }
    }
}

/// The values that start a new page.
fn is_page(v: &str) -> bool {
    ["page", "always", "left", "right", "recto", "verso"].contains(&v)
}

/// The names of the entries in the table of contents of other software (`nav.xhtml` or `toc.ncx`). `None` if
/// it also has other lists (pages or landmarks).
pub(crate) fn toc_labels(xml: &str) -> Option<Vec<String>> {
    let mut r = Reader::from_str(xml);
    let mut out: Vec<String> = Vec::new();
    // The depth inside the table of contents being read, and whether inside the element of a name
    let (mut depth, mut inside) = (0usize, false);
    let label = |n: &str| matches!(n, "a" | "span" | "text");
    loop {
        match r.read_event().ok()? {
            Event::Eof => return Some(out),
            Event::Start(e) => {
                let n = local(&e);
                match n.as_str() {
                    "nav" if !has_type(&e, &["toc", "doc-toc"]) => return None,
                    "pageList" | "navList" => return None,
                    _ if depth > 0 => {
                        depth += 1;
                        if label(&n) && !inside {
                            inside = true;
                            out.push(String::new());
                        }
                    }
                    "nav" | "navMap" => depth = 1,
                    _ => {}
                }
            }
            Event::End(e) if depth > 0 => {
                depth -= 1;
                inside &= !matches!(e.local_name().as_ref(), "a" | "text" | "li" | "navLabel");
            }
            Event::Text(t) if inside => out.last_mut()?.push_str(&t.xml10_content()),
            Event::CData(t) if inside => out.last_mut()?.push_str(&t.into_inner()),
            Event::GeneralRef(g) if inside => out.last_mut()?.push_str(&entity(g).0?),
            _ => {}
        }
    }
}

/// Whether `epub:type` or `role` has any of `names`.
fn has_type(e: &BytesStart, names: &[&str]) -> bool {
    let has = |a: &str| attr(e, a).is_some_and(|v| v.split_whitespace().any(|w| names.contains(&w)));
    has("type") || has("role")
}

/// The `id` of the text, if this is a footnote number.
fn note_target(e: &BytesStart) -> Option<String> {
    let href = attr(e, "href")?;
    let id = href.strip_prefix('#').filter(|id| !id.is_empty())?;
    has_type(e, &["noteref", "doc-noteref"]).then(|| id.to_string())
}

/// The character of an entity reference. `None` if unknown. The second value is its name.
fn entity(g: quick_xml::events::BytesRef) -> (Option<String>, String) {
    let char_ref = g.resolve_char_ref();
    let name = g.into_inner().to_string();
    let known = match char_ref {
        Ok(Some(c)) => Some(c.to_string()),
        // The 5 of XML, and the named entities of XHTML (&nbsp;, &mdash; and so on)
        _ => quick_xml::escape::resolve_xml_entity(&name)
            .or_else(|| quick_xml::escape::resolve_html5_entity(&name))
            .map(String::from),
    };
    (known, name)
}

/// First collects the footnote texts that numbers point to.
fn note_texts(xhtml: &str) -> HashMap<String, NoteText> {
    let mut notes: HashMap<String, NoteText> = HashMap::new();
    if !xhtml.contains("noteref") {
        return notes;
    }
    let mut r = Reader::from_str(xhtml);
    while let Ok(ev) = r.read_event() {
        match ev {
            Event::Eof => break,
            Event::Start(e) if local(&e) == "a" => {
                if let Some(id) = note_target(&e) {
                    let n = notes.entry(id).or_insert(NoteText { text: String::new(), from: Vec::new(), lossy: false, used: false });
                    n.from.extend(attr(&e, "id"));
                }
            }
            _ => {}
        }
    }
    // The texts are read in the second pass. `open` is the footnote being read and the depth within it
    let mut r = Reader::from_str(xhtml);
    let mut open: Option<(String, usize)> = None;
    let mut skip = 0usize;
    let mut found: HashSet<String> = HashSet::new();
    let mut paragraphs = 0;
    while let Ok(ev) = r.read_event() {
        match ev {
            Event::Eof => break,
            Event::Start(e) => {
                let Some((id, depth)) = &mut open else {
                    if let Some(id) = attr(&e, "id").filter(|id| notes.contains_key(id) && local(&e) != "a" && !found.contains(id)) {
                        found.insert(id.clone());
                        paragraphs = usize::from(local(&e) == "p");
                        open = Some((id, 0));
                    }
                    continue;
                };
                *depth += 1;
                if skip > 0 {
                    skip += 1;
                    continue;
                }
                let n = notes.get_mut(id).expect("上で確かめた");
                match local(&e).as_str() {
                    "p" | "div" => {
                        paragraphs += usize::from(local(&e) == "p");
                        n.lossy |= paragraphs > 1;
                        n.text.push(' ');
                    }
                    "a" if has_type(&e, &["backlink", "doc-backlink"])
                        || attr(&e, "href").and_then(|h| h.strip_prefix('#').map(String::from)).is_some_and(|h| n.from.contains(&h)) =>
                    {
                        skip = 1;
                    }
                    "span" if attr(&e, "style").is_none() => {}
                    "math" | "svg" | "rt" | "rp" | "script" | "style" => {
                        n.lossy = true;
                        skip = 1;
                    }
                    _ => n.lossy = true,
                }
            }
            Event::End(_) => {
                skip = skip.saturating_sub(1);
                match &mut open {
                    Some((_, 0)) => open = None,
                    Some((_, d)) => *d -= 1,
                    None => {}
                }
            }
            Event::Empty(e) => {
                if let Some(n) = open.as_ref().filter(|_| skip == 0).and_then(|o| notes.get_mut(&o.0)) {
                    n.text.push(' ');
                    n.lossy |= local(&e) != "br";
                }
            }
            Event::Text(t) => {
                if let Some(n) = open.as_ref().filter(|_| skip == 0).and_then(|o| notes.get_mut(&o.0)) {
                    n.text.push_str(&t.xml10_content());
                }
            }
            Event::CData(t) => {
                if let Some(n) = open.as_ref().filter(|_| skip == 0).and_then(|o| notes.get_mut(&o.0)) {
                    n.text.push_str(&t.into_inner());
                }
            }
            Event::GeneralRef(g) => {
                if let Some(n) = open.as_ref().filter(|_| skip == 0).and_then(|o| notes.get_mut(&o.0)) {
                    let (known, name) = entity(g);
                    n.text.push_str(&known.unwrap_or_else(|| format!("&{name};")));
                }
            }
            _ => {}
        }
    }
    // One without a text is read as an ordinary link
    notes.retain(|_, n| {
        let one = MarkKind::footnote(&n.text);
        let MarkKind::Footnote(t) = one else { return false };
        n.text = t;
        !n.text.is_empty()
    });
    notes
}

/// Reads the XHTML of a chapter and adds blocks to `out`.
/// `exact` is for files Lenpitsu wrote. Spaces at the start and end of paragraphs are then kept as part of
/// the text.
pub fn read_chapter(xhtml: &str, out: &mut Vec<Block>, ids: &mut IdGen, notes: &mut ReadNotes, exact: bool) -> Result<(), String> {
    let mut r = Reader::from_str(xhtml);
    r.config_mut().trim_text(false);
    // Nesting of lists (whether numbered)
    let mut lists: Vec<bool> = Vec::new();
    let mut cur: Option<Building> = None;
    let mut taken: HashSet<BlockId> = out.iter().map(|b| b.id.clone()).collect();
    let mut table: Option<TableRead> = None;
    // Depth of tables within a table (their text becomes paragraphs of the outer cell)
    let mut nested = 0usize;
    // Depth of the element being skipped
    let mut skip = 0usize;
    let mut capture: Option<Capture> = None;
    let mut in_body = false;
    let mut figure: Option<Figure> = None;
    // Blocks with a page break before them (numbers in `out`), and whether the page breaks after the open
    // elements
    let mut footnotes = note_texts(xhtml);
    let mut breaks: Vec<usize> = Vec::new();
    let mut after: Vec<bool> = Vec::new();
    let mut end: Option<Event> = None;
    loop {
        let ev = match end.take() {
            Some(e) => e,
            None => r.read_event().map_err(|e| pw_i18n::t!("export-xhtml-unreadable", error = e.to_string()))?,
        };
        // An element without contents is divided into a start and an end, and read in the same way (line
        // breaks and others that place a character are read below)
        let ev = match ev {
            Event::Empty(e) if !matches!(local(&e).as_str(), "br" | "hr" | "col" | "math" | "wbr") => {
                end = Some(Event::End(e.to_end().into_owned()));
                Event::Start(e)
            }
            ev => ev,
        };
        match ev {
            Event::Eof => break,
            Event::Start(e) => {
                let name = local(&e);
                if skip > 0 {
                    skip += 1;
                    if let Some(c) = capture.as_mut().filter(|c| c.math.is_some())
                        && name == "annotation"
                        && attr(&e, "encoding").as_deref() == Some(crate::math::TEX)
                    {
                        c.at = Some(skip);
                        c.text.clear();
                    }
                    continue;
                }
                if name == "body" {
                    in_body = true;
                    lost_attrs(&e, &name, false, exact, notes);
                    continue;
                }
                if !in_body {
                    match name.as_str() {
                        "style" | "script" => push_unique(&mut notes.skipped, &name),
                        "html" => lost_attrs(&e, &name, false, exact, notes),
                        _ => {}
                    }
                    if name == "style" && ["vertical-rl", "vertical-lr"].iter().any(|v| xhtml.contains(v)) {
                        notes.lose(PackagePart::Vertical);
                    }
                    continue;
                }
                // The text of a footnote is read where its number is
                if name != "a" && attr(&e, "id").is_some_and(|id| footnotes.contains_key(&id)) {
                    skip = 1;
                    continue;
                }
                if name == "a"
                    && let Some(n) = note_target(&e).and_then(|id| footnotes.get_mut(&id))
                {
                    skip = 1;
                    n.used = true;
                    let b = match &mut cur {
                        Some(b) => b,
                        None => cur.insert(cell_paragraph(&mut table).unwrap_or_else(|| Building::new(None, None, BlockKind::Paragraph))),
                    };
                    b.notes.push(MarkKind::footnote(&n.text));
                    if b.ruby.is_none() {
                        b.put_notes();
                    }
                    continue;
                }
                let own_toc = name == "nav" && attr(&e, "class").is_some_and(|c| c.split_whitespace().any(|c| c == TOC));
                if name != "math" && !own_toc {
                    lost_attrs(&e, &name, table.is_some(), exact, notes);
                }
                let page = if table.is_some() { (false, false) } else { page_breaks(&e) };
                after.push(page.1);
                match name.as_str() {
                    // A paragraph in a list item becomes the text of the item. From the 2nd on, it is
                    // appended
                    "p" if cur.as_ref().is_some_and(|b| matches!(b.kind, BlockKind::ListItem { .. })) => {
                        let b = cur.as_mut().expect("確かめた");
                        if b.text.trim().is_empty() {
                            b.id = b.id.take().or_else(|| attr(&e, "id"));
                            b.class = b.class.take().or_else(|| style_class(&e));
                        } else {
                            push_unique(&mut notes.flattened, "p");
                            push_text(b, "\n");
                        }
                    }
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "li" => {
                        // Spaces before paragraphs in a cell (such as &nbsp;) do not become a paragraph
                        if let Some(c) = table.as_mut().and_then(|t| t.cell.as_mut())
                            && let Some(b) = cur.take_if(|b| b.text.trim().is_empty() && b.marks.is_empty() && b.open.is_empty() && b.notes.is_empty() && !b.after_picture)
                            && c.3 == out.len()
                        {
                            (c.1, c.2) = (b.id, b.class);
                        }
                        finish(&mut cur, out, ids, &mut taken, exact);
                        let cell = table.as_ref().and_then(|t| t.cell.as_ref()).map(|c| c.0);
                        // A heading in a list becomes a heading outside the list
                        if (cell.is_some() && name != "p") || (!lists.is_empty() && name.starts_with('h')) {
                            push_unique(&mut notes.flattened, &name);
                        }
                        let kind = match name.as_str() {
                            _ if cell.is_some() => BlockKind::Cell(cell.expect("確かめた")),
                            "p" => BlockKind::Paragraph,
                            "li" => BlockKind::ListItem {
                                ordered: lists.last().copied().unwrap_or(false),
                                depth: lists.len().saturating_sub(1).min(8) as u8,
                            },
                            h => BlockKind::Heading(h[1..].parse().unwrap_or(1)),
                        };
                        let class = style_class(&e);
                        if class.as_deref() == Some("pw-wrap") {
                            continue;
                        }
                        cur = Some(Building::new(attr(&e, "id"), class, kind));
                    }
                    "ul" | "ol" => {
                        finish(&mut cur, out, ids, &mut taken, exact);
                        // Items go down to 9 levels
                        if lists.len() > 8 {
                            push_unique(&mut notes.flattened, &name);
                        }
                        lists.push(name == "ol");
                    }
                    "table" if table.is_some() => {
                        push_unique(&mut notes.flattened, "table");
                        nested += 1;
                    }
                    "table" => {
                        finish(&mut cur, out, ids, &mut taken, exact);
                        if !lists.is_empty() {
                            push_unique(&mut notes.flattened, "table");
                        }
                        table = Some(TableRead::new(out));
                    }
                    "thead" | "tbody" | "tfoot" | "colgroup" | "caption" | "tr" if nested > 0 => {}
                    "thead" | "tbody" | "tfoot" | "colgroup" | "caption" | "tr" if table.is_some() => {
                        finish(&mut cur, out, ids, &mut taken, exact);
                        let t = table.as_mut().expect("確かめた");
                        match name.as_str() {
                            "tr" => t.next_row(),
                            "caption" => {
                                // A table caption becomes a paragraph before the table
                                push_unique(&mut notes.flattened, "caption");
                                cur = Some(Building::new(attr(&e, "id"), None, BlockKind::Paragraph));
                            }
                            _ => {
                                t.in_head = name == "thead";
                                // A row that appears at the bottom even if it was written first. Put in the
                                // order in which they were written
                                if name == "tfoot" {
                                    push_unique(&mut notes.flattened, "tfoot");
                                }
                            }
                        }
                    }
                    "td" | "th" if table.is_some() => {
                        finish(&mut cur, out, ids, &mut taken, exact);
                        let t = table.as_mut().expect("確かめた");
                        if nested == 0 {
                            let span = |k| attr(&e, k).and_then(|v| v.trim().parse::<u16>().ok()).unwrap_or(1);
                            let c = t.place(name == "th" || t.in_head, span("colspan"), span("rowspan"));
                            t.cell = Some((c, attr(&e, "id"), attr(&e, "class"), out.len()));
                        }
                    }
                    "math" => {
                        skip = 1;
                        capture = Some(Capture { math: Some(attr(&e, "display").as_deref() == Some("block")), text: String::new(), at: None });
                    }
                    "rt" => {
                        skip = 1;
                        capture = Some(Capture { math: None, text: String::new(), at: Some(1) });
                    }
                    "rp" => skip = 1,
                    "img" => {
                        let (in_table, at) = (table.is_some(), out.len());
                        picture(&e, &mut figure, &mut cur, in_table, out, ids, &mut taken, notes);
                        // Page breaks set directly on a picture (for a picture that could not be placed, they
                        // go before the next paragraph)
                        if page.0 {
                            breaks.push(at);
                        }
                        if page.1 {
                            breaks.push(out.len());
                        }
                        skip = 1;
                    }
                    "figure" if table.is_none() => {
                        finish(&mut cur, out, ids, &mut taken, exact);
                        figure = Some(Figure { id: attr(&e, "id"), class: style_class(&e), style: attr(&e, "style").unwrap_or_default() });
                    }
                    "figcaption" if table.is_none() => {
                        // A figure caption becomes a paragraph after (or before) the picture
                        finish(&mut cur, out, ids, &mut taken, exact);
                        push_unique(&mut notes.flattened, "figcaption");
                        cur = Some(Building::new(attr(&e, "id"), None, BlockKind::Paragraph));
                    }
                    // The contents are made again from the headings, so they are not read. A second one, or
                    // one in a table or a list, cannot be held either
                    "nav" if own_toc => {
                        skip = 1;
                        if table.is_none() && lists.is_empty() && !out.iter().any(|b| b.kind().toc().is_some()) {
                            finish(&mut cur, out, ids, &mut taken, exact);
                            out.push(toc_block(&e, ids, &mut taken));
                            if page.0 {
                                breaks.push(out.len() - 1);
                            }
                        } else {
                            push_unique(&mut notes.skipped, &name);
                        }
                    }
                    "figure" | "svg" | "script" | "style" | "aside" | "hr" => {
                        push_unique(&mut notes.skipped, &name);
                        skip = 1;
                    }
                    _ => {
                        if name == "br" && let Some(b) = &mut cur {
                            b.push(' ');
                        }
                        // Text written directly before a box is not joined with the text in it
                        if (is_container(&name) || is_block(&name)) && let Some(b) = cur.as_mut().filter(|b| b.open.is_empty() && !b.text.trim().is_empty()) {
                            if matches!(b.kind, BlockKind::Paragraph | BlockKind::Cell(_)) {
                                finish(&mut cur, out, ids, &mut taken, exact);
                            } else {
                                push_text(b, "\n");
                            }
                        }
                        // Marks written directly in a cell
                        if cur.is_none() && !is_container(&name) && !is_block(&name) {
                            cur = cell_paragraph(&mut table);
                        }
                        if let Some(b) = &mut cur {
                            let kind = match name.as_str() {
                                "strong" | "b" => Some(MarkKind::Bold),
                                "em" | "i" => Some(MarkKind::Italic),
                                "u" => Some(MarkKind::Underline),
                                "s" | "del" | "strike" => Some(MarkKind::Strike),
                                "sup" => Some(MarkKind::Superscript),
                                "sub" => Some(MarkKind::Subscript),
                                "a" => attr(&e, "href").map(MarkKind::Link),
                                "span" if attr(&e, "class").is_some_and(|c| c.split_whitespace().any(|c| c == "tcy")) => Some(MarkKind::tcy()),
                                "span" => attr(&e, "style").and_then(|s| first_family(&s)).map(MarkKind::Font),
                                "ruby" => {
                                    b.ruby = Some(text::grapheme_len(&b.text));
                                    b.rb.clear();
                                    None
                                }
                                "rb" => None,
                                other => {
                                    push_unique(&mut notes.flattened, other);
                                    None
                                }
                            };
                            let at = text::grapheme_len(&b.text);
                            b.open.push((kind, at));
                        } else if !is_container(&name) {
                            push_unique(&mut notes.flattened, &name);
                        }
                    }
                }
                if skip > 0 {
                    // The ends of elements whose contents are skipped are not counted
                    after.pop();
                } else if page.0 && cur.as_ref().is_none_or(|b| b.text.is_empty()) {
                    breaks.push(out.len());
                }
            }
            Event::End(e) => {
                let name = e.local_name().as_ref().to_string();
                if skip > 0 {
                    skip -= 1;
                    if let Some(c) = &mut capture
                        && c.math.is_some()
                        && c.at.is_some_and(|d| skip < d)
                    {
                        c.at = None;
                    }
                    if skip == 0
                        && let Some(c) = capture.take()
                    {
                        match c.math {
                            Some(_) if c.text.trim().is_empty() => push_unique(&mut notes.skipped, "math"),
                            Some(display) => {
                                let alone = cur.is_none();
                                if alone {
                                    cur = cell_paragraph(&mut table).or_else(|| Some(Building::new(None, None, BlockKind::Paragraph)));
                                }
                                let b = cur.as_mut().expect("上で作った");
                                let at = text::grapheme_len(&b.text);
                                b.push(OBJECT);
                                b.marks.push(Mark::new(MarkKind::math(&c.text, display), at..at + 1));
                                if alone && table.is_none() {
                                    finish(&mut cur, out, ids, &mut taken, exact);
                                }
                            }
                            None => {
                                let rt = MarkKind::one_line(&c.text);
                                let rt = rt.as_str();
                                match &mut cur {
                                    // A reading without base characters becomes characters of the text
                                    Some(b) => {
                                        if !b.reading(rt) {
                                            b.push_str(rt);
                                            push_unique(&mut notes.flattened, "rt");
                                        }
                                    }
                                    None if !rt.is_empty() => push_unique(&mut notes.skipped, "rt"),
                                    None => {}
                                }
                            }
                        }
                    }
                    continue;
                }
                let page = after.pop().unwrap_or(false);
                match name.as_str() {
                    // The end of a paragraph in an item does not close the item
                    "p" if cur.as_ref().is_some_and(|b| matches!(b.kind, BlockKind::ListItem { .. })) => {}
                    n if (is_container(n) || is_block(n)) && cur.as_ref().is_some_and(|b| b.open.is_empty()) => finish(&mut cur, out, ids, &mut taken, exact),
                    "figure" | "figcaption" if table.is_none() => {
                        finish(&mut cur, out, ids, &mut taken, exact);
                        if name == "figure" {
                            figure = None;
                        }
                    }
                    "body" => {
                        finish(&mut cur, out, ids, &mut taken, exact);
                        in_body = false;
                    }
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "li" => finish(&mut cur, out, ids, &mut taken, exact),
                    "table" | "td" | "th" | "tr" if nested > 0 => {
                        finish(&mut cur, out, ids, &mut taken, exact);
                        if name == "table" {
                            nested -= 1;
                        }
                    }
                    "td" | "th" if table.is_some() => {
                        finish(&mut cur, out, ids, &mut taken, exact);
                        let t = table.as_mut().expect("確かめた");
                        // Put one paragraph in an empty cell too
                        if t.cell.as_ref().is_some_and(|c| c.3 == out.len()) {
                            cur = cell_paragraph(&mut table);
                            finish(&mut cur, out, ids, &mut taken, exact);
                        }
                        if let Some(t) = &mut table {
                            t.cell = None;
                        }
                    }
                    "caption" if table.is_some() => {
                        finish(&mut cur, out, ids, &mut taken, exact);
                        if let Some(t) = &mut table
                            && t.row.is_none()
                        {
                            t.start = out.len();
                        }
                    }
                    "table" => {
                        finish(&mut cur, out, ids, &mut taken, exact);
                        if let Some(t) = table.take() {
                            t.close(out, ids, &mut taken);
                        }
                    }
                    "thead" | "tbody" | "tfoot" | "colgroup" | "tr" if table.is_some() => {
                        if let Some(t) = &mut table
                            && name == "thead"
                        {
                            t.in_head = false;
                        }
                    }
                    "ul" | "ol" => {
                        finish(&mut cur, out, ids, &mut taken, exact);
                        lists.pop();
                    }
                    _ => {
                        if let Some(b) = &mut cur
                            && let Some((kind, start)) = b.open.pop()
                            && let Some(kind) = kind
                        {
                            let end = text::grapheme_len(&b.text);
                            // A superscript that surrounds only the number is part of the footnote
                            let number = kind == MarkKind::Superscript
                                && (start..end).all(|i| b.marks.iter().any(|m| matches!(m.kind, MarkKind::Footnote(_)) && m.range.contains(&i)));
                            if end > start && !number {
                                b.mark(kind, start..end);
                            }
                        } else if let Some(b) = &mut cur {
                            match name.as_str() {
                                "ruby" => {
                                    b.ruby = None;
                                    b.put_notes();
                                }
                                "rb" => {
                                    let from = b.rb.back().map_or(b.ruby, |r| Some(r.end));
                                    let end = text::grapheme_len(&b.text);
                                    b.rb.extend(from.filter(|f| *f < end).map(|f| f..end));
                                }
                                _ => {}
                            }
                        }
                    }
                }
                if page && cur.is_none() && table.is_none() {
                    breaks.push(out.len());
                }
            }
            Event::Empty(e) => {
                let name = local(&e);
                if skip == 0 && in_body && name != "math" {
                    lost_attrs(&e, &name, table.is_some(), exact, notes);
                }
                // Do not read column widths (columns are always equal)
                if skip == 0 && name == "col" && (attr(&e, "width").is_some() || attr(&e, "style").is_some()) {
                    push_unique(&mut notes.flattened, "col");
                }
                if skip == 0 && in_body && matches!(name.as_str(), "br" | "wbr") {
                    if name == "br" && let Some(b) = &mut cur {
                        b.push(' ');
                    }
                    push_unique(&mut notes.flattened, &name);
                }
                if skip == 0 && in_body && table.is_none() && cur.is_none() && page_breaks(&e) != (false, false) {
                    breaks.push(out.len());
                }
                if skip == 0 && in_body && matches!(name.as_str(), "math" | "hr") {
                    push_unique(&mut notes.skipped, &name);
                }
            }
            Event::Text(t) => {
                if skip > 0 {
                    if let Some(c) = capture.as_mut().filter(|c| c.at.is_some()) {
                        c.text.push_str(&t.xml10_content());
                    }
                    continue;
                }
                // In cells Lenpitsu wrote, leading spaces are part of the text too (except line breaks from
                // formatting)
                let content = t.xml10_content();
                let in_cell = table.as_ref().is_some_and(|t| t.cell.as_ref().is_some_and(|c| c.3 == out.len()));
                let kept = exact && in_cell && !content.is_empty() && !content.contains(['\n', '\r']);
                if in_body && cur.is_none() && (kept || !content.trim().is_empty()) {
                    loose_text(&mut cur, &mut table, notes);
                }
                if let Some(b) = &mut cur {
                    push_text(b, &t.xml10_content());
                } else if in_body && !t.xml10_content().trim().is_empty() {
                    push_unique(&mut notes.skipped, "text");
                }
            }
            Event::GeneralRef(g) => {
                let (known, name) = entity(g);
                let value = known.unwrap_or_else(|| {
                    // Unknown entities are kept as written and reported
                    if skip == 0 {
                        push_unique(&mut notes.flattened, &format!("&{name};"));
                    }
                    format!("&{name};")
                });
                if skip > 0 {
                    if let Some(c) = capture.as_mut().filter(|c| c.at.is_some()) {
                        c.text.push_str(&value);
                    }
                    continue;
                }
                // Spaces between paragraphs (such as &nbsp;) do not become a paragraph
                if in_body && cur.is_none() {
                    if table.as_ref().is_some_and(|t| t.cell.is_some()) {
                        cur = cell_paragraph(&mut table);
                    } else if !value.trim().is_empty() {
                        loose_text(&mut cur, &mut table, notes);
                    }
                }
                if let Some(b) = &mut cur {
                    push_text(b, &value);
                } else if in_body && !value.trim().is_empty() {
                    push_unique(&mut notes.skipped, "text");
                }
            }
            Event::CData(t) => {
                let content = t.into_inner();
                if skip > 0 {
                    if let Some(c) = capture.as_mut().filter(|c| c.at.is_some()) {
                        c.text.push_str(&content);
                    }
                    continue;
                }
                if in_body && cur.is_none() && !content.trim().is_empty() {
                    loose_text(&mut cur, &mut table, notes);
                }
                if let Some(b) = &mut cur {
                    push_text(b, &content);
                } else if in_body && !content.trim().is_empty() {
                    push_unique(&mut notes.skipped, "text");
                }
            }
            _ => {}
        }
    }
    finish(&mut cur, out, ids, &mut taken, exact);
    // Footnotes that lost part of their text, or whose number had no place to go
    if footnotes.values().any(|n| n.lossy || !n.used) {
        push_unique(&mut notes.skipped, "aside");
    }
    for i in breaks {
        if let Some(b) = out.get_mut(i) {
            b.attrs.break_before = true;
        }
    }
    Ok(())
}

/// Adds text. A run of whitespace containing a line break becomes one space (so that the indentation of
/// formatted XHTML does not go into the text).
fn push_text(b: &mut Building, s: &str) {
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' || c == '\r' || (c.is_ascii_whitespace() && chars.peek().is_some_and(|n| *n == '\n' || *n == '\r')) {
            let mut nl = c == '\n' || c == '\r';
            while chars.peek().is_some_and(|n| n.is_ascii_whitespace()) {
                nl |= matches!(chars.next(), Some('\n' | '\r'));
            }
            if !nl {
                b.push(' ');
            } else if !b.text.is_empty() && !b.text.ends_with(' ') {
                b.push(' ');
                b.soft_end = true;
            }
        } else if c != OBJECT {
            // U+FFFC is used to mark the place of math and the like, so do not insert it as a character
            b.push(c);
        }
    }
}

impl Building {
    /// Applies a mark. A character has only one font, so fonts are not applied where an inner element
    /// specified one (which was closed earlier).
    fn mark(&mut self, kind: MarkKind, r: std::ops::Range<usize>) {
        let mut parts = vec![r.clone()];
        if matches!(kind, MarkKind::Font(_)) {
            for m in self.marks.iter().filter(|m| matches!(m.kind, MarkKind::Font(_)) && m.range.start >= r.start) {
                let cut = |p: std::ops::Range<usize>| [p.start..p.end.min(m.range.start), p.start.max(m.range.end)..p.end];
                parts = parts.into_iter().flat_map(cut).filter(|p| p.start < p.end).collect();
            }
        }
        self.marks.extend(parts.into_iter().map(|p| Mark::new(kind.clone(), p)));
    }

    fn new(id: Option<String>, class: Option<String>, kind: BlockKind) -> Self {
        Self {
            id,
            class,
            kind,
            text: String::new(),
            marks: Vec::new(),
            open: Vec::new(),
            ruby: None,
            rb: Default::default(),
            soft_end: false,
            after_picture: false,
            notes: Vec::new(),
        }
    }

    fn push(&mut self, c: char) {
        // If they are not removed here, the positions of the formatting and formulas after them shift
        if !pw_model::fits(c) {
            return;
        }
        self.text.push(c);
        self.soft_end = false;
    }

    fn push_str(&mut self, s: &str) {
        s.chars().filter(|c| *c != OBJECT).for_each(|c| self.push(c));
    }

    /// Places the waiting footnotes here.
    fn put_notes(&mut self) {
        for kind in std::mem::take(&mut self.notes) {
            let at = text::grapheme_len(&self.text);
            self.push(OBJECT);
            self.marks.push(Mark::new(kind, at..at + 1));
        }
    }

    /// A furigana reading. Applies to the preceding base characters without a reading yet. False if there are
    /// no base characters to apply it to.
    fn reading(&mut self, rt: &str) -> bool {
        let end = text::grapheme_len(&self.text);
        let Some(base) = self.rb.pop_front().or_else(|| self.ruby.map(|s| s..end)) else { return rt.is_empty() };
        self.ruby = Some(base.end);
        if rt.is_empty() || base.end <= base.start {
            return rt.is_empty();
        }
        self.marks.push(pw_model::ruby_mark(&self.marks, base, rt));
        true
    }
}

/// Starts a paragraph for text written directly in the open cell (the first paragraph takes over the `id` and
/// `class` of the cell).
fn cell_paragraph(table: &mut Option<TableRead>) -> Option<Building> {
    let (cell, id, class, _) = table.as_mut()?.cell.as_mut()?;
    Some(Building::new(id.take(), class.take(), BlockKind::Cell(*cell)))
}

/// Starts a paragraph for text written directly outside paragraphs and the like (in a table, there is no
/// place for it outside the cells).
fn loose_text(cur: &mut Option<Building>, table: &mut Option<TableRead>, notes: &mut ReadNotes) {
    *cur = cell_paragraph(table);
    if cur.is_none() && table.is_none() {
        push_unique(&mut notes.flattened, "text");
        *cur = Some(Building::new(None, None, BlockKind::Paragraph));
    }
}

/// Elements that only contain paragraphs and the like.
fn is_container(name: &str) -> bool {
    matches!(name, "section" | "div" | "article" | "main" | "header" | "footer" | "nav")
}

/// Elements that have no form to be placed in, but become a paragraph apart from the text around them.
fn is_block(name: &str) -> bool {
    matches!(name, "dl" | "dt" | "dd" | "blockquote" | "pre" | "address" | "details" | "summary" | "fieldset" | "legend" | "center" | "form" | "hgroup" | "menu")
}

fn finish(cur: &mut Option<Building>, out: &mut Vec<Block>, ids: &mut IdGen, taken: &mut HashSet<BlockId>, exact: bool) {
    let Some(mut b) = cur.take() else { return };
    // Remove spaces at the start and end that came from formatting (shifting the positions of marks too).
    // Full-width spaces are indents, so they stay. In files Lenpitsu wrote, everything except spaces from
    // line breaks is part of the text
    if b.soft_end {
        b.text.pop();
    }
    let blank = |c: char| !exact && c.is_ascii_whitespace();
    let lead = b.text.len() - b.text.trim_start_matches(blank).len();
    let lead_g = text::grapheme_len(&b.text) - text::grapheme_len(&b.text[lead..]);
    let txt = b.text.trim_matches(blank).to_string();
    if b.after_picture && txt.trim().is_empty() {
        return;
    }
    let n = text::grapheme_len(&txt);
    let marks: Vec<Mark> = b
        .marks
        .drain(..)
        .filter_map(|m| {
            let s = m.range.start.saturating_sub(lead_g).min(n);
            let e = m.range.end.saturating_sub(lead_g).min(n);
            (e > s).then(|| Mark::new(m.kind, s..e))
        })
        .collect();
    let id = b
        .id
        .and_then(BlockId::new)
        .filter(|id| !taken.contains(id))
        .unwrap_or_else(|| ids.next(b.kind, |id| taken.contains(id)));
    taken.insert(id.clone());
    let mut attrs = BlockAttrs::new(b.kind);
    attrs.style = b.class.filter(|c| !c.is_empty());
    out.push(Block::new(id, attrs, &txt).with_marks(marks));
}

fn local(e: &BytesStart) -> String {
    e.local_name().as_ref().to_string()
}

fn attr(e: &BytesStart, name: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == name)
        .and_then(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok().map(|v| v.to_string()))
}

fn push_unique(v: &mut Vec<String>, s: &str) {
    if !v.iter().any(|x| x == s) {
        v.push(s.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_model::{Op, Transaction};

    fn doc() -> Document {
        let mut d = Document::with_id_gen(IdGen::fixed(1));
        d.meta.title = "見本".into();
        let first = d.blocks()[0].id.clone();
        let mut ops = vec![d.insert_text_op(&first, 0, "はじめに", &[])];
        let a = d.blocks()[0].attrs.clone();
        ops.push(d.set_attrs_op(&first, BlockAttrs { kind: BlockKind::Heading(1), ..a }).unwrap());
        let mut after = first;
        let items: [(BlockKind, &str); 7] = [
            (BlockKind::Paragraph, "太字と斜めと<記号>&リンク"),
            (BlockKind::ListItem { ordered: false, depth: 0 }, "一"),
            (BlockKind::ListItem { ordered: false, depth: 1 }, "一の下"),
            (BlockKind::ListItem { ordered: false, depth: 0 }, "二"),
            (BlockKind::ListItem { ordered: true, depth: 0 }, "番号"),
            (BlockKind::Heading(1), "次の章"),
            (BlockKind::Paragraph, "x²とH₂O"),
        ];
        for (k, t) in items {
            let b = d.new_block(BlockAttrs::new(k), t);
            let id = b.id.clone();
            ops.push(Op::InsertBlock { after: Some(after), block: b });
            after = id;
        }
        d.apply(Transaction { ops, ..Transaction::user() }).unwrap();
        let p = d.blocks()[1].id.clone();
        let mut ops = vec![
            d.set_mark_op(&p, 0..2, MarkKind::Bold, true).unwrap(),
            d.set_mark_op(&p, 1..5, MarkKind::Italic, true).unwrap(),
        ];
        d.apply(Transaction { ops: std::mem::take(&mut ops), ..Transaction::user() }).unwrap();
        let op = d.set_mark_op(&p, 11..14, MarkKind::Link("https://example.com/?a=1&b=2".into()), true).unwrap();
        d.apply(Transaction { ops: vec![op], ..Transaction::user() }).unwrap();
        d
    }

    fn read_all(chs: &[Chapter]) -> (Vec<Block>, ReadNotes) {
        let mut out = Vec::new();
        let mut notes = ReadNotes::default();
        let mut ids = IdGen::fixed(2);
        for c in chs {
            read_chapter(&c.xhtml, &mut out, &mut ids, &mut notes, true).unwrap();
        }
        (out, notes)
    }

    fn with_source(d: &mut Document, kind: BlockKind, src: &str) -> Block {
        let (t, m) = pw_model::read_source(src);
        d.new_block(BlockAttrs::new(kind), &t).with_marks(m)
    }

    /// Footnotes: adds them to headings, lists, tables, side by side, and in two chapters, then writes and
    /// reads them.
    #[test]
    fn footnotes_round_trip() {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let cell = |c: u16| BlockKind::Cell(Cell::new(1, 0, c, false));
        let blocks: Vec<Block> = [
            (BlockKind::Heading(1), "章<footnote>見出しの注</footnote>"),
            (BlockKind::Paragraph, "本文<footnote>同じ</footnote><footnote>同じ</footnote>。<ruby>山<rt>やま</rt></ruby><footnote>a &lt;b&gt; & c</footnote>"),
            (BlockKind::ListItem { ordered: false, depth: 0 }, "項目<footnote>箇条書き</footnote>"),
            (cell(0), "表<footnote>表の注</footnote>"),
            (cell(1), "$x$"),
            (BlockKind::Heading(1), "次の章"),
            (BlockKind::Paragraph, "<footnote>頭の注</footnote>あと"),
        ]
        .into_iter()
        .map(|(k, s)| with_source(&mut m, k, s))
        .collect();
        let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        let chs = chapters(&d, "見本");
        assert_eq!(chs.len(), 2);
        assert!(chs[0].label == "章" && chs[1].xhtml.contains("href=\"#pw-fn-7\"") && chs[1].xhtml.contains("id=\"pw-fnref-7\""), "{}", chs[1].xhtml);
        let (out, notes) = read_all(&chs);
        assert_eq!(notes, ReadNotes::default());
        assert_eq!(out.len(), d.blocks().len());
        for (a, b) in out.iter().zip(d.blocks()) {
            assert_eq!((a.text(), a.marks(), &a.id), (b.text(), b.marks(), &b.id));
        }
    }

    /// Footnotes written by other software.
    #[test]
    fn foreign_footnotes() {
        let read = |x: &str| {
            let mut out = Vec::new();
            let mut notes = ReadNotes::default();
            read_chapter(&format!("<html><body>{x}</body></html>"), &mut out, &mut IdGen::fixed(3), &mut notes, false).unwrap();
            (out.iter().map(|b| b.source()).collect::<Vec<_>>(), notes)
        };
        let (s, n) = read(
            "<p>本文<a epub:type=\"noteref\" href=\"#n1\"><sup>1</sup></a>の続き。</p>\
<aside id=\"n1\" epub:type=\"footnote\"><p>注&amp;文。</p></aside><p>次</p>",
        );
        assert_eq!(s, ["本文<footnote>注&文。</footnote>の続き。", "次"]);
        assert_eq!(n, ReadNotes::default());
        // In the form of a list, with formatting, two paragraphs, and links back
        let (s, n) = read(
            "<p>甲<sup><a role=\"doc-noteref\" id=\"r\" href=\"#n\">*</a></sup></p>\
<section><ol><li id=\"n\"><p>一<b>二</b> <a href=\"#r\">↩</a></p><p>三</p></li></ol></section>",
        );
        assert_eq!(s, ["甲<footnote>一二  三</footnote>"]);
        assert_eq!(n.skipped, ["aside"]);
        // A number that points nowhere stays a link. A box without a number is skipped, with a notice
        let (s, n) = read("<p>乙<a epub:type=\"noteref\" href=\"notes.xhtml#n\">1</a></p><aside><p>囲み</p></aside>");
        assert_eq!(s, ["乙1"]);
        assert_eq!(n.skipped, ["aside"]);
        // A number within furigana is moved after it
        let (s, _) = read("<p><ruby>山<a epub:type=\"noteref\" href=\"#n\">1</a><rt>やま</rt></ruby>へ</p><aside id=\"n\">注</aside>");
        assert_eq!(s, ["<ruby>山<rt>やま</rt></ruby><footnote>注</footnote>へ"]);
    }

    /// Page breaks: writes and reads them on paragraphs, headings, lists, tables, pictures and the start of
    /// chapters.
    #[test]
    fn page_breaks_round_trip() {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let item = |ordered, depth| BlockKind::ListItem { ordered, depth };
        let mut blocks: Vec<Block> = [
            (BlockKind::Paragraph, "最初"),
            (BlockKind::Paragraph, "段落"),
            (BlockKind::Heading(2), "見出し"),
            (item(true, 0), "一"),
            (item(true, 0), "二"),
            (item(false, 2), "深い"),
            (BlockKind::Paragraph, ""),
        ]
        .into_iter()
        .map(|(k, t)| m.new_block(BlockAttrs::new(k), t))
        .collect();
        let p = Picture::new(ImageData::new("a.png", "image/png", vec![1, 2], Some((4, 2))), 600);
        blocks.push(m.new_block(BlockAttrs::picture(p), ""));
        let table = blocks.len();
        blocks.extend(pw_model::table_blocks(&mut m, 1, &[vec!["左".into(), "右".into()]], 2, false));
        blocks.push(m.new_block(BlockAttrs::new(BlockKind::Heading(1)), "次の章"));
        for b in blocks.iter_mut() {
            b.attrs.break_before = true;
        }
        blocks[1].attrs.style = Some("a b".into());
        let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        let want: Vec<bool> = (0..d.blocks().len()).map(|i| d.page_break_at(i)).collect();
        assert_eq!(want.iter().filter(|x| !**x).count(), 2, "最初の段落と、2 つ目のセルのほか");
        let chs = chapters(&d, "T");
        assert_eq!(chs.len(), 2);
        let x = &chs[0].xhtml;
        assert!(x.contains("class=\"pw-break a b\">段落"), "{x}");
        assert!(x.contains("<table class=\"pw-break\">") && x.contains("\" class=\"pw-break\"><img"), "{x}");
        assert!(!x.contains("class=\"pw-break\">最初"), "効かないものは書かない");
        let (read, notes) = read_all(&chs);
        assert_eq!(notes.flattened, Vec::<String>::new());
        assert_eq!(read.iter().map(|b| b.attrs.break_before).collect::<Vec<_>>(), want);
        assert_eq!(read[1].attrs.style.as_deref(), Some("a b"));
        assert_eq!(read[2].attrs.style, None);
        assert!(read[table].kind().cell().is_some());
    }

    /// For EPUBs from other software, only page breaks written directly on elements are read. Even if a
    /// paragraph contains a line break written as a reference, or characters that cannot be in the text, the
    /// positions of the formulas, footnotes and formatting after them are right.
    #[test]
    fn newlines_by_reference_keep_what_follows() {
        for (x, want) in [("&#10;", " "), ("&#13;", " "), ("&#xA;&#xD;", " "), ("&#13;&#10;", " "), ("&#1;", ""), ("\u{FFFE}", ""), ("&#xFFFF;", ""), ("&#9;", "\t")] {
            for exact in [false, true] {
                let body = format!("<html xmlns:epub='http://www.idpf.org/2007/ops'><body><p>あ{x}い<b>太字</b><ruby>漢{x}字<rt>かん{x}じ</rt></ruby><math xmlns='http://www.w3.org/1998/Math/MathML'><semantics><mi>x</mi><annotation encoding='application/x-tex'>x</annotation></semantics></math>う<a epub:type='noteref' href='#n'>1</a>え</p><aside epub:type='footnote' id='n'><p>注</p></aside></body></html>");
                let mut out = Vec::new();
                read_chapter(&body, &mut out, &mut IdGen::fixed(3), &mut ReadNotes::default(), exact).unwrap();
                let b = &out[0];
                assert_eq!(b.text(), format!("あ{want}い太字漢{want}字\u{FFFC}う\u{FFFC}え"), "{x}");
                let at = |k: fn(&MarkKind) -> bool| b.marks().iter().find(|m| k(&m.kind)).map(|m| text::slice(b.text(), m.range.clone()).unwrap().to_string());
                assert_eq!(at(|k| matches!(k, MarkKind::Bold)).as_deref(), Some("太字"), "{x}");
                assert_eq!(at(|k| matches!(k, MarkKind::Ruby { .. })), Some(format!("漢{want}字")), "{x}");
                assert_eq!(at(|k| matches!(k, MarkKind::Math { .. })).as_deref(), Some("\u{FFFC}"), "{x}");
                assert_eq!(at(|k| matches!(k, MarkKind::Footnote(_))).as_deref(), Some("\u{FFFC}"), "{x}");
            }
        }
    }

    /// Line breaks inside ruby readings are not kept (if they were, a rewrite by AI would split the
    /// paragraph).
    #[test]
    fn readings_are_one_line() {
        for (x, want) in [("か\n    ん", "か ん"), ("\r\nかん\n", "かん"), ("か&#10;ん", "か ん"), ("か&#13;&#10;ん", "か ん")] {
            for exact in [false, true] {
                let mut out = Vec::new();
                let body = format!("<html><body><p>あ<ruby>漢<rt>{x}</rt></ruby>い</p><p><rt>{x}</rt>う</p></body></html>");
                read_chapter(&body, &mut out, &mut IdGen::fixed(3), &mut ReadNotes::default(), exact).unwrap();
                assert_eq!(out[0].source(), format!("あ<ruby>漢<rt>{want}</rt></ruby>い"), "{x:?}");
                assert_eq!(out[1].text(), format!("{want}う"), "{x:?}");
                assert_eq!(pw_model::read_source(&out[0].source()).1.len(), 1);
            }
        }
    }

    /// Spaces before paragraphs in a cell do not become a paragraph even when written as references. Text
    /// written directly in the cell is kept.
    #[test]
    fn blanks_before_the_paragraphs_of_a_cell() {
        let read = |x: &str| {
            let mut out = Vec::new();
            read_chapter(&format!("<html><body><table><tr><td id='c' class='k'>{x}</td></tr></table></body></html>"), &mut out, &mut IdGen::fixed(3), &mut ReadNotes::default(), false).unwrap();
            out.iter().map(|b| (b.id.as_str().to_string(), b.text().to_string())).collect::<Vec<_>>()
        };
        let own = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        for x in ["", "&#10;", "&nbsp;", "&#160; &#10;", "\n  "] {
            assert_eq!(read(&format!("{x}<p id='p'>あ</p><p id='q'>い</p>")), own(&[("p", "あ"), ("q", "い")]), "{x:?}");
        }
        assert_eq!(read("&nbsp;"), own(&[("c", "\u{a0}")]));
        assert_eq!(read("&#10;"), own(&[("c", "")]));
        assert_eq!(read("&amp;<p id='p'>あ</p>"), own(&[("c", "&"), ("p", "あ")]));
    }

    /// The description of a "Decorative" picture is kept without being read aloud.
    #[test]
    fn descriptions_of_decorative_pictures_are_kept() {
        for alt in ["窓の <絵>", ""] {
            let mut m = Document::with_id_gen(IdGen::fixed(1));
            let p = Picture { alt: alt.into(), decorative: true, ..Picture::new(ImageData::new("a.png", "image/png", vec![1, 2], Some((4, 2))), 600) };
            let b = m.new_block(BlockAttrs::picture(p), "");
            let d = Document::from_blocks(vec![b], IdGen::fixed(2)).unwrap();
            let x = chapters(&d, "T")[0].xhtml.clone();
            assert!(x.contains(" alt=\"\" role=\"presentation\""), "{x}");
            let (mut out, mut notes) = (Vec::new(), ReadNotes::default());
            read_chapter(&x, &mut out, &mut IdGen::fixed(3), &mut notes, true).unwrap();
            let p = out[0].picture().unwrap();
            assert_eq!((p.alt.as_str(), p.decorative), (alt, true));
            assert!(notes.package.is_empty(), "{:?}", notes.package);
        }
    }

    #[test]
    fn page_breaks_of_other_epubs() {
        let read = |x: &str| {
            let mut out = Vec::new();
            read_chapter(&format!("<html><body>{x}</body></html>"), &mut out, &mut IdGen::fixed(3), &mut ReadNotes::default(), false).unwrap();
            out.iter().map(|b| format!("{}{}", if b.attrs.break_before { "^" } else { "" }, b.text())).collect::<Vec<_>>().join("/")
        };
        assert_eq!(read("<p>一</p><p style='page-break-before: always'>二</p><p style='break-before:page;'>三</p>"), "一/^二/^三");
        assert_eq!(read("<p style='page-break-after:always'>一</p><p>二</p><p style='break-before:avoid'>三</p>"), "一/^二/三");
        assert_eq!(read("<p>一</p><div style='break-before: right'><h2>二</h2><p>三</p></div>"), "一/^二/三");
        assert_eq!(read("<p>一</p><div style='page-break-after: always'></div><p>二</p>"), "一/^二");
        assert_eq!(read("<p>一</p><div style='page-break-before: always'></div><p>二</p>"), "一/^二");
        assert_eq!(read("<p>一</p><div style='page-break-before: always'/><p>二</p>"), "一/^二");
        // Set directly on the picture. The paragraph of a picture has no text, so only the mark is visible
        assert_eq!(read("<p>一</p><img src='a.png' style='page-break-before: always'/><p>二</p>"), "一/^/二");
        assert_eq!(read("<p>一</p><p><img src='a.png' style='break-before: page'/></p><p>二</p>"), "一/^/二");
        assert_eq!(read("<p>一</p><figure><img src='a.png' style='break-after: page'></img></figure><p>二</p>"), "一//^二");
        assert_eq!(read("<p>一<ruby>字<rt style='break-after:page'>じ</rt></ruby></p><p>二</p>"), "一字/二");
        assert_eq!(read("<p>一</p><table style='break-before:page'><tr><td style='break-before:page'>左</td><td style='break-before:page'>右</td></tr></table><p>二</p>"), "一/^左/右/二");
    }

    #[test]
    fn round_trip_keeps_blocks_ids_and_marks() {
        let d = doc();
        let chs = chapters(&d, "T");
        assert_eq!(chs.len(), 2);
        assert_eq!(chs[0].label, "はじめに");
        assert_eq!(chs[1].href, "text/ch-002.xhtml");
        let x = &chs[0].xhtml;
        assert!(x.contains("<strong>太</strong><strong><em>字</em></strong><em>と斜め</em>"), "{x}");
        assert!(x.contains("&lt;記号&gt;&amp;<a href=\"https://example.com/?a=1&amp;b=2\">リンク</a>"), "{x}");
        let (blocks, notes) = read_all(&chs);
        assert_eq!(notes, ReadNotes::default());
        assert_eq!(blocks.len(), d.blocks().len());
        for (a, b) in blocks.iter().zip(d.blocks()) {
            assert_eq!(a.id, b.id);
            assert_eq!(a.kind(), b.kind(), "{}", a.text());
            assert_eq!(a.text(), b.text());
            assert_eq!(a.marks(), b.marks(), "{}", a.text());
        }
    }

    /// Turns a table into a sequence of "row|column+rows x columns=text" (headings are prefixed with #).
    fn cells(blocks: &[Block]) -> Vec<String> {
        blocks
            .iter()
            .map(|b| match b.kind().cell() {
                Some(c) => {
                    let h = if c.header { "#" } else { "" };
                    format!("{}:{h}{}|{}+{}x{}={}", c.table, c.row, c.col, c.rows, c.cols, b.text())
                }
                None => b.text().to_string(),
            })
            .collect()
    }

    #[test]
    fn tables_round_trip() {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let rows = |v: &[&[&str]]| -> Vec<Vec<String>> { v.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect() };
        let mut blocks = vec![m.new_block(BlockAttrs::new(BlockKind::Paragraph), "前")];
        blocks.extend(pw_model::table_blocks(&mut m, 1, &rows(&[&["月", "数"], &["4 月\n（春）", "1,200"], &["5 月", ""]]), 2, true));
        // A table without a heading right next to it
        blocks.extend(pw_model::table_blocks(&mut m, 2, &rows(&[&["あ & い", "う"]]), 2, false));
        blocks[1] = blocks[1].clone().with_marks([Mark::new(MarkKind::Italic, 0..1)]);
        let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        let chs = chapters(&d, "T");
        let x = &chs[0].xhtml;
        assert!(x.contains("<thead>") && x.contains("text-align: right"), "{x}");
        let (back, notes) = read_all(&chs);
        assert_eq!(notes, ReadNotes::default());
        assert_eq!(back, d.blocks());
    }

    /// Leading spaces in cells Lenpitsu wrote stay. Line breaks from formatting do not become text.
    #[test]
    fn leading_spaces_in_cells_are_kept() {
        let x = "<table><tr><td> <b>a</b></td>\n<td>  </td>\n<td>\n</td></tr></table>";
        assert_eq!(read(x, true).0.iter().map(|b| b.text().to_string()).collect::<Vec<_>>(), [" a", "  ", ""]);
        assert_eq!(read(x, false).0.iter().map(|b| b.text().to_string()).collect::<Vec<_>>(), ["a", "", ""]);
    }

    #[test]
    fn reads_foreign_tables() {
        let x = r##"<html xmlns="http://www.w3.org/1999/xhtml"><body>
<table>
  <caption>表 1</caption>
  <colgroup><col/><col/></colgroup>
  <thead><tr><td colspan="2">題</td><th>数</th></tr></thead>
  <tbody>
    <tr><td rowspan="2">甲<br/>乙</td><td><p>一</p><ul><li>二</li></ul></td></tr>
    <tr><td><b>太</b>字</td><td/><td>余り</td></tr>
    <tr><td rowspan="9">終<table><tr><td>中</td></tr></table></td></tr>
  </tbody>
</table><p>後</p></body></html>"##;
        let mut out = Vec::new();
        let mut notes = ReadNotes::default();
        read_chapter(x, &mut out, &mut IdGen::fixed(3), &mut notes, false).unwrap();
        assert_eq!(
            cells(&out),
            [
                "表 1", "1:#0|0+1x2=題", "1:#0|2+1x1=数", "1:0|3+1x1=", "1:1|0+2x1=甲 乙", "1:1|1+1x1=一", "1:1|1+1x1=二",
                "1:1|2+1x1=", "1:1|3+1x1=", "1:2|1+1x1=太字", "1:2|2+1x1=", "1:2|3+1x1=余り", "1:3|0+1x1=終", "1:3|0+1x1=中",
                "1:3|1+1x1=", "1:3|2+1x1=", "1:3|3+1x1=", "後",
            ]
        );
        assert_eq!(notes.flattened, ["caption", "br", "li", "table"]);
        // Merged cells are also unchanged after writing and reading back
        let d = Document::from_blocks(out, IdGen::fixed(4)).unwrap();
        let (back, notes) = read_all(&chapters(&d, "T"));
        assert_eq!(back, d.blocks());
        assert_eq!(notes, ReadNotes::default());
    }

    #[test]
    fn nested_list_is_valid_nesting() {
        let x = &chapters(&doc(), "T")[0].xhtml;
        // A nested ul goes inside the li of its parent
        let i = x.find(">一<").unwrap();
        let tail = &x[i..];
        assert!(tail.starts_with(">一<ul>\n<li"), "{tail}");
    }

    #[test]
    fn reads_foreign_xhtml() {
        let x = r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head>
<body>
  <section>
    <h2>見出し</h2>
    <p>
      改行を含む
      段落と<b>太字</b>&amp;<span>スパン</span>
    </p>
    <p id="dup">一</p><p id="dup">二</p>
    <table><tr><td>表</td></tr></table>
    <p><ruby>漢字<rt>かんじ</rt></ruby>と<mark>印</mark></p>
  </section>
</body></html>"#;
        let mut out = Vec::new();
        let mut notes = ReadNotes::default();
        read_chapter(x, &mut out, &mut IdGen::fixed(3), &mut notes, false).unwrap();
        let texts: Vec<&str> = out.iter().map(|b| b.text()).collect();
        assert_eq!(texts, ["見出し", "改行を含む 段落と太字&スパン", "一", "二", "表", "漢字と印"]);
        assert_eq!(out[0].kind(), BlockKind::Heading(2));
        assert_eq!(out[1].marks().ranges_of(&MarkKind::Bold), vec![9..11]);
        assert_eq!(out[2].id.as_str(), "dup");
        assert_ne!(out[3].id.as_str(), "dup");
        assert_eq!(out[5].source(), "<ruby>漢字<rt>かんじ</rt></ruby>と印");
        assert!(notes.skipped.is_empty());
        assert_eq!(notes.flattened, ["mark"]);
    }

    fn read(x: &str, exact: bool) -> (Vec<Block>, ReadNotes) {
        let mut out = Vec::new();
        let mut notes = ReadNotes::default();
        read_chapter(&format!("<html><body>{x}</body></html>"), &mut out, &mut IdGen::fixed(3), &mut notes, exact).unwrap();
        (out, notes)
    }

    /// Pictures from other software. Those that can be placed become picture paragraphs; those that cannot
    /// are reported.
    #[test]
    fn reads_foreign_pictures() {
        // (XHTML, paragraphs [pictures are `#description`], what was skipped)
        let cases: [(&str, &[&str], &[&str]); 9] = [
            ("<p>前</p><img src='a.png' alt='絵'/><p>後</p>", &["前", "#絵", "後"], &[]),
            ("<div><p><img src='a.png' alt='絵'/></p></div>", &["#絵"], &[]),
            ("<figure><img src='a.png' alt='絵'/><figcaption>題</figcaption></figure>", &["#絵", "題"], &[]),
            ("<p><img src='a.png' alt='一'/> <img src='b.png' alt='二'/></p>", &["#一", "#二"], &[]),
            ("<p><img src='a.png' alt='絵'/>続きの字</p>", &["#絵", "続きの字"], &[]),
            ("<p>字の<img src='a.png' alt='絵'/>途中</p>", &["字の途中"], &["img"]),
            ("<h1><img src='a.png' alt='絵'/>見出し</h1>", &["見出し"], &["img"]),
            ("<table><tr><td>表<img src='a.png'/></td></tr></table>", &["表"], &["img"]),
            ("<p style='float:none'><img style='float:left' src='a.png' alt='絵'/></p>", &["#絵"], &["img"]),
        ];
        for (x, want, skipped) in cases {
            let (out, notes) = read(x, false);
            let got: Vec<String> = out.iter().map(|b| b.picture().map_or(b.text().to_string(), |p| format!("#{}", p.alt))).collect();
            assert_eq!((got.iter().map(String::as_str).collect::<Vec<_>>().as_slice(), notes.skipped.iter().map(String::as_str).collect::<Vec<_>>().as_slice()), (want, skipped), "{x}");
        }
        let widths = |x: &str| read(x, false).1.pictures.into_iter().map(|p| p.width).collect::<Vec<_>>();
        assert_eq!(widths("<img src='a' style='width: 62.5%'/><img src='a' width='300'/><img src='a'/>"), [Some(Width::Part(625)), Some(Width::Px(300)), None]);
        let (out, _) = read("<img src='a' role='presentation' alt=''/><img src='a' alt=''/>", false);
        assert_eq!(out.iter().map(|b| b.picture().unwrap().decorative).collect::<Vec<_>>(), [true, false], "説明がないだけでは、飾りと決めつけない");
    }

    fn round_trip(b: Vec<Block>) -> Vec<Block> {
        let d = Document::from_blocks(b, IdGen::fixed(2)).unwrap();
        let chs = chapters(&d, "題");
        let (out, notes) = read_all(&chs);
        assert_eq!(notes, ReadNotes::default(), "{}", chs[0].xhtml);
        assert_eq!(out.len(), d.blocks().len());
        for (a, b) in out.iter().zip(d.blocks()) {
            assert_eq!((a.kind(), a.text(), a.marks()), (b.kind(), b.text(), b.marks()), "{}", chs[0].xhtml);
        }
        out
    }

    /// With nested font specifications, only the inner font is applied (one per character).
    #[test]
    fn nested_fonts_leave_one_font_per_character() {
        let x = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p><span style="font-family: 'A'">一<span style="font-family: 'B'">二</span>三<b>四<span style="font-family: 'C'">五</span></b></span></p></body></html>"#;
        let mut out = Vec::new();
        read_chapter(x, &mut out, &mut IdGen::fixed(2), &mut ReadNotes::default(), false).unwrap();
        assert_eq!(out[0].text(), "一二三四五");
        let font = |i: usize| {
            let on = out[0].marks().iter().filter(|m| m.range.contains(&i));
            on.filter_map(|m| if let MarkKind::Font(f) = &m.kind { Some(f.as_str()) } else { None }).collect::<Vec<_>>()
        };
        assert_eq!((0..5).map(font).collect::<Vec<_>>(), [["A"], ["B"], ["A"], ["A"], ["C"]]);
    }

    #[test]
    fn formulas_readings_and_fonts_round_trip() {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let blocks = [
            "<ruby>図書館<rt>としょかん</rt></ruby>の式 $x^2 < y \\& z$ と $x$$x$",
            "$$\\frac{a}{b}$$",
            "<ruby>日<rt>ひ</rt>日<rt>ひ</rt></ruby>と<ruby>図<rt>と</rt>書<rt>しょ</rt></ruby>",
            "$\\nosuchcommand{a}$",
        ]
        .iter()
        .map(|src| {
            let (t, mut marks) = pw_model::read_source(src);
            marks.push(Mark::new(MarkKind::Font("It's \"A\" & B".into()), 0..1));
            marks.push(Mark::new(MarkKind::Bold, 0..2));
            m.new_block(BlockAttrs::new(BlockKind::Paragraph), &t).with_marks(marks)
        })
        .collect();
        round_trip(blocks);
    }

    /// Characters set side by side are written outside the styles and inside the furigana. Ranges with a
    /// wrong number of characters are not written.
    #[test]
    fn letters_side_by_side() {
        let marks = |v: &[(usize, usize, MarkKind)]| v.iter().map(|(a, z, k)| Mark::new(k.clone(), *a..*z)).collect::<Vec<_>>();
        let ruby = MarkKind::Ruby { text: "ひ".into(), alt: false };
        let b = Block::new(BlockId::new("a").unwrap(), BlockAttrs::new(BlockKind::Paragraph), "12日3456789").with_marks(marks(&[
            (0, 2, MarkKind::tcy()),
            (0, 2, ruby),
            (1, 3, MarkKind::Bold),
            (3, 4, MarkKind::tcy()),
            (4, 8, MarkKind::tcy()),
        ]));
        let mut s = String::new();
        inline(&mut s, &b, &mut NoteList { before: 0, texts: Vec::new() });
        assert_eq!(s, "<ruby><span class=\"tcy\">1<strong>2</strong></span><rt>ひ</rt></ruby><strong>日</strong>3456789");
        let (out, notes) = read("<p>一<span class=\"x tcy\">12</span><span class=\"tcy\">34</span></p>", false);
        assert_eq!(out[0].tcy_ranges(), [1..3, 3..5]);
        assert_eq!(notes, ReadNotes::default());
        // In horizontal layout, there is not even a division
        assert_eq!(segments(&out[0]).len(), 1);
    }

    #[test]
    fn leading_and_trailing_spaces_stay() {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let kinds = [BlockKind::Paragraph, BlockKind::Heading(2), BlockKind::ListItem { ordered: false, depth: 0 }];
        let mut blocks = Vec::new();
        for k in kinds {
            for t in ["　吾輩は猫である。", "　", " 半角 ", "", "終わりに　"] {
                blocks.push(m.new_block(BlockAttrs::new(k), t));
            }
        }
        let rows = vec![vec!["　字下げ".to_string(), " x ".into()]];
        blocks.extend(pw_model::table_blocks(&mut m, 1, &rows, 2, false));
        round_trip(blocks);
        // In EPUBs made by other software, only spaces from formatting are removed, and full-width spaces
        // stay
        let (out, _) = read("<p>\n    　吾輩は\n    猫 \n</p>", false);
        assert_eq!(out[0].text(), "　吾輩は 猫");
        // Reformatting a file by Lenpitsu does not let indentation in
        let (out, _) = read("<p>\n    　吾輩は猫\n</p>", true);
        assert_eq!(out[0].text(), "　吾輩は猫");
    }

    #[test]
    fn paragraphs_inside_list_items() {
        let (out, notes) = read("<ul><li><p id=\"a\">一</p></li><li>\n<p>二</p>\n<p>続き</p>\n<ul><li><p>内</p></li></ul></li></ul><p>後</p>", false);
        let got: Vec<(BlockKind, &str)> = out.iter().map(|b| (b.kind(), b.text())).collect();
        let li = |depth| BlockKind::ListItem { ordered: false, depth };
        assert_eq!(got, [(li(0), "一"), (li(0), "二 続き"), (li(1), "内"), (BlockKind::Paragraph, "後")]);
        assert_eq!(out[0].id.as_str(), "a");
        assert_eq!(notes.flattened, ["p"]);
    }

    #[test]
    fn entities_and_other_forms() {
        let (out, notes) = read("<p>a&mdash;b&hellip;&copy;&nbsp;c&amp;&nosuch;</p><div>じかの文字</div>", false);
        assert_eq!(out[0].text(), "a—b…©\u{A0}c&&nosuch;");
        assert_eq!(out[1].text(), "じかの文字");
        assert_eq!(notes.flattened, ["&nosuch;", "text"]);
        let (out, notes) = read(
            "<p><ruby><rb>図</rb><rb>書</rb><rp>(</rp><rt>と</rt><rt>しょ</rt><rp>)</rp></ruby>と<math><mi>x</mi></math>と\
             <math display=\"block\"><semantics><mi>x</mi><annotation encoding=\"application/x-tex\">x &lt; 1</annotation></semantics></math></p>",
            false,
        );
        assert_eq!(out[0].source(), "<ruby>図<rt>と</rt>書<rt>しょ</rt></ruby>とと$$x < 1$$");
        assert_eq!(notes.skipped, ["math"]);
    }
}
