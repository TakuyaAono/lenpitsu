//! Table of contents: saving and reading, page numbers, and export.

#[cfg(windows)]
use pw_export::layout;
use pw_export::{SaveOptions, flow, load, save};
use pw_model::{Block, BlockAttrs, BlockKind as K, Document, IdGen, Mode, Toc};

fn doc(kinds: &[(K, &str)]) -> Document {
    let mut m = Document::with_id_gen(IdGen::fixed(1));
    let blocks: Vec<Block> = kinds.iter().map(|(k, t)| m.new_block(BlockAttrs::new(*k), t)).collect();
    Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
}

fn toc(depth: u8, title: bool) -> (K, &'static str) {
    (K::Toc(Toc { depth, title }), "")
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut x = String::new();
    std::io::Read::read_to_string(&mut z.by_name(name).unwrap(), &mut x).unwrap();
    x
}

/// The depth, the title and the page break come back, and the text in it does not mix with the document.
#[test]
fn saved_and_read_back() {
    let p = (K::Paragraph, "本文");
    let cases: [Vec<(K, &str)>; 7] = [
        vec![p, toc(3, true), (K::Heading(1), "一 <章>"), (K::Heading(2), "節"), p, (K::Heading(1), "二"), (K::Heading(3), "小")],
        // A level is skipped
        vec![toc(3, false), (K::Heading(3), "小"), (K::Heading(1), "大"), (K::Heading(3), "小"), (K::Heading(2), "中")],
        vec![(K::Heading(1), "一"), p, (K::Heading(1), "二"), toc(1, true), p],
        // There are no headings
        vec![p, toc(2, true), p],
        vec![toc(2, true)],
        vec![(K::ListItem { ordered: true, depth: 1 }, "項目"), toc(2, true), (K::ListItem { ordered: false, depth: 0 }, "項目")],
        vec![p, toc(3, true), p, (K::Heading(6), "深い")],
    ];
    for c in cases {
        for mode in [Mode::Yokogaki, Mode::Genko] {
            for page_break in [false, true] {
                let mut d = doc(&c);
                let mut blocks = d.blocks().to_vec();
                blocks.iter_mut().skip(1).for_each(|b| b.attrs.break_before = page_break);
                d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
                d.mode = mode;
                let bytes = save(&mut d, &SaveOptions::default()).unwrap();
                let l = load(&bytes).unwrap();
                assert_eq!(l.doc.blocks(), d.blocks(), "{c:?}");
                assert_eq!(l.doc.mode, mode);
                for ch in flow::chapters(&d, "T") {
                    let mut r = quick_xml::Reader::from_str(&ch.xhtml);
                    while !matches!(r.read_event().unwrap(), quick_xml::events::Event::Eof) {}
                }
            }
        }
    }
}

#[test]
fn links_go_to_the_chapter_of_the_heading() {
    let d = doc(&[(K::Heading(1), "一"), toc(3, true), (K::Heading(2), "節"), (K::Heading(1), "二")]);
    let id = |i: usize| d.blocks()[i].id.to_string();
    let chs = flow::chapters(&d, "T");
    let x = &chs[0].xhtml;
    let want = format!(
        "role=\"doc-toc\" data-depth=\"3\">\n<p class=\"pw-toc-title\">目次</p>\n<ol>\n<li><a href=\"#{}\">一</a><ol>\n<li><a href=\"#{}\">節</a></li>\n</ol>\n</li>\n<li><a href=\"ch-002.xhtml#{}\">二</a></li>\n</ol>\n</nav>",
        id(0),
        id(2),
        id(3)
    );
    assert!(x.contains(&want), "{want}\n{x}");
}

/// Even with an odd table of contents written by hand, the text is not lost.
#[test]
fn odd_tocs_in_files() {
    let read = |x: &str| {
        let (mut out, mut notes) = (Vec::new(), Default::default());
        flow::read_chapter(&format!("<html xmlns=\"http://www.w3.org/1999/xhtml\"><body>{x}</body></html>"), &mut out, &mut IdGen::fixed(1), &mut notes, true).unwrap();
        out.iter().map(|b| b.kind().toc().map_or(b.text().to_string(), |t| format!("[{}{}]", t.depth, if t.title { "題" } else { "" }))).collect::<Vec<_>>().join("/")
    };
    assert_eq!(read("<nav class=\"a pw-toc\" data-depth=\"9\"><p>目次</p><nav><p>中</p></nav></nav><p>後</p>"), "[3題]/後");
    assert_eq!(read("<nav class=\"pw-toc\" data-depth=\"1\" data-title=\"no\"/><p>後</p><nav class=\"pw-toc\"><ol><li>二つ目</li></ol></nav><p>終</p>"), "[1]/後/終");
    assert_eq!(read("<p>前</p><nav><ol><li>ほか</li></ol></nav><p>後</p>"), "前/ほか/後");
    assert_eq!(read("<ul><li>項<nav class=\"pw-toc\"><p>x</p></nav></li><li>目</li></ul>"), "項/目");
}

/// The text on a page (text at the same height joined together).
#[cfg(windows)]
fn rows(p: &pw_page::Page) -> Vec<String> {
    let mut out: Vec<(f32, String)> = Vec::new();
    for i in &p.items {
        if let pw_page::Item::Glyphs(g) = i {
            let text: String = g.glyphs.iter().map(|g| g.text.as_str()).collect();
            match out.last_mut().filter(|o| (o.0 - g.baseline).abs() < 0.05) {
                Some(o) => o.1.push_str(&text),
                None => out.push((g.baseline, text)),
            }
        }
    }
    out.into_iter().map(|o| o.1).collect()
}

/// The number is the same as the one at the bottom of the page with the heading. The lines of the table of
/// contents do not move when the digits of the numbers change.
#[cfg(windows)]
#[test]
fn page_numbers_match_the_pages() {
    let long = "吾輩は猫である。名前はまだ無い。".repeat(36);
    let heads: Vec<(K, String)> = (0..130)
        .flat_map(|i| {
            let k = K::Heading([1, 2, 3, 2][i % 4]);
            let t = if i % 9 == 0 { format!("{i}番 {}", "長い見出しの文が続いて折り返すところ".repeat(3)) } else { format!("{i}番 見出し") };
            [(k, t), (K::Paragraph, long.clone())]
        })
        .collect();
    let mut kinds: Vec<(K, &str)> = vec![(K::Paragraph, "前書き"), toc(3, true)];
    kinds.extend(heads.iter().map(|(k, t)| (*k, t.as_str())));
    let d = doc(&kinds);
    let pages = layout::layout(&d, "T").unwrap();
    assert!(pages.pages.len() > 100, "{}", pages.pages.len());
    let id = d.blocks()[1].id.to_string();
    let of_toc: Vec<usize> = (0..pages.pages.len()).filter(|i| pages.pages[*i].block_ids.contains(&id)).collect();
    assert!(of_toc.len() >= 3 && of_toc[0] == 0, "{of_toc:?}");
    let mut links = Vec::new();
    for i in &of_toc {
        let p = &pages.pages[*i];
        assert_eq!(p.block_ids.iter().filter(|b| **b == id).count(), 1);
        assert!(p.block_ids.iter().all(|b| !b.contains('\n')), "{:?}", p.block_ids);
        assert!(p.spots.iter().all(|s| (s.block as usize) < p.block_ids.len()));
        links.extend(p.items.iter().filter_map(|i| if let pw_page::Item::Goto { page, label, x, w, .. } = i { Some((*page, label.clone(), *x, *w)) } else { None }));
    }
    let lines = d.toc_lines(3);
    assert_eq!(links.len(), lines.len());
    let numbers = layout::heading_pages(&d);
    let mut last_right = None;
    for (l, (page, label, x, w)) in lines.iter().zip(&links) {
        let head = d.blocks()[l.block].id.to_string();
        let first = pages.pages.iter().position(|p| p.block_ids.contains(&head)).unwrap();
        assert_eq!(*page, first, "{label}");
        assert_eq!(numbers[&l.block], first + 1);
        assert_eq!(*label, format!("{} {}", l.text, first + 1));
        // The right ends are aligned
        assert!(last_right.is_none_or(|r: f32| (r - (x + w)).abs() < 0.01));
        last_right = Some(x + w);
    }
    // The text of the table of contents can be read in the order of title, text and number
    let text = rows(&pages.pages[0]).join("\n");
    assert!(text.contains("目次\n0番"), "{text}");
    let n = numbers[&lines[1].block];
    assert!(text.contains(&format!("1番 見出し{n}\n")), "{text}");
    // When laying out while showing, the form without numbers is passed first, and the places of the lines
    // are the same
    let (mut shown, mut fixed) = (Vec::new(), 0);
    layout::layout_each(&d, "T", &mut |s| {
        match s {
            layout::Step::Page(p) => shown.push(p),
            layout::Step::Numbered(i, p) => {
                fixed += 1;
                assert_eq!(shown[i].spots, p.spots);
                assert!(!shown[i].items.iter().any(|i| matches!(i, pw_page::Item::Goto { .. })));
            }
            _ => {}
        }
        true
    })
    .unwrap();
    assert_eq!(fixed, of_toc.len());
    // The PDF gets the links to pages too
    let pdf = layout::pdf(&d, "T").unwrap();
    let count = |s: &[u8]| pdf.windows(s.len()).filter(|w| *w == s).count();
    assert_eq!(count(b"/S /GoTo") + count(b"/GoTo"), 2 * lines.len());
}

/// If there are no headings to list, nothing is shown, and no blank page for the page break appears.
/// Manuscript paper does not show it either.
#[cfg(windows)]
#[test]
fn nothing_to_show() {
    let build = |kinds: &[(K, &str)], breaks: &[usize], mode| {
        let mut blocks = doc(kinds).blocks().to_vec();
        breaks.iter().for_each(|i| blocks[*i].attrs.break_before = true);
        let mut d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
        d.mode = mode;
        d
    };
    let p = (K::Paragraph, "字");
    let h = (K::Heading(1), "見出し");
    let n = |d: &Document| layout::layout(d, "T").unwrap().pages.len();
    for (kinds, breaks, want) in [
        (vec![p, toc(3, true), p], vec![], 1),
        (vec![p, toc(3, true), p], vec![1], 2),
        (vec![p, toc(3, true), p], vec![1, 2], 2),
        (vec![toc(3, true), p], vec![1], 1),
        (vec![p, toc(3, true)], vec![], 1),
        (vec![toc(3, true)], vec![], 1),
    ] {
        assert_eq!(n(&build(&kinds, &breaks, Mode::Yokogaki)), want, "{kinds:?} {breaks:?}");
        assert_eq!(n(&build(&kinds, &breaks, Mode::Genko)), want, "原稿用紙 {kinds:?} {breaks:?}");
    }
    let d = build(&[p, toc(3, true), h], &[1], Mode::Genko);
    assert_eq!(n(&d), 2);
    assert!(!pw_export::markdown::write(&d, "").contains("目次"));
    assert_eq!(n(&build(&[p, toc(3, true), h], &[1, 2], Mode::Yokogaki)), 3);
}

/// The fixed version links to the file of the page with the heading.
#[cfg(windows)]
#[test]
fn fixed_pages_link_to_each_other() {
    let mut blocks = doc(&[toc(3, true), (K::Heading(1), "一"), (K::Heading(1), "二")]).blocks().to_vec();
    blocks[1].attrs.break_before = true;
    blocks[2].attrs.break_before = true;
    let mut d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
    let bytes = save(&mut d, &SaveOptions::default()).unwrap();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let names: Vec<String> = z.file_names().map(|n| n.unwrap().into_owned()).collect();
    let first = names.iter().find(|n| n.ends_with("page-0001.xhtml")).unwrap();
    let mut x = String::new();
    std::io::Read::read_to_string(&mut z.by_name(first).unwrap(), &mut x).unwrap();
    for (n, t) in [(2, "一"), (3, "二")] {
        assert!(x.contains(&format!("href=\"page-000{n}.xhtml\" aria-label=\"{t} {n}\"")), "{x}");
    }
}

#[test]
fn docx_and_markdown() {
    let mut blocks = doc(&[(K::Paragraph, "前"), toc(2, true), (K::Heading(1), "一 & 二"), (K::Heading(2), "節"), (K::Heading(3), "小"), (K::Paragraph, "後")]).blocks().to_vec();
    blocks[1].attrs.break_before = true;
    let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
    let bytes = pw_export::docx::write(&d, "T").unwrap();
    let x = part(&bytes, "word/document.xml");
    let mut r = quick_xml::Reader::from_str(&x);
    while !matches!(r.read_event().unwrap(), quick_xml::events::Event::Eof) {}
    let count = |s: &str| x.matches(s).count();
    assert!(x.contains("<w:pStyle w:val=\"TOCHeading\"/><w:pageBreakBefore/></w:pPr><w:r><w:t>目次"), "{x}");
    assert!(x.contains(" TOC \\o \"1-2\" \\h "), "{x}");
    assert_eq!((count("w:val=\"TOC1\""), count("w:val=\"TOC2\""), count("w:val=\"TOC3\"")), (1, 1, 0));
    assert_eq!((count("\"begin\""), count("\"separate\""), count("\"end\"")), (count("\"end\""), count("\"end\""), count("\"end\"")), "{x}");
    assert_eq!((count("<w:bookmarkStart"), count("<w:bookmarkEnd")), (2, 2));
    assert!(part(&bytes, "word/styles.xml").contains("w:styleId=\"TOC3\""));
    let md = pw_export::markdown::write(&d, "");
    assert!(md.contains("**目次**\n\n- 一 \\& 二\n  - 節\n\n# "), "{md}");
}

/// The page break of a table of contents that is not shown goes to the next paragraph. Nothing is added to a
/// document without a table of contents.
#[test]
fn docx_without_lines() {
    let mut blocks = doc(&[(K::Paragraph, "前"), toc(2, true), (K::Paragraph, "後")]).blocks().to_vec();
    blocks[1].attrs.break_before = true;
    let d = Document::from_blocks(blocks, IdGen::fixed(2)).unwrap();
    let x = part(&pw_export::docx::write(&d, "T").unwrap(), "word/document.xml");
    assert!(!x.contains("sdt") && x.contains("<w:pageBreakBefore/></w:pPr><w:r>") && x.matches("<w:pageBreakBefore/>").count() == 1, "{x}");
    let plain = pw_export::docx::write(&doc(&[(K::Heading(1), "一")]), "T").unwrap();
    assert!(!part(&plain, "word/styles.xml").contains("TOC") && !part(&plain, "word/document.xml").contains("bookmark"));
}
