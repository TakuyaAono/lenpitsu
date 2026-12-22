//! Export to docx. Transfers the structure of the text (headings, paragraphs, lists, marks) and leaves
//! pagination to the word processor.
//!
//! Only the parts needed are written, by our own code. The order of elements follows the specification
//! (ECMA-376); with a different order, a word processor may consider the file broken.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use epub_multi::escape;
use pw_model::{Block, BlockKind, Document, MarkKind, Mode};
use zip::write::SimpleFileOptions;

use crate::flow::segments;

/// Bullets (number of the numbering definition). For ordered lists a new one is made for each run, starting
/// at 2 (so that numbers start from 1).
const BULLETS: usize = 1;
const LINK_COLOR: &str = "2F43A3";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const W_NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_NS: &str = "http://schemas.openxmlformats.org/package/2006";
const CT: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";

/// 0.1mm → twip (1/1440 inch).
fn twip(v: u16) -> i32 {
    (f64::from(v) / 254.0 * 1440.0).round() as i32
}

fn fonts(name: &str) -> String {
    format!("<w:rFonts w:ascii=\"{name}\" w:hAnsi=\"{name}\" w:eastAsia=\"{name}\"/>")
}

/// Turns a document into docx.
pub fn write(doc: &Document, title: &str) -> Result<Vec<u8>, String> {
    let mut body = String::new();
    // Targets of external links (relationship IDs start at rIdL1)
    let mut links: Vec<&str> = Vec::new();
    // The ordered list now running (definition number per depth)
    let mut open: Vec<Option<usize>> = Vec::new();
    let mut lists = BULLETS;
    for b in doc.blocks() {
        body.push_str("<w:p>");
        match b.kind() {
            BlockKind::Heading(l) => {
                let _ = write!(body, "<w:pPr><w:pStyle w:val=\"Heading{l}\"/></w:pPr>");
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
                    "<w:pPr><w:numPr><w:ilvl w:val=\"{depth}\"/><w:numId w:val=\"{id}\"/></w:numPr></w:pPr>"
                );
            }
            BlockKind::Paragraph => {}
        }
        if !matches!(b.kind(), BlockKind::ListItem { .. }) {
            open.clear();
        }
        inline(&mut body, b, &mut links);
        body.push_str("</w:p>");
    }

    let document = format!(
        "{HEAD}<w:document {W_NS} xmlns:r=\"{R_NS}\"><w:body>{body}{}</w:body></w:document>",
        section(doc)
    );
    let mut rels = String::new();
    for (i, part) in ["styles", "numbering", "settings"].iter().enumerate() {
        let _ = write!(rels, "<Relationship Id=\"rId{}\" Type=\"{R_NS}/{part}\" Target=\"{part}.xml\"/>", i + 1);
    }
    for (i, url) in links.iter().enumerate() {
        let _ = write!(
            rels,
            "<Relationship Id=\"rIdL{}\" Type=\"{R_NS}/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
            i + 1,
            escape(url)
        );
    }
    let types = format!(
        "{HEAD}<Types xmlns=\"{PKG_NS}/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"{CT}.document.main+xml\"/>\
<Override PartName=\"/word/styles.xml\" ContentType=\"{CT}.styles+xml\"/>\
<Override PartName=\"/word/numbering.xml\" ContentType=\"{CT}.numbering+xml\"/>\
<Override PartName=\"/word/settings.xml\" ContentType=\"{CT}.settings+xml\"/>\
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
        "{HEAD}<w:settings {W_NS}><w:compat><w:compatSetting w:name=\"compatibilityMode\" \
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
        ("word/numbering.xml", numbering(lists)),
        ("word/settings.xml", settings),
    ] {
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file(name, options).map_err(|e| e.to_string())?;
        z.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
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

fn styles(doc: &Document) -> String {
    let lang = match doc.meta.language.as_str() {
        "" | "ja" => "ja-JP".to_string(),
        l => escape(l),
    };
    // Sizes are in half points (body text 10pt)
    let mut s = format!(
        "{HEAD}<w:styles {W_NS}><w:docDefaults><w:rPrDefault><w:rPr>{}<w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/>\
<w:lang w:val=\"{lang}\" w:eastAsia=\"ja-JP\"/></w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults>\
<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>",
        fonts("Yu Mincho")
    );
    for (i, size) in [32, 26, 22, 22, 22, 22].into_iter().enumerate() {
        let l = i + 1;
        let _ = write!(
            s,
            "<w:style w:type=\"paragraph\" w:styleId=\"Heading{l}\"><w:name w:val=\"heading {l}\"/><w:basedOn w:val=\"Normal\"/>\
<w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before=\"200\" w:after=\"100\"/>\
<w:outlineLvl w:val=\"{i}\"/></w:pPr><w:rPr>{}<w:b/><w:bCs/><w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/></w:rPr></w:style>",
            fonts("Yu Gothic")
        );
    }
    s.push_str("</w:styles>");
    s
}

/// List definitions. `BULLETS` is bullets; those after it up to `last` are numbered.
fn numbering(last: usize) -> String {
    let mut s = format!("{HEAD}<w:numbering {W_NS}>");
    for id in BULLETS..=last {
        let _ = write!(s, "<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"multilevel\"/>");
        for l in 0..9 {
            let (format, text) = match (id == BULLETS, l) {
                (true, 0) => ("bullet", "・".to_string()),
                (true, _) => ("bullet", "◦".to_string()),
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

/// Text and marks.
fn inline<'a>(s: &mut String, b: &'a Block, links: &mut Vec<&'a str>) {
    for seg in segments(b) {
        if seg.text.is_empty() {
            continue;
        }
        let has = |k: MarkKind| seg.kinds.contains(&&k);
        let link = seg.kinds.iter().find_map(|k| match k {
            MarkKind::Link(url) => Some(url.as_str()),
            _ => None,
        });
        let mut props = String::new();
        if has(MarkKind::Bold) {
            props.push_str("<w:b/><w:bCs/>");
        }
        if has(MarkKind::Italic) {
            props.push_str("<w:i/><w:iCs/>");
        }
        if has(MarkKind::Strike) {
            props.push_str("<w:strike/>");
        }
        if link.is_some() {
            let _ = write!(props, "<w:color w:val=\"{LINK_COLOR}\"/>");
        }
        if has(MarkKind::Underline) || link.is_some() {
            props.push_str("<w:u w:val=\"single\"/>");
        }
        if has(MarkKind::Superscript) {
            props.push_str("<w:vertAlign w:val=\"superscript\"/>");
        } else if has(MarkKind::Subscript) {
            props.push_str("<w:vertAlign w:val=\"subscript\"/>");
        }
        if let Some(url) = link {
            let i = links.iter().position(|l| *l == url).unwrap_or_else(|| {
                links.push(url);
                links.len() - 1
            });
            let _ = write!(s, "<w:hyperlink r:id=\"rIdL{}\">", i + 1);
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
        if link.is_some() {
            s.push_str("</w:hyperlink>");
        }
    }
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
