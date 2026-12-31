# mcp-desk

[日本語](README.ja.md)

Turn a running desktop app into an MCP server that AI apps such as Claude Desktop and Codex can use. Windows and Linux.

AI apps start MCP servers themselves, but a desktop app wants the AI to use the one window its user already has open. This crate connects the two.

```text
AI app ─stdio─ relay (a small executable) ─pipe / socket─ your app ─ UI thread
```

Write your tools as an ordinary [rmcp](https://crates.io/crates/rmcp) server and call `Connection::call` inside them.

```rust
// shared by the app and the relay
let app = mcp_desk::App::new("Notes", "notes", "notes-mcp");

// in the app
let mut desk = mcp_desk::Desk::new("Notes", wake);
desk.listen(move || app.address(), Server::new, |state| { /* show it on screen */ })?;
// on the UI thread, once per frame
desk.process(|call| match call.request { /* answer */ });

// in the relay (main of notes-mcp)
mcp_desk::relay::main(app, || Server::new(mcp_desk::Connection::detached("Notes")), "1.0.0")
```

See [`examples/notes.rs`](examples/notes.rs) for the whole program.

- **No window opens by itself**: when an AI app starts up and asks for the list of tools, the relay answers on its own. Your app is started only when a tool is first used
- **Only the UI thread holds the data**: calls arrive one at a time and in order, so they never collide with what the user is doing. Cancelled calls are not run
- **No change is made twice**: if the connection drops after a call was sent, only tools annotated with `readOnlyHint` are sent again
- **Few can connect**: the pipe and the socket accept the same user only, and the relay also checks that it reached a process of that user. HTTP (optional) listens on 127.0.0.1 only, needs a token and refuses requests from browsers
- **Old relays follow new versions**: if your app records its location at every start, an older relay left in another folder or in an extension (.mcpb) hands over to the relay next to the current app
- **Logs hold no content**: `relay.log` has only the time, the name of the AI app, the name of the tool and whether it succeeded

## The version of rmcp

This crate passes `rmcp` server types straight through. With another major version of `rmcp` on your side the types do not match and your app will not compile (currently 3.x, 3.16 or later). It is re-exported, so `use mcp_desk::rmcp;` always gives you the right one. Macros such as `#[tool_router]` look for a crate named `rmcp`, though, so also put `rmcp = "3.16"` in your `Cargo.toml` and keep the two the same.

MIT license. Extracted from [Lenpitsu](https://github.com/TakuyaAono/lenpitsu), a word processor.
