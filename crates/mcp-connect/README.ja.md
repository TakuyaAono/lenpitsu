# mcp-connect

[English](README.md)

自分のアプリの MCP サーバを、PC に入っている AI アプリに 1 回の呼び出しで登録する。利用者に設定ファイルを手で書かせない。

Windows と Linux の Claude Desktop、Claude Code、Codex、LM Studio、VS Code (Copilot)、Cursor、Antigravity CLI、opencode、Gemini CLI に対応。

```rust
let app = mcp_connect::App::new("my-notes", r"C:\Program Files\MyNotes\my-notes-mcp.exe");
let (definitions, errors) = app.definitions();
for d in &definitions {
    if app.status(d) == mcp_connect::Status::NotRegistered {
        app.connect(d)?;
        println!("{}", d.note("ja").unwrap_or_default()); // 「起動し直すと使えます」など
    }
}
```

- 書き換えるのは自分の項目だけ。ほかの設定・コメント・並び・字下げは残し、外すと元に戻る
- 初めて書き換える前の中身を `<設定ファイル名>.<名前>-backup` に残す。読めない・形の違う設定ファイルには書かない
- 失敗は [`Error`] の種類で返すので、アプリの言葉で伝えられる
- 状態の見分け: 見つからない、登録していない、登録してある、別の場所の実行ファイルで登録してある、拡張（.mcpb）で入っている、二重になっている

## 定義ファイル

AI アプリごとの違いは `clients/*.toml` に書いてある。`App::definitions_dir` を決めると、利用者がそのフォルダーに定義を足せる。

```toml
name = "My App"
client_names = ["my-app"]             # MCP で名乗る名前
installed = ["~/.myapp"]              # どれかがあれば、入っていると見る

[config]
format = "json"                       # json（コメントがあってもよい）か toml
paths = ["{MYAPP_HOME|~/.myapp}/mcp.json"]
servers = ["mcpServers"]              # サーバの一覧までの鍵

[config.entry]                        # 一覧に、自分の名前で足す中身
command = "{relay}"                   # MCP サーバの実行ファイルに置き換わる
args = []

[note]                                # 登録したあとの案内（言語タグごと。なければ英語）
en = "Restart My App to use it."
```

`{name}` は `App` の名前、`{relay}` は実行ファイル、そのほかの `{変数}` は環境変数に置き換わる。

利用者が置いた定義では、登録できるコマンドは `{relay}` だけで、コマンドを動かす `[cli]` は使えない。書く先は `.json`・`.jsonc`・`.toml` の絶対パスだけ。

ライセンスは MIT。[連筆（Lenpitsu）](https://github.com/TakuyaAono/lenpitsu)から切り出した。
