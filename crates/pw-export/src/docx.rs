//! Export to docx. Transfers the structure of the text (headings, paragraphs, lists, marks) and leaves
//! pagination to the word processor.
//!
//! Only the parts needed are written, by our own code. The order of elements follows the specification
//! (ECMA-376); with a different order, a word processor may consider the file broken.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use epub_multi::escape;
use pw_model::{Block, BlockKind, Document, Grid, GridCell, ImageData, MarkKind, Mode, table_range};
use zip::write::SimpleFileOptions;

use crate::flow::{Segment, segments};
use crate::images::Images;
use crate::typeset::Typeset;

/// Bullets (number of the numbering definition). For ordered lists a new one is made for each run, starting
/// at 2 (so that numbers start from 1).
const BULLETS: usize = 1;
const LINK_COLOR: &str = "2F43A3";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const W_NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
const M_NS: &str = "xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const A_PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const PKG_NS: &str = "http://schemas.openxmlformats.org/package/2006";
const CT: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";

/// 0.1mm → twip (1/1440 inch).
/// Setting that breaks the page before a paragraph (inside `w:pPr`, after the style and before numbering,
/// borders and alignment).
const BREAK: &str = "<w:pageBreakBefore/>";

fn twip(v: u16) -> i32 {
    (f64::from(v) / 254.0 * 1440.0).round() as i32
}

fn fonts(name: &str) -> String {
    let name = escape(name);
    format!("<w:rFonts w:ascii=\"{name}\" w:hAnsi=\"{name}\" w:eastAsia=\"{name}\"/>")
}

/// Pictures to include (original file name, data, form for docx; `None` if it cannot be shown).
type MediaFile<'a> = (&'a str, &'a ImageData, Option<(pw_image::Format, Vec<u8>)>);

/// What the text refers to.
#[derive(Default)]
struct Refs<'a> {
    /// The destinations of external links.
    links: Vec<&'a str>,
    /// The text of footnotes (numbered from 1).
    notes: Vec<&'a str>,
}

/// Turns a document into docx.
pub fn write(doc: &Document, title: &str) -> Result<Vec<u8>, String> {
    let mut body = String::new();
    // Targets of external links (relationship IDs start at rIdL1)
    let mut refs = Refs::default();
    // The ordered list now running (definition number per depth)
    let mut open: Vec<Option<usize>> = Vec::new();
    let mut lists = BULLETS;
    let mut in_table = 0;
    let images = Images::of(doc);
    let files: Vec<MediaFile> =
        images.files().map(|(d, n)| (n, d, d.size().and_then(|_| pw_image::plain(d.bytes())))).collect();
    let mut drawings = 0;
    // The lines of the table of contents, and the page numbers of the headings. The headings get marks for
    // the table of contents to point at
    let toc = doc.toc().filter(|_| doc.mode == Mode::Yokogaki).map(|(_, t)| doc.toc_lines(t.depth)).unwrap_or_default();
    let numbers = if toc.is_empty() { Default::default() } else { crate::layout::heading_pages(doc) };
    // The page break of a table of contents that shows nothing is put on the next paragraph
    let mut carry = false;
    for (i, b) in doc.blocks().iter().enumerate() {
        if i < in_table {
            continue;
        }
        let page = if doc.page_break_at(i) || std::mem::take(&mut carry) { BREAK } else { "" };
        if let BlockKind::Toc(t) = b.kind() {
            open.clear();
            if toc.is_empty() {
                carry = !page.is_empty() && i > 0;
            } else {
                contents(&mut body, doc, t, &toc, &numbers, page);
            }
            continue;
        }
        if let Some(r) = table_range(doc.blocks(), i) {
            // Word joins adjacent tables into one and does not accept a document that ends with a table, so
            // put an empty paragraph between them and at the end
            let next = doc.blocks().get(r.end);
            open.clear();
            table(&mut body, &doc.blocks()[r.clone()], doc, &mut refs, page);
            if next.is_none_or(|b| b.kind().cell().is_some()) {
                body.push_str("<w:p/>");
            }
            in_table = r.end;
            continue;
        }
        if let Some(p) = b.picture() {
            open.clear();
            let at = files.iter().position(|f| *f.1 == p.image && f.2.is_some());
            drawings += 1;
            picture(&mut body, p, at, drawings, doc, page);
            continue;
        }
        body.push_str("<w:p>");
        match b.kind() {
            BlockKind::Heading(l) => {
                let _ = write!(body, "<w:pPr><w:pStyle w:val=\"Heading{l}\"/>{page}</w:pPr>");
            }
            BlockKind::ListItem { ordered, depth } => {
                // Lists in Word have at most 9 levels
                let depth = usize::from(depth).min(8);
                open.truncate(depth + 1);
                open.resize(depth + 1, None);
                let id = if ordered {
                    *open[depth].get_or_insert_with(|| {
                        lists += 1;
                        lists
                    })
                } else {
                    open[depth] = None;
                    BULLETS
                };
                let _ = write!(
                    body,
                    "<w:pPr>{page}<w:numPr><w:ilvl w:val=\"{depth}\"/><w:numId w:val=\"{id}\"/></w:numPr></w:pPr>"
                );
            }
            BlockKind::Paragraph | BlockKind::Cell(_) | BlockKind::Picture | BlockKind::Toc(_) if page.is_empty() => {}
            BlockKind::Paragraph | BlockKind::Cell(_) | BlockKind::Picture | BlockKind::Toc(_) => {
                let _ = write!(body, "<w:pPr>{page}</w:pPr>");
            }
        }
        if !matches!(b.kind(), BlockKind::ListItem { .. }) {
            open.clear();
        }
        let mark = toc.binary_search_by_key(&i, |l| l.block).ok();
        if let Some(n) = mark {
            let _ = write!(body, "<w:bookmarkStart w:id=\"{n}\" w:name=\"{}\"/>", toc_mark(n));
        }
        inline(&mut body, b, &mut refs, false, half_points(doc, b.kind()));
        if let Some(n) = mark {
            let _ = write!(body, "<w:bookmarkEnd w:id=\"{n}\"/>");
        }
        body.push_str("</w:p>");
    }

    let document = format!(
        "{HEAD}<w:document {W_NS} {M_NS} xmlns:r=\"{R_NS}\"><w:body>{body}{}</w:body></w:document>",
        section(doc)
    );
    let mut rels = String::new();
    for (i, part) in ["styles", "numbering", "settings"].iter().enumerate() {
        let _ = write!(rels, "<Relationship Id=\"rId{}\" Type=\"{R_NS}/{part}\" Target=\"{part}.xml\"/>", i + 1);
    }
    if !refs.notes.is_empty() {
        let _ = write!(rels, "<Relationship Id=\"rIdN\" Type=\"{R_NS}/footnotes\" Target=\"footnotes.xml\"/>");
    }
    for (i, url) in refs.links.iter().enumerate() {
        let _ = write!(
            rels,
            "<Relationship Id=\"rIdL{}\" Type=\"{R_NS}/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
            i + 1,
            escape(url)
        );
    }
    let mut kinds: Vec<pw_image::Format> = Vec::new();
    for (i, (_, _, data)) in files.iter().enumerate() {
        let Some((f, _)) = data else { continue };
        let _ = write!(rels, "<Relationship Id=\"rIdP{0}\" Type=\"{R_NS}/image\" Target=\"media/image{0}.{1}\"/>", i + 1, f.extension());
        if !kinds.contains(f) {
            kinds.push(*f);
        }
    }
    let kinds: String =
        kinds.iter().map(|f| format!("<Default Extension=\"{}\" ContentType=\"{}\"/>", f.extension(), f.media_type())).collect();
    let (note_type, note_settings) = if refs.notes.is_empty() {
        (String::new(), "")
    } else {
        (
            format!("<Override PartName=\"/word/footnotes.xml\" ContentType=\"{CT}.footnotes+xml\"/>"),
            "<w:footnotePr><w:footnote w:id=\"-1\"/><w:footnote w:id=\"0\"/></w:footnotePr>",
        )
    };
    let types = format!(
        "{HEAD}<Types xmlns=\"{PKG_NS}/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>{kinds}\
<Override PartName=\"/word/document.xml\" ContentType=\"{CT}.document.main+xml\"/>\
<Override PartName=\"/word/styles.xml\" ContentType=\"{CT}.styles+xml\"/>\
<Override PartName=\"/word/numbering.xml\" ContentType=\"{CT}.numbering+xml\"/>\
<Override PartName=\"/word/settings.xml\" ContentType=\"{CT}.settings+xml\"/>{note_type}\
<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
</Types>"
    );
    let root = format!(
        "<Relationship Id=\"rId1\" Type=\"{R_NS}/officeDocument\" Target=\"word/document.xml\"/>\
<Relationship Id=\"rId2\" Type=\"{PKG_NS}/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>"
    );
    let relationships = |r: &str| format!("{HEAD}<Relationships xmlns=\"{PKG_NS}/relationships\">{r}</Relationships>");
    // Specify the layout of Word 2013 and later, so that it does not open in compatibility mode
    let settings = format!(
        "{HEAD}<w:settings {W_NS}>{note_settings}<w:compat><w:compatSetting w:name=\"compatibilityMode\" \
w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>"
    );

    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in [
        ("[Content_Types].xml", types),
        ("_rels/.rels", relationships(&root)),
        ("docProps/core.xml", core_props(doc, title)),
        ("word/document.xml", document),
        ("word/_rels/document.xml.rels", relationships(&rels)),
        ("word/styles.xml", styles(doc)),
        ("word/numbering.xml", numbering(lists, Typeset::of_doc(doc))),
        ("word/settings.xml", settings),
    ] {
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file(name, options).map_err(|e| e.to_string())?;
        z.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
    }
    if !refs.notes.is_empty() {
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file("word/footnotes.xml", options).map_err(|e| e.to_string())?;
        z.write_all(footnotes(&refs.notes).as_bytes()).map_err(|e| e.to_string())?;
    }
    for (i, (_, _, data)) in files.iter().enumerate() {
        let Some((f, data)) = data else { continue };
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        z.start_file(format!("word/media/image{}.{}", i + 1, f.extension()), options).map_err(|e| e.to_string())?;
        z.write_all(data).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}

/// The name of the mark through which the table of contents points at a heading (the same form as those Word
/// makes).
fn toc_mark(n: usize) -> String {
    format!("_Toc{:08}", n + 1)
}

/// The table of contents. Written as a table of contents of Word, so that it can be updated in Word. The
/// lines and numbers in it are those laid out by Lenpitsu.
fn contents(s: &mut String, doc: &Document, t: pw_model::Toc, lines: &[pw_model::TocLine], numbers: &std::collections::HashMap<usize, usize>, page: &str) {
    s.push_str("<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val=\"Table of Contents\"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent>");
    let mut page = page;
    if t.title {
        let _ = write!(
            s,
            "<w:p><w:pPr><w:pStyle w:val=\"TOCHeading\"/>{}</w:pPr><w:r><w:t>{}</w:t></w:r></w:p>",
            std::mem::take(&mut page),
            escape(doc.toc_title())
        );
    }
    let field = |kind: &str| format!("<w:r><w:fldChar w:fldCharType=\"{kind}\"/></w:r>");
    for (n, l) in lines.iter().enumerate() {
        let mark = toc_mark(n);
        let _ = write!(s, "<w:p><w:pPr><w:pStyle w:val=\"TOC{}\"/>{}</w:pPr>", l.level, std::mem::take(&mut page));
        if n == 0 {
            let _ = write!(s, "{}<w:r><w:instrText xml:space=\"preserve\"> TOC \\o \"1-{}\" \\h </w:instrText></w:r>{}", field("begin"), t.depth, field("separate"));
        }
        let _ = write!(s, "<w:hyperlink w:anchor=\"{mark}\"><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>", escape(&l.text));
        if let Some(p) = numbers.get(&l.block) {
            let _ = write!(
                s,
                "<w:r><w:tab/></w:r>{}<w:r><w:instrText xml:space=\"preserve\"> PAGEREF {mark} \\h </w:instrText></w:r>{}<w:r><w:t>{p}</w:t></w:r>{}",
                field("begin"),
                field("separate"),
                field("end")
            );
        }
        s.push_str("</w:hyperlink>");
        if n + 1 == lines.len() {
            s.push_str(&field("end"));
        }
        s.push_str("</w:p>");
    }
    s.push_str("</w:sdtContent></w:sdt>");
}

/// The text of footnotes. The first two are the separator line and the line used when continuing on the next
/// page.
fn footnotes(notes: &[&str]) -> String {
    let mut s = format!("{HEAD}<w:footnotes {W_NS}>");
    for (id, kind, mark) in [(-1, "separator", "separator"), (0, "continuationSeparator", "continuationSeparator")] {
        let _ = write!(s, "<w:footnote w:type=\"{kind}\" w:id=\"{id}\"><w:p><w:r><w:{mark}/></w:r></w:p></w:footnote>");
    }
    for (i, t) in notes.iter().enumerate() {
        let _ = write!(
            s,
            "<w:footnote w:id=\"{}\"><w:p><w:pPr><w:pStyle w:val=\"FootnoteText\"/></w:pPr>\
<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteRef/></w:r>\
<w:r><w:t xml:space=\"preserve\"> {}</w:t></w:r></w:p></w:footnote>",
            i + 1,
            escape(t)
        );
    }
    s.push_str("</w:footnotes>");
    s
}

/// A table. Column widths are equal.
fn table<'a>(s: &mut String, blocks: &'a [Block], doc: &Document, refs: &mut Refs<'a>, page: &str) {
    let colors = doc.look.as_ref().map(|l| l.colors.clone()).unwrap_or_default();
    let [line, ground] = [colors.line, colors.ground].map(|c| crate::look::hex(c).to_uppercase());
    let grid = Grid::of(blocks);
    let numeric = grid.numeric_cols(blocks);
    let p = doc.page_setup();
    let measure = twip(p.width) - twip(p.left) - twip(p.right);
    let col = measure / i32::from(grid.cols.max(1));
    s.push_str("<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblBorders>");
    for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
        let _ = write!(s, "<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"{line}\"/>");
    }
    s.push_str("</w:tblBorders><w:tblLayout w:type=\"fixed\"/></w:tblPr><w:tblGrid>");
    for _ in 0..grid.cols {
        let _ = write!(s, "<w:gridCol w:w=\"{col}\"/>");
    }
    s.push_str("</w:tblGrid>");
    let mut header_rows = true;
    let mut cells = grid.cells.iter().peekable();
    // Cells continuing from the row above (starting column → remaining rows, columns taken, whether a
    // heading)
    let mut below: std::collections::BTreeMap<u16, (u16, u16, bool)> = Default::default();
    for r in 0..grid.rows {
        let mut row: Vec<(u16, Option<&GridCell>)> = below.keys().map(|c| (*c, None)).collect();
        while let Some(c) = cells.next_if(|c| c.cell.row == r) {
            row.push((c.cell.col, Some(c)));
        }
        row.sort_by_key(|x| x.0);
        header_rows &= row.iter().all(|(_, c)| c.is_some_and(|c| c.cell.header));
        s.push_str("<w:tr>");
        if header_rows {
            s.push_str("<w:trPr><w:tblHeader/></w:trPr>");
        }
        for (at, c) in row {
            let (cols, header, merge) = match c {
                Some(c) => (c.cell.cols, c.cell.header, if c.cell.rows > 1 { "<w:vMerge w:val=\"restart\"/>" } else { "" }),
                None => {
                    let b = &below[&at];
                    (b.1, b.2, "<w:vMerge/>")
                }
            };
            let _ = write!(s, "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>", col * i32::from(cols));
            if cols > 1 {
                let _ = write!(s, "<w:gridSpan w:val=\"{cols}\"/>");
            }
            s.push_str(merge);
            if header {
                let _ = write!(s, "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{ground}\"/>");
            }
            s.push_str("</w:tcPr>");
            for b in c.map_or(&[][..], |c| &blocks[c.blocks.clone()]) {
                s.push_str("<w:p>");
                // A page break before a table is put on its first paragraph
                let page = if std::ptr::eq(b, &blocks[0]) { page } else { "" };
                let right = if cols == 1 && numeric[usize::from(at)] { "<w:jc w:val=\"right\"/>" } else { "" };
                // The space between "standard" paragraphs does not apply inside cells
                let gap = if doc.look.is_some() && doc.mode == Mode::Yokogaki { NO_GAP } else { "" };
                if !page.is_empty() || !right.is_empty() || !gap.is_empty() {
                    let _ = write!(s, "<w:pPr>{page}{gap}{right}</w:pPr>");
                }
                inline(s, b, refs, header, half_points(doc, b.kind()));
                s.push_str("</w:p>");
            }
            if c.is_none() {
                s.push_str("<w:p/>");
            }
            s.push_str("</w:tc>");
            if let Some(c) = c.filter(|c| c.cell.rows > 1) {
                below.insert(at, (c.cell.rows, cols, header));
            }
        }
        below.retain(|_, b| {
            b.0 -= 1;
            b.0 > 0
        });
        s.push_str("</w:tr>");
    }
    s.push_str("</w:tbl>");
}

/// A picture paragraph. `at` is the number of the picture (relationship IDs start at `rIdP1`). For a picture
/// that cannot be shown, only a dotted frame and its name appear.
fn picture(s: &mut String, p: &pw_model::Picture, at: Option<usize>, id: usize, doc: &Document, brk: &str) {
    let alt = escape(if p.decorative { "" } else { &p.alt });
    let Some(at) = at else {
        let _ = write!(s, "<w:p><w:pPr>{brk}<w:pBdr>");
        for side in ["top", "left", "bottom", "right"] {
            let _ = write!(s, "<w:{side} w:val=\"dashed\" w:sz=\"6\" w:space=\"8\" w:color=\"B0AB9F\"/>");
        }
        let _ = write!(
            s,
            "</w:pBdr><w:jc w:val=\"center\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t><w:br/><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            escape(&pw_i18n::tr("picture-unshown")),
            escape(p.image.name())
        );
        return;
    };
    // The unit of length is 1/12700 point (635 times a twip). Make it fit on one page
    let page = doc.page_setup();
    let measure = f64::from(twip(page.width) - twip(page.left) - twip(page.right)) * 635.0;
    let tall = f64::from(twip(page.height) - twip(page.top) - twip(page.bottom)) * 635.0 * 0.98;
    let ratio = f64::from(p.image.ratio());
    let w = (measure * f64::from(p.width) / 1000.0).min(tall / ratio);
    let (cx, cy) = (w.round() as i64, (w * ratio).round() as i64);
    let _ = write!(
        s,
        "<w:p><w:pPr>{brk}<w:jc w:val=\"center\"/></w:pPr><w:r><w:drawing>\
<wp:inline xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
<wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{id}\" name=\"Picture {id}\" descr=\"{alt}\"/>\
<wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a=\"{A_NS}\" noChangeAspect=\"1\"/></wp:cNvGraphicFramePr>\
<a:graphic xmlns:a=\"{A_NS}\"><a:graphicData uri=\"{A_PIC}\"><pic:pic xmlns:pic=\"{A_PIC}\">\
<pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"Picture {id}\"/><pic:cNvPicPr/></pic:nvPicPr>\
<pic:blipFill><a:blip r:embed=\"rIdP{}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
<pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
        at + 1
    );
}

/// Paper, margins and text direction.
fn section(doc: &Document) -> String {
    let p = doc.page_setup();
    let mut s = format!("<w:sectPr><w:pgSz w:w=\"{}\" w:h=\"{}\"", twip(p.width), twip(p.height));
    if p.is_landscape() {
        s.push_str(" w:orient=\"landscape\"");
    }
    let _ = write!(
        s,
        "/><w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"{}\" w:footer=\"{}\" w:gutter=\"0\"/>",
        twip(p.top),
        twip(p.right),
        twip(p.bottom),
        twip(p.left),
        twip(p.top) / 2,
        twip(p.bottom) / 2
    );
    if doc.mode == Mode::Genko {
        s.push_str("<w:textDirection w:val=\"tbRl\"/>");
    }
    s.push_str("</w:sectPr>");
    s
}

/// Leaves no space after the paragraph.
const NO_GAP: &str = "<w:spacing w:after=\"0\"/>";

/// Size of headings (half points, when the body text is 10pt).
const HEADINGS: [u32; 6] = [32, 26, 22, 22, 22, 22];

/// Character size (half points).
fn half_points(doc: &Document, kind: BlockKind) -> u32 {
    let v = match kind {
        BlockKind::Heading(l) => match doc.look.as_ref().filter(|_| doc.mode == Mode::Yokogaki) {
            Some(look) => (u32::from(look.head(l).size) + 2) / 5,
            None => HEADINGS[usize::from(l.clamp(1, 6)) - 1],
        },
        _ => 20,
    };
    (v * u32::from(doc.horizontal_text().unwrap_or_default().size) / 100).max(2)
}

/// The heading font. If the look is set to "Same as the text", that of the text.
fn heading_font(doc: &Document, t: &Typeset) -> String {
    let as_body = doc.look.as_ref().is_some_and(|l| l.body_heading);
    fonts(match (&doc.fonts.heading, as_body) {
        (Some(f), _) => f,
        (None, true) => doc.fonts.body.as_deref().unwrap_or(&t.output.docx_serif),
        (None, false) => &t.output.docx_sans,
    })
}

fn styles(doc: &Document) -> String {
    let t = Typeset::of_doc(doc);
    // Japanese and Chinese are written in the form word processors use (such as `zh-CN`)
    let own = pw_i18n::language_of_locale(&t.output.docx_east_asia).as_ref() == Some(&t.language);
    let lang = match doc.meta.language.as_str() {
        "" => t.output.docx_east_asia.clone(),
        l if own && pw_i18n::language_of_locale(l).as_ref() == Some(&t.language) => t.output.docx_east_asia.clone(),
        l => escape(l),
    };
    // Sizes are in half points, line spacing in 1/20 points. For documents that do not specify it, line
    // spacing is left to the default of the word processor
    let size = half_points(doc, BlockKind::Paragraph);
    let spacing = doc.horizontal_text().map_or_else(String::new, |t| {
        format!("<w:pPr><w:spacing w:line=\"{}\" w:lineRule=\"atLeast\"/></w:pPr>", u32::from(t.pitch) * 2)
    });
    // 0.1 of a character, in units of 1/20 point (the size of the text is in units of 0.1 point)
    let tenths = |v: u16| u32::from(v) * u32::from(doc.horizontal_text().unwrap_or_default().size) / 5;
    let gap = match doc.look.as_ref().filter(|_| doc.mode == Mode::Yokogaki) {
        Some(l) => format!("<w:pPr><w:spacing w:after=\"{}\"/></w:pPr>", tenths(l.gap)),
        None => String::new(),
    };
    let mut s = format!(
        "{HEAD}<w:styles {W_NS}><w:docDefaults><w:rPrDefault><w:rPr>{}<w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/>\
<w:lang w:val=\"{lang}\" w:eastAsia=\"{}\"/></w:rPr></w:rPrDefault><w:pPrDefault>{spacing}</w:pPrDefault></w:docDefaults>\
<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/>{gap}</w:style>",
        fonts(doc.fonts.body.as_deref().unwrap_or(&t.output.docx_serif)),
        t.output.docx_east_asia
    );
    let heading = heading_font(doc, t);
    for i in 0..HEADINGS.len() {
        let (l, size) = (i + 1, half_points(doc, BlockKind::Heading(i as u8 + 1)));
        let (mut spacing, mut bold, mut color) = ("<w:spacing w:before=\"200\" w:after=\"100\"/>".to_string(), "<w:b/><w:bCs/>", String::new());
        if let Some(look) = &doc.look {
            let h = look.head(l as u8);
            if doc.mode == Mode::Yokogaki {
                spacing = format!("<w:spacing w:before=\"{}\" w:after=\"{}\"/>{}", tenths(h.before), tenths(h.after), if h.center { "<w:jc w:val=\"center\"/>" } else { "" });
                bold = if h.bold { bold } else { "" };
            }
            let c = look.color(l as u8);
            if c != [0; 3] {
                color = format!("<w:color w:val=\"{}\"/>", crate::look::hex(c).to_uppercase());
            }
        }
        let _ = write!(
            s,
            "<w:style w:type=\"paragraph\" w:styleId=\"Heading{l}\"><w:name w:val=\"heading {l}\"/><w:basedOn w:val=\"Normal\"/>\
<w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/>{spacing}\
<w:outlineLvl w:val=\"{i}\"/></w:pPr><w:rPr>{heading}{bold}{color}<w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/></w:rPr></w:style>"
        );
    }
    let note = (size * 4 / 5).max(2);
    let no_gap = if gap.is_empty() { "" } else { NO_GAP };
    let flat = if gap.is_empty() { String::new() } else { format!("<w:pPr>{NO_GAP}</w:pPr>") };
    let _ = write!(
        s,
        "<w:style w:type=\"paragraph\" w:styleId=\"FootnoteText\"><w:name w:val=\"footnote text\"/><w:basedOn w:val=\"Normal\"/>{flat}\
<w:rPr><w:sz w:val=\"{note}\"/><w:szCs w:val=\"{note}\"/></w:rPr></w:style>\
<w:style w:type=\"character\" w:styleId=\"FootnoteReference\"><w:name w:val=\"footnote reference\"/>\
<w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr></w:style>"
    );
    if doc.toc().is_some() {
        let p = doc.page_setup();
        let right = twip(p.width) - twip(p.left) - twip(p.right);
        let title = half_points(doc, BlockKind::Heading(2));
        let _ = write!(
            s,
            "<w:style w:type=\"paragraph\" w:styleId=\"TOCHeading\"><w:name w:val=\"TOC Heading\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/>\
<w:pPr><w:keepNext/><w:spacing w:before=\"200\" w:after=\"100\"/></w:pPr><w:rPr>{heading}<w:b/><w:bCs/><w:sz w:val=\"{title}\"/><w:szCs w:val=\"{title}\"/></w:rPr></w:style>"
        );
        for l in 1..=3 {
            let bold = if l == 1 { format!("<w:rPr>{heading}<w:b/><w:bCs/></w:rPr>") } else { String::new() };
            let _ = write!(
                s,
                "<w:style w:type=\"paragraph\" w:styleId=\"TOC{l}\"><w:name w:val=\"toc {l}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/>\
<w:pPr><w:tabs><w:tab w:val=\"right\" w:leader=\"dot\" w:pos=\"{right}\"/></w:tabs>{no_gap}<w:ind w:left=\"{}\"/></w:pPr>{bold}</w:style>",
                (l - 1) * size * 12
            );
        }
    }
    s.push_str("</w:styles>");
    s
}

/// List definitions. `BULLETS` is bullets; those after it up to `last` are numbered.
fn numbering(last: usize, t: &Typeset) -> String {
    let mut s = format!("{HEAD}<w:numbering {W_NS}>");
    for id in BULLETS..=last {
        let _ = write!(s, "<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"multilevel\"/>");
        for l in 0..9 {
            let (format, text) = match (id == BULLETS, l) {
                (true, _) => ("bullet", Typeset::bullet(&t.paragraph.bullets_page, l as u8).to_string()),
                (false, _) => ("decimal", format!("%{}.", l + 1)),
            };
            let _ = write!(
                s,
                "<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{format}\"/><w:lvlText w:val=\"{text}\"/>\
<w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"420\"/></w:pPr></w:lvl>",
                420 * (l + 1)
            );
        }
        s.push_str("</w:abstractNum>");
    }
    for id in BULLETS..=last {
        let _ = write!(s, "<w:num w:numId=\"{id}\"><w:abstractNumId w:val=\"{id}\"/></w:num>");
    }
    s.push_str("</w:numbering>");
    s
}

/// Text and marks. With `bold`, all of it is bold (table headings). `size` is the character size (half
/// points).
fn inline<'a>(s: &mut String, b: &'a Block, refs: &mut Refs<'a>, bold: bool, size: u32) {
    let segs = segments(b);
    let mut i = 0;
    while i < segs.len() {
        let seg = &segs[i];
        // For furigana, combine all segments in the range into one element
        let len = match seg.ruby {
            Some(_) => segs[i..].iter().position(|x| x.ruby_end).map_or(1, |n| n + 1),
            None => 1,
        };
        let part = &segs[i..i + len];
        i += len;
        if part.iter().all(|x| x.is_blank()) {
            continue;
        }
        let link = part.iter().flat_map(|x| &x.kinds).find_map(|k| match k {
            MarkKind::Link(url) => Some(url.as_str()),
            _ => None,
        });
        if let Some(url) = link {
            let i = refs.links.iter().position(|l| *l == url).unwrap_or_else(|| {
                refs.links.push(url);
                refs.links.len() - 1
            });
            let _ = write!(s, "<w:hyperlink r:id=\"rIdL{}\">", i + 1);
        }
        match seg.ruby {
            Some(rt) => {
                let small = (size / 2).max(2);
                let _ = write!(
                    s,
                    "<w:r><w:ruby><w:rubyPr><w:rubyAlign w:val=\"distributeSpace\"/><w:hps w:val=\"{small}\"/><w:hpsRaise w:val=\"{}\"/>\
<w:hpsBaseText w:val=\"{size}\"/><w:lid w:val=\"ja-JP\"/></w:rubyPr><w:rt><w:r><w:rPr><w:sz w:val=\"{small}\"/><w:szCs w:val=\"{small}\"/></w:rPr>\
<w:t xml:space=\"preserve\">{}</w:t></w:r></w:rt><w:rubyBase>",
                    size * 9 / 10,
                    escape(rt)
                );
                for x in part {
                    run(s, x, bold, refs);
                }
                s.push_str("</w:rubyBase></w:ruby></w:r>");
            }
            None => run(s, seg, bold, refs),
        }
        if link.is_some() {
            s.push_str("</w:hyperlink>");
        }
    }
}

/// One run of characters with the same marks.
fn run<'a>(s: &mut String, seg: &Segment<'a>, bold: bool, refs: &mut Refs<'a>) {
    if let Some((latex, display)) = seg.math {
        s.push_str(&crate::math::omml(latex, display));
        return;
    }
    if let Some(t) = seg.note {
        refs.notes.push(t);
        let id = refs.notes.len();
        let _ = write!(s, "<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteReference w:id=\"{id}\"/></w:r>");
        return;
    }
    if seg.is_blank() {
        return;
    }
    let has = |k: MarkKind| seg.kinds.contains(&&k);
    let link = seg.kinds.iter().any(|k| matches!(k, MarkKind::Link(_)));
    let mut props = String::new();
    if let Some(f) = seg.kinds.iter().find_map(|k| match k {
        MarkKind::Font(f) => Some(f),
        _ => None,
    }) {
        props.push_str(&fonts(f));
    }
    if bold || has(MarkKind::Bold) {
        props.push_str("<w:b/><w:bCs/>");
    }
    if has(MarkKind::Italic) {
        props.push_str("<w:i/><w:iCs/>");
    }
    if has(MarkKind::Strike) {
        props.push_str("<w:strike/>");
    }
    if link {
        let _ = write!(props, "<w:color w:val=\"{LINK_COLOR}\"/>");
    }
    if has(MarkKind::Underline) || link {
        props.push_str("<w:u w:val=\"single\"/>");
    }
    if has(MarkKind::Superscript) {
        props.push_str("<w:vertAlign w:val=\"superscript\"/>");
    } else if has(MarkKind::Subscript) {
        props.push_str("<w:vertAlign w:val=\"subscript\"/>");
    }
    s.push_str("<w:r>");
    if !props.is_empty() {
        let _ = write!(s, "<w:rPr>{props}</w:rPr>");
    }
    // Tabs are written as an element, not as a character
    for (i, t) in seg.text.split('\t').enumerate() {
        if i > 0 {
            s.push_str("<w:tab/>");
        }
        if !t.is_empty() {
            let _ = write!(s, "<w:t xml:space=\"preserve\">{}</w:t>", escape(t));
        }
    }
    s.push_str("</w:r>");
}

fn core_props(doc: &Document, title: &str) -> String {
    let lang = if doc.meta.language.is_empty() { "ja" } else { &doc.meta.language };
    format!(
        "{HEAD}<cp:coreProperties xmlns:cp=\"{PKG_NS}/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
<dc:title>{}</dc:title><dc:creator>{}</dc:creator><dc:language>{}</dc:language></cp:coreProperties>",
        escape(title),
        escape(&doc.meta.author),
        escape(lang)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_model::{BlockAttrs, IdGen, Mark};
    use std::io::Read;

    #[test]
    fn tables() {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let rows = [["月", "数"], ["4 月", "12"], ["5 月", "3"]].map(|r| r.map(String::from).to_vec());
        let mut blocks = pw_model::table_blocks(&mut m, 1, &rows, 2, true);
        // Merge the 2nd and 3rd rows of the left column
        blocks.remove(4);
        if let BlockKind::Cell(c) = &mut blocks[2].attrs.kind {
            c.rows = 2;
        }
        let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        let bytes = write(&d, "表").unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut x = String::new();
        z.by_name("word/document.xml").unwrap().read_to_string(&mut x).unwrap();
        let mut r = quick_xml::Reader::from_str(&x);
        while !matches!(r.read_event().unwrap(), quick_xml::events::Event::Eof) {}
        let count = |s: &str| x.matches(s).count();
        assert_eq!((count("<w:tr>"), count("<w:tc>"), count("<w:tblHeader/>")), (3, 6, 1), "{x}");
        assert_eq!((count("<w:vMerge w:val=\"restart\"/>"), count("<w:vMerge/>")), (1, 1), "{x}");
        assert_eq!((count("<w:b/>"), count("w:val=\"right\"")), (2, 3), "{x}");
        assert!(x.contains("</w:tbl><w:p/><w:sectPr>"), "{x}");
    }

    /// The page break setting goes in the required order (after the style, before numbering and alignment).
    /// For a table, it is on the paragraph of the first cell.
    #[test]
    fn page_breaks() {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let item = BlockKind::ListItem { ordered: true, depth: 0 };
        let kinds = [BlockKind::Paragraph, BlockKind::Paragraph, BlockKind::Heading(1), item];
        let mut blocks: Vec<Block> = kinds.into_iter().map(|k| m.new_block(BlockAttrs::new(k), "あ")).collect();
        blocks.extend(pw_model::table_blocks(&mut m, 1, &[vec!["1".into(), "2".into()]], 2, false));
        blocks.push(m.new_block(BlockAttrs::picture(pw_model::Picture::new(crate::images::image_data("m.svg", None, b"<svg/>".to_vec()), 500)), ""));
        blocks.iter_mut().for_each(|b| b.attrs.break_before = true);
        let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(write(&d, "改ページ").unwrap())).unwrap();
        let mut x = String::new();
        z.by_name("word/document.xml").unwrap().read_to_string(&mut x).unwrap();
        for s in [
            "<w:body><w:p><w:r>",
            "<w:pPr><w:pageBreakBefore/></w:pPr>",
            "<w:pStyle w:val=\"Heading1\"/><w:pageBreakBefore/></w:pPr>",
            "<w:pPr><w:pageBreakBefore/><w:numPr>",
            "<w:pPr><w:pageBreakBefore/><w:jc w:val=\"right\"/></w:pPr>",
            "<w:pPr><w:pageBreakBefore/><w:pBdr>",
        ] {
            assert!(x.contains(s), "{s}: {x}");
        }
        assert_eq!(x.matches("<w:pageBreakBefore/>").count(), 5, "最初の段落と、2 つ目のセルには付けない");
    }

    #[test]
    fn pictures() {
        let png = pw_image::Pixels { width: 40, height: 20, rgba: vec![7; 3200] }.to_png().unwrap();
        let image = crate::images::image_data("a.png", None, png.clone());
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let half = pw_model::Picture { alt: "窓 & <本>".into(), ..pw_model::Picture::new(image, 500) };
        let svg = pw_model::Picture::new(crate::images::image_data("m.svg", None, b"<svg/>".to_vec()), 500);
        let blocks = [half.clone(), half, svg].map(|p| m.new_block(BlockAttrs::picture(p), ""));
        let d = Document::from_blocks(blocks.to_vec(), IdGen::fixed(2)).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(write(&d, "画像").unwrap())).unwrap();
        let mut read = |n: &str| {
            let mut v = Vec::new();
            z.by_name(n).unwrap().read_to_end(&mut v).unwrap();
            v
        };
        let x = String::from_utf8(read("word/document.xml")).unwrap();
        let mut r = quick_xml::Reader::from_str(&x);
        while !matches!(r.read_event().unwrap(), quick_xml::events::Event::Eof) {}
        assert_eq!(x.matches("<w:drawing>").count(), 2, "{x}");
        assert!(x.contains("descr=\"窓 &amp; &lt;本&gt;\"") && x.contains("m.svg"), "{x}");
        // The height is half the width
        let size = x.split("<wp:extent cx=\"").nth(1).unwrap();
        let n: Vec<i64> = size.split('"').filter_map(|s| s.parse().ok()).take(2).collect();
        assert!((n[0] - n[1] * 2).abs() <= 2, "{n:?}");
        assert_eq!(read("word/media/image1.png"), png, "同じ画像は 1 つだけ、そのまま入れる");
        assert_eq!(z.file_names().filter(|n| n.as_ref().is_ok_and(|n| n.starts_with("word/media/"))).count(), 1);
    }

    #[test]
    fn formulas_readings_and_fonts() {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let (t, mut marks) = pw_model::read_source("<ruby>図書館<rt>としょかん</rt></ruby>の式 $x^2$");
        marks.push(Mark::new(MarkKind::Font("BIZ UDゴシック".into()), 0..2));
        let (d, dm) = pw_model::read_source("$$\\frac{a}{b}$$");
        let p = BlockAttrs::new(BlockKind::Paragraph);
        let blocks = vec![m.new_block(p.clone(), &t).with_marks(marks), m.new_block(p, &d).with_marks(dm)];
        let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(write(&d, "式").unwrap())).unwrap();
        let mut x = String::new();
        z.by_name("word/document.xml").unwrap().read_to_string(&mut x).unwrap();
        let mut r = quick_xml::Reader::from_str(&x);
        while !matches!(r.read_event().unwrap(), quick_xml::events::Event::Eof) {}
        let count = |s: &str| x.matches(s).count();
        assert_eq!((count("<w:ruby>"), count("<w:rubyBase><w:r><w:rPr><w:rFonts")), (1, 1), "{x}");
        assert_eq!((count("<m:sSup>"), count("<m:oMathPara>"), count("<m:f>"), count("\u{FFFC}")), (1, 1, 1, 0), "{x}");
    }

    #[test]
    fn footnotes_are_real_footnotes() {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let (t, marks) = pw_model::read_source("語<footnote>一 & 二</footnote>と<footnote>三</footnote>。");
        let b = m.new_block(BlockAttrs::new(BlockKind::Paragraph), &t).with_marks(marks);
        let d = Document::from_blocks(vec![b], IdGen::fixed(2)).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(write(&d, "注").unwrap())).unwrap();
        let mut part = |name: &str| {
            let mut x = String::new();
            z.by_name(name).unwrap().read_to_string(&mut x).unwrap();
            let mut r = quick_xml::Reader::from_str(&x);
            while !matches!(r.read_event().unwrap(), quick_xml::events::Event::Eof) {}
            x
        };
        let body = part("word/document.xml");
        assert_eq!(body.matches("<w:footnoteReference ").count(), 2, "{body}");
        assert!(!body.contains('\u{FFFC}') && !body.contains("一 &"));
        let notes = part("word/footnotes.xml");
        assert!(notes.contains("一 &amp; 二") && notes.contains("三"), "{notes}");
        assert!(part("[Content_Types].xml").contains("/word/footnotes.xml"));
        assert!(part("word/_rels/document.xml.rels").contains("footnotes.xml"));
    }

    #[test]
    fn structure_marks_and_properties() {
        let li = |ordered| BlockKind::ListItem { ordered, depth: 0 };
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let mut block = |k, t: &str, marks: Vec<Mark>| m.new_block(BlockAttrs::new(k), t).with_marks(marks);
        let blocks = vec![
            block(BlockKind::Heading(1), "見出し", vec![]),
            block(
                BlockKind::Paragraph,
                "太字とリンク & H2O",
                vec![
                    Mark::new(MarkKind::Bold, 0..2),
                    Mark::new(MarkKind::Link("https://example.com/?a=1&b=2".into()), 3..6),
                    Mark::new(MarkKind::Subscript, 10..11),
                ],
            ),
            block(li(true), "一", vec![]),
            block(li(true), "二", vec![]),
            block(BlockKind::Paragraph, "間", vec![]),
            block(li(true), "また一", vec![]),
            block(li(false), "点", vec![]),
        ];
        let mut d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        d.meta.author = "筆者".into();
        d.page = Some(d.page_setup().with_paper("A4"));
        let bytes = write(&d, "題<名>").unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut part = |name: &str| {
            let mut s = String::new();
            z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
            // Every part is well-formed XML
            let mut r = quick_xml::Reader::from_str(&s);
            while !matches!(r.read_event().unwrap(), quick_xml::events::Event::Eof) {}
            s
        };
        let x = part("word/document.xml");
        assert!(x.contains("w:val=\"Heading1\""), "{x}");
        assert!(x.contains("<w:b/>"), "{x}");
        assert!(x.contains("w:val=\"subscript\""), "{x}");
        assert!(x.contains("<w:hyperlink"), "{x}");
        assert!(x.contains("w:w=\"11906\"") && x.contains("w:h=\"16838\""), "A4: {x}");
        // Separate ordered lists get separate numbering definitions and start again from 1
        let ids: Vec<&str> = x.split("<w:numId w:val=\"").skip(1).map(|s| s.split('"').next().unwrap()).collect();
        assert_eq!(ids, ["2", "2", "3", "1"], "{x}");
        assert!(part("word/_rels/document.xml.rels").contains("https://example.com/?a=1&amp;b=2"));
        assert!(part("docProps/core.xml").contains("<dc:title>題&lt;名&gt;</dc:title><dc:creator>筆者</dc:creator>"));
        part("word/styles.xml");
        // Definition numbers do not clash
        let n = part("word/numbering.xml");
        let mut ids: Vec<&str> =
            n.split("<w:abstractNum w:abstractNumId=\"").skip(1).map(|s| s.split('"').next().unwrap()).collect();
        let all = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!((all, ids.len()), (3, 3), "{n}");
        // Every part in the zip has its type registered, and parts used from the text have their
        // relationships registered too
        let types = part("[Content_Types].xml");
        for p in ["word/document.xml", "word/styles.xml", "word/numbering.xml", "word/settings.xml", "docProps/core.xml"] {
            assert!(types.contains(&format!("PartName=\"/{p}\"")), "{p}");
            part(p);
        }
        let rels = part("word/_rels/document.xml.rels");
        assert!(["styles.xml", "numbering.xml", "settings.xml"].iter().all(|p| rels.contains(p)), "{rels}");
    }
}
