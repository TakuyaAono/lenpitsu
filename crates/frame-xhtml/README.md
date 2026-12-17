# frame-xhtml

Writes laid-out pages (positioned text, shapes and images) as XHTML for EPUB 3 fixed layout.
Characters stay text instead of becoming shapes, so readers can search, select and read them aloud.

- Independent of the layout engine. The caller repacks its layout result into `Page`
- Horizontal text runs are positioned absolutely, with a 2em strut that aligns the baseline of the line (independent of the ascent/descent of the font)
- Vertical text in cells (manuscript paper) goes into `writing-mode: vertical-rl` boxes, one character each
- Rules and other shapes are collected into one SVG per page

Renpitsu uses it to make the author's layout version from the layout results of Typst and genko-grid. MIT license.
