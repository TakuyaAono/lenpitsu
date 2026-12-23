//! Generates the samples for the M0 technical validation in out/m0 (all layout is our own code).
//!
//! - yokogaki.pdf / yokogaki-N.png: a horizontal sample laid out with yokogumi (turned into PDF and images
//!   with pw-page)
//! - yokogaki.epub: an EPUB with both versions, the author's layout version (pw-page → frame-xhtml) + the
//!   reflowable version
//! - yokogaki-lines.txt: string and adjustment of each line (to check by eye)
//! - genko.pdf / genko-N.png: manuscript paper laid out with genko-grid
//! - genko.epub: the author's layout version on manuscript paper (genko-grid → frame-xhtml) + a vertical
//!   reflowable version
//! - kinsoku-stress.txt: result of a mechanical check of the kinsoku of yokogumi with varying line lengths
//!
//! No fonts go into the EPUB (the default). They are embedded only with `--embed-fonts` (output to
//! out/m0-embed). The math font is found on the running system (Cambria Math on Windows).

use std::fmt::Write as _;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use epub_multi::{
    Container, ContainerMetadata, EpubWriter, Item, Itemref, Package, Rootfile, Selection, escape, nav_xhtml,
};
use frame_xhtml as fx;
use genko_grid::geometry::{Geometry, Paper};
use genko_grid::{GridSpec, Paragraph, SlotPosition, UnitKind};
use sha2::{Digest, Sha256};
use yokogumi as yk;

const IDENTIFIER: &str = "urn:uuid:5f0c1d2e-8a8b-4c39-9d7e-0000000000a0";

// The BIZ UD fonts that come with Windows (by Morisawa, also published under SIL OFL 1.1). Used only for
// generating the samples
const MINCHO: &str = "C:/Windows/Fonts/BIZ-UDMinchoM.ttc";
const GOTHIC_B: &str = "C:/Windows/Fonts/BIZ-UDGothicB.ttc";

fn main() {
    // Output the version with fonts to another folder (so that it can be compared with the default)
    let (embedding, dir) = if std::env::args().any(|a| a == "--embed-fonts") {
        (FontEmbedding::Embed, "out/m0-embed")
    } else {
        (FontEmbedding::Reference, "out/m0")
    };
    let out = Path::new(dir);
    fs::create_dir_all(out).unwrap();
    println!("EPUB のフォント: {embedding:?}");
    yokogaki(out, embedding);
    genko(out, embedding);
    kinsoku_stress(out);
}

fn load_font(path: &str, _index: u32) -> Arc<Vec<u8>> {
    Arc::new(fs::read(path).unwrap_or_else(|e| panic!("{path} を読めない: {e}")))
}

fn now_iso() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Days since 1970-01-01 to year, month and day (algorithm by Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

fn sha256_hex(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Contents of one rendition.
struct Rendition {
    package_path: String,
    package: Package,
    selection: Selection,
}

fn write_epub(path: &Path, title: &str, renditions: Vec<Rendition>, files: Vec<(String, Vec<u8>)>) {
    let mut w = EpubWriter::new(Cursor::new(Vec::new())).unwrap();
    for (p, data) in &files {
        w.add_file(p, data).unwrap();
    }
    for r in &renditions {
        w.add_file(&r.package_path, r.package.to_xml().as_bytes()).unwrap();
    }
    let container = Container {
        rootfiles: renditions
            .iter()
            .map(|r| Rootfile::new(r.package_path.clone()).with_selection(r.selection.clone()))
            .collect(),
    };
    let meta = ContainerMetadata {
        identifier: IDENTIFIER.into(),
        modified: renditions[0].package.modified.clone(),
        title: Some(title.into()),
        language: Some("ja".into()),
    };
    let bytes = w.finish(&container, Some(&meta)).unwrap().into_inner();
    println!("  {} ({:.1} MB)", path.display(), bytes.len() as f64 / 1e6);
    fs::write(path, bytes).unwrap();
}

/// Whether to embed fonts (as in the comparison for M0; embedded whole).
#[derive(Clone, Copy, Debug, PartialEq)]
enum FontEmbedding {
    Reference,
    Embed,
}

struct EpubFont {
    face: fx::FontFace,
    file: Option<(String, Vec<u8>)>,
}

fn epub_fonts(doc: &pw_page::Document, embedding: FontEmbedding) -> Vec<EpubFont> {
    let mut out = Vec::new();
    for (i, mut face) in pw_page::epub_fonts(doc, &|_| None).into_iter().enumerate() {
        let font = doc.fonts.iter().find(|f| f.family == face.family && f.weight.to_string() == face.weight);
        let data = font.filter(|_| embedding == FontEmbedding::Embed).and_then(pw_page::font_file);
        let file = data.map(|d| (format!("f{}.ttf", i + 1), d));
        if let Some((name, _)) = &file {
            face.sources.push(fx::FontSource::Url(format!("../../shared/fonts/{name}")));
        }
        out.push(EpubFont { face, file });
    }
    out
}

fn app_manifest(flow_hash: &str, engine: &str, embedding: FontEmbedding) -> Vec<u8> {
    let fonts = match embedding {
        FontEmbedding::Reference => "reference",
        FontEmbedding::Embed => "embed",
    };
    format!(
        "{{\n  \"format_version\": 1,\n  \"app_version\": \"0.0.0-m0\",\n  \"flow_hash\": \"sha256:{flow_hash}\",\n  \"layout_built_from\": \"sha256:{flow_hash}\",\n  \"layout_engine\": \"{engine}\",\n  \"layout_fonts\": \"{fonts}\",\n  \"ai_policy\": null,\n  \"protected_ids\": []\n}}\n"
    )
    .into_bytes()
}

/// Makes the package and files of the author's layout version.
fn layout_rendition(
    title: &str,
    modified: &str,
    pages: &[fx::Page],
    fonts: &[EpubFont],
    rtl: bool,
    files: &mut Vec<(String, Vec<u8>)>,
) -> Rendition {
    let mut pkg = Package::new(IDENTIFIER, title, "ja", modified);
    pkg.add_meta("rendition:layout", "pre-paginated");
    pkg.add_meta("rendition:spread", "none");
    pkg.add_meta("rendition:orientation", "auto");
    if rtl {
        pkg.page_progression_direction = Some("rtl".into());
    }
    let faces: Vec<fx::FontFace> = fonts.iter().map(|f| f.face.clone()).collect();
    files.push(("layout/css/page.css".into(), fx::page_css(&faces).into_bytes()));
    pkg.add_item(Item::new("css", "css/page.css", "text/css"));
    for (i, (file_name, data)) in fonts.iter().filter_map(|f| f.file.as_ref()).enumerate() {
        let mt = if file_name.ends_with(".otf") { "font/otf" } else { "font/ttf" };
        files.push((format!("shared/fonts/{file_name}"), data.clone()));
        pkg.add_item(Item::new(format!("font{}", i + 1), format!("../shared/fonts/{file_name}"), mt));
    }
    let opts = fx::PageOptions { title: title.into(), lang: "ja".into(), css_href: "css/page.css".into() };
    for (i, page) in pages.iter().enumerate() {
        let name = format!("page-{:04}.xhtml", i + 1);
        files.push((format!("layout/{name}"), fx::page_xhtml(page, &opts).into_bytes()));
        let mut item = Item::new(format!("pg{:04}", i + 1), name, "application/xhtml+xml");
        if fx::uses_svg(page) {
            item = item.with_properties("svg");
        }
        pkg.add_item(item);
        pkg.spine.push(Itemref::new(format!("pg{:04}", i + 1)));
    }
    files.push((
        "layout/nav.xhtml".into(),
        nav_xhtml(title, "ja", &[(title.to_string(), "page-0001.xhtml".to_string())]).into_bytes(),
    ));
    pkg.add_item(Item::new("nav", "nav.xhtml", "application/xhtml+xml").with_properties("nav"));
    Rendition {
        package_path: "layout/package.opf".into(),
        package: pkg,
        selection: Selection {
            layout: Some("pre-paginated".into()),
            label: Some("筆者レイアウト".into()),
            ..Selection::default()
        },
    }
}

fn flow_rendition(
    title: &str,
    modified: &str,
    chapter: &str,
    css: &str,
    rtl: bool,
    files: &mut Vec<(String, Vec<u8>)>,
) -> (Rendition, String) {
    let mut pkg = Package::new(IDENTIFIER, title, "ja", modified);
    pkg.add_meta("rendition:layout", "reflowable");
    if rtl {
        pkg.page_progression_direction = Some("rtl".into());
    }
    let mut ch_item = Item::new("ch001", "text/ch-001.xhtml", "application/xhtml+xml");
    if chapter.contains("<math") {
        ch_item = ch_item.with_properties("mathml");
    }
    pkg.add_item(ch_item);
    pkg.add_item(Item::new("css", "css/theme.css", "text/css"));
    pkg.add_item(Item::new("nav", "nav.xhtml", "application/xhtml+xml").with_properties("nav"));
    pkg.spine.push(Itemref::new("ch001"));
    let flow_hash = sha256_hex(&[chapter.as_bytes(), css.as_bytes()]);
    files.push(("flow/text/ch-001.xhtml".into(), chapter.as_bytes().to_vec()));
    files.push(("flow/css/theme.css".into(), css.as_bytes().to_vec()));
    files.push((
        "flow/nav.xhtml".into(),
        nav_xhtml(title, "ja", &[(title.to_string(), "text/ch-001.xhtml".to_string())]).into_bytes(),
    ));
    (
        Rendition {
            // Kindle fails to convert when the zip contains two .opf files, so the 2nd version is .xml
            package_path: "flow/package.xml".into(),
            package: pkg,
            selection: Selection {
                layout: Some("reflowable".into()),
                label: Some("リフロー".into()),
                ..Selection::default()
            },
        },
        flow_hash,
    )
}

// ---------------------------------------------------------------------------
// Horizontal writing

/// Splits the notation `｜base《ruby》` into text and ruby.
fn parse_ruby(src: &str) -> (String, Vec<yk::Ruby>) {
    let mut text = String::new();
    let mut ruby = Vec::new();
    let mut rest = src;
    while let Some(i) = rest.find('｜') {
        text.push_str(&rest[..i]);
        let after = &rest[i + '｜'.len_utf8()..];
        let (Some(o), Some(c)) = (after.find('《'), after.find('》')) else {
            text.push_str(after);
            rest = "";
            break;
        };
        let start = text.len();
        text.push_str(&after[..o]);
        ruby.push(yk::Ruby { base: start..text.len(), text: after[o + '《'.len_utf8()..c].to_string() });
        rest = &after[c + '》'.len_utf8()..];
    }
    text.push_str(rest);
    (text, ruby)
}

enum Block {
    Para(yk::Paragraph),
    /// A paragraph containing math as `$...$`.
    MathPara(String, yk::Paragraph),
    /// Display math.
    Math { id: String, latex: String },
    Table { id: String, rows: Vec<Vec<String>>, right: Vec<bool> },
}

struct Styles {
    body: yk::ParaStyle,
    h1: yk::ParaStyle,
    h2: yk::ParaStyle,
    cell: yk::ParaStyle,
    cell_head: yk::ParaStyle,
}

fn styles(mincho: usize, gothic: usize, mincho_p: usize, gothic_p: usize) -> Styles {
    let ts = |f: usize, size: f32| yk::TextStyle {
        cjk_font: f,
        latin_font: if f == mincho { mincho_p } else if f == gothic { gothic_p } else { f },
        size,
    };
    let body = yk::ParaStyle {
        text: ts(mincho, 10.0),
        line_height: 17.5,
        space_before: 0.0,
        space_after: 6.0,
        left_indent: 0.0,
        justify: true,
        keep_with_next: false,
        center: false,
    };
    Styles {
        h1: yk::ParaStyle { text: ts(gothic, 16.0), line_height: 24.0, space_before: 0.0, space_after: 12.0, justify: false, keep_with_next: true, ..body.clone() },
        h2: yk::ParaStyle { text: ts(gothic, 12.0), line_height: 18.0, space_before: 10.0, space_after: 4.0, justify: false, keep_with_next: true, ..body.clone() },
        cell: yk::ParaStyle { line_height: 15.0, space_after: 0.0, justify: false, ..body.clone() },
        cell_head: yk::ParaStyle { text: ts(gothic, 10.0), line_height: 15.0, space_after: 0.0, justify: false, ..body.clone() },
        body,
    }
}

fn sample_blocks(st: &Styles) -> Vec<Block> {
    let para = |id: &str, style: &yk::ParaStyle, src: &str, marker: Option<&str>| {
        let (text, ruby) = parse_ruby(src);
        Block::Para(yk::Paragraph { id: Some(id.into()), text, spans: vec![], ruby, objects: vec![], marker: marker.map(String::from), style: style.clone() })
    };
    let li = |level: f32| yk::ParaStyle { left_indent: 10.0 * 1.5 * level, space_after: 2.0, ..st.body.clone() };
    vec![
        para("h_01", &st.h1, "第一章　組版見本", None),
        para("h_02", &st.h2, "禁則処理", None),
        para("p_01", &st.body, "　吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。吾輩はここで始めて人間というものを見た。しかもあとで聞くとそれは書生という人間中で一番獰悪な種族であったそうだ。「この書生というのは時々我々を捕えて煮て食うという話である。」しかしその当時は何という考もなかったから別段恐しいとも思わなかった。", None),
        para("p_02", &st.body, "　句読点が行頭に来る箇所を作るための文：あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめも、やゆよらりるれろわをん。「かぎ括弧」と（丸括弧）と『二重かぎ括弧』と【隅付き括弧】が続く――ダッシュや……三点リーダーも入れる。ちょっとしたキャッシュ、ジャッジ、ショッピングのような小書き仮名と長音を含む語。", None),
        para("h_03", &st.h2, "和欧混植", None),
        para("p_03", &st.body, "　LenpitsuはRustで書かれ、組版は自作のyokogumi 0.1で行う。MCP（Model Context Protocol）経由でClaudeなどのLLMから文書を読み書きできる。数字は2026年12月17日、版は3.15.0、割合は30%とする。", None),
        para("h_04", &st.h2, "ルビ", None),
        para("p_04", &st.body, "　｜連筆《れんぴつ》は、｜原稿用紙《げんこうようし》の縦書きにも対応する。｜鞦韆《ぶら》下げ、｜東叡府《とうえいふ》のように親文字より長いルビも試す。", None),
        para("h_05", &st.h2, "箇条書き", None),
        para("l_01", &li(1.0), "人が書ける", Some("・")),
        para("l_01", &li(1.0), "AIが書ける（MCP経由）", Some("・")),
        para("l_01", &li(1.0), "AIが添削できる（提案→承認）", Some("・")),
        para("l_01", &li(2.0), "承認制", Some("1.")),
        para("l_01", &li(2.0), "自動承認", Some("2.")),
        para("h_06", &st.h2, "表", None),
        Block::Table {
            id: "t_01".into(),
            rows: vec![
                vec!["項目".into(), "内容".into(), "字数".into()],
                vec!["題名".into(), "連筆 M0 組版見本".into(), "8".into()],
                vec!["本文".into(), "禁則、ルビ、表、数式を含む見本文".into(), "1,234".into()],
                vec!["備考".into(), "列幅は比率で持ち、ページ幅に合わせる".into(), "—".into()],
            ],
            right: vec![false, false, true],
        },
        para("h_07", &st.h2, "数式", None),
        Block::MathPara(
            r"　文中の数式 $E = mc^2$ と $\sum_{k=1}^{n} k = \frac{n(n+1)}{2}$ を含む。別行立て：".into(),
            yk::Paragraph { id: Some("p_05".into()), text: String::new(), spans: vec![], ruby: vec![], objects: vec![], marker: None, style: st.body.clone() },
        ),
        Block::Math { id: "m_01".into(), latex: r"\int_0^\infty e^{-x^2}\,\mathrm{d}x = \frac{\sqrt{\pi}}{2}".into() },
        Block::Math {
            id: "m_02".into(),
            latex: r"\mathbf{A} = \begin{pmatrix} a_{11} & a_{12} \\ a_{21} & a_{22} \end{pmatrix},\quad \det \mathbf{A} = a_{11} a_{22} - a_{12} a_{21}".into(),
        },
    ]
}

fn to_runs(runs: Vec<yk::GlyphRun>) -> impl Iterator<Item = pw_page::Item> {
    runs.into_iter().map(|r| {
        pw_page::Item::Glyphs(pw_page::GlyphRun {
            font: r.font,
            size: r.size,
            color: pw_page::Color::BLACK,
            baseline: r.baseline,
            hscale: 1.0, bold: false, italic: false,
            glyphs: r.glyphs.into_iter().map(|g| pw_page::Glyph { id: g.id, x: g.x, text: g.text }).collect(),
        })
    })
}

fn line_width(line: &yk::Line) -> f32 {
    line.width
}

/// Flows paragraphs and tables into pages (a simple flow for the sample; pw-core does this in the product).
/// Places typeset math in the common page format (x, baseline are the origin of the formula).
fn math_items(b: &suushiki::MathBox, font: usize, x: f32, baseline: f32) -> Vec<pw_page::Item> {
    b.items
        .iter()
        .map(|it| match *it {
            suushiki::MathItem::Hole { x: rx, y, w, h } => {
                pw_page::Item::Rect { x: x + rx, y: baseline + y, w, h, stroke: Some((pw_page::Color::BLACK, 0.5)), fill: None }
            }
            suushiki::MathItem::Glyph { id, x: gx, y, size, ch, .. } => pw_page::Item::Glyphs(pw_page::GlyphRun {
                font,
                size,
                color: pw_page::Color::BLACK,
                baseline: baseline + y,
                hscale: 1.0, bold: false, italic: false,
                glyphs: vec![pw_page::Glyph { id, x: x + gx, text: ch.map(String::from).unwrap_or_default() }],
            }),
            suushiki::MathItem::Rule { x: rx, y, w, h } => {
                pw_page::Item::Rect { x: x + rx, y: baseline + y, w, h, stroke: None, fill: Some(pw_page::Color::BLACK) }
            }
        })
        .collect()
}

/// Replaces `$...$` with U+FFFC and typesets the math as something in the line.
fn math_paragraph(src: &str, base: &yk::Paragraph, math: &suushiki::MathFont<'_>) -> (yk::Paragraph, Vec<suushiki::MathBox>) {
    let mut p = base.clone();
    let mut boxes = Vec::new();
    for (i, part) in src.split('$').enumerate() {
        if i % 2 == 0 {
            p.text.push_str(part);
        } else {
            let b = math.layout_latex(part, p.style.text.size, false).unwrap_or_else(|e| panic!("数式 {part}: {e}"));
            p.objects.push(yk::InlineObject { at: p.text.len(), width: b.width, ascent: b.ascent, descent: b.descent, tag: boxes.len() });
            p.text.push(yk::OBJECT);
            boxes.push(b);
        }
    }
    (p, boxes)
}

#[allow(clippy::too_many_arguments)]
fn flow(
    fonts: &yk::FontSet,
    blocks: &[Block],
    st: &Styles,
    spec: &yk::PageSpec,
    title: &str,
    math: &suushiki::MathFont<'_>,
    math_font: usize,
    log: &mut String,
) -> pw_page::Document {
    let opts = yk::Options::default();
    let bottom = spec.height - spec.margin_bottom;
    let mut doc = pw_page::Document { title: title.into(), ..Default::default() };
    let new_page = || pw_page::Page { width: spec.width, height: spec.height, ..Default::default() };
    doc.pages.push(new_page());
    let mut y = spec.margin_top;
    let mut at_top = true;
    let rule = pw_page::Color(0x40, 0x40, 0x40);
    for (bi, b) in blocks.iter().enumerate() {
        let math_para;
        let (b, boxes): (&Block, Vec<suushiki::MathBox>) = match b {
            Block::MathPara(src, base) => {
                let (p, boxes) = math_paragraph(src, base, math);
                math_para = Block::Para(p);
                (&math_para, boxes)
            }
            other => (other, Vec::new()),
        };
        match b {
            Block::MathPara(..) => unreachable!(),
            Block::Math { id, latex } => {
                let size = st.body.text.size;
                let mb = math.layout_latex(latex, size, true).unwrap_or_else(|e| panic!("数式 {latex}: {e}"));
                let gap = size * 0.6;
                let h = mb.ascent + mb.descent + gap * 2.0;
                if y + h > bottom && !at_top {
                    doc.pages.push(new_page());
                    y = spec.margin_top;
                }
                let x = spec.margin_left + (spec.measure() - mb.width) / 2.0;
                let baseline = y + gap + mb.ascent;
                let pg = doc.pages.last_mut().unwrap();
                pg.block_ids.push(id.clone());
                pg.items.extend(math_items(&mb, math_font, x, baseline));
                let _ = writeln!(log, "   math  {id}| {latex}（幅 {:.1}pt、高さ {:.1}+{:.1}pt）", mb.width, mb.ascent, mb.descent);
                y += h;
                at_top = false;
            }
            Block::Para(p) => {
                let s = &p.style;
                let lines = yk::layout_paragraph(fonts, p, spec.measure() - s.left_indent, &opts);
                for l in &lines {
                    let _ = writeln!(log, "{:>7.2} {}{}| {}", l.adjustment, if l.forced { "!" } else { " " }, p.id.as_deref().unwrap_or(""), l.text);
                }
                if !at_top {
                    y += s.space_before;
                    if s.keep_with_next {
                        // If 2 lines do not fit after a heading, start a new page
                        let next_h = match blocks.get(bi + 1) {
                            Some(Block::Para(n)) | Some(Block::MathPara(_, n)) => n.style.space_before + n.style.line_height * 2.0,
                            Some(Block::Table { .. }) | Some(Block::Math { .. }) => 40.0,
                            None => 0.0,
                        };
                        if y + s.line_height * lines.len() as f32 + s.space_after + next_h > bottom {
                            doc.pages.push(new_page());
                            y = spec.margin_top;
                            at_top = true;
                        }
                    }
                }
                let x0 = spec.margin_left + s.left_indent;
                for (li, line) in lines.iter().enumerate() {
                    let mut placed = yk::place_line(fonts, line, s, &opts, x0, y, at_top);
                    if y + placed.height > bottom + 0.01 && !at_top {
                        doc.pages.push(new_page());
                        y = spec.margin_top;
                        at_top = true;
                        placed = yk::place_line(fonts, line, s, &opts, x0, y, at_top);
                    }
                    let pg = doc.pages.last_mut().unwrap();
                    if let Some(id) = &p.id
                        && !pg.block_ids.contains(id)
                    {
                        pg.block_ids.push(id.clone());
                    }
                    if li == 0
                        && let Some(m) = &p.marker
                    {
                        let mp = yk::Paragraph { id: None, text: m.clone(), spans: vec![], ruby: vec![], objects: vec![], marker: None, style: s.clone() };
                        let ml = yk::layout_paragraph(fonts, &mp, f32::MAX / 4.0, &opts);
                        let mx = x0 - line_width(&ml[0]) - s.text.size * 0.4;
                        pg.items.extend(to_runs(yk::place_line(fonts, &ml[0], s, &opts, mx, y, at_top).runs));
                    }
                    for &(oi, ox, ob) in &placed.objects {
                        pg.items.extend(math_items(&boxes[oi], math_font, ox, ob));
                    }
                    pg.items.extend(to_runs(placed.runs));
                    y += placed.height;
                    at_top = false;
                }
                y += s.space_after;
            }
            Block::Table { id, rows, right } => {
                let pad = 4.0;
                let ncol = rows[0].len();
                let cell_para = |r: usize, text: &str, measure: f32| {
                    let style = if r == 0 { &st.cell_head } else { &st.cell };
                    let p = yk::Paragraph { id: None, text: text.into(), spans: vec![], ruby: vec![], objects: vec![], marker: None, style: style.clone() };
                    yk::layout_paragraph(fonts, &p, measure, &opts)
                };
                // Column widths: the outer columns follow their contents, and the middle column takes the
                // rest
                let mut widths = vec![0.0f32; ncol];
                for (r, row) in rows.iter().enumerate() {
                    for (c, t) in row.iter().enumerate() {
                        widths[c] = widths[c].max(line_width(&cell_para(r, t, f32::MAX / 4.0)[0]) + pad * 2.0);
                    }
                }
                let fixed: f32 = widths.iter().enumerate().filter(|(c, _)| *c != 1).map(|(_, w)| w).sum();
                widths[1] = spec.measure() - fixed;
                let pg_idx = doc.pages.len() - 1;
                doc.pages[pg_idx].block_ids.push(id.clone());
                let x_left = spec.margin_left;
                let x_right = x_left + spec.measure();
                let mut row_tops = vec![y];
                for (r, row) in rows.iter().enumerate() {
                    let mut h = 0.0f32;
                    let mut x = x_left;
                    let mut items = Vec::new();
                    for (c, t) in row.iter().enumerate() {
                        let lines = cell_para(r, t, widths[c] - pad * 2.0);
                        let s = if r == 0 { &st.cell_head } else { &st.cell };
                        let mut cy = y + pad;
                        for line in &lines {
                            let shift = if right[c] { widths[c] - pad * 2.0 - line_width(line) } else { 0.0 };
                            let placed = yk::place_line(fonts, line, s, &opts, x + pad + shift, cy, false);
                            cy += placed.height;
                            items.extend(to_runs(placed.runs));
                        }
                        h = h.max(cy - y + pad);
                        x += widths[c];
                    }
                    doc.pages[pg_idx].items.extend(items);
                    y += h;
                    row_tops.push(y);
                }
                let pg = &mut doc.pages[pg_idx];
                for (i, &ry) in row_tops.iter().enumerate() {
                    let w = if i == 0 || i == row_tops.len() - 1 { 1.0 } else if i == 1 { 0.6 } else { 0.3 };
                    pg.items.push(pw_page::Item::Line { x1: x_left, y1: ry, x2: x_right, y2: ry, width: w, color: rule });
                }
                y += 8.0;
            }
        }
    }
    // Page number
    let nombre_style = yk::ParaStyle { text: st.body.text, line_height: 10.0, ..st.body.clone() };
    let n = doc.pages.len();
    for (i, pg) in doc.pages.iter_mut().enumerate() {
        let p = yk::Paragraph { id: None, text: format!("{}", i + 1), spans: vec![], ruby: vec![], objects: vec![], marker: None, style: nombre_style.clone() };
        let l = &yk::layout_paragraph(fonts, &p, f32::MAX / 4.0, &opts)[0];
        let x = (spec.width - line_width(l)) / 2.0;
        pg.items.extend(to_runs(yk::place_line(fonts, l, &nombre_style, &opts, x, spec.height - spec.margin_bottom + 14.0, false).runs));
    }
    let _ = n;
    doc
}

fn yokogaki(out: &Path, embedding: FontEmbedding) {
    let title = "連筆 M0 組版見本";
    let mincho_data = load_font(MINCHO, 0);
    let gothic_data = load_font(GOTHIC_B, 0);
    let mut fonts = yk::FontSet::default();
    let mincho = fonts.add(yk::Font::new(mincho_data.clone(), 0).expect("明朝"));
    let gothic = fonts.add(yk::Font::new(gothic_data.clone(), 0).expect("ゴシック"));
    // Proportional faces for Latin text (BIZ UDPMincho/Gothic, the 2nd in the same .ttc)
    let mincho_p = fonts.add(yk::Font::new(mincho_data.clone(), 1).expect("P明朝"));
    let gothic_p = fonts.add(yk::Font::new(gothic_data.clone(), 1).expect("Pゴシック"));
    let st = styles(mincho, gothic, mincho_p, gothic_p);
    let blocks = sample_blocks(&st);
    let mm = |v: f32| v * 72.0 / 25.4;
    let spec = yk::PageSpec {
        width: mm(148.0),
        height: mm(210.0),
        margin_top: mm(18.0),
        margin_bottom: mm(18.0),
        // Make the width of the text area a whole multiple (33 characters) of the character advance
        margin_left: (mm(148.0) - 330.0) / 2.0,
        margin_right: (mm(148.0) - 330.0) / 2.0,
    };
    // The math font is one of the running system (Cambria Math on Windows)
    let t = std::time::Instant::now();
    let math_sys = pw_page::system_fonts::SystemFonts::load().math_font().expect("実行環境に数式フォントがない");
    println!("数式フォント: {} ({}, {})、探索 {:?}", math_sys.family, math_sys.path.display(), math_sys.index, t.elapsed());
    let t = std::time::Instant::now();
    let mut log = String::new();
    let math_index = math_sys.index;
    let math_data = Arc::new(math_sys.read().expect("数式フォントを読めない"));
    let math = suushiki::MathFont::new(&math_data, math_index).expect("数式フォントに MATH 表がない");
    let math_font = 4; // Font number in the pw-page document (the 5th of doc.fonts below)
    let mut doc = flow(&fonts, &blocks, &st, &spec, title, &math, math_font, &mut log);
    println!("横書き見本: {} ページ、組版 {:?}", doc.pages.len(), t.elapsed());
    fs::write(out.join("yokogaki-lines.txt"), log).unwrap();
    // Register the fonts in the same order as in the FontSet of yokogumi
    doc.fonts = vec![
        pw_page::Font { data: mincho_data.clone(), index: 0, family: "rpm".into(), weight: 400, generic: Some("serif".into()), outline_in_xhtml: false },
        pw_page::Font { data: gothic_data.clone(), index: 0, family: "rpg".into(), weight: 700, generic: Some("sans-serif".into()), outline_in_xhtml: false },
        pw_page::Font { data: mincho_data, index: 1, family: "rpmp".into(), weight: 400, generic: Some("serif".into()), outline_in_xhtml: false },
        pw_page::Font { data: gothic_data, index: 1, family: "rpgp".into(), weight: 700, generic: Some("sans-serif".into()), outline_in_xhtml: false },
        pw_page::Font { data: math_data.clone(), index: math_index, family: "rpmath".into(), weight: 400, generic: None, outline_in_xhtml: true },
    ];
    fs::write(out.join("yokogaki.pdf"), pw_page::write_pdf(&doc).unwrap()).unwrap();
    for i in 0..doc.pages.len() {
        fs::write(out.join(format!("yokogaki-{}.png", i + 1)), pw_page::render_png(&doc, i, 200.0).unwrap()).unwrap();
    }

    let pages = pw_page::to_frame_pages(&doc, &|_| None);
    let fonts = epub_fonts(&doc, embedding);
    for f in &fonts {
        if let Some((name, data)) = &f.file {
            println!("  埋め込みフォント {name}: {} ({:.1} MB)", f.face.family, data.len() as f64 / 1e6);
        }
    }
    let modified = now_iso();
    let mut files = Vec::new();
    let layout = layout_rendition(title, &modified, &pages, &fonts, false, &mut files);
    let chapter = include_str!("../assets/flow-yokogaki.xhtml");
    let css = include_str!("../assets/theme.css");
    let (flow, flow_hash) = flow_rendition(title, &modified, chapter, css, false, &mut files);
    files.push(("postword/manifest.json".into(), app_manifest(&flow_hash, "yokogumi 0.1.0", embedding)));
    write_epub(&out.join("yokogaki.epub"), title, vec![layout, flow], files);
}

// ---------------------------------------------------------------------------
// Manuscript paper

const GENKO_TEXT: &[&str] = &[
    "　　　　吾輩は猫である",
    "　　　　　　　　　　　　夏目漱石",
    "　吾輩は猫である。名前はまだ無い。",
    "　どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。吾輩はここで始めて人間というものを見た。しかもあとで聞くとそれは書生という人間中で一番獰悪な種族であったそうだ。",
    "「この書生というのは時々我々を捕えて煮て食うという話である。」しかしその当時は何という考もなかったから別段恐しいとも思わなかった。",
    "　明治38年1月、「ホトトギス」に発表された――とある。……続きは12月に。",
    "ぶら下げの見本：さしすせそたちつてとなに。ここまで",
    "追い出しの見本：さしすせそたちつてとなに」ここまで",
];

fn genko_paragraphs() -> Vec<Paragraph> {
    GENKO_TEXT
        .iter()
        .map(|s| {
            let mut p = Paragraph::new(*s);
            for num in ["38", "12"] {
                if let Some(i) = s.find(num) {
                    p = p.with_tcy(i..i + num.len());
                }
            }
            p
        })
        .collect()
}

fn genko(out: &Path, embedding: FontEmbedding) {
    let title = "原稿用紙見本";
    let spec = GridSpec::default();
    let paras = genko_paragraphs();
    let layout = genko_grid::layout(&spec, &paras);
    let geo = Geometry::fit(&spec, Paper::B4_LANDSCAPE, 12.0, 0.4);
    println!(
        "原稿用紙見本: {} 字、{} 行、{} ページ、マス {:.2} mm、警告 {}",
        layout.char_count,
        layout.line_count,
        layout.page_count,
        geo.cell_mm,
        layout.warnings.len()
    );
    let font_pt = geo.auto_font_size_pt();

    // Lay out in the common page format (PDF, images and fixed-layout XHTML are made from the same pages)
    let pt = |mm: f64| (mm * 72.0 / 25.4) as f32;
    let mut doc = pw_page::Document { title: title.into(), ..Default::default() };
    let mincho = load_font(MINCHO, 0);
    let fid = doc.add_font(pw_page::Font { data: mincho.clone(), index: 0, family: "rpm".into(), weight: 400, generic: Some("serif".into()), outline_in_xhtml: false });
    let grid_color = pw_page::Color(0xc8, 0x55, 0x3d);
    let font_pt = font_pt as f32;
    for page in 0..layout.page_count {
        let mut pg = pw_page::Page { width: pt(geo.paper.width_mm), height: pt(geo.paper.height_mm), ..Default::default() };
        let c = pt(geo.cell_mm);
        for line in 0..u32::from(spec.lines_per_page) {
            for slot in 0..spec.chars_per_line {
                let (x, y) = geo.cell_origin(line, slot);
                pg.items.push(pw_page::Item::Rect { x: pt(x), y: pt(y), w: c, h: c, stroke: Some((grid_color, 0.45)), fill: None });
            }
        }
        for p in layout.placements.iter().filter(|p| p.page == page) {
            let (x, y, _, _) = geo.placement_rect(p);
            let cells: Vec<(String, f64)> = if p.kind == UnitKind::Pair {
                p.text.chars().enumerate().map(|(i, ch)| (ch.to_string(), y + geo.cell_mm * i as f64)).collect()
            } else {
                // Place a shared one toward the bottom of the last cell
                let y = if p.position == SlotPosition::Shared { y + geo.cell_mm * 0.35 } else { y };
                vec![(p.text.clone(), y)]
            };
            for (text, y) in cells {
                let tcy = p.kind == UnitKind::Tcy;
                let fs = if tcy { font_pt * 0.9 } else { font_pt };
                let cell = pw_page::cell(fid, &doc.fonts[fid], (pt(x), pt(y), c), fs, &text, tcy);
                pg.items.push(pw_page::Item::Cell(cell));
            }
        }
        pg.block_ids = vec!["p_01".into()];
        doc.pages.push(pg);
    }
    fs::write(out.join("genko.pdf"), pw_page::write_pdf(&doc).unwrap()).unwrap();
    for i in 0..doc.pages.len() {
        fs::write(out.join(format!("genko-{}.png", i + 1)), pw_page::render_png(&doc, i, 110.0).unwrap()).unwrap();
    }
    let pages = pw_page::to_frame_pages(&doc, &|_| None);
    let fonts = epub_fonts(&doc, embedding);
    let modified = now_iso();
    let mut files = Vec::new();
    let layout_r = layout_rendition(title, &modified, &pages, &fonts, true, &mut files);
    let mut body = String::new();
    for (i, p) in paras.iter().enumerate() {
        let mut html = String::new();
        let mut pos = 0;
        let mut tcy = p.tcy.clone();
        tcy.sort_by_key(|r| r.start);
        for r in tcy {
            html.push_str(&escape(&p.text[pos..r.start]));
            let _ = write!(html, "<span class=\"tcy\">{}</span>", escape(&p.text[r.clone()]));
            pos = r.end;
        }
        html.push_str(&escape(&p.text[pos..]));
        let _ = writeln!(body, "<p id=\"p_{:02}\">{html}</p>", i + 1);
    }
    let chapter = include_str!("../assets/flow-genko.xhtml").replace("BODY", &body);
    let css = include_str!("../assets/theme-genko.css");
    let (flow, flow_hash) = flow_rendition(title, &modified, &chapter, css, true, &mut files);
    files.push(("postword/manifest.json".into(), app_manifest(&flow_hash, "genko-grid 0.1.0", embedding)));
    write_epub(&out.join("genko.epub"), title, vec![layout_r, flow], files);
}

// ---------------------------------------------------------------------------
// Mechanical check of the horizontal kinsoku of yokogumi

fn kinsoku_stress(out: &Path) {
    let rules = genko_grid::KinsokuRules::strong();
    let text = "「吾輩は猫である。」名前はまだ無い。どこで生れたか、とんと見当がつかぬ。何でも（薄暗い）じめじめした所で、ニャーニャー泣いていた事だけは記憶している！　吾輩はここで始めて『人間』というものを見た？　しかもあとで聞くと、それは書生という人間中で一番獰悪な種族であったそうだ……。この書生というのは――時々我々を捕えて【煮て】食うという話である。LenpitsuはRustで書かれ、MCP（Model Context Protocol）経由で読み書きできる。";
    let mut fonts = yk::FontSet::default();
    let f = fonts.add(yk::Font::new(load_font(MINCHO, 0), 0).unwrap());
    let style = yk::ParaStyle {
        text: yk::TextStyle { cjk_font: f, latin_font: f, size: 10.0 },
        line_height: 17.5,
        space_before: 0.0,
        space_after: 0.0,
        left_indent: 0.0,
        justify: true,
        keep_with_next: false,
        center: false,
    };
    let para = yk::Paragraph { id: None, text: text.into(), spans: vec![], ruby: vec![], objects: vec![], marker: None, style };
    let mut report = String::new();
    let (mut total, mut violations, mut forced, mut overflow) = (0, 0, 0, 0);
    for width_em in 8..=40 {
        let measure = width_em as f32 * 10.0;
        let lines = yk::layout_paragraph(&fonts, &para, measure, &yk::Options::default());
        for (i, l) in lines.iter().enumerate() {
            total += 1;
            let first = l.text.chars().next().map(String::from).unwrap_or_default();
            let last = l.text.chars().last().map(String::from).unwrap_or_default();
            let bad = rules.forbids_line_start(&first) || rules.forbids_line_end(&last);
            let w = line_width(l);
            let over = i + 1 < lines.len() && (w - measure).abs() > 0.05;
            if bad {
                violations += 1;
            }
            if l.forced {
                forced += 1;
            }
            if over {
                overflow += 1;
            }
            if bad || l.forced || over {
                let _ = writeln!(report, "行長 {width_em}em: 禁則{} 強制{} 幅{:.2}/{measure}: {}", bad as u8, l.forced as u8, w, l.text);
            }
        }
    }
    let _ = writeln!(report, "\n検査した行: {total}、禁則違反: {violations}、強制分割: {forced}、行長不一致（最終行以外）: {overflow}");
    println!("yokogumi 横書き禁則の機械検査: {total} 行中 禁則違反 {violations}、強制分割 {forced}、行長不一致 {overflow}");
    fs::write(out.join("kinsoku-stress.txt"), report).unwrap();
}
