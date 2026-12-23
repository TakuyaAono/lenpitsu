use std::io::Cursor;

use epub_multi::*;

fn two_rendition_epub() -> Vec<u8> {
    let modified = "2026-12-17T00:00:00Z";
    let mut layout = Package::new("urn:uuid:a", "見本", "ja", modified);
    layout.add_meta("rendition:layout", "pre-paginated");
    layout.add_item(Item::new("nav", "nav.xhtml", "application/xhtml+xml").with_properties("nav"));
    layout.add_item(Item::new("p1", "page-0001.xhtml", "application/xhtml+xml"));
    layout.spine.push(Itemref::new("p1").with_properties("page-spread-right"));
    layout.page_progression_direction = Some("rtl".into());

    let mut flow = Package::new("urn:uuid:a", "見本 & <原稿>", "ja", modified);
    flow.add_meta("rendition:layout", "reflowable");
    flow.add_item(Item::new("nav", "nav.xhtml", "application/xhtml+xml").with_properties("nav"));
    flow.add_item(Item::new("c1", "text/ch-001.xhtml", "application/xhtml+xml"));
    flow.spine.push(Itemref::new("c1"));

    let mut w = EpubWriter::new(Cursor::new(Vec::new())).unwrap();
    // The second version gets an extension other than .opf (Kindle fails when there are two .opf files)
    for (p, pkg) in [("layout/package.opf", &layout), ("flow/package.xml", &flow)] {
        w.add_file(p, pkg.to_xml().as_bytes()).unwrap();
    }
    w.add_file("layout/page-0001.xhtml", b"<html/>").unwrap();
    w.add_file("flow/text/ch-001.xhtml", "<p>本文</p>".as_bytes()).unwrap();
    let container = Container {
        rootfiles: vec![
            Rootfile::new("layout/package.opf").with_selection(Selection {
                layout: Some("pre-paginated".into()),
                label: Some("筆者レイアウト".into()),
                ..Selection::default()
            }),
            Rootfile::new("flow/package.xml").with_selection(Selection {
                layout: Some("reflowable".into()),
                label: Some("リフロー".into()),
                ..Selection::default()
            }),
        ],
    };
    let meta = ContainerMetadata {
        identifier: "urn:uuid:a".into(),
        modified: modified.into(),
        title: Some("見本".into()),
        language: Some("ja".into()),
    };
    w.finish(&container, Some(&meta)).unwrap().into_inner()
}

#[test]
fn mimetype_is_first_and_stored() {
    let bytes = two_rendition_epub();
    // ZIP local header: the name starts at byte 30, the compression method is at byte 8 (0 = stored)
    assert_eq!(&bytes[0..4], b"PK\x03\x04");
    assert_eq!(u16::from_le_bytes([bytes[8], bytes[9]]), 0);
    assert_eq!(&bytes[30..38], b"mimetype");
    assert_eq!(&bytes[38..38 + MIMETYPE.len()], MIMETYPE.as_bytes());
}

#[test]
fn roundtrip_two_renditions() {
    let mut r = EpubReader::new(Cursor::new(two_rendition_epub())).unwrap();
    let rs = r.renditions().unwrap();
    assert_eq!(rs.len(), 2);
    assert_eq!(rs[0].0.full_path, "layout/package.opf");
    assert_eq!(rs[0].0.selection.layout.as_deref(), Some("pre-paginated"));
    assert_eq!(rs[0].0.selection.label.as_deref(), Some("筆者レイアウト"));
    assert_eq!(rs[0].1.meta_value("rendition:layout"), Some("pre-paginated"));
    assert_eq!(rs[0].1.page_progression_direction.as_deref(), Some("rtl"));
    assert_eq!(rs[0].1.spine[0].properties.as_deref(), Some("page-spread-right"));
    assert_eq!(rs[1].0.full_path, "flow/package.xml");
    assert_eq!(rs[1].1.title, "見本 & <原稿>");
    assert_eq!(rs[1].1.modified, "2026-12-17T00:00:00Z");
    let flow = r.rendition_by_layout("reflowable").unwrap().unwrap();
    let ch = flow.1.item("c1").unwrap();
    let path = resolve_href(&flow.0.full_path, &ch.href);
    let opfs = r.file_names().iter().filter(|n| n.ends_with(".opf")).count();
    assert_eq!(opfs, 1);
    assert_eq!(path, "flow/text/ch-001.xhtml");
    assert_eq!(r.read_string(&path).unwrap(), "<p>本文</p>");
    assert!(r.file_names().contains(&"META-INF/metadata.xml".to_string()));
}

#[test]
fn container_parse_accepts_other_prefix() {
    let src = r#"<?xml version="1.0"?>
<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:r="http://www.idpf.org/2013/rendition" version="1.0">
 <rootfiles><rootfile full-path="a.opf" media-type="application/oebps-package+xml" r:layout="reflowable"/></rootfiles>
</container>"#;
    let c = Container::parse(src).unwrap();
    assert_eq!(c.rootfiles[0].selection.layout.as_deref(), Some("reflowable"));
}

#[test]
fn resolve_relative_paths() {
    assert_eq!(resolve_href("OEBPS/content.opf", "../shared/a.woff2"), "shared/a.woff2");
    assert_eq!(resolve_href("content.opf", "text/a.xhtml#x"), "text/a.xhtml");
    // Review item 26: %XX is turned back into the character. Unreadable forms stay as they are
    assert_eq!(resolve_href("a/content.opf", "%E7%AB%A0%201.xhtml"), "a/章 1.xhtml");
    assert_eq!(resolve_href("content.opf", "100%.xhtml"), "100%.xhtml");
    assert_eq!(resolve_href("content.opf", "%FF.xhtml"), "%FF.xhtml");
}
