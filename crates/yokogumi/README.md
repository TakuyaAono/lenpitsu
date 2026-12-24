# yokogumi

Horizontal typesetting of Japanese (line breaking and line adjustment). It is guided by [JIS X 4051](https://www.jisc.go.jp/) and
[Requirements for Japanese Text Layout (jlreq)](https://www.w3.org/TR/jlreq/).

Made for [Lenpitsu (連筆)](../../README.md) and published as an independent crate.

## What it can do

- **Punctuation spacing**: brackets, commas, full stops and middle dots are treated as "half-em character + space", and the space between consecutive ones follows the rules
  (「。」」 takes 1em, dropping the space after the full stop; 「」「」 is half an em). The space after a full stop, comma or closing bracket at the end of a line is dropped. An opening bracket at the start of a line keeps its full width
- **Spacing between Japanese and Latin text**: a quarter em between Japanese characters and Latin text (shrinks to an eighth, stretches to a half). None next to brackets, punctuation and full-width symbols
- **Kinsoku**: characters that must not start a line (closing brackets, commas, full stops, middle dots, ？！, iteration marks, and small kana and prolonged sound marks in strict mode),
  characters that must not end a line (opening brackets), sequences that must not be split (―― …… ‥‥), and no breaks inside Latin words
- **Line breaking**: breaks where the natural width allows; if not possible, **squeezes in** (first the spaces of punctuation, then those between Japanese and Latin text and between Latin words),
  and if that fails too, **pushes out**
- **Line adjustment**: when stretching, first the spaces between Japanese and Latin text and between Latin words, then the character spacing (evenly), uniformly within the line
- **Ruby**: group ruby. The shorter side is distributed 1:2:1
- **Changing the look within a paragraph**: changes the font, size, and raising or lowering for part of a paragraph (`Paragraph::spans`). Underlines and colors are drawn by the caller, guided by the `tag`
- **Flowing paragraphs**: constant line spacing, and simple pagination that keeps headings with the next paragraph (documents with tables and so on are flowed by the caller)

Shaping is left to [harfrust](https://crates.io/crates/harfrust) (OpenType GSUB/GPOS).
The output is a sequence of glyph IDs and positions; it does not draw or make PDF.

## Usage

```rust,no_run
use std::sync::Arc;
use yokogumi::*;

let data = Arc::new(std::fs::read("BIZ-UDMinchoM.ttc").unwrap());
let mut fonts = FontSet::default();
let mincho = fonts.add(Font::new(data, 0).unwrap());
let style = ParaStyle {
    text: TextStyle { cjk_font: mincho, latin_font: mincho, size: 10.0 },
    line_height: 17.5,
    space_before: 0.0,
    space_after: 0.0,
    left_indent: 0.0,
    justify: true,
    keep_with_next: false,
};
let para = Paragraph {
    id: None,
    text: "吾輩は猫である。名前はまだ無い。".into(),
    spans: vec![], ruby: vec![],
    objects: vec![],
    marker: None,
    style,
};
for line in layout_paragraph(&fonts, &para, 100.0, &Options::default()) {
    println!("{} (width {} pt)", line.text, line.width);
}
```

## What it cannot do yet

- Vertical writing (for manuscript paper, use [genko-grid](../genko-grid))
- Ruby aligned to the top, jukugo ruby, and ruby overhanging neighboring characters
- Warichu, emphasis dots, tate-chu-yoko (not needed in horizontal writing)
- Hyphenation of Latin text, hanging punctuation (not used by default in horizontal writing)
- Mixing characters of different sizes (one size per line)

## Tests

```sh
cargo test -p yokogumi
```

Tests that need a font run when the environment variable `YOKOGUMI_TEST_FONT` holds the path of a .ttf/.otf/.ttc
(on Windows, BIZ UDMincho is used automatically).
The tests fail if there is no font. To skip them, set `LENPITSU_SKIP_FONT_TESTS=1`.

## License

MIT
