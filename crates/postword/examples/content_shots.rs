//! Screenshots of text with math, furigana and character styles. No window is opened.
//!
//! `cargo run -p postword --example content_shots -- <output folder>` (default `out/content-shots`)
//! With `--no-mincho`, looks like a PC without a Japanese Mincho font (uses only Gothic and English fonts).

use egui::Vec2;
use egui_kittest::Harness;
use postword::App;
use pw_model::{Block, BlockAttrs, BlockKind, Document, Mark, MarkKind, Op, Transaction};

/// A sample document with math, furigana and character styles.
fn document() -> Document {
    let mut d = Document::new();
    d.meta.title = "光の速さ".into();
    let src: &[(BlockKind, &str)] = &[
        (BlockKind::Heading(1), "光の<ruby>速度<rt>はやさ</rt></ruby>を測る"),
        (
            BlockKind::Paragraph,
            "　<ruby>吾輩<rt>わがはい</rt></ruby>は猫である。質量 $m$ の物体のエネルギーは $E=mc^2$ で、<ruby>光<rt>ひかり</rt></ruby>の速さ $c$ の2乗に比例する。文の中の分数 $\\frac{a+b}{2}$ は小さく組む。",
        ),
        (BlockKind::Paragraph, "$$\\text{速さ} = \\frac{\\text{距離}}{\\text{時間}}$$"),
        (BlockKind::Paragraph, "$$\\int_0^\\infty e^{-x^2}\\,dx = \\frac{\\sqrt{\\pi}}{2}$$"),
        (BlockKind::Paragraph, "この一文だけ書体を変えた。続きは元のまま。<ruby>承<rt>うけたまわ</rt></ruby>る。"),
        (BlockKind::ListItem { ordered: false, depth: 0 }, "行列 $\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}$ と、組めない式 $\\frac{1$"),
    ];
    let mut tx = Transaction::user();
    let first = d.blocks()[0].clone();
    let mut after = Some(first.id.clone());
    for (k, s) in src {
        let (t, mut marks) = pw_model::read_source(s);
        if t.starts_with("この一文") {
            marks.push(Mark::new(MarkKind::Font("Yu Gothic".into()), 0..13));
        }
        let b: Block = d.new_block(BlockAttrs::new(*k), &t).with_marks(marks);
        let id = b.id.clone();
        tx.push(Op::InsertBlock { after, block: b });
        after = Some(id);
    }
    tx.push(Op::DeleteBlock { after: None, block: first });
    d.apply(tx).expect("見本");
    d
}

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "out/content-shots".into()));
    std::fs::create_dir_all(&dir).expect("出力先");
    let no_mincho = std::env::args().any(|a| a == "--no-mincho");
    if no_mincho {
        let fonts = ["msgothic.ttc", "segoeui.ttf", "cambria.ttc"].map(|n| std::path::Path::new(r"C:\Windows\Fonts").join(n));
        pw_export::fonts::use_only(Some(fonts.to_vec()));
    }
    let name = if no_mincho { "no-mincho" } else { "content" };
    for (lang, scale) in [("ja", 1.0), ("en", 1.0), ("ja", 1.5)] {
        postword::lang::set(lang);
        let mut app = App::new(document(), None);
        app.set_autosave_root(None);
        let mut h = Harness::builder()
            .with_size(Vec2::new(1280.0, 800.0) / scale)
            .with_pixels_per_point(scale)
            .with_context_setup(|ctx| {
                App::setup_context(ctx);
            })
            .wgpu()
            .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
        h.run_steps(4);
        let p = dir.join(format!("m3-{lang}-{name}{}.png", if scale > 1.0 { "-150" } else { "" }));
        h.render().expect("描画").save(&p).expect("PNG の保存");
        println!("{}", p.display());
    }
}
