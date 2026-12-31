//! Checks a font list (`fonts.toml`, `my-fonts.toml`).
//!
//! `cargo run -p postword --example check_fonts -- <list file> [folder to download to and check]`
//!
//! With only the first argument, only the format is checked (no network). With the second, the files are
//! really downloaded, and the size, sha256, license text, family names and whether they may be put into
//! documents are checked.

use postword::font_catalog::Catalog;
use postword::font_store::install;

fn main() -> std::process::ExitCode {
    let mut args = std::env::args().skip(1);
    let file = std::path::PathBuf::from(args.next().expect("一覧のファイル"));
    let to = args.next().map(std::path::PathBuf::from);
    let text = std::fs::read_to_string(&file).expect("読めない");
    let own = file.file_name().is_some_and(|n| n == postword::font_catalog::OWN_FILE);
    let c = if own { Catalog::read(Some(postword::font_catalog::SPARE), Some(&text)) } else { Catalog::read(Some(&text), None) };
    let mut bad = c.problems.len();
    for p in &c.problems {
        println!("{p:?}");
    }
    for e in c.fonts.iter().filter(|e| e.own == own) {
        let Some(dir) = &to else {
            println!("{}: {:.1} MB", e.id, e.bytes() as f64 / 1e6);
            continue;
        };
        std::fs::create_dir_all(dir).expect("フォルダを作れない");
        if let Err(x) = install(dir, e, &postword::fetch::get, &|_| true) {
            println!("{}: {x:?}", e.id);
            bad += 1;
            continue;
        }
        for f in &e.files {
            let data = std::fs::read(dir.join(&e.id).join(f.file_name())).expect("いま置いた");
            let ok = pw_page::Face::new(&data, 0).is_some_and(|f| f.embedding().epub);
            println!("{}: {} {}", e.id, f.file_name(), if ok { "ok" } else { "文書に入れられない" });
            bad += usize::from(!ok);
        }
    }
    if bad == 0 { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE }
}
