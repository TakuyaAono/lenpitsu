# Changelog

## 0.1.0 (unreleased)

- First version. Typesets the main part of the LaTeX math notation (scripts, fractions, radicals, large operators, stretchy delimiters, matrices, operator names, alphabets) with the values of the OpenType MATH table
- Reading and writing the "simple notation" (based on AsciiMath): `parse_simple`, `simple_to_latex`, `latex_to_simple`. Returns the kind of error (`ErrorKind`) and its position
- `to_latex` writes the syntax tree as LaTeX, `normalize` prepares trees for comparison, and `has_holes` checks for unfilled places
- Accents above and below characters (`\hat`, `\overline` and so on), and Japanese inside `\text` (pass a font for words with `MathFont::with_text_font`)
