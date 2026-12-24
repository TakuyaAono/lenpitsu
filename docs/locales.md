# 言語ファイルの作り方 / How to add a language

連筆（Lenpitsu）の画面の文は、言語ファイル（Fluent 形式、`.ftl`）から引いている。日本語、英語、中国語（簡体字）はアプリに埋め込んであり、ほかの言語は言語ファイルを置くだけで選べるようになる。

The text on Lenpitsu's screen comes from language files (Fluent, `.ftl`). Japanese, English and Simplified Chinese are built in; any other language can be added just by placing a language file. The English version of this guide follows the Japanese one.

---

## 日本語

### 1. 置き場所

```
%APPDATA%\PostWord\locales\<言語タグ>\lenpitsu.ftl
```

- `<言語タグ>` は BCP 47 の言語タグ（例: `fr`、`de`、`pt-BR`、`zh-Hans`、`zh-Hant`）。フォルダの名前が言語タグとして読めないと使わない
- 1 つのフォルダに複数の `.ftl` を置いてもよい（名前の順に読み、後のファイルの文が優先）
- 中国語のように字体で分かれる言語は、`zh-Hans`（簡体字）と `zh-Hant`（繁体字）を別の言語として置ける。Windows の表示言語が `zh-Hans-CN` なら `zh-Hans` が選ばれる（地域を外して同じ → 言語だけ同じ、の順に近いものを探す）

### 2. 見本から始める

英語の言語ファイル [`crates/pw-i18n/locales/en/lenpitsu.ftl`](../crates/pw-i18n/locales/en/lenpitsu.ftl) を写して置き、`=` の右側を訳す。英語の文は言語ファイルの書き方の見本も兼ねている（日本語の言語ファイルも同じ鍵を持つ）。

| 書いてあるもの | どうするか |
| --- | --- |
| `鍵 = 文` の `文` | 訳す |
| `.tip`（ボタンの説明）、`.aliases`（コマンド検索の別名） | 訳す。`.aliases` は `\|` で区切る。その言語の Word で使われている機能名を入れると、Word に慣れた人がコマンド検索で引ける |
| `{ $name }` などの変数 | **そのまま残す**（語順は変えてよい） |
| `-brand`（製品名） | 英語の画面では「Lenpitsu (連筆)」。ほかの言語もこのままを勧める |
| `language-name` | その言語での、その言語の名前（例: `Français`）。「画面の言語」の一覧に出る |
| `#` で始まる行 | 説明のコメント。訳さなくてよい |

数で言い分ける文は、Fluent の書き方で書く（英語の言語ファイルの `seconds-ago` などが見本）。分け方（`[one]`、`[few]`、`[many]`、`*[other]`）は言語ごとに Unicode CLDR の決まりに従う。日本語・中国語のように分けない言語は 1 つの文でよい。

```
seconds-ago = { $count ->
    [one] { $count } seconde
   *[other] { $count } secondes
}
```

### 3. 選ぶ

連筆の「表示」タブ →「画面の言語」で選ぶ（「言語フォルダを開く」で置き場所が開く）。言語ファイルを置いて窓に戻ると一覧に加わるので、起動し直さなくてよい。いま使っている言語のファイルを書き直したときは、ほかの言語を選んでから選び直すと反映する。

- 訳していない行は英語で出る（英語にもなければ日本語）。少しずつ訳してもよい
- 書き方の誤りがある部分は読み飛ばし、ほかの行は使う。誤りは「画面の言語」の窓に、ファイルの場所と誤りの数を赤字で出す
- 埋め込みの言語（`ja`、`en`、`zh-Hans`）と同じタグのフォルダに置くと、置いたファイルの文が優先される。直したい行だけを書けば、訳の手直しに使える

### 4. 訳さないもの

- **AI に渡す文**（MCP のツールの説明、ツールの結果の決まった文、エラー）は、画面の言語にかかわらず英語。言語ファイルには入っていない
- 文書の中身（本文・題名）は書かれたまま
- 操作の記録の「AI に返した文」（失敗した行にポインターを重ねると出る）は、AI に返した英語の文そのもの

### 5. 注意

- 画面の字は、日本語の画面では日本語のフォント（Yu Gothic UI など）、簡体字の画面（`zh`、`zh-Hans`）では中国語のフォント（Microsoft YaHei UI など）、ほかの言語では Segoe UI などと日本語のフォントで描く。足りない字は、ほかの言語のフォントで補う。繁体字（`zh-Hant`）とハングルの字形を先に選ぶ仕組みはまだない
- **右から左に書く言語（アラビア語、ヘブライ語など）と、モンゴル語の縦書きには対応していない**（初回リリースには入れない）。言語ファイルを足すと画面の文は替わるが、画面の左右の配置と、本文を書き進める向きは変わらない

### 開発する人へ

- コードで新しい文を使うときは `t!("鍵")` と書き、埋め込みの言語ファイル（日本語、英語、中国語）のすべてに鍵を足す。足りないとテスト `every_key_used_in_code_exists` が失敗する
- 言語をアプリに埋め込むときは、`crates/pw-i18n/locales/<言語タグ>/lenpitsu.ftl` を置き、`crates/pw-i18n/src/lib.rs` の `EMBEDDED` に足す

---

## English

### 1. Where to put the file

```
%APPDATA%\PostWord\locales\<language tag>\lenpitsu.ftl
```

- `<language tag>` is a BCP 47 tag (e.g. `fr`, `de`, `pt-BR`, `zh-Hans`, `zh-Hant`). A folder whose name is not a valid language tag is ignored
- You may put several `.ftl` files in one folder (read in name order; later files win)
- Languages with several scripts can be added separately, e.g. `zh-Hans` (Simplified) and `zh-Hant` (Traditional). If Windows is set to `zh-Hans-CN`, `zh-Hans` is chosen (Lenpitsu drops the region first, then matches the language only)

### 2. Start from the English file

Copy [`crates/pw-i18n/locales/en/lenpitsu.ftl`](../crates/pw-i18n/locales/en/lenpitsu.ftl) and translate the text after `=`.

| In the file | What to do |
| --- | --- |
| The text in `key = text` | Translate it |
| `.tip` (tooltip), `.aliases` (command search aliases) | Translate them. Separate aliases with `\|`. Adding the names Word uses in your language lets Word users find commands by those names |
| Variables such as `{ $name }` | **Keep them as they are** (you may move them within the sentence) |
| `-brand` (product name) | The English screen uses "Lenpitsu (連筆)". Keeping it for other languages is recommended |
| `language-name` | The name of the language in that language (e.g. `Français`). Shown in the language list |
| Lines starting with `#` | Comments for translators. No need to translate |

Write plural forms in Fluent's syntax (see `seconds-ago` in the English file). The categories (`[one]`, `[few]`, `[many]`, `*[other]`) follow Unicode CLDR for each language.

### 3. Choose the language

In Lenpitsu, open the "View" tab → "Display language". The files are read again every time the window opens, so you do not need to restart. After editing the file of the language in use, choose another language and then choose it again.

- Lines you have not translated appear in English (or Japanese if English lacks them), so you can translate a little at a time
- Parts with syntax errors are skipped and the other lines are used. The "Display language" window lists the file and the number of errors in red
- A folder with the tag of a built-in language (`ja`, `en`, `zh-Hans`) overrides those lines, so you can fix individual translations

### 4. What is not translated

- **Text given to the AI** (MCP tool descriptions, fixed text in tool results, errors) is always English, whatever the screen language. It is not in the language files
- Document content (body text, titles) stays as written
- In the activity record, "Returned to the AI" (shown when hovering over a failed line) is the English text that was returned to the AI

### 5. Notes

- The Japanese screen uses Japanese fonts (Yu Gothic UI etc.), the Simplified Chinese screen (`zh`, `zh-Hans`) uses Chinese fonts (Microsoft YaHei UI etc.), and other languages use Segoe UI etc. followed by a Japanese font. Missing characters are taken from fonts of other languages. There is no preference yet for Traditional Chinese (`zh-Hant`) or Korean glyph shapes
- **Right-to-left languages (Arabic, Hebrew, etc.) and vertical Mongolian are not supported** (not in the first release). Adding a language file changes the words on the screen, but not the left/right layout of the screen or the direction in which the text itself runs

### For developers

- Use `t!("key")` for new text in code and add the key to every built-in file (Japanese, English and Chinese). The test `every_key_used_in_code_exists` fails otherwise
- To build a language into the app, add `crates/pw-i18n/locales/<tag>/lenpitsu.ftl` and list it in `EMBEDDED` in `crates/pw-i18n/src/lib.rs`
