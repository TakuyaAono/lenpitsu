# mcp-connect

[日本語](README.ja.md)

Register your app's MCP server in the AI apps on this PC with one call, so your users never have to edit a settings file by hand.

Supports Claude Desktop, Claude Code, Codex, LM Studio, VS Code (Copilot), Cursor, Antigravity CLI, opencode and Gemini CLI on Windows and Linux.

```rust
let app = mcp_connect::App::new("my-notes", r"C:\Program Files\MyNotes\my-notes-mcp.exe");
let (definitions, errors) = app.definitions();
for d in &definitions {
    if app.status(d) == mcp_connect::Status::NotRegistered {
        app.connect(d)?;
        println!("{}", d.note("en").unwrap_or_default()); // such as "Restart the app to use it."
    }
}
```

- Only your own entry is written. Other settings, comments, order and indentation stay as they are, and disconnecting restores the file
- The contents before the first change are kept in `<settings file>.<name>-backup`. A settings file that cannot be read, or has an unexpected shape, is never written to
- Failures come back as kinds of [`Error`], so your app can explain them in its own words
- The status tells apart: app not found, not registered, registered, registered with an executable somewhere else, installed as an extension (.mcpb), and registered twice

## Definition files

What differs between AI apps is written in `clients/*.toml`. Set `App::definitions_dir` to let users add definitions in a folder of their own.

```toml
name = "My App"
client_names = ["my-app"]             # the names it gives itself over MCP
installed = ["~/.myapp"]              # any of these means it is installed

[config]
format = "json"                       # json (comments allowed) or toml
paths = ["{MYAPP_HOME|~/.myapp}/mcp.json"]
servers = ["mcpServers"]              # the keys leading to the list of servers

[config.entry]                        # what is added to the list under your app's name
command = "{relay}"                   # replaced with your MCP server's executable
args = []

[note]                                # shown after registering, by language tag (English if missing)
en = "Restart My App to use it."
```

`{name}` becomes the name of the `App`, `{relay}` the executable, and any other `{VARIABLE}` an environment variable.

Definitions added by users can only register `{relay}` as the command and cannot use `[cli]`, which runs commands. They can only write to absolute paths ending in `.json`, `.jsonc` or `.toml`.

MIT license. Extracted from [Lenpitsu](https://github.com/TakuyaAono/lenpitsu), a word processor.
