# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and version numbers follow [Semantic Versioning](https://semver.org/).
Tags are `frame-xhtml-v<version>`.

## [Unreleased]

### Fixed
- Characters that cannot be written in XML 1.0 (such as control characters) are dropped

### Added
- `Text::line`: the line within a paragraph. When known, a paragraph becomes one element and the text inside each line flows continuously
- Combining characters (voiced marks, accents, variation selectors) go into the same element as the character they belong to
- `FontRef::synthetic_bold`: lets the viewer embolden a font that has no bold face. Synthetic italics are also allowed, only for the text that asks for them
- `Item::Link`: lays the area of a link over the text
- Writes a page of positioned text, shapes and images as fixed-layout XHTML (text stays text)
- Horizontal text runs (baseline aligned), single vertical characters in cells (including tate-chu-yoko), SVG paths and images
- CSS for `@font-face`. `src` can list fonts on the device (`FontSource::Local`, `local()`) and files in the EPUB (`FontSource::Url`). Not embedding fonts is the default
- `FontRef::generic`: adds a generic family (`serif` and so on) to `font-family` for when the font is missing
