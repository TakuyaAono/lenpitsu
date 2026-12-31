//! When an EPUB of other software, or of another version of Lenpitsu, is opened and saved over, nothing is
//! lost silently.
//!
//! One at a time, opens an EPUB with just one thing that is lost, and checks that it is reported and that the
//! characters stay.

use std::io::{Cursor, Write};

use pw_export::{PackagePart as P, load, save};
use pw_model::{BlockAttrs, BlockKind, Document, IdGen, Look, Toc};

/// The parts of the EPUB that can be changed.
struct Book<'a> {
    body: &'a str,
    head: &'a str,
    html: &'a str,
    meta: &'a str,
    items: &'a str,
    spine: &'a str,
    package: &'a str,
    nav: &'a str,
    roots: &'a str,
    files: &'a [(&'a str, &'a str)],
}

const PLAIN: Book<'static> = Book {
    body: "<p>本文です。</p>",
    head: "",
    html: "lang=\"ja\"",
    meta: "",
    items: "",
    spine: "",
    package: "",
    nav: "<nav epub:type=\"toc\"><ol><li><a href=\"a.xhtml\">題</a></li></ol></nav>",
    roots: "",
    files: &[],
};

const NS: &str = "xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"";

fn epub(b: &Book) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let plain = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut put = |name: &str, data: String| {
        z.start_file(name, plain).unwrap();
        z.write_all(data.as_bytes()).unwrap();
    };
    put("mimetype", "application/epub+zip".into());
    put("META-INF/container.xml", format!("<?xml version=\"1.0\"?><container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"O/p.opf\" media-type=\"application/oebps-package+xml\"/>{}</rootfiles></container>", b.roots));
    put("O/p.opf", format!("<?xml version=\"1.0\"?><package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"i\"><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:opf=\"http://www.idpf.org/2007/opf\"><dc:identifier id=\"i\">urn:x:1</dc:identifier><dc:title>題</dc:title><dc:language>ja</dc:language><meta property=\"dcterms:modified\">2026-01-01T00:00:00Z</meta>{}</metadata><manifest><item id=\"n\" href=\"n.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/><item id=\"a\" href=\"a.xhtml\" media-type=\"application/xhtml+xml\"/>{}</manifest><spine><itemref idref=\"a\"/>{}</spine>{}</package>", b.meta, b.items, b.spine, b.package));
    put("O/n.xhtml", format!("<html {NS}><head><title>t</title></head><body>{}</body></html>", b.nav));
    put("O/a.xhtml", format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><html {NS} {}><head><title>t</title>{}</head><body>{}</body></html>", b.html, b.head, b.body));
    for (n, d) in b.files {
        put(n, d.to_string());
    }
    z.finish().unwrap().into_inner()
}

/// The reports, and the characters of the text (`|` between paragraphs). They are the same after saving over
/// the file and reading it again.
fn open(b: &Book) -> (Vec<P>, Vec<String>, String) {
    let mut l = load(&epub(b)).unwrap();
    let text = l.doc.plain_text().replace('\n', "|");
    let again = load(&save(&mut l.doc, &Default::default()).unwrap()).unwrap();
    assert_eq!(again.doc.plain_text().replace('\n', "|"), text, "{}", b.body);
    let mut package = l.notes.package;
    package.sort();
    (package, [l.notes.skipped, l.notes.flattened].concat(), text)
}

fn body(body: &str) -> (Vec<P>, Vec<String>, String) {
    open(&Book { body, ..PLAIN })
}

#[test]
fn a_plain_book_needs_no_notice() {
    let none = |b: Book| {
        let (p, e, _) = open(&b);
        assert!(p.is_empty() && e.is_empty(), "{} {p:?} {e:?}", b.body);
    };
    none(PLAIN);
    none(Book { html: "", ..PLAIN });
    none(Book { html: "lang=\"JA\" xml:lang=\"ja\"", ..PLAIN });
    none(Book {
        body: "<p id=\"x\" class=\"y\">一<b>二</b><a href=\"https://example.com/\">三</a><span style=\"font-family: 'M PLUS 1p', serif\">四</span></p>\
               <div style=\"page-break-before: always\"/><p>五</p><ul><li>六</li></ul>\
               <table><tr><th>七</th><td colspan=\"2\">八</td></tr><tr><td/><td/><td>九</td></tr></table>",
        ..PLAIN
    });
}

#[test]
fn looks_written_in_the_text_are_noticed() {
    for b in [
        "<p style=\"text-align: center\">中央</p>",
        "<p align=\"center\">中央</p>",
        "<p>字<span style=\"color: red\">赤</span></p>",
        "<p>字<span style=\"font-family: serif\">明朝</span></p>",
        "<p>字<font color=\"red\">赤</font></p>",
        "<p style=\"font-family: 'M PLUS 1p'\">段落の書体</p>",
        "<table border=\"1\"><tr><td>表</td></tr></table>",
        "<table><tr><td style=\"text-align: right\">表</td></tr></table>",
    ] {
        assert!(body(b).0.contains(&P::Style), "{b}");
    }
    let styled = |head: &str, html: &str| open(&Book { head, html, ..PLAIN });
    assert_eq!(styled("<style>p { color: red }</style>", "").1, ["style"]);
    assert_eq!(styled("", "style=\"font-size: 2em\"").0, [P::Style]);
    assert_eq!(styled("<style>body { writing-mode: vertical-rl }</style>", "").0, [P::Vertical]);
    assert_eq!(body("<div style=\"-epub-writing-mode: vertical-rl\"><p>縦</p></div>").0, [P::Style, P::Vertical]);
}

#[test]
fn details_of_elements_are_noticed() {
    for b in [
        "<p>これは <span lang=\"en\">English</span> です。</p>",
        "<p>見える</p><p hidden=\"hidden\">隠れている</p>",
        "<section epub:type=\"epigraph\"><p>題辞</p></section>",
        "<ol start=\"5\"><li>五</li></ol>",
        "<ol><li value=\"9\">九</li></ol>",
        "<p title=\"補足\">本文</p>",
        "<p dir=\"rtl\">右から</p>",
    ] {
        assert_eq!(body(b).0, [P::Details], "{b}");
    }
    assert_eq!(open(&Book { html: "lang=\"en\"", ..PLAIN }).0, [P::Details]);
    for (b, name) in [
        ("<p onclick=\"x()\">押す</p>", "script"),
        ("<script>x()</script><p>字</p>", "script"),
        ("<p>名前 <input/></p>", "input"),
        ("<p>前<video/>後</p>", "video"),
        ("<p>前<svg xmlns=\"http://www.w3.org/2000/svg\"/>後</p>", "svg"),
        ("<p>一</p><hr/><p>二</p>", "hr"),
        ("<p>一</p><hr></hr><p>二</p>", "hr"),
        ("<p>一<br/>二</p>", "br"),
        ("<p>一<br></br>二</p>", "br"),
        ("<ul><li>一<h3>見出し</h3></li></ul>", "h3"),
        ("<ul><li>一<table><tr><td>表</td></tr></table></li></ul>", "table"),
        ("<table><tfoot><tr><td>計</td></tr></tfoot><tbody><tr><td>中</td></tr></tbody></table>", "tfoot"),
        ("<p><q>引用</q></p>", "q"),
    ] {
        assert!(body(b).1.iter().any(|n| n == name), "{b}: {:?}", body(b).1);
    }
    assert_eq!(open(&Book { head: "<script src=\"x.js\"/>", ..PLAIN }).1, ["script"]);
}

/// Characters are never dropped, however they are written.
#[test]
fn letters_are_never_dropped() {
    for (b, want) in [
        ("<p>一</p><![CDATA[直に]]><p>二</p>", "一|直に|二"),
        ("<p>一</p>&#x5B57;だけ<p>二</p>", "一|字だけ|二"),
        ("<p>一</p>&#160;<p>二</p>", "一|二"),
        ("<p>一</p><p/><p></p><p>二</p>", "一|||二"),
        ("<p>一</p>直に<b>太字</b>続き<p>二</p>", "一|直に太字続き|二"),
        ("<div>一<div>二</div>三</div>", "一|二|三"),
        ("<h1><div>一</div></h1><p><div>二</div></p><p>三<div>四</div></p>", "一|二|三|四"),
        ("<ul><li>一<div>二</div></li><li>四</li></ul>", "一 二|四"),
        ("<table><tr><td><![CDATA[一]]></td><td>&#x4E8C;</td></tr></table>", "一|二"),
        ("<table><tr><td colspan=\"2\"/><td>c</td></tr><tr><td>1</td><td>2</td><td>3</td></tr></table>", "|c|1|2|3"),
        ("<dl><dt>一</dt><dd>二</dd></dl><blockquote>三</blockquote><pre>四</pre>", "一|二|三|四"),
    ] {
        assert_eq!(body(b).2, want, "{b}");
    }
    let ruby = load(&epub(&Book { body: "<p><ruby>漢<rt><![CDATA[かん]]></rt></ruby></p>", ..PLAIN })).unwrap();
    assert_eq!(ruby.doc.blocks()[0].marks().iter().count(), 1);
}

#[test]
fn parts_outside_the_text_are_noticed() {
    let page = |n| (n, "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>t</title></head><body><p>別</p></body></html>");
    let z = "<item id=\"z\" href=\"z.xhtml\" media-type=\"application/xhtml+xml\"/>";
    let book = |b: Book, want: &[P]| assert_eq!(open(&b).0, want, "{}", b.meta);
    book(Book { items: z, files: &[page("O/z.xhtml")], ..PLAIN }, &[P::Files]);
    book(Book { items: "<item id=\"z\" href=\"z.pdf\" media-type=\"application/pdf\"/>", files: &[("O/z.pdf", "%PDF")], ..PLAIN }, &[P::Files]);
    book(Book { files: &[("O/memo.txt", "メモ")], ..PLAIN }, &[P::Files]);
    book(Book { items: z, spine: "<itemref idref=\"z\" linear=\"no\"/>", files: &[page("O/z.xhtml")], ..PLAIN }, &[P::Details]);
    let cover = "<item id=\"c\" href=\"c.png\" media-type=\"image/png\" properties=\"cover-image\"/>";
    book(Book { body: "<img src=\"c.png\" alt=\"表紙\"/>", items: cover, files: &[("O/c.png", "x")], ..PLAIN }, &[P::Media]);
    for meta in [
        "<dc:creator>甲</dc:creator><dc:creator>乙</dc:creator>",
        "<dc:creator id=\"c\">甲</dc:creator><meta refines=\"#c\" property=\"role\">trl</meta>",
        "<dc:creator opf:role=\"trl\">甲</dc:creator>",
        "<dc:identifier>isbn:1</dc:identifier>",
        "<dc:title>副題</dc:title>",
        "<dc:language>en</dc:language>",
        "<meta property=\"rendition:spread\">none</meta>",
    ] {
        book(Book { meta, ..PLAIN }, &[P::Metadata]);
    }
    book(Book { package: "<guide><reference type=\"cover\" href=\"a.xhtml\"/></guide>", ..PLAIN }, &[P::Toc]);
    let other = "<?xml version=\"1.0\"?><package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"i\"><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:identifier id=\"i\">x</dc:identifier><dc:title>題</dc:title><dc:language>ja</dc:language></metadata><manifest><item id=\"a\" href=\"a.xhtml\" media-type=\"application/xhtml+xml\"/></manifest><spine><itemref idref=\"a\"/></spine></package>";
    book(Book { roots: "<rootfile full-path=\"F/p.opf\" media-type=\"application/oebps-package+xml\"/>", files: &[("F/p.opf", other), page("F/a.xhtml")], ..PLAIN }, &[P::Rendition]);
    book(Book { meta: "<meta property=\"rendition:layout\">pre-paginated</meta>", ..PLAIN }, &[P::Rendition]);
}

#[test]
fn a_different_table_of_contents_is_noticed() {
    let toc = |nav: &str, body: &str| open(&Book { nav, body, ..PLAIN }).0;
    let nav = |items: &str| format!("<nav epub:type=\"toc\"><h1>もくじ</h1><ol>{items}</ol></nav>");
    let one = "<li><a href=\"a.xhtml\">第一章\n <b>始</b>まり</a></li>";
    let text = "<h1>第一章 始まり</h1><h2>節</h2>";
    assert_eq!(toc(&nav(one), text), []);
    assert_eq!(toc(&nav("<li><a href=\"a.xhtml\">別の名前</a></li>"), text), [P::Toc]);
    assert_eq!(toc(&nav(&format!("{one}<li><a href=\"a.xhtml#x\">節</a></li>")), text), [P::Toc]);
    assert_eq!(toc(&format!("{}<nav epub:type=\"page-list\"><ol><li><a href=\"a.xhtml\">1</a></li></ol></nav>", nav(one)), text), [P::Toc]);
}

/// Only documents with a table of contents or a look get the number that makes earlier versions of Lenpitsu
/// confirm before saving over them.
#[test]
fn older_versions_are_told_about_new_parts() {
    let make = |toc: bool, look: Option<Look>| {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let mut b = Vec::new();
        if toc {
            b.push(m.new_block(BlockAttrs::new(BlockKind::Toc(Toc::default())), ""));
        }
        b.push(m.new_block(BlockAttrs::new(BlockKind::Heading(1)), "第一章"));
        let mut d = Document::from_blocks(b, IdGen::fixed(2)).unwrap();
        d.look = look;
        let l = load(&save(&mut d, &Default::default()).unwrap()).unwrap();
        assert_eq!(l.notes, Default::default());
        l.manifest.unwrap().format_version
    };
    assert_eq!([make(false, None), make(true, None), make(false, Look::themed("report")), make(true, Look::themed("report"))], [1, 2, 2, 2]);
}

/// However elements are nested at random, the characters stay, or it is reported that they were skipped.
/// Saving over the file and reading it again changes nothing.
mod nested {
    use super::*;
    use proptest::prelude::*;

    fn tree() -> impl Strategy<Value = String> {
        let leaf = prop_oneof![
            6 => Just("@".to_string()),
            1 => Just("<![CDATA[@]]>".to_string()),
            1 => Just("&#x@;".to_string()),
            1 => Just("<br/>".to_string()),
            1 => Just("<p/>".to_string()),
            1 => Just("<hr/>".to_string()),
            1 => Just("\n  ".to_string()),
        ];
        leaf.prop_recursive(5, 40, 5, |inner| {
            let names = prop::sample::select(vec![
                "p", "h1", "h3", "ul", "ol", "li", "div", "section", "table", "tbody", "thead", "tr", "td", "th", "caption", "b", "i", "span", "a", "ruby",
                "rb", "rt", "blockquote", "dl", "dt", "dd", "pre", "figure", "figcaption", "center", "q", "nav", "form", "details", "br", "hr", "aside",
            ]);
            (names, prop::collection::vec(inner, 0..5)).prop_map(|(n, c)| format!("<{n}>{}</{n}>", c.concat()))
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 300, failure_persistence: None, ..ProptestConfig::default() })]
        #[test]
        fn letters_stay_or_are_reported(parts in prop::collection::vec(tree(), 1..5)) {
            // Makes every character a different one
            let mut n = 0x4E00;
            let mut letters = Vec::new();
            let mut body = String::new();
            let all = parts.concat();
            let mut rest = all.as_str();
            while let Some(i) = rest.find('@') {
                body.push_str(&rest[..i]);
                let c = char::from_u32(n).unwrap();
                if rest[..i].ends_with("&#x") { body.push_str(&format!("{n:X}")) } else { body.push(c) }
                letters.push(c);
                n += 1;
                rest = &rest[i + 1..];
            }
            body.push_str(rest);
            let l = load(&epub(&Book { body: &body, ..PLAIN })).unwrap();
            let readings: String = l.doc.blocks().iter().flat_map(|b| b.marks().iter()).map(|m| format!("{:?}", m.kind)).collect();
            let text = l.doc.plain_text();
            let gone = letters.iter().filter(|c| !text.contains(**c) && !readings.contains(**c)).count();
            prop_assert!(gone == 0 || !l.notes.skipped.is_empty(), "{gone} 字が消えた: {body}\n{text}\n{:?}", l.notes);
            let _ = open(&Book { body: &body, ..PLAIN });
        }
    }
}
