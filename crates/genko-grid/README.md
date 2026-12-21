# genko-grid

Grid layout for Japanese manuscript paper (genko yoshi: vertical writing in fixed cells) with Japanese line-breaking rules (kinsoku).

- One character per cell (by grapheme cluster). Characters per line and lines per page are free (20×20 is just a preset)
- The cells are fixed, so kinsoku never squeezes characters in; it uses hanging and pushing out
  - Commas and periods: hang outside the frame (or share the last cell, by setting)
  - Closing brackets, middle dots, exclamation marks and so on: push out characters of the previous line (up to 3; a warning beyond that)
  - Opening brackets: never at the end of a line; moved to the next line
  - Small kana and the long vowel mark: not allowed at the start of a line, only at the strong level
  - ―― and …… are not split across their 2 cells
- The caller gives the ranges of tate-chu-yoko. Notation (indents, kanji numerals and so on) is placed as typed, never converted
- Glyph forms (substitution of vertical forms) are out of scope. Use OpenType `vert` when drawing

```rust
use genko_grid::{layout, GridSpec, Paragraph};

let spec = GridSpec { chars_per_line: 5, lines_per_page: 4, ..GridSpec::default() };
let out = layout(&spec, &[Paragraph::new("あいうえお。かきく")]);
assert_eq!(out.lines(), vec!["あいうえお。", "かきく"]); // "。" hangs outside the frame
```

Developed as part of Lenpitsu. MIT license.
