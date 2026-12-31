//! The window for getting fonts on the first start, "Fonts" in the settings, and "Get and include" from the
//! warning. No network is used (the download is replaced). There is one font list and one location for the
//! whole process, so there is only one test.

#![cfg(windows)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::installable;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::App;
use postword::SettingsTab;
use postword::fetch::FetchError;
use postword::font_catalog::{Catalog, set_catalog};
use postword::settings::Settings;
use pw_i18n::{t, tr};
use sha2::{Digest, Sha256};

type H = Harness<'static, App>;

/// The number of times the network was used, and a connection that fails while `down`.
struct Net {
    calls: AtomicUsize,
    /// 0: works, 1: only gothic fails, 2: everything fails, 3: waits in the middle of a download.
    mode: AtomicUsize,
}

fn entry(id: &str, name: &str, family: &str, file: &str, data: &[u8]) -> String {
    let hash: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
    format!(
        r#"
[[fonts]]
id = "{id}"
name = "{name}"
families = ["{family}"]
source = "x"
kind = "ud-mincho"
languages = ["ja"]
recommended = ["ja"]
license = "OFL-1.1"
base = "https://example.invalid/"
license_file = "OFL.txt"
files = [{{ path = "{file}", bytes = {}, sha256 = "{hash}" }}]
"#,
        data.len()
    )
}

struct Place {
    root: PathBuf,
    net: Arc<Net>,
    mincho: Arc<Vec<u8>>,
    gothic: Arc<Vec<u8>>,
}

impl Place {
    fn start(&self, name: &str, fonts: &str, file: bool) -> H {
        let mut doc = postword::lang::new_document();
        let id = doc.blocks()[0].id.clone();
        doc.apply_op(&pw_model::Op::InsertText { block: id, at: 0, text: "本文だけの文書。".into(), marks: Default::default() }).unwrap();
        let mut a = App::new(doc, None);
        a.set_autosave_root(None);
        a.set_font_dir(Some(self.root.join(fonts)));
        a.set_settings_path(Some(self.root.join(name)));
        let (net, mincho, gothic) = (self.net.clone(), self.mincho.clone(), self.gothic.clone());
        a.set_font_fetch(Arc::new(move |url, sink| {
            net.calls.fetch_add(1, Ordering::SeqCst);
            let mode = net.mode.load(Ordering::SeqCst);
            if mode == 2 || mode == 1 && url.ends_with("g.ttc") {
                return Err(FetchError::Network(String::new()));
            }
            let data: &[u8] = if url.ends_with("OFL.txt") {
                b"SIL OPEN FONT LICENSE"
            } else if url.ends_with("m.ttc") {
                &mincho
            } else {
                &gothic
            };
            for c in data.chunks(1 << 16) {
                while net.mode.load(Ordering::SeqCst) == 3 {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    if !sink(&[]) {
                        return Err(FetchError::Stopped);
                    }
                }
                if !sink(c) {
                    return Err(FetchError::Stopped);
                }
            }
            Ok(())
        }));
        a.offer_fonts(file);
        common::show(a, (1280.0, 900.0), 0.05, 4)
    }

    fn offered(&self, name: &str) -> bool {
        Settings::load_from(&self.root.join(name)).fonts_offered
    }
}

fn wait(h: &mut H, what: &str, ok: impl Fn(&H) -> bool) {
    let t = std::time::Instant::now();
    while !ok(h) {
        assert!(t.elapsed().as_secs() < 60, "{what}: {:?}", h.state().message());
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.run_steps(2);
    }
    h.run_steps(4);
}

fn has(h: &H, key: &str) -> bool {
    h.query_all_by_label(&tr(key)).next().is_some()
}

fn press(h: &mut H, s: &str) {
    h.get_by_label(s).click();
    h.run_steps(4);
}

fn toggle(h: &mut H, s: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, s).click();
    h.run_steps(4);
}

fn save(h: &mut H, to: &Path) {
    h.state_mut().save_checked(to.to_path_buf(), false, None);
    h.run_steps(4);
    assert!(to.is_file());
}

#[test]
fn fonts_are_offered_once_and_can_be_got() {
    let win = PathBuf::from(std::env::var("WINDIR").unwrap()).join("Fonts");
    let (Ok(mincho), Ok(gothic)) = (std::fs::read(win.join("BIZ-UDMinchoM.ttc")), std::fs::read(win.join("BIZ-UDGothicR.ttc"))) else {
        return;
    };
    std::mem::forget(pw_i18n::override_for_thread(pw_i18n::Catalog::embedded().localizer("ja")));
    let root = std::env::temp_dir().join(format!("pw-font-first-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let p = Place {
        net: Arc::new(Net { calls: AtomicUsize::new(0), mode: AtomicUsize::new(0) }),
        mincho: Arc::new(installable(mincho)),
        gothic: Arc::new(installable(gothic)),
        root,
    };
    let head = "format = 1\n[sources.x]\nname = \"例の配布元\"\nsite = \"https://example.invalid/\"\n";
    let list = format!("{head}{}{}", entry("t-mincho", "例の明朝", "BIZ UDMincho", "m.ttc", &p.mincho), entry("t-gothic", "例のゴシック", "BIZ UDGothic", "g.ttc", &p.gothic));
    let c = Catalog::read(Some(&list), None);
    assert!(c.problems.is_empty(), "{:?}", c.problems);
    set_catalog(c);
    let mb = |b: usize| format!("{:.1}", b as f64 / 1e6);
    let both = t!("font-first-get", count = 2, size = mb(p.mincho.len() + p.gothic.len()));

    // It does not appear when started with a file, and that does not count as done
    let h = p.start("a.toml", "f1", true);
    assert!(!has(&h, "font-first") && !p.offered("a.toml"));
    // It appears on a normal start (BIZ UD that comes with Windows does not count). Only showing it does not
    // count as done
    let mut h = p.start("a.toml", "f1", false);
    assert!(has(&h, "font-first") && !p.offered("a.toml"));
    // Clearing check marks changes the number, and with none left the button cannot be pressed
    toggle(&mut h, "例の明朝");
    assert!(h.query_by_label(&t!("font-first-get", count = 1, size = mb(p.gothic.len()))).is_some());
    toggle(&mut h, "例のゴシック");
    assert!(h.get_by_label(&tr("font-get")).accesskit_node_disabled());
    toggle(&mut h, "例の明朝");
    toggle(&mut h, "例のゴシック");
    assert!(h.query_by_label(&both).is_some());
    // The first focus is on "Later". The network has not been used yet
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(!has(&h, "font-first") && p.offered("a.toml"));
    let h = p.start("a.toml", "f1", false);
    assert!(!has(&h, "font-first"), "2 度は出さない");
    assert_eq!(p.net.calls.load(Ordering::SeqCst), 0);
    drop(h);

    // No connection: writing works, and it can be tried again
    p.net.mode.store(2, Ordering::SeqCst);
    let mut h = p.start("b.toml", "f2", false);
    press(&mut h, &both);
    wait(&mut h, "失敗", |h| has(h, "font-first-none"));
    assert!(p.offered("b.toml"));
    // Only one can be downloaded
    p.net.mode.store(1, Ordering::SeqCst);
    press(&mut h, &t!("font-first-again", size = mb(p.mincho.len() + p.gothic.len())));
    wait(&mut h, "片方", |h| h.query_by_label(&t!("font-first-some", count = 1)).is_some());
    // Stopping in the middle keeps what was downloaded and goes back to the first list
    p.net.mode.store(3, Ordering::SeqCst);
    press(&mut h, &t!("font-first-again", size = mb(p.gothic.len())));
    press(&mut h, &tr("font-get-stop"));
    wait(&mut h, "止まる", |h| has(h, "font-first-later"));
    assert!(h.query_by_label(&t!("font-first-get", count = 1, size = mb(p.gothic.len()))).is_some());
    // It goes on after the window closes. Saving meanwhile tells in the bar, not in a window
    press(&mut h, &t!("font-first-get", count = 1, size = mb(p.gothic.len())));
    press(&mut h, &tr("font-first-close"));
    assert!(!has(&h, "font-first"));
    let doc = h.state_mut().session_and_ai().0.doc_for_ops();
    let _ = doc.fonts.body.replace("BIZ UDGothic".into());
    let out = p.root.join("a.epub");
    save(&mut h, &out);
    assert!(!has(&h, "embed-leave"));
    assert_eq!(h.state().message().as_deref(), Some(&*t!("font-first-saving", fonts = "例のゴシック")));
    p.net.mode.store(0, Ordering::SeqCst);
    let done = t!("font-get-done", font = "例のゴシック");
    wait(&mut h, "終わり", |h| h.state().message().as_deref() == Some(&*done));
    assert!(!h.state().is_dirty(), "入手しただけで変更ありにしない");
    // The next save includes them. No warning appears
    save(&mut h, &out);
    assert!(!has(&h, "embed-leave"), "{:?}", h.state().message());
    let has_fonts = |p: &Path| zip::ZipArchive::new(std::fs::File::open(p).unwrap()).unwrap().file_names().any(|n| n.unwrap().starts_with("shared/fonts/"));
    assert!(has_fonts(&out));

    // They appear under "Fonts" in the settings and can be removed
    h.state_mut().open_settings(SettingsTab::Font);
    h.run_steps(4);
    assert_eq!(h.query_all_by_label(&tr("font-remove")).count(), 2);
    assert!(h.query_by_label(&t!("settings-font-size", size = mb(p.mincho.len() + p.gothic.len()))).is_some());
    for _ in 0..2 {
        h.get_all_by_label(&tr("font-remove")).next().unwrap().click();
        h.run_steps(4);
    }
    wait(&mut h, "消える", |h| has(h, "settings-font-empty") && pw_export::fonts::book().added_files().is_empty());
    drop(h);

    // Get fonts from the warning when saving, include them and save again
    let mut h = p.start("a.toml", "f3", false);
    let out = p.root.join("b.epub");
    save(&mut h, &out);
    assert!(has(&h, "embed-leave") && !has_fonts(&out));
    press(&mut h, &tr("embed-get"));
    wait(&mut h, "入れて保存", |h| !has(h, "embed-warn"));
    assert!(has_fonts(&out), "{:?}", h.state().message());
    assert!(h.state().message().unwrap().contains("例の明朝"), "{:?}", h.state().message());
    assert!(!h.state().is_dirty());
    h.state_mut().set_font_dir(None);
    drop(h);
    std::fs::remove_dir_all(&p.root).ok();
}

trait Disabled {
    fn accesskit_node_disabled(&self) -> bool;
}

impl Disabled for egui_kittest::Node<'_> {
    fn accesskit_node_disabled(&self) -> bool {
        use egui_kittest::kittest::NodeT;
        self.accesskit_node().is_disabled()
    }
}
