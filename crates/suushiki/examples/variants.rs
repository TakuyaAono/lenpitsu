//! Shows how a math font stretches vertically (glyph variants and assembly).
//! `cargo run -p suushiki --example variants -- <font> [index] [characters...]`
fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("フォントのパス");
    let index: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let chars: Vec<char> = args.flat_map(|s| s.chars().collect::<Vec<_>>()).collect();
    let data = std::fs::read(path).unwrap();
    let face = ttf_parser::Face::parse(&data, index).unwrap();
    let math = face.tables().math.expect("MATH 表がない");
    let c = math.constants.unwrap();
    println!("upem {} DisplayOperatorMinHeight {} AxisHeight {}", face.units_per_em(), c.display_operator_min_height(), c.axis_height().value);
    for ch in if chars.is_empty() { vec!['∫', '∑', '(', '√'] } else { chars } {
        let g = face.glyph_index(ch).unwrap();
        let cons = math.variants.and_then(|v| v.vertical_constructions.get(g));
        print!("{ch} gid {}:", g.0);
        if let Some(cons) = cons {
            for v in cons.variants {
                print!(" [{} {}]", v.variant_glyph.0, v.advance_measurement);
            }
            if let Some(a) = cons.assembly {
                print!(" 組み立て {} 部品", a.parts.len());
            }
        } else {
            print!(" 伸ばし方なし");
        }
        println!();
    }
}
