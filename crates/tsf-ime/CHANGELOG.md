# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and version numbers follow [Semantic Versioning](https://semver.org/).
The tag is `tsf-ime-v<version>`.

## [Unreleased]

### Added
- `TsfIme::disable`, `is_disabled`, `has_focus`: accept no IME input anywhere while there is no text box
- Feature `testing`: creates the composing state without running a real IME (for tests)
- Text store for TSF (`ITextStoreACP`): locks, selection, reading and writing text, character rectangles (`GetTextExt`), attributes for vertical writing (`TSATTRID_Text_VerticalWriting`, `TSATTRID_Text_Orientation`)
- Reading the composition range (`ITfContextOwnerCompositionSink`) and the display attributes of clauses (`GUID_PROP_ATTRIBUTE`)
- `TsfIme`, the interface for the application (getting the text, selection, composition range and clauses; edits by the application itself; passing the layout of characters; recording events)
- Passes mouse operations on the composition string to the IME (implements `ITfMouseTrackerACP`; `TsfIme::mouse_event`, `TsfIme::tracks_mouse`, `ImeEvent::MouseSinks`)
- No longer ties the document to the window permanently (`AssociateFocus` was dropped), because the IME did not work in other text boxes of the same window (which go through IMM). Call `TsfIme::ensure_focus` every frame instead
- `TsfIme::debug_state`: returns where the TSF focus is and the state of IMM, for investigation
- `TsfIme::complete_composition`: commits the composition string (when another place on the canvas is clicked, for example)
- `TsfIme::blur`: removes the tie to the window (to hand IME input to another text box in the same window). `focus` ties it again
