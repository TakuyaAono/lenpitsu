# Definition files of AI clients

The separate crate `mcp-connect` (`crates/mcp-connect`) does the registering, and the texts and notes of the screen are in `crates/postword/src/clients/`. `{name}` in a definition is replaced with the name of the registration (`lenpitsu`).

The "Connect" button in "Connecting AI" reads a **definition file** per client and adds the relay of Lenpitsu to the settings of that client. It is not made for one particular AI.

A definition file is TOML that only says what to write, where, and in which settings file. It is not code that runs.

- Embedded definitions: `crates/mcp-connect/clients/*.toml`
- Definitions added by the user: `%APPDATA%\PostWord\clients\*.toml` (`~/.config/lenpitsu/clients/*.toml` on Linux). With the same file name as an embedded definition, the added one takes precedence (the same idea as language files). Read when "Connecting AI" in "Settings" opens

## Format

```toml
name = "My App"                       # name shown on screen
order = 90                            # order in the list (smaller is higher; 1000 if omitted)
client_names = ["my-app"]             # names the app gives when it connects (a * at the end matches anything). Used for the name in the bar at the bottom, in proposals and in the operation log. If omitted, the name it gives is shown as is
installed = ["~/.myapp"]              # counts as "installed" if any exists (judged by the place of the settings file if omitted)

[config]
format = "json"                       # json (comments allowed) or toml
paths = ["{MYAPP_HOME|~/.myapp}/mcp.json"]  # candidates for the settings file
servers = ["mcpServers"]              # keys leading to the list of servers
# pick = "all"                        # write to every candidate found (only the first one if omitted)

[config.entry]                        # what is added to the list under the name "lenpitsu"
command = "{relay}"                   # replaced with the location of the relay
args = []

# [linux]                             # write only what differs on Linux (the same as above if omitted)
# installed = ["~/.config/myapp"]     # instead of installed
# paths = ["~/.config/myapp/mcp.json"]  # instead of config.paths

[note]                                # guidance after connecting (per language tag; English if missing)
ja = "My App を起動し直すと使えます。"
en = "Restart My App to use it."
```

| Notation | Meaning |
| --- | --- |
| `~` | The user's folder (`%USERPROFILE%`; `$HOME` on Linux) |
| `{VARIABLE}` | Environment variable. If missing, the candidate is not used |
| `{VARIABLE\|substitute}` | Environment variable. If missing, the substitute place |
| `*` | Part of a folder name (`Claude_*` and so on). Not usable in file names |

With `training = "claude"` or `"chatgpt"`, pressing "Connect" shows guidance on the setting that keeps your input out of training before registering (the steps are in `crates/postword/src/app/training.rs`). Without it, the app is registered at once.

## Rules for safety

- `config.entry.command` is read only if it is `"{relay}"` or `["{relay}", …]`, so that a definition file cannot register a program other than the relay of Lenpitsu
- The place to write must be an absolute path, and only `.json`, `.jsonc` and `.toml`. `..` is not allowed
- `[cli]`, which runs a command (`claude mcp add` of Claude Code), is only for embedded definitions. It is not read if a definition placed by the user has it
- Only the entry of Lenpitsu is rewritten. Other settings, comments, order and indentation stay. The contents before the first rewrite are kept in `<settings file name>.lenpitsu-backup`. Nothing is written to a settings file that cannot be read or has a different form

## The Claude Desktop extension (.mcpb)

Claude Desktop can be connected with just the "Connect" button. The extension is another way, for people who do not want their settings file rewritten and so on. **Use only one of the two** (with both, the same tools are listed twice).

To make it: `cargo run -p postword-mcp --example make_mcpb`. This also makes the release build of the relay and produces `out/lenpitsu.mcpb`. The license texts of Lenpitsu and of the third-party software inside are included too.

To install it:

1. Start Lenpitsu once (the extension finds Lenpitsu from the record of its location, which Lenpitsu writes at startup)
2. If it was registered with the "Connect" button, remove that with "Remove"
3. Open Claude Desktop and drag `lenpitsu.mcpb` into its window
4. When a confirmation appears, read it and install

The same steps are shown under "Install as an extension" in the Claude Desktop row of "Connecting AI" in "Settings" (`lenpitsu.mcpb` is looked for in the same folder as the running `lenpitsu.exe`).

### The permission windows of Claude Desktop

Claude Desktop decides whether to ask for permission each time a tool is used. Lenpitsu cannot change that, and does not rewrite the settings of Claude Desktop. Lenpitsu does the following 3 things on its side.

- Corrections are given together in one call of `propose_corrections`. Each correction is approved on the screen of Lenpitsu. So that nothing is overlooked when they are given together, the points to look at and the steps are given in `proofreading_steps`
- The steps are attached to the answer of `read_range` (`proofreading: true`), which reads the text. The number of the document is written in the request, so `list_documents` is not needed, and 2 calls are enough: reading, and giving the corrections. For extensions of an earlier version, see "Updating the extension" below
- Tool annotations state the facts. Tools that only read have `readOnlyHint: true`. `propose_corrections` only adds to the list and does not change the text, so it has `destructiveHint: false`. `propose_edit` and `propose_title` rewrite the text or title at once in documents with automatic approval, so they have `destructiveHint: true`

According to the official help, users decide permissions in "Connectors" → Lenpitsu → "Tool permissions" under "Permissions", choosing "Always allow", "Always ask" or "Blocked" for each tool (<https://support.claude.com/en/articles/13345190-get-started-with-claude-cowork>, checked 2026-12-26). The help does not say whether this is the same for extensions (.mcpb), and users have reported being asked every time even with "Always allow" (<https://github.com/anthropics/claude-code/issues/106284>). Until this is checked, it is not put in the guidance on screen.

### Updating the extension

Extensions distributed by individuals are not updated automatically (<https://support.claude.com/en/articles/10949351>, checked 2026-12-26). So extensions from 2026.12.26.02 on are made so that they need not be reinstalled.

- At every start, the relay inside the extension finds `lenpitsu-mcp.exe` in the folder of Lenpitsu from the record of its location (`app-path.txt`), runs it as a child and passes standard input and output straight through. After updating Lenpitsu, quitting and reopening Claude Desktop is enough to get the new list of tools as well. If that relay is not found or cannot be started, the relay inside the extension answers by itself
- An app registered with "Connect" runs the relay in the folder it was registered with. If Lenpitsu was updated in the same folder, starting a new chat in the app or reopening the app is enough. If it was extracted to another folder, "Connect here instead" appears in "Connecting AI", and a notice also appears above the text when Lenpitsu starts
- Relays from 2026.12.26.03 on hand over to the relay next to the Lenpitsu opened last, whatever folder they are in. When starting Lenpitsu, they also start the one opened last. Even if the earlier folder is left and the app was not connected again, the new Lenpitsu is used. If the earlier folder is deleted, the app needs to be connected again
- Earlier relays connect to the Lenpitsu that is open if one is running, but otherwise start the earlier Lenpitsu next to them. The record of the location then also returns to the earlier Lenpitsu. Opening the new Lenpitsu fixes it
- The relay in the folder of Lenpitsu is in use while Claude Desktop is running, so quit Claude Desktop before overwriting the same folder
- Earlier extensions are recognized by reading the version in `manifest.json` (only reading; the extension folder and settings are not rewritten), and "Update" appears in "Connecting AI". Pressing it passes `lenpitsu.mcpb` to the executable in `[extension] open` of the definition file (`claude-desktop.exe`, the alias of the Store version). If that is not found, the folder opens with the file selected, and the steps for dragging it are shown. Other AI apps use the `.mcpb` format too, so the file association is neither used nor changed. The user decides whether to install it on the screen of Claude Desktop
- Proofreading works with an earlier extension too. While it is asked with the button, the text and the steps are attached to the answer of `list_documents` as well, and "first get only the list" is added to the request. 2 calls are enough: reading, and giving the corrections. Points for the author to check go into the reasons of the corrections

Passing a `.mcpb` to the executable shows the "Update" screen even with the old extension still installed (not in the official documentation; confirmed with Store version 20.3155.1 on 2026-12-26). Accepting it installed the new version without removing the old extension. **Not checked**: how a Claude Desktop that is not the Store version behaves. In case the screen does not appear, the steps for installing by hand are shown too.

**To reinstall by hand**, first remove the old extension, quit Claude Desktop (from the task tray too), and then install. Installing over the old one can leave the display name and so on as they were.

**Do not tell people that a double-click installs it**. The Store version of Claude Desktop (MSIX; checked with 19.39161.4 on 2026-12-21) does not register the `.mcpb` association with Windows, so a double-click shows "Select an app".

The display name of the extension (`display_name`) is also put before the tool names, with every character other than alphanumerics, `_` and `-` replaced with `_`. So it is "Lenpitsu", in letters only ("Lenpitsu (連筆)" gave `Lenpitsu_______list_documents`; "Lenpitsu" gives `Lenpitsu__list_documents`).

Whether it is installed as an extension is judged by `[extension]` in the definition file (it is installed if a folder in `paths` exists, and the `enabled` key in the `.json` of the same name in the `settings` folder is not false). If false, it counts as installed but off, and the user is told to turn it on. In both cases "Connect" is not shown, and if it is also registered in the settings file, the duplication is reported.

## Clients that use the same folder

Antigravity CLI (`agy`) and Gemini CLI both use `~/.gemini` (with separate settings files: `~/.gemini/config/mcp_config.json` and `~/.gemini/settings.json`). With `~/.gemini` in `installed`, someone who installed only one of them would see the other as "installed" too, so they are detected by what only each has (`agy.exe`, `~/.gemini/settings.json`).

Free personal use of Gemini CLI ended on 2026-06-18, so it is deprecated and placed last in the list (the definition stays for people using it with a business contract or a paid API key). For free use, its successor Antigravity CLI is suggested.

## Embedding a new client

1. Check the place and form of the settings file in the official documentation, and write the URL and the date of checking in a comment of the definition file
2. Put `crates/mcp-connect/clients/<name>.toml` in place, and add it to `EMBEDDED` in `crates/mcp-connect/src/def.rs` (if you forget, a test fails)
3. Check it with the real client

`cargo run -p postword --example connect_clients` shows the state of all of them, and `-- <name> add <relay>` and `-- <name> remove` do the same as the buttons, without a window.
