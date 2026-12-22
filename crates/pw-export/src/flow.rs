//! Converts between the XHTML of the reflowable version (manuscript) and the document model.
//!
//! Writing: splits into chapter files at each level 1 heading. A block is one element (`h1` to `h6`, `p`,
//! `li` of `ul`/`ol`), with the block ID as `id` and the style name as `class`. Marks are `strong`, `em`,
//! `u`, `s`, `sup`, `sub` and `a`. Reading: reads the elements above, and keeps only the text inside unknown
//! elements (tables, figures and math will be added in M3).

use std::collections::HashSet;

use epub_multi::escape;
use pw_model::{Block, BlockAttrs, BlockId, BlockKind, Document, IdGen, Mark, MarkKind, Mode, text};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

/// One chapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chapter {
    /// Path relative to the package, such as `text/ch-001.xhtml`.
    pub href: String,
    /// Name shown in the table of contents (the first heading of the chapter, or else the document title).
    pub label: String,
    pub xhtml: String,
}

/// Splits a document into chapters and turns them into XHTML.
pub fn chapters(doc: &Document, title: &str) -> Vec<Chapter> {
    let mut groups: Vec<Vec<&Block>> = Vec::new();
    for b in doc.blocks() {
        if groups.is_empty() || (b.kind() == BlockKind::Heading(1) && !groups.last().is_some_and(|g| g.is_empty())) {
            groups.push(Vec::new());
        }
        groups.last_mut().expect("直前に足した").push(b);
    }
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let label = g
                .iter()
                .find(|b| matches!(b.kind(), BlockKind::Heading(_)) && !b.is_empty())
                .map(|b| b.text().to_string())
                .unwrap_or_else(|| title.to_string());
            Chapter {
                href: format!("text/ch-{:03}.xhtml", i + 1),
                xhtml: chapter_xhtml(doc, &label, g),
                label,
            }
        })
        .collect()
}

/// XHTML of a chapter.
fn chapter_xhtml(doc: &Document, label: &str, blocks: &[&Block]) -> String {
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
    for b in blocks {
        let attrs = block_attrs(b);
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
                inline(&mut s, b);
                lists.last_mut().expect("開いた").1 = true;
                // Close it at the next item or at the end of the list (so that nested lists go inside)
            }
            BlockKind::Heading(l) => {
                close_all(&mut s, &mut lists);
                s.push_str(&format!("<h{l}{attrs}>"));
                inline(&mut s, b);
                s.push_str(&format!("</h{l}>\n"));
            }
            BlockKind::Paragraph => {
                close_all(&mut s, &mut lists);
                s.push_str(&format!("<p{attrs}>"));
                inline(&mut s, b);
                s.push_str("</p>\n");
            }
        }
    }
    close_all(&mut s, &mut lists);
    s.push_str("</body>\n</html>\n");
    s
}

fn block_attrs(b: &Block) -> String {
    let mut a = format!(" id=\"{}\"", escape(b.id.as_str()));
    if let Some(c) = &b.attrs.style {
        a.push_str(&format!(" class=\"{}\"", escape(c)));
    }
    a
}

/// Nesting order of marks (from the outside).
fn order(k: &MarkKind) -> u8 {
    match k {
        MarkKind::Link(_) => 0,
        MarkKind::Bold => 1,
        MarkKind::Italic => 2,
        MarkKind::Underline => 3,
        MarkKind::Strike => 4,
        MarkKind::Superscript => 5,
        MarkKind::Subscript => 6,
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
    }
}

/// A run of characters with the same marks.
pub(crate) struct Segment<'a> {
    pub text: String,
    /// The marks applied (from the outside, in the order of [`order`]).
    pub kinds: Vec<&'a MarkKind>,
}

/// Divides the text of a block where the marks change.
pub(crate) fn segments(b: &Block) -> Vec<Segment<'_>> {
    let g = text::graphemes(b.text());
    let mut cuts: Vec<usize> = vec![0, g.len()];
    for m in b.marks().iter() {
        cuts.push(m.range.start.min(g.len()));
        cuts.push(m.range.end.min(g.len()));
    }
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .map(|w| {
            let (a, z) = (w[0], w[1]);
            let mut kinds: Vec<&MarkKind> = b
                .marks()
                .iter()
                .filter(|m| m.range.start <= a && z <= m.range.end)
                .map(|m| &m.kind)
                .collect();
            kinds.sort_by_key(|k| order(k));
            Segment { text: g[a..z].concat(), kinds }
        })
        .collect()
}

/// Text and marks of a block. Elements are opened and closed for each segment.
fn inline(s: &mut String, b: &Block) {
    for seg in segments(b) {
        for k in &seg.kinds {
            s.push_str(&open_tag(k));
        }
        s.push_str(&escape(&seg.text));
        for k in seg.kinds.iter().rev() {
            s.push_str(close_tag(k));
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
}

struct Building {
    id: Option<String>,
    class: Option<String>,
    kind: BlockKind,
    text: String,
    marks: Vec<Mark>,
    /// Open marks (kind, start).
    open: Vec<(Option<MarkKind>, usize)>,
}

/// Reads the XHTML of a chapter and adds blocks to `out`.
pub fn read_chapter(xhtml: &str, out: &mut Vec<Block>, ids: &mut IdGen, notes: &mut ReadNotes) -> Result<(), String> {
    let mut r = Reader::from_str(xhtml);
    r.config_mut().trim_text(false);
    // Nesting of lists (whether numbered)
    let mut lists: Vec<bool> = Vec::new();
    let mut cur: Option<Building> = None;
    // Depth of the element being skipped
    let mut skip = 0usize;
    let mut in_body = false;
    loop {
        let ev = r.read_event().map_err(|e| pw_i18n::t!("export-xhtml-unreadable", error = e.to_string()))?;
        match ev {
            Event::Eof => break,
            Event::Start(e) => {
                let name = local(&e);
                if skip > 0 {
                    skip += 1;
                    continue;
                }
                if name == "body" {
                    in_body = true;
                    continue;
                }
                if !in_body {
                    continue;
                }
                match name.as_str() {
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "li" => {
                        finish(&mut cur, out, ids);
                        let kind = match name.as_str() {
                            "p" => BlockKind::Paragraph,
                            "li" => BlockKind::ListItem {
                                ordered: lists.last().copied().unwrap_or(false),
                                depth: lists.len().saturating_sub(1).min(8) as u8,
                            },
                            h => BlockKind::Heading(h[1..].parse().unwrap_or(1)),
                        };
                        let class = attr(&e, "class");
                        if class.as_deref() == Some("pw-wrap") {
                            continue;
                        }
                        cur = Some(Building {
                            id: attr(&e, "id"),
                            class,
                            kind,
                            text: String::new(),
                            marks: Vec::new(),
                            open: Vec::new(),
                        });
                    }
                    "ul" | "ol" => {
                        finish(&mut cur, out, ids);
                        lists.push(name == "ol");
                    }
                    "table" | "figure" | "math" | "svg" | "img" | "script" | "style" | "aside" | "rt" | "rp" => {
                        // rt and rp are ruby readings (only the base characters are kept until ruby is added
                        // in M3)
                        if !matches!(name.as_str(), "rt" | "rp") {
                            push_unique(&mut notes.skipped, &name);
                        }
                        skip = 1;
                    }
                    _ => {
                        if let Some(b) = &mut cur {
                            let kind = match name.as_str() {
                                "strong" | "b" => Some(MarkKind::Bold),
                                "em" | "i" => Some(MarkKind::Italic),
                                "u" => Some(MarkKind::Underline),
                                "s" | "del" | "strike" => Some(MarkKind::Strike),
                                "sup" => Some(MarkKind::Superscript),
                                "sub" => Some(MarkKind::Subscript),
                                "a" => attr(&e, "href").map(MarkKind::Link),
                                "span" | "ruby" | "rb" => None,
                                other => {
                                    push_unique(&mut notes.flattened, other);
                                    None
                                }
                            };
                            let at = text::grapheme_len(&b.text);
                            b.open.push((kind, at));
                        } else if !matches!(name.as_str(), "section" | "div" | "article" | "main" | "header" | "footer" | "nav") {
                            push_unique(&mut notes.flattened, &name);
                        }
                    }
                }
            }
            Event::End(e) => {
                let name = e.local_name().as_ref().to_string();
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                match name.as_str() {
                    "body" => {
                        finish(&mut cur, out, ids);
                        in_body = false;
                    }
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "li" => finish(&mut cur, out, ids),
                    "ul" | "ol" => {
                        finish(&mut cur, out, ids);
                        lists.pop();
                    }
                    _ => {
                        if let Some(b) = &mut cur
                            && let Some((kind, start)) = b.open.pop()
                            && let Some(kind) = kind
                        {
                            let end = text::grapheme_len(&b.text);
                            if end > start {
                                b.marks.push(Mark::new(kind, start..end));
                            }
                        }
                    }
                }
            }
            Event::Empty(e) => {
                let name = local(&e);
                if skip == 0 && name == "br" && let Some(b) = &mut cur {
                    b.text.push(' ');
                }
                if skip == 0 && in_body && matches!(name.as_str(), "img" | "math" | "hr") {
                    push_unique(&mut notes.skipped, &name);
                }
            }
            Event::Text(t) => {
                if skip > 0 {
                    continue;
                }
                if let Some(b) = &mut cur {
                    push_text(&mut b.text, &t.xml10_content());
                }
            }
            Event::GeneralRef(g) => {
                if skip > 0 {
                    continue;
                }
                if let Some(b) = &mut cur {
                    let s = match g.resolve_char_ref() {
                        Ok(Some(c)) => c.to_string(),
                        _ => match &*g.into_inner() {
                            "amp" => "&".into(),
                            "lt" => "<".into(),
                            "gt" => ">".into(),
                            "quot" => "\"".into(),
                            "apos" => "'".into(),
                            // Named entities of XHTML (&nbsp; and so on) cannot be read, so make them spaces
                            _ => " ".into(),
                        },
                    };
                    b.text.push_str(&s);
                }
            }
            Event::CData(t) => {
                if skip == 0 && let Some(b) = &mut cur {
                    push_text(&mut b.text, &t.into_inner());
                }
            }
            _ => {}
        }
    }
    finish(&mut cur, out, ids);
    Ok(())
}

/// Adds text. A run of whitespace containing a line break becomes one space (so that the indentation of
/// formatted XHTML does not go into the text).
fn push_text(dst: &mut String, s: &str) {
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' || c == '\r' || (c.is_ascii_whitespace() && chars.peek().is_some_and(|n| *n == '\n' || *n == '\r')) {
            let mut nl = c == '\n' || c == '\r';
            while chars.peek().is_some_and(|n| n.is_ascii_whitespace()) {
                nl |= matches!(chars.next(), Some('\n' | '\r'));
            }
            if nl {
                if !dst.is_empty() && !dst.ends_with(' ') {
                    dst.push(' ');
                }
            } else {
                dst.push(' ');
            }
        } else {
            dst.push(c);
        }
    }
}

fn finish(cur: &mut Option<Building>, out: &mut Vec<Block>, ids: &mut IdGen) {
    let Some(mut b) = cur.take() else { return };
    // Remove spaces at the start and end that came from formatting (shifting the positions of marks too)
    let lead = b.text.len() - b.text.trim_start().len();
    let lead_g = text::grapheme_len(&b.text[..lead]);
    let txt = b.text.trim().to_string();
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
    let taken: HashSet<BlockId> = out.iter().map(|b| b.id.clone()).collect();
    let id = b
        .id
        .and_then(BlockId::new)
        .filter(|id| !taken.contains(id))
        .unwrap_or_else(|| ids.next(b.kind, |id| taken.contains(id)));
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
            read_chapter(&c.xhtml, &mut out, &mut ids, &mut notes).unwrap();
        }
        (out, notes)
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
        read_chapter(x, &mut out, &mut IdGen::fixed(3), &mut notes).unwrap();
        let texts: Vec<&str> = out.iter().map(|b| b.text()).collect();
        assert_eq!(texts, ["見出し", "改行を含む 段落と太字&スパン", "一", "二", "漢字と印"]);
        assert_eq!(out[0].kind(), BlockKind::Heading(2));
        assert_eq!(out[1].marks().ranges_of(&MarkKind::Bold), vec![9..11]);
        assert_eq!(out[2].id.as_str(), "dup");
        assert_ne!(out[3].id.as_str(), "dup");
        assert_eq!(notes.skipped, ["table"]);
        assert_eq!(notes.flattened, ["mark"]);
    }
}
