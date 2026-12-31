# Lenpitsu (連筆)

[日本語](README.ja.md)

A word processor for Windows and Linux that connects to the AI app you already use, so that you can write and edit together. Free and open source, under the MIT License.

- **Use the AI you already have**: Lenpitsu has a built-in MCP server and works with apps that support MCP (Claude Desktop, Codex, LM Studio and others). It is not tied to one AI
- **Changes from the AI stay out of your text until you accept them**: compare before and after inside your text, then accept or reject (this is the initial setting)
- **Documents are saved as EPUB 3**: one file holds both the pages as you laid them out and a version that reflows to fit the screen

![The Lenpitsu window: a list of headings on the left, a document with headings, a list, a table and a formula in the middle, and an AI proposal waiting for approval on the right](docs/images/horizontal-en.png)

**Lenpitsu is still in development.** Keep a copy of any document that matters to you.

## Download

Get the file for your system from the [Releases page](https://github.com/TakuyaAono/lenpitsu/releases). If the SHA-256 value on that page matches that of your file, it is the file that was released. A release may have a file for only one system: if yours is not there, look for the newest release that has it.

### Windows

`Lenpitsu-(version)-windows-x64.zip` is for 64-bit (x64) Windows and has only been tested on Windows 11. Extract it to a folder you can write to, and open `lenpitsu.exe`. The app is not signed yet, so Windows may show a warning the first time you open it.

### Linux (early preview)

`Lenpitsu-(version)-linux-x64.tar.gz` is for 64-bit (x86_64) Linux with glibc 2.35 or later, such as Ubuntu 22.04 or Debian 12.

1. **Install a Japanese font first**, unless you already have one. Without it, Japanese text appears as empty boxes. On Ubuntu and Debian: `sudo apt install fonts-noto-cjk`
2. Extract the file to a folder you can write to, and open `lenpitsu`. To add it to the applications menu, run `./add-to-menu.sh` in the same folder

It has been tried on few systems, all of them virtual environments with Ubuntu 24.04. These have not been tested yet: a PC running Linux, Japanese input with Mozc on Wayland, a real printer, and connecting to Claude Desktop for Linux. See `README.en.txt` in the archive for the rest.

## What it does

- Headings, lists, text formatting, tables (including paste from Excel and CSV), math, ruby (furigana) and pictures
- Vertical writing on Japanese manuscript paper: you write on the grid, and can set the characters per line, lines per sheet and text size. Horizontal-in-vertical text is supported
- Table of contents: made from your headings and updated when you change them, with page numbers, and with links to the headings in PDF and EPUB
- Themes (report, letter, novel, large print and others), color sets for headings and tables, and styles for the text and headings
- Page breaks and footnotes
- Find and replace
- **Ask AI to proofread**: one button opens Claude Desktop with the request filled in, for the whole document or only the text you selected. You can also use ChatGPT (Plus or Pro; beta). Corrections arrive in a list with reasons, and you accept them one by one. You can read and change the instructions given to the AI, and choose a set for letters, fiction or papers, or one of your own
- Version history: keep the current text as a version, then compare or go back later. The history stays on your PC
- Page view and printing
- Export to PDF, Word (.docx), Markdown and EPUB
- Fonts: free Japanese, Chinese and Latin fonts can be downloaded from inside Lenpitsu (Windows). Fixed-layout EPUB files include the fonts you use, if they may be redistributed, with only the characters you used. If a font cannot be included, Lenpitsu tells you after saving
- Autosave, and recovery after a crash. Before it first saves over an EPUB made by another app, it keeps a copy of the original on your PC
- Japanese, English and Simplified Chinese, both on screen and in documents. Other display languages can be added with a [language file](docs/locales.md)

The AI gets tools to read your document and to propose edits or a title. For each document you choose whether the AI can only read, needs your approval, or can edit directly. You can also see a record of what the AI did.

## What it does not do yet

- Columns
- Changing the width of table columns (they are all equal), and merged cells
- On Linux: downloading fonts from inside Lenpitsu (fonts installed on your system work), proofreading with ChatGPT, the notice of a new version, and connecting through the Claude Desktop extension or a URL (HTTP). Use "Connect" instead
- Using the "Ask AI to proofread" button with an AI other than Claude Desktop and ChatGPT (beta) (you can ask for proofreading from other AI apps)
- Showing bold and other formatting, the table of contents, tables, math and pictures on manuscript paper. Tables, math and pictures appear as text only (they stay in the document and come back when you switch to horizontal)
- Opening Word documents (.docx)
- Right-to-left languages. Documents in languages other than Japanese, Simplified Chinese and English are currently laid out by Japanese rules
- Some table row and column commands cannot be reached with the keyboard alone
- Screen readers have not been tested with actual speech

The Chinese translation has not been checked by a native speaker yet. Corrections are welcome.

Other EPUB readers may show a document differently or fail to open it.

## Building from source

You need 64-bit (x64) Windows or Linux, and Rust 1.96 or later. On Ubuntu and Debian, also install `libfontconfig-dev` and `pkg-config`.

```
cargo run -p postword --bin lenpitsu                # run
cargo run -p postword --bin lenpitsu -- --sample    # run with a sample document
cargo test --workspace                              # test
cargo run -p make-dist                              # build the distribution package (zip, or tar.gz on Linux) in out/dist
```

To connect AI apps to a build made with `cargo`, also build the relay with `cargo build -p postword-mcp`.

## Connecting an AI app

Open "Connecting AI" on the AI tab and choose "Connect" next to your app. You do not need to edit any settings files.

**If you use ChatGPT, connect through Codex.** Choose "Connect" next to Codex in "Connecting AI", and start a new session in Codex on your PC. See the [official pricing page](https://learn.chatgpt.com/docs/pricing) for the plans that include Codex.

Tested, including reading a document: Claude Desktop, Claude Code, Codex, LM Studio, VS Code, Cursor, opencode and Antigravity CLI. Gemini CLI is listed but has not been tested. You can add other apps with a [definition file](docs/clients.md). AI apps that can only connect to servers on the internet will not work.

## Network use and privacy

- Lenpitsu itself goes online in three cases only
  - When you press "Get" for one or more fonts, or "Get and include" (Windows only). Nothing is downloaded until you press the button. The files come from GitHub, where the makers and distributors of the fonts publish them. Your document is not sent
  - When it starts, to check GitHub for a new version (Windows only, at most once a day). It sends only a request for the list of versions, never your document. You can turn this off under Lenpitsu updates in Settings
  - When you choose ChatGPT for Ask AI to proofread, and when you sign in, sign out or load the list of models in Settings (Windows only; see Proofreading with ChatGPT below)
- It accepts connections from AI apps on the same PC only
- **What an AI app reads from your document may be sent to the company behind that app.** Check the terms of the AI app you use
- With "Ask AI to proofread", Claude receives the title, the text, your notes to the AI and the proofreading instructions. If you ask about a selection, the text is limited to the selection and one paragraph on each side. You press Send yourself in Claude Desktop

### Proofreading with ChatGPT (beta)

- **This is in beta.** With the real ChatGPT, it has been tested only partway through sign-in. It requires ChatGPT Plus or Pro; the free plan does not work. Please report problems in [Issues](https://github.com/TakuyaAono/lenpitsu/issues)
- **What is sent**: the text to proofread, your notes to the AI and the proofreading instructions. If you ask about a selection, the text is limited to the selection and one paragraph on each side. The title, file name, author name and other documents are not sent. Nothing goes to the developer of Lenpitsu
- **Where it goes**: OpenAI. It counts toward the usage of your own ChatGPT plan. See the [OpenAI privacy policy](https://openai.com/policies/privacy-policy/)
- **What is kept on your PC**: your sign-in (the tokens received from signing in with your browser, and the email address of the account), encrypted by Windows, in `%LOCALAPPDATA%\PostWord\chatgpt.bin`. Lenpitsu never receives your password. It keeps no record of the text sent or the answers
- **How to delete it**: choose Sign out under AI for proofreading in Settings. This deletes the sign-in and asks OpenAI to revoke it. You can also remove the connection in ChatGPT’s settings
- Do not send text that contains personal information about children under 13

## Source code

The interface and the typesetting are written in Rust, without a WebView or JavaScript.

| Path | Contents |
| --- | --- |
| `crates/postword`, `crates/postword-mcp` | The application, and the relay that connects AI apps to it |
| `crates/pw-*` | Parts of the application (document model, commands, MCP, UI, editing canvas, pages and PDF, export) |
| `crates/yokogumi` | Horizontal Japanese typesetting |
| `crates/suushiki` | Math typesetting |
| `crates/genko-grid` | Layout and line-breaking rules for Japanese manuscript paper |
| `crates/epub-multi`, `crates/frame-xhtml` | EPUB with multiple renditions, and fixed-layout XHTML |
| `crates/tsf-ime` | Japanese input on Windows |
| `crates/ja-diff` | Diff for Japanese text |
| `crates/mcp-connect` | Registers an app's MCP server in the AI apps on the PC |
| `crates/mcp-desk` | Turns a running desktop app into an MCP server that AI apps can use |
| `crates/ask-assistant` | Asks the user's AI (Claude Desktop, ChatGPT) from a desktop app |
| `experiments/` | Programs for technical validation and development tools |

### How it is developed

Lenpitsu is developed using [Claude Code](https://claude.com/claude-code).

Development takes place in a separate repository with comments in Japanese. This repository is its English edition: the comments and commit messages, including those of past commits, are translated, and design notes are left out. Strings such as test data and sample documents stay in Japanese. Changes made here are carried back to the Japanese repository.

## Reporting problems

Please use the Issues of this repository. "About Lenpitsu" on the File tab lets you copy the version and other details to include. Do not include private document text or tokens for your AI apps.

## License

[MIT License](LICENSE). The licenses of the other software used can be read in "About Lenpitsu".

### No warranty

- Lenpitsu is a preview that is still in development. Keep a copy of any document that matters to you before you use it
- Lenpitsu is provided "as is", without warranty of any kind, and the author is not liable for any damage arising from its use. See the [LICENSE](LICENSE) (MIT License) for the full terms
