# ask-assistant

[English](README.md)

デスクトップアプリから、利用者が契約している AI に頼む。API キーを利用者に用意させない。

| 相手 | すること | 対応 |
| --- | --- | --- |
| Claude（`claude`） | 依頼の文が入った Claude Desktop を開く。送信は利用者が押し、答えは Claude Desktop に出る | Windows、Linux |
| ChatGPT（`chatgpt`） | ブラウザーでログインした利用者のプランで頼み、答えをアプリの中で受け取る | Windows |

**ChatGPT は試験中です。** 公開の文書（Sign in with ChatGPT）のとおりに作り、模擬の相手で試してありますが、本物の ChatGPT ではログインの途中までしか確かめていません。無料プランでは使えません。

```rust
use ask_assistant::{Asker, Cancel, Question, SignIn, claude};

// Claude Desktop に頼む
claude::open(&claude::new_chat("開いているメモを校正してください"))?;

// ChatGPT に頼む（どれも終わるまで待つので、画面とは別のスレッドで）
let ai = ask_assistant::chatgpt::ChatGpt::new("Notes", Default::default(), &data_dir.join("chatgpt.bin"));
if ai.account().is_none() {
    let waiting = ai.sign_in()?;
    claude::open_web(waiting.url())?;
    waiting.finish(&page, &mut |url| { /* 許可のやり直しで、アドレスが変わった */ }, &cancel)?;
}
let answer = ai.ask(&Question { system: rules, user: text }, None, &cancel)?;
```

- Claude のログインの情報には、一切触れない
- ChatGPT のログインの情報は、Windows の仕組み（DPAPI）で暗号化して PC に置く。誤りの文にも記録にも入れない
- 文を送る先は `Asker::sends_to` で分かる。送る前に、利用者の同意をアプリで取る
- 途中でやめると、通信もその場で切れる。失敗は種類（`AskError`）で返す
- ほかの AI（PC の中で動くものなど）は、`Asker` を実装して足す

ライセンスは MIT。[連筆（Lenpitsu）](https://github.com/TakuyaAono/lenpitsu)から切り出した。
