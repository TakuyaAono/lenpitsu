# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and version numbers follow [Semantic Versioning](https://semver.org/).
Tags are `epub-multi-v<version>`.

## [Unreleased]

### Added
- Writes container.xml for multiple renditions (selection attributes `rendition:*`) and `META-INF/metadata.xml`
- Writes and reads OPF (the parts needed)
- Writes a ZIP with an uncompressed mimetype first, and checks it on reading
- Minimal navigation document (nav.xhtml)

### Documentation
- Note: give the package documents of the second and later renditions an extension other than `.opf` (Kindle fails to convert when there are two `.opf` files)
