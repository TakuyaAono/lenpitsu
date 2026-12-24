# suushiki (数式, "math formula")

A Rust crate that reads the LaTeX math notation (the commonly used part) and typesets it with a math font that has an OpenType **MATH table**.
It uses neither TeX nor JavaScript. Made for [Lenpitsu (連筆)](../../README.md) and published as an independent crate.

The layout follows the values of [OpenType MATH](https://learn.microsoft.com/typography/opentype/spec/math) and
the layout rules of [MathML Core](https://www.w3.org/TR/mathml-core/).

## What it can do

- Characters: Latin and Greek letters (italic by default), digits, symbols, `\mathbf` `\mathrm` `\mathbb` `\mathcal` `\boldsymbol`
- Superscripts and subscripts (`^` `_`), fractions (`\frac`), radicals (`\sqrt`, `\sqrt[n]`)
- Large operators (`\sum` `\prod` `\int` and so on). In display style they use larger glyphs, and `\sum` and others put their limits above and below
- Operator names (`\sin` `\log` `\lim` `\det` `\operatorname{...}`)
- Stretchy delimiters (`\left( ... \right)`), matrices (`matrix` `pmatrix` `bmatrix` `vmatrix` `cases` and so on)
- The same spacing as TeX, by kind of atom (ordinary, operator, binary, relation, opening, closing, punctuation)
- Accents above and below characters (`\hat` `\bar` `\vec` `\tilde` `\dot` `\overline` `\underline` and so on)
- `\text{...}` (Japanese and so on can be typeset by passing a font for words with `MathFont::with_text_font`), explicit spaces (`\,` `\;` `\quad` and so on)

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

## Simple notation

A notation for people who do not know LaTeX, readable as typed (based on [AsciiMath](https://asciimath.org/)).
`parse_simple` returns the same syntax tree as for LaTeX, and `simple_to_latex` and `latex_to_simple` convert between the two
(for LaTeX that cannot be written in the simple notation, `latex_to_simple` returns `None`).

| Simple notation | LaTeX |
| --- | --- |
| `1/2` | `\frac{1}{2}` |
| `(a+b)/c` | `\frac{a+b}{c}` |
| `sqrt(x)` | `\sqrt{x}` |
| `sum_(i=0)^n i` | `\sum_{i=0}^{n}i` |
| `alpha <= beta` | `\alpha \leq \beta` |
| `vec(x)` | `\vec{x}` |
| `[[a,b],[c,d]]` | `\begin{bmatrix} a & b \\ c & d \end{bmatrix}` |

There are three differences from AsciiMath. A run of Japanese is read as one word. Full-width alphanumerics and symbols are read the same as half-width ones.
Unclosed brackets, and formulas without a denominator or script, are errors instead of being turned into something (the kind is `ErrorKind`, the place is `at`).

## What it cannot do yet

- Braces above and below (`\overbrace` and so on)
- Horizontally stretching glyphs (long arrows and so on), `\stackrel`, `\substack`
- Kerning of the MATH table (tucking in scripts), `ssty` (glyphs for scripts)
- Breaking a formula in the middle of a line

## Tests

```sh
cargo test -p suushiki
```

Tests that need a font run when a math font is given in the environment variables `SUUSHIKI_TEST_FONT` (and `SUUSHIKI_TEST_FONT_INDEX`)
(on Windows, Cambria Math is used automatically).
The tests fail if there is no font. To skip them, set `LENPITSU_SKIP_FONT_TESTS=1`.

## License

MIT
