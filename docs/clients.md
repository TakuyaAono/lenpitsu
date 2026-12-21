# Definition files of AI clients

The "Connect" button in "Connecting AI" reads a **definition file** per client and adds the relay of Lenpitsu to the settings of that client. It is not made for one particular AI.

A definition file is TOML that only says what to write, where, and in which settings file. It is not code that runs.

- Embedded definitions: `crates/postword/clients/*.toml`
- Definitions added by the user: `%APPDATA%\PostWord\clients\*.toml`. With the same file name as an embedded definition, the added one takes precedence (the same idea as language files). Read when the "Connecting AI" window opens

## Format

```toml
name = "My App"                       # name shown on screen
order = 90                            # order in the list (smaller is higher; 1000 if omitted)
installed = ["~/.myapp"]              # counts as "installed" if any exists (judged by the place of the settings file if omitted)

[config]
format = "json"                       # json (comments allowed) or toml
paths = ["{MYAPP_HOME|~/.myapp}/mcp.json"]  # candidates for the settings file
servers = ["mcpServers"]              # keys leading to the list of servers
# pick = "all"                        # write to every candidate found (only the first one if omitted)

[config.entry]                        # what is added to the list under the name "lenpitsu"
command = "{relay}"                   # replaced with the location of the relay
args = []

[note]                                # guidance after connecting (per language tag; English if missing)
ja = "My App を起動し直すと使えます。"
en = "Restart My App to use it."
```

| Notation | Meaning |
| --- | --- |
| `~` | The user's folder (`%USERPROFILE%`) |
| `{VARIABLE}` | Environment variable. If missing, the candidate is not used |
| `{VARIABLE\|substitute}` | Environment variable. If missing, the substitute place |
| `*` | Part of a folder name (`Claude_*` and so on). Not usable in file names |

## Rules for safety

- `config.entry.command` is read only if it is `"{relay}"` or `["{relay}", …]`, so that a definition file cannot register a program other than the relay of Lenpitsu
- The place to write must be an absolute path, and only `.json`, `.jsonc` and `.toml`. `..` is not allowed
- `[cli]`, which runs a command (`claude mcp add` of Claude Code), is only for embedded definitions. It is not read if a definition placed by the user has it
- Only the entry of Lenpitsu is rewritten. Other settings, comments, order and indentation stay. The contents before the first rewrite are kept in `<settings file name>.lenpitsu-backup`. Nothing is written to a settings file that cannot be read or has a different form

## Embedding a new client

1. Check the place and form of the settings file in the official documentation, and write the URL and the date of checking in a comment of the definition file
2. Put `crates/postword/clients/<name>.toml` in place and add it to `EMBEDDED` in `crates/postword/src/clients/def.rs` (a test fails if you forget)
3. Check it with the real client

`cargo run -p postword --example connect_clients` shows the state of all of them, and `-- <name> add <relay>` and `-- <name> remove` do the same as the buttons, without a window.
