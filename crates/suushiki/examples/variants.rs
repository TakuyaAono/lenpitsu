//! Shows how a math font stretches vertically (glyph variants and assembly).
//! `cargo run -p suushiki --example variants -- <font> [index] [characters...]`
use skrifa::raw::TableProvider;
use skrifa::raw::tables::math::StretchAxis;
use skrifa::{FontRef, MetadataProvider};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("フォントのパス");
    let index: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let chars: Vec<char> = args.flat_map(|s| s.chars().collect::<Vec<_>>()).collect();
    let data = std::fs::read(path).unwrap();
    let face = FontRef::from_index(&data, index).unwrap();
    let math = face.math().expect("MATH 表がない");
    let c = math.math_constants().unwrap();
    println!(
        "upem {} DisplayOperatorMinHeight {} DelimitedSubFormulaMinHeight {} AxisHeight {} 値の入れ違い {}",
        face.head().unwrap().units_per_em(),
        c.display_operator_min_height().to_u16(),
        c.delimited_sub_formula_min_height().to_u16(),
        c.axis_height().value().to_i16(),
        math.has_swapped_min_heights()
    );
    for ch in if chars.is_empty() { vec!['∫', '∑', '(', '√'] } else { chars } {
        let g = face.charmap().map(ch).unwrap();
        let cons = math.math_variants().ok().and_then(|v| v.glyph_construction(g, StretchAxis::Vertical));
        print!("{ch} gid {}:", g.to_u32());
        if let Some(cons) = cons {
            for v in cons.math_glyph_variant_records() {
                print!(" [{} {}]", v.variant_glyph().to_u16(), v.advance_measurement().to_u16());
            }
            if let Some(Ok(a)) = cons.glyph_assembly() {
                print!(" 組み立て {} 部品", a.part_count());
            }
        } else {
            print!(" 伸ばし方なし");
        }
        println!();
    }
}
