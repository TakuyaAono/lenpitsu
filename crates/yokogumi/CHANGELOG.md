# Changelog

## 0.4.0 (unreleased)

- The table of punctuation and the rules for widths and spaces are now in `Rules`, and can be replaced with `Options::rules`. The default is Japanese, with the same results as before
- Added what the rules of Chinese need: punctuation without space between, kinsoku for half-width punctuation, the width of two-character dashes (moved together in fonts that leave a gap between the lines), tightening of opening brackets at the start of a line, ’ in English words, kinsoku for `/`, not stretching the indent at the start of a line, and centered Latin ruby
- The language of the document is now passed to the font when choosing glyph shapes (`Rules::language`)
- In fonts that leave a gap between the lines of a two-character dash, the two are moved together with the Japanese rules too (the width does not change)
- In fonts where ’ has a full-width glyph, the space around ’ in English words (don’t, students’, ’n’) is tightened. With the Japanese rules too, it is laid out as part of the English word (`apostrophes`)
- 3 or more dashes in a row are joined into one line too. Up to 8 are not split at the end of a line
- Footnotes can be laid out (`layout_notes_each`, `Notes`, `Span::note`, `Page::note_rule`)
- Fixed: with a long footnote in a table that repeats a tall heading row, the place to cut went backwards, and the layout sometimes did not finish
- A repeated heading row is no longer cut in the middle (the same lines also appeared on the next page). A heading row that does not fit on one page is also cut within the page and continues (it ran into the bottom margin)
- Returns, for each line on a page, the range of glyph runs, the paragraph number, the baseline and the left edges of inline objects (`Page::lines`)
- Half-width spaces at the start of a paragraph now stay as an indent (they used to disappear)
- Half-width brackets and punctuation now follow the rules for the start and the end of a line too
- With fonts whose characters have different widths (BIZ UDPMincho and so on), brackets and punctuation also follow kinsoku at line starts and ends
- **Breaking change**: `Options` is no longer `Copy`. `classify` moved to `Rules::classify`

## 0.3.1 (unreleased)

- The next item can start on a new page (`Flow::PageBreak`)
- Tabs are laid out as a space of 2 characters (box symbols for a character missing from the font used to appear)
- Glyphs of the same characters and words are not looked up again (the result is the same, and long documents are laid out about 3 times faster)

## 0.3.0 (unreleased)

- Added a `tag` to things placed in lines (`InlineObject`), and their places are given in `Page::objects` (in table cells too)
- Finished pages can be received one at a time (`layout_flow_each`)
- The places of characters can be looked up (`Page::spots`, `Line::stops`)
- Paragraphs can be centered (`ParaStyle::center`)

## 0.2.0 (unreleased)

- The look of characters (font, size, raising and lowering) can be changed for part of a paragraph (`Paragraph::spans`). Underlines and colors are drawn by the caller, guided by `Span::tag`
- Tables can be laid out (`layout_flow`, `Table`), including merged cells, tables across pages, and repeated heading rows
- Added `shift` and `tag` to `GlyphRun`
- Even if the look changes in the middle of a Latin word, the line is not broken there

## 0.1.0 (unreleased)

- First version: punctuation spacing, spacing between Japanese and Latin text, kinsoku (squeezing in first, then pushing out), justification, group ruby, simple pagination
