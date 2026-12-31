//! Regenerates the sample images shown in the "Add fonts" window (`assets/font-samples/`). Downloads the
//! fonts in the list that have no image yet and draws with them. The fonts themselves only go into the given
//! folder, never into the product.
//!
//! `cargo run -p postword --example font_samples -- <folder for the fonts>`

use postword::app::{SAMPLE_EN, SAMPLE_JA, SAMPLE_ZH};
use postword::font_catalog::catalog;
use postword::font_store::{install, installed};

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("フォントを置くフォルダ"));
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/font-samples");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    std::thread::scope(|s| {
        for e in catalog().fonts.iter().filter(|e| !out.join(format!("{}.png", e.id)).is_file()) {
            let (dir, out) = (&dir, &out);
            s.spawn(move || {
                let t = std::time::Instant::now();
                if !installed(dir, e) {
                    install(dir, e, &postword::fetch::get, &|_| true).unwrap_or_else(|x| panic!("{}: {x:?}", e.id));
                }
                let file = e.files[0].file_name();
                let data = std::fs::read(dir.join(&e.id).join(file)).unwrap();
                let face = pw_page::Face::new(&data, 0).unwrap();
                // Twice 18, so that it stays smooth on 150% and 200% displays
                let png = pw_page::render_line(&face, match e.languages[0].as_str() { "ja" => SAMPLE_JA, "en" => SAMPLE_EN, _ => SAMPLE_ZH }, 36.0).unwrap().encode_png().unwrap();
                std::fs::write(out.join(format!("{}.png", e.id)), &png).unwrap();
                println!("{} {:?} {} KB {:.1?}", e.id, face.family_name(), png.len() / 1024, t.elapsed());
            });
        }
    });
}
