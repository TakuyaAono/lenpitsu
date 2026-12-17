# suushiki (数式, "math formula")

A Rust crate that reads the LaTeX math notation (the commonly used part) and typesets it with a math font that has an OpenType **MATH table**.
It uses neither TeX nor JavaScript. Made for [Renpitsu (連筆)](../../README.md) and published as an independent crate.

The layout follows the values of [OpenType MATH](https://learn.microsoft.com/typography/opentype/spec/math) and
the layout rules of [MathML Core](https://www.w3.org/TR/mathml-core/).

## What it can do

- Characters: Latin and Greek letters (italic by default), digits, symbols, `\mathbf` `\mathrm` `\mathbb` `\mathcal` `\boldsymbol`
- Superscripts and subscripts (`^` `_`), fractions (`\frac`), radicals (`\sqrt`, `\sqrt[n]`)
- Large operators (`\sum` `\prod` `\int` and so on). In display style they use larger glyphs, and `\sum` and others put their limits above and below
- Operator names (`\sin` `\log` `\lim` `\det` `\operatorname{...}`)
- Stretchy delimiters (`\left( ... \right)`), matrices (`matrix` `pmatrix` `bmatrix` `vmatrix` `cases` and so on)
- The same spacing as TeX, by kind of atom (ordinary, operator, binary, relation, opening, closing, punctuation)
- `\text{...}`, explicit spaces (`\,` `\;` `\quad` and so on)

The output is a sequence of glyph IDs and positions (`MathBox`); it does not draw or make PDF.

## Usage

```rust,no_run
let data = std::fs::read("STIXTwoMath-Regular.otf").unwrap();
let font = suushiki::MathFont::new(&data, 0).unwrap();
let b = font.layout_latex(r"\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}", 10.0, true).unwrap();
for item in &b.items {
    println!("{item:?}");
}
```

## What it cannot do yet

- Accents (`\hat` `\bar` `\vec`), braces above and below (`\overbrace`), `\overline`
- Horizontally stretching glyphs (long arrows and so on), `\stackrel`, `\substack`
- Drawing characters missing from the math font (Japanese and so on; the caller has to use another font)
- Kerning of the MATH table (tucking in scripts), `ssty` (glyphs for scripts)
- Breaking a formula in the middle of a line

## Tests

```sh
cargo test -p suushiki
```

Tests that need a font run when a math font is given in the environment variables `SUUSHIKI_TEST_FONT` (and `SUUSHIKI_TEST_FONT_INDEX`)
(on Windows, Cambria Math is used automatically).

## License

MIT
