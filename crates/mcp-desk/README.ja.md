# mcp-desk

[English](README.md)

動いているデスクトップアプリを、AI アプリ（Claude Desktop、Codex など）から使える MCP サーバにする。Windows と Linux に対応。

AI アプリは MCP サーバを自分で起動するが、デスクトップアプリは、利用者が開いた 1 つの窓を AI にも使わせたい。その間をつなぐ。

```text
AI アプリ ─標準入出力─ 中継（小さな実行ファイル） ─パイプ / ソケット─ アプリ ─ 画面のスレッド
```

道具は、ふつうの [rmcp](https://crates.io/crates/rmcp) のサーバとして書き、中で `Connection::call` を呼ぶ。

```rust
// アプリと中継で同じものを使う
let app = mcp_desk::App::new("Notes", "notes", "notes-mcp");

// アプリの側
let mut desk = mcp_desk::Desk::new("Notes", wake);
desk.listen(move || app.address(), Server::new, |state| { /* 画面に出す */ })?;
// 画面のスレッドで、1 コマごとに
desk.process(|call| match call.request { /* 答えを返す */ });

// 中継の側（notes-mcp の main）
mcp_desk::relay::main(app, || Server::new(mcp_desk::Connection::detached("Notes")), "1.0.0")
```

全体は [`examples/notes.rs`](examples/notes.rs)。

- **窓を勝手に開かない**: AI アプリが起動して道具の一覧を尋ねても、中継が自分で答える。道具が使われたときに、初めてアプリを起動する
- **画面のスレッドだけが中身を持つ**: 呼び出しは 1 つずつ順に届くので、人の操作とぶつからない。取り消された呼び出しは実行しない
- **変更を 2 回入れない**: 送ったあとで接続が切れたら、注釈に `readOnlyHint` のある道具だけを送り直す
- **つながせる相手を絞る**: パイプとソケットは同じユーザーだけ。中継も、つないだ先が同じユーザーのものかを確かめる。HTTP（任意）は 127.0.0.1 だけで、トークンが要り、ブラウザーからの要求は断る
- **新しい版に付いていく**: アプリが起動のたびに自分の場所を書いておくと、前のフォルダーや拡張（.mcpb）に入った古い中継は、いまのアプリの隣の中継に任せる
- **記録に中身を残さない**: `relay.log` には、時刻、AI アプリの名前、道具の名前、成否だけを書く

## rmcp の版

`rmcp` のサーバの型を、そのまま受け渡す。使う側の `rmcp` が別のメジャー版だと、型が合わずにコンパイルできない（いまは 3 系、3.16 以上）。`mcp_desk::rmcp` として再公開しているので、`use mcp_desk::rmcp;` と書けば版はそろう。ただし `#[tool_router]` などのマクロは `rmcp` という名前のクレートを探すので、`Cargo.toml` にも `rmcp = "3.16"` と書いて、同じ版にそろえる。

ライセンスは MIT。[連筆（Lenpitsu）](https://github.com/TakuyaAono/lenpitsu)から切り出した。
