# ask-assistant

[日本語](README.ja.md)

Ask the AI your users already pay for from a desktop app, without making them get an API key.

| AI | What happens | Platforms |
| --- | --- | --- |
| Claude (`claude`) | Opens Claude Desktop with the request filled in. The user sends it, and the answer appears in Claude Desktop | Windows, Linux |
| ChatGPT (`chatgpt`) | Uses the plan of the user, who signs in through the browser. The answer comes back to your app | Windows |

**ChatGPT support is experimental.** It follows the public documentation (Sign in with ChatGPT) and is tested against a mock, but with the real ChatGPT only part of the sign-in has been confirmed. It does not work with the free plan.

```rust
use ask_assistant::{Asker, Cancel, Question, SignIn, claude};

// ask in Claude Desktop
claude::open(&claude::new_chat("Please proofread the open note"))?;

// ask ChatGPT (every call blocks, so stay off the UI thread)
let ai = ask_assistant::chatgpt::ChatGpt::new("Notes", Default::default(), &data_dir.join("chatgpt.bin"));
if ai.account().is_none() {
    let waiting = ai.sign_in()?;
    claude::open_web(waiting.url())?;
    waiting.finish(&page, &mut |url| { /* asked for permission again: the address changed */ }, &cancel)?;
}
let answer = ai.ask(&Question { system: rules, user: text }, None, &cancel)?;
```

- It never touches Claude sign-in information
- ChatGPT sign-in information is stored on the PC, encrypted by Windows (DPAPI). It never appears in error messages or logs
- `Asker::sends_to` tells where the text goes. Getting the user's consent before sending is up to your app
- Cancelling also cuts the connection at once. Failures come back as kinds (`AskError`)
- Implement `Asker` to add another AI, such as one running on the PC

MIT license. Extracted from [Lenpitsu](https://github.com/TakuyaAono/lenpitsu), a word processor.
