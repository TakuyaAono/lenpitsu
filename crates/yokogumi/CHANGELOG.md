# Changelog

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
