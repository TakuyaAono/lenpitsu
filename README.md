# Lenpitsu

A desktop word processor written in Rust with a built-in MCP server, so that any LLM you subscribe to (through Claude Desktop or another MCP client) can read, write and edit your documents. Documents are saved as EPUB 3. MIT license.

In development (M0: technical validation).

## Layout

| Path | Contents |
| --- | --- |
| `crates/postword` | The application (bin) |
| `crates/postword-mcp` | stdio relay (bin) |
| `crates/pw-*` | Parts of the application (document model, commands, MCP, UI, editing canvas, common page format with PDF and image output, export) |
| `crates/yokogumi` | Horizontal Japanese typesetting (punctuation tightening, kinsoku, justification, ruby) (published separately) |
| `crates/suushiki` | Math typesetting, LaTeX → OpenType MATH (published separately) |
| `crates/genko-grid` | Grid layout and kinsoku for Japanese manuscript paper (published separately) |
| `crates/epub-multi` | Reading and writing multiple-rendition EPUB (published separately) |
| `crates/frame-xhtml` | Layout result → fixed-layout XHTML (published separately) |
| `crates/ja-diff` | Character-level diff for Japanese (published separately) |
| `experiments/` | Programs for technical validation (not published as crates) |

## Building the M0 samples

```
cargo run -p m0-sample     # writes PDF, PNG and EPUB to out/m0
cargo run -p ime-probe     # test window for Japanese IMEs
```
