//! Writes the sample document as a saved file (EPUB with both versions), for checking with epubcheck and the
//! like.
//!
//! `cargo run -p postword --example save_sample -- <output.epub> [--reflow-only]`
//!
//! `--reflow-only` saves as when the user chose the reflowable version only (without the author's layout
//! version).

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "out/sample.epub".into());
    let reflow_only = std::env::args().any(|a| a == "--reflow-only");
    let mut doc = postword::sample_document();
    doc.meta.title = "連筆の見本".into();
    let bytes = pw_export::save(&mut doc, &pw_export::SaveOptions { app_version: env!("CARGO_PKG_VERSION").into(), reflow_only, ..Default::default() })
        .expect("保存");
    std::fs::write(&path, bytes).expect("書き込み");
    println!("{path}");
    if reflow_only {
        return;
    }
    // Render the pages of the author's layout version as images (the same layout result)
    for mode in [pw_model::Mode::Yokogaki, pw_model::Mode::Genko] {
        doc.mode = mode;
        let pages = pw_export::layout::layout(&doc, &doc.meta.title).expect("組版");
        for i in 0..pages.pages.len().min(2) {
            let png = std::path::Path::new(&path).with_file_name(format!("layout-{mode:?}-{}.png", i + 1));
            std::fs::write(&png, pw_page::render_png(&pages, i, 110.0).expect("描画")).expect("書き込み");
            println!("{}", png.display());
        }
    }
}
