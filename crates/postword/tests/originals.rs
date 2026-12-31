//! Before saving over a file for the first time, a copy of the original stays on this PC.

mod common;

use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::{App, sample_document};
use pw_i18n::tr;
use pw_model::{Coalesce, Transaction};

fn root(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pw-originals-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn app(root: &Path) -> App {
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let mut a = App::new(sample_document(), None);
    a.set_autosave_root(Some(root.join("autosave")));
    a
}

fn type_one(a: &mut App) {
    let (s, _) = a.session_and_ai();
    let op = s.doc().insert_text_op(&s.doc().blocks()[0].id.clone(), 0, "あ", &[]);
    s.commit(Transaction { ops: vec![op], ..Transaction::user() }, Coalesce::Never, 0).unwrap();
}

/// The contents of the copies.
fn copies(a: &App) -> Vec<Vec<u8>> {
    let Ok(d) = std::fs::read_dir(a.originals_dir().unwrap()) else { return Vec::new() };
    d.flatten().map(|f| std::fs::read(f.path()).unwrap()).collect()
}

/// An ordinary file written by Lenpitsu.
fn ours(r: &Path) -> Vec<u8> {
    let p = r.join("ours.epub");
    app(r).save_to(&p).unwrap();
    std::fs::read(p).unwrap()
}

/// An EPUB of other software, without the record of Lenpitsu.
fn foreign(r: &Path) -> Vec<u8> {
    common::rewrite_epub(&ours(r), |name, s| if name == "postword/manifest.json" { "x".into() } else { s })
}

#[test]
fn our_own_files_are_not_copied() {
    let r = root("own");
    let bytes = ours(&r);
    let p = r.join("a.epub");
    std::fs::write(&p, &bytes).unwrap();
    let mut a = app(&r);
    a.open_path(&p);
    for _ in 0..2 {
        type_one(&mut a);
        assert!(a.save_as(&p, false));
    }
    // When saving over another file of Lenpitsu that is not open
    let q = r.join("b.epub");
    std::fs::write(&q, &bytes).unwrap();
    assert!(a.save_as(&q, false));
    assert!(copies(&a).is_empty());
}

#[test]
fn the_original_is_copied_once_before_it_is_replaced() {
    let r = root("foreign");
    let bytes = foreign(&r);
    let p = r.join("本.epub");
    std::fs::write(&p, &bytes).unwrap();
    let mut a = app(&r);
    a.open_path(&p);
    assert!(copies(&a).is_empty(), "開いただけでは写さない");
    type_one(&mut a);
    assert!(a.save_as(&p, false));
    assert_eq!(copies(&a), std::slice::from_ref(&bytes));
    let kept = std::fs::read_dir(a.originals_dir().unwrap()).unwrap().next().unwrap().unwrap().path();
    assert!(a.message().unwrap().contains(&kept.display().to_string()), "{:?}", a.message());
    // From the second time on, it is already a file of Lenpitsu
    type_one(&mut a);
    assert!(a.save_as(&p, false));
    assert_eq!(copies(&a).len(), 1);
    // When opened, the copy is the original document
    let mut b = app(&r);
    b.open_path(&kept);
    assert!(!b.session().doc().blocks()[0].text().starts_with('あ'));
    // A copy is also made when saving over a file that is not open, and when exporting.
    for (i, export) in [false, true].into_iter().enumerate() {
        let q = r.join(format!("q{i}.epub"));
        let other = common::rewrite_epub(&bytes, |n, s| if n.ends_with("nav.xhtml") { format!("{s}<!--{i}-->") } else { s });
        std::fs::write(&q, &other).unwrap();
        if export {
            a.export(postword::app::Export::EpubReflow, &q).unwrap();
        } else {
            assert!(a.save_as(&q, false));
        }
        assert!(copies(&a).contains(&other), "{i}");
    }
}

/// A document of a newer Lenpitsu, and one changed elsewhere after it was opened, are copied too.
#[test]
fn newer_and_changed_files_are_copied() {
    let r = root("newer");
    let bytes = ours(&r);
    let p = r.join("a.epub");
    let newer = common::rewrite_epub(&bytes, |n, s| if n.ends_with("manifest.json") { s.replace("\"format_version\": 1", "\"format_version\": 99") } else { s });
    assert_ne!(newer, bytes);
    std::fs::write(&p, &newer).unwrap();
    let mut a = app(&r);
    a.open_path(&p);
    assert!(a.save_as(&p, false));
    assert_eq!(copies(&a), [newer]);
    let mut other = app(&r);
    type_one(&mut other);
    other.save_to(&p).unwrap();
    let theirs = std::fs::read(&p).unwrap();
    type_one(&mut a);
    assert!(a.save_as(&p, false));
    assert!(copies(&a).contains(&theirs));
}

/// If the copy cannot be kept, the file is not saved over. The document stays as it is.
#[test]
fn nothing_is_replaced_without_a_copy() {
    let r = root("blocked");
    let bytes = foreign(&r);
    let p = r.join("a.epub");
    std::fs::write(&p, &bytes).unwrap();
    let mut a = app(&r);
    std::fs::write(a.originals_dir().unwrap(), "フォルダーを作れなくする").unwrap();
    a.open_path(&p);
    type_one(&mut a);
    assert!(!a.save_as(&p, false));
    assert_eq!(std::fs::read(&p).unwrap(), bytes);
    assert!(a.is_dirty() && a.message().unwrap().contains("別の名前で保存"), "{:?}", a.message());
    assert!(a.save_as(&r.join("b.epub"), false));
}

/// Even if many things would be lost, all buttons can be reached in a small window.
#[test]
fn a_long_list_of_losses_fits() {
    let r = root("many");
    let p = r.join("a.epub");
    let add = "<p style=\"color: red\" lang=\"en\">一<br/>二<video/><input/><math/></p><hr/><aside>注</aside><script/><table>外<tr><td>表</td></tr></table><svg/>";
    let made = common::rewrite_epub(&foreign(&r), |n, s| match n {
        "flow/package.xml" => s
            .replace("</metadata>", "<dc:publisher>社</dc:publisher></metadata>")
            .replace("</manifest>", "<item id=\"z\" href=\"z.png\" media-type=\"image/png\" properties=\"cover-image\"/><item id=\"y\" href=\"y.pdf\" media-type=\"application/pdf\"/></manifest>"),
        n if n.ends_with("ch-001.xhtml") => s.replace("</body>", &format!("{add}</body>")),
        _ => s,
    });
    std::fs::write(&p, &made).unwrap();
    let mut a = app(&r);
    a.open_path(&p);
    let mut h: Harness<'_, App> = common::show(a, (640.0, 400.0), 0.25, 3);
    h.state_mut().save_checked(p.clone(), false, None);
    h.run_steps(3);
    for key in ["overwrite-other-name", "overwrite-anyway", "confirm-cancel"] {
        let b = h.get_by_label(&tr(key)).rect();
        assert!(b.top() >= 0.0 && b.bottom() <= 400.0, "{key} {b:?}");
    }
    for key in ["loss-math", "loss-script", "loss-embed", "loss-files", "loss-details", "loss-style", "loss-media", "loss-text"] {
        assert!(h.query_by_label(&format!("・ {}", tr(key))).is_some(), "{key}");
    }
    h.get_by_label(&tr("overwrite-anyway")).click();
    h.run_steps(3);
    assert_eq!(copies(h.state()), [made]);
}
