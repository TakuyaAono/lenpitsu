//! Export to Markdown (GitHub Flavored Markdown).
//!
//! Marks missing from Markdown (underline, superscript, subscript, furigana) are kept as HTML elements. Math
//! is `$…$` and `$$…$$`. Fonts are dropped. HTML elements are also used where symbols such as those for bold
//! would not be read as marks because of the neighboring characters (such as next to punctuation).

use pw_model::{Block, BlockKind, Document, Grid, MarkKind, table_range};

use crate::flow::segments;
use crate::images::Images;

/// Turns a document into Markdown. `folder` is the name of the folder for pictures (placed under the file
/// names of [`Images`]).
pub fn write(doc: &Document, folder: &str) -> String {
    write_with(doc, folder, &Images::of(doc))
}

/// Decides the file names of pictures and then calls [`write`].
pub fn write_with(doc: &Document, folder: &str, images: &Images) -> String {
    let mut out = String::new();
    // Open lists (indent width of the contents, number), per depth
    let mut lists: Vec<(usize, u32, bool)> = Vec::new();
    let mut in_list = false;
    let mut in_table = 0;
    // The text of footnotes (numbered from 1; all written at the end)
    let mut notes: Vec<String> = Vec::new();
    // Markdown has no page breaks, so they are kept as HTML
    let page = |out: &mut String, indent: usize| {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&" ".repeat(indent));
        out.push_str("<div style=\"page-break-before: always\"></div>\n");
    };
    for (i, b) in doc.blocks().iter().enumerate() {
        if i < in_table {
            continue;
        }
        let breaks = doc.page_break_at(i);
        if breaks && !matches!(b.kind(), BlockKind::ListItem { .. }) {
            page(&mut out, 0);
        }
        if let Some(r) = table_range(doc.blocks(), i) {
            in_table = r.end;
            lists.clear();
            in_list = false;
            if !out.is_empty() {
                out.push('\n');
            }
            table(&mut out, &doc.blocks()[r], &mut notes);
            continue;
        }
        if let BlockKind::ListItem { ordered, depth } = b.kind() {
            // If the depth skips levels, put it one level inside the current one (too much indentation would
            // be read as code)
            let d = usize::from(depth).min(lists.len());
            lists.truncate(d + 1);
            if lists.get(d).is_none_or(|l| l.2 != ordered) {
                lists.truncate(d);
                lists.push((0, 0, ordered));
            }
            let indent: usize = lists[..d].iter().map(|l| l.0).sum();
            let top = &mut lists[d];
            top.1 += 1;
            let marker = if ordered { format!("{}. ", top.1) } else { "- ".to_string() };
            top.0 = marker.len();
            if breaks {
                page(&mut out, indent);
            }
            if (breaks || !in_list) && !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&" ".repeat(indent));
            out.push_str(&marker);
            out.push_str(&line(b, &mut notes));
            out.push('\n');
            in_list = true;
            continue;
        }
        lists.clear();
        in_list = false;
        if let Some(p) = b.picture() {
            if !out.is_empty() {
                out.push('\n');
            }
            let name = p.image.name();
            let to = if name.contains("://") { name.to_string() } else { format!("{folder}/{}", images.name(&p.image).unwrap_or_default()) };
            out.push_str(&format!("![{}](<{}>)\n", if p.decorative { String::new() } else { escape(&p.alt) }, link_target(&to)));
            continue;
        }
        if let Some(t) = b.kind().toc() {
            let list = if doc.is_hidden(i) { String::new() } else { toc(doc, t) };
            if !list.is_empty() {
                out.push_str(if out.is_empty() { "" } else { "\n" });
                out.push_str(&list);
            }
            continue;
        }
        // Markdown cannot express empty paragraphs
        if b.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        if let BlockKind::Heading(l) = b.kind() {
            out.push_str(&"#".repeat(usize::from(l)));
            out.push(' ');
        }
        out.push_str(&line(b, &mut notes));
        out.push('\n');
    }
    for (i, t) in notes.iter().enumerate() {
        out.push_str(&format!("{}[^{}]: {}\n", if i == 0 && !out.is_empty() { "\n" } else { "" }, i + 1, t));
    }
    out
}

/// The table of contents (an indented list of the texts of the headings). Empty if there are no headings to
/// list.
fn toc(doc: &Document, t: pw_model::Toc) -> String {
    let lines = doc.toc_lines(t.depth);
    let mut out = String::new();
    if t.title && !lines.is_empty() {
        out.push_str(&format!("**{}**\n\n", doc.toc_title()));
    }
    // If a level is skipped, puts it one level inside the current one (with too much indent it would be read
    // as code)
    let mut open: Vec<u8> = Vec::new();
    for l in lines {
        while open.last().is_some_and(|o| *o >= l.level) {
            open.pop();
        }
        out.push_str(&format!("{}- {}\n", "  ".repeat(open.len()), escape(&l.text)));
        open.push(l.level);
    }
    out
}

/// A table. In Markdown the 1st row of a table is always a heading, so a table without one gets an empty
/// heading. Merged cells cannot be expressed, so the contents go into the top left square and the rest is
/// empty.
fn table(out: &mut String, blocks: &[Block], notes: &mut Vec<String>) {
    let grid = Grid::of(blocks);
    let cols = usize::from(grid.cols);
    let mut rows = vec![vec![String::new(); cols]; usize::from(grid.rows)];
    for c in &grid.cells {
        let text: Vec<String> = blocks[c.blocks.clone()].iter().map(|b| line(b, notes)).collect();
        rows[usize::from(c.cell.row)][usize::from(c.cell.col)] = text.join("<br>");
    }
    if !grid.has_header() {
        rows.insert(0, vec![String::new(); cols]);
    }
    let numeric = grid.numeric_cols(blocks);
    let rule = numeric.iter().map(|n| if *n { "---:" } else { "---" }.to_string()).collect();
    rows.insert(1, rule);
    for r in rows {
        out.push_str(&format!("| {} |\n", r.join(" | ")));
    }
}

/// Text of a block.
fn line(b: &Block, notes: &mut Vec<String>) -> String {
    let segs = segments(b);
    let in_cell = b.kind().cell().is_some();
    let mut s = String::new();
    for (i, seg) in segs.iter().enumerate() {
        let neighbours = [i.checked_sub(1).and_then(|p| segs.get(p)), segs.get(i + 1)];
        let plain_around = neighbours.iter().flatten().all(|n| n.kinds.iter().all(|k| matches!(k, MarkKind::Font(_))) && n.math.is_none());
        let html = !(plain_around && can_flank(&seg.text));
        if seg.ruby_start && !neighbours[0].is_some_and(|p| p.ruby.is_some()) {
            s.push_str("<ruby>");
        }
        if let Some(t) = seg.note {
            notes.push(escape_line_start(escape(t)));
            s.push_str(&format!("[^{}]", notes.len()));
        } else if !seg.is_blank() {
            let mut close = Vec::new();
            for k in &seg.kinds {
                let (open, end) = tags(k, html);
                s.push_str(&open);
                close.push(end);
            }
            match seg.math {
                Some((latex, display)) => {
                    let q = if display { "$$" } else { "$" };
                    // A vertical bar in a table would be read as a cell separator
                    let latex = if in_cell { latex.replace('|', "\\vert ") } else { latex.to_string() };
                    s.push_str(&format!("{q}{latex}{q}"));
                }
                None => s.push_str(&escape(&seg.text)),
            }
            for c in close.iter().rev() {
                s.push_str(c);
            }
        }
        if let Some(rt) = seg.ruby.filter(|_| seg.ruby_end) {
            s.push_str(&format!("<rt>{}</rt>", escape(rt)));
            if neighbours[1].is_none_or(|n| n.ruby.is_none()) {
                s.push_str("</ruby>");
            }
        }
    }
    escape_line_start(s)
}

/// Whether symbols such as `**` are certain to be read as marks (letters or digits at both inner ends).
fn can_flank(t: &str) -> bool {
    let ok = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    ok(t.chars().next()) && ok(t.chars().next_back())
}

fn tags(k: &MarkKind, html: bool) -> (String, String) {
    let tag = |n: &str| (format!("<{n}>"), format!("</{n}>"));
    let both = |m: &str| (m.to_string(), m.to_string());
    match k {
        MarkKind::Bold if !html => both("**"),
        MarkKind::Italic if !html => both("*"),
        MarkKind::Strike if !html => both("~~"),
        MarkKind::Bold => tag("strong"),
        MarkKind::Italic => tag("em"),
        MarkKind::Strike => tag("s"),
        MarkKind::Underline => tag("u"),
        MarkKind::Superscript => tag("sup"),
        MarkKind::Subscript => tag("sub"),
        // Markdown cannot express fonts. Furigana and math are written with the segments
        MarkKind::Font(_) | MarkKind::Ruby { .. } | MarkKind::Math { .. } | MarkKind::Footnote(_) | MarkKind::Tcy(_) => Default::default(),
        MarkKind::Link(url) => {
            ("[".into(), format!("](<{}>)", link_target(url)))
        }
    }
}

/// A target that can be written inside `<…>`.
fn link_target(url: &str) -> String {
    let one = |c| match c {
        '<' => "%3C".into(),
        '>' => "%3E".into(),
        '\\' => "%5C".into(),
        ' ' => "%20".into(),
        c => c.to_string(),
    };
    url.chars().map(one).collect()
}

/// Puts `\\` before characters that would be read as Markdown symbols.
fn escape(t: &str) -> String {
    let mut s = String::new();
    for c in t.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '&' | '~' | '|' | '$') {
            s.push('\\');
        }
        s.push(c);
    }
    s
}

/// Avoids forms at the start of a line that would be read as a heading, list, code and so on.
fn escape_line_start(s: String) -> String {
    let spaces = s.len() - s.trim_start_matches([' ', '\t']).len();
    if spaces > 0 {
        return format!("&#32;{}", &s[1..]);
    }
    // "[^1]:" would be read as the start of the text of a footnote, not as main text
    if let Some((n, rest)) = s.strip_prefix("[^").and_then(|r| r.split_once("]:"))
        && n.chars().all(|c| c.is_ascii_digit())
    {
        return format!("[^{n}]\\:{rest}");
    }
    let digits = s.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && s[digits..].starts_with(['.', ')']) {
        return format!("{}\\{}", &s[..digits], &s[digits..]);
    }
    if s.starts_with(['#', '+', '-', '=']) {
        return format!("\\{s}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_model::{BlockAttrs, IdGen, Mark};

    fn doc(items: Vec<(BlockKind, &str, Vec<Mark>)>) -> Document {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let blocks = items.into_iter().map(|(k, t, marks)| m.new_block(BlockAttrs::new(k), t).with_marks(marks)).collect();
        Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
    }

    #[test]
    fn tables() {
        let mut m = Document::new();
        let rows = |v: &[[&str; 2]]| v.iter().map(|r| r.map(String::from).to_vec()).collect::<Vec<_>>();
        let mut blocks = pw_model::table_blocks(&mut m, 1, &rows(&[["月", "数"], ["a|b\nc", "12"]]), 2, true);
        blocks.extend(pw_model::table_blocks(&mut m, 2, &rows(&[["あ", ""]]), 2, false));
        let d = Document::from_blocks(blocks, pw_model::IdGen::fixed(1)).unwrap();
        assert_eq!(
            write(&d, "images"),
            "| 月 | 数 |\n| --- | ---: |\n| a\\|b<br>c | 12 |\n\n|  |  |\n| --- | --- |\n| あ |  |\n"
        );
    }

    #[test]
    fn a_colon_after_the_first_note() {
        let (t, m) = pw_model::read_source("<footnote>注</footnote>: 本文<footnote>二</footnote>: 続き");
        let d = doc(vec![(BlockKind::Paragraph, &t, m)]);
        assert_eq!(write(&d, "images"), "[^1]\\: 本文[^2]: 続き\n\n[^1]: 注\n[^2]: 二\n");
    }

    #[test]
    fn page_breaks() {
        let li = BlockKind::ListItem { ordered: true, depth: 0 };
        let mut d = doc(vec![(BlockKind::Paragraph, "一", vec![]), (BlockKind::Heading(2), "二", vec![]), (li, "三", vec![]), (li, "四", vec![])]);
        for i in [1, 3] {
            let id = d.blocks()[i].id.clone();
            let op = d.set_page_break_op(&id, true).unwrap().unwrap();
            d.apply(pw_model::Transaction { ops: vec![op], ..pw_model::Transaction::user() }).unwrap();
        }
        let b = "<div style=\"page-break-before: always\"></div>\n\n";
        assert_eq!(write(&d, "images"), format!("一\n\n{b}## 二\n\n1. 三\n\n{b}2. 四\n"));
    }

    #[test]
    fn blocks_and_lists() {
        let li = |ordered, depth| BlockKind::ListItem { ordered, depth };
        let d = doc(vec![
            (BlockKind::Heading(2), "見出し", vec![]),
            (BlockKind::Paragraph, "本文", vec![]),
            (BlockKind::Paragraph, "", vec![]),
            (li(true, 0), "一", vec![]),
            (li(false, 1), "内", vec![]),
            (li(true, 0), "二", vec![]),
            (li(false, 0), "点", vec![]),
            (li(false, 3), "飛んだ深さ", vec![]),
            (BlockKind::Paragraph, "後", vec![]),
        ]);
        assert_eq!(write(&d, "images"), "## 見出し\n\n本文\n\n1. 一\n   - 内\n2. 二\n- 点\n  - 飛んだ深さ\n\n後\n");
    }

    #[test]
    fn pictures() {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let image = crate::images::image_data("a.png", None, vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        let p = pw_model::Picture { alt: "窓 [1]".into(), ..pw_model::Picture::new(image, 500) };
        let blocks = vec![m.new_block(BlockAttrs::new(BlockKind::Paragraph), "前"), m.new_block(BlockAttrs::picture(p), "")];
        let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        assert_eq!(write(&d, "夏の たより_images"), "前\n\n![窓 \\[1\\]](<夏の%20たより_images/a.png>)\n");
    }

    #[test]
    fn marks() {
        let p = |t, marks| write(&doc(vec![(BlockKind::Paragraph, t, marks)]), "images");
        assert_eq!(p("これは太字だ", vec![Mark::new(MarkKind::Bold, 3..5)]), "これは**太字**だ\n");
        // Bold text that starts or ends with punctuation is not read as a mark when written with symbols
        assert_eq!(p("これは「太字」だ", vec![Mark::new(MarkKind::Bold, 3..7)]), "これは<strong>「太字」</strong>だ\n");
        // When marks follow one another, use elements so that the symbols do not run together
        assert_eq!(
            p("太斜", vec![Mark::new(MarkKind::Bold, 0..1), Mark::new(MarkKind::Italic, 1..2)]),
            "<strong>太</strong><em>斜</em>\n"
        );
        assert_eq!(
            p("見る", vec![Mark::new(MarkKind::Link("https://example.com/a(b)".into()), 0..2)]),
            "[見る](<https://example.com/a(b)>)\n"
        );
    }

    #[test]
    fn formulas_and_readings() {
        let p = |src: &str| {
            let (t, m) = pw_model::read_source(src);
            write(&doc(vec![(BlockKind::Paragraph, t.as_str(), m)]), "images")
        };
        assert_eq!(p("式 $x^2$ と 5$"), "式 $x^2$ と 5\\$\n");
        assert_eq!(p("$$a|b$$"), "$$a|b$$\n");
        assert_eq!(p("<ruby>図<rt>と</rt>書<rt>しょ</rt></ruby>へ"), "<ruby>図<rt>と</rt>書<rt>しょ</rt></ruby>へ\n");
    }

    #[test]
    fn footnotes() {
        let (t, m) = pw_model::read_source("語<footnote>一*つ*</footnote>と<footnote>二つ</footnote>。");
        let md = write(&doc(vec![(BlockKind::Paragraph, t.as_str(), m)]), "images");
        assert_eq!(md, "語[^1]と[^2]。\n\n[^1]: 一\\*つ\\*\n[^2]: 二つ\n");
    }

    #[test]
    fn special_characters_stay_text() {
        let p = |t| write(&doc(vec![(BlockKind::Paragraph, t, vec![])]), "images");
        assert_eq!(p("a*b_c <x>"), "a\\*b\\_c \\<x\\>\n");
        assert_eq!(p("# 見出しではない"), "\\# 見出しではない\n");
        assert_eq!(p("- 点ではない"), "\\- 点ではない\n");
        assert_eq!(p("2026. 番号ではない"), "2026\\. 番号ではない\n");
        assert_eq!(p("    コードではない"), "&#32;   コードではない\n");
        assert_eq!(p("　字下げ"), "　字下げ\n");
    }
}
