# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and version numbers follow [Semantic Versioning](https://semver.org/).
The tag is `tsf-ime-v<version>`.

## [Unreleased]

### Added
- Text store for TSF (`ITextStoreACP`): locks, selection, reading and writing text, character rectangles (`GetTextExt`), attributes for vertical writing (`TSATTRID_Text_VerticalWriting`, `TSATTRID_Text_Orientation`)
- Reading the composition range (`ITfContextOwnerCompositionSink`) and the display attributes of clauses (`GUID_PROP_ATTRIBUTE`)
- `TsfIme`, the interface for the application (getting the text, selection, composition range and clauses; edits by the application itself; passing the layout of characters; recording events)
