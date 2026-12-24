# UI text of Lenpitsu (連筆), Japanese.
# The format is Fluent (https://projectfluent.org/). Keys are English; the text is written in this language.
# To add a language, copy the English file (../en/lenpitsu.ftl) and translate only the text.

## Language and product name

language-name = 日本語
# Product name (used in the window title and so on)
-brand = 連筆 Lenpitsu
brand-short = 連筆
app-title = { -brand }

## Commands (display name; .tip is the description, .aliases the search aliases, separated by |)

cmd-file-new = 新しく作る
    .tip = 新しい文書を作ります
    .aliases = 新規|新規作成|白紙の文書
cmd-file-open = ファイルを開く
    .tip = EPUB の文書を開きます
    .aliases = 開く
cmd-file-save = 保存する
    .tip = 文書を保存します
    .aliases = 上書き保存|保存
cmd-file-save_as = 別の名前で保存
    .tip = 名前や場所を変えて保存します
    .aliases = 名前を付けて保存
cmd-file-export_pdf = PDF に書き出す
    .tip = PDF を作ります
    .aliases = PDF/XPS の作成|エクスポート|PDF
cmd-file-export_docx = docx に書き出す
    .tip = docx を作ります
    .aliases = エクスポート|ファイルの種類の変更|docx
cmd-file-export_md = Markdown に書き出す
    .tip = Markdown を作ります
    .aliases = エクスポート|Markdown
cmd-file-export_epub_fixed = 固定 EPUB に書き出す
    .tip = 筆者レイアウト版だけの EPUB を作ります
    .aliases = エクスポート|固定レイアウト
cmd-file-export_epub_reflow = リフロー版だけの EPUB に書き出す
    .tip = リフロー版だけの EPUB を、別のファイルとして作ります（いまの文書の保存先と保存の形は変わりません）
    .aliases = エクスポート|リフロー|リフロー版|reflow
cmd-file-print = 印刷する
    .tip = 印刷します
    .aliases = 印刷
cmd-home-undo = 取り消す
    .tip = 直前の操作を取り消します
    .aliases = 元に戻す|アンドゥ
cmd-home-redo = やり直す
    .tip = 取り消した操作をやり直します
    .aliases = やり直し|繰り返し|リドゥ
cmd-home-paste = 貼り付ける
    .tip = クリップボードの内容を入れます
    .aliases = 貼り付け|ペースト
cmd-home-cut = 切り取る
    .tip = 選んだ範囲を切り取ります
    .aliases = 切り取り|カット
cmd-home-copy = 写し取る
    .tip = 選んだ範囲をクリップボードに写します
    .aliases = コピー
cmd-home-font = フォントを選ぶ
    .tip = 選んだ文字のフォントを変えます
    .aliases = フォント|書体|Font
cmd-home-bold = 太く
    .tip = 文字を太くします
    .aliases = 太字|ボールド
cmd-home-italic = 斜めに
    .tip = 文字を斜めにします
    .aliases = 斜体|イタリック
cmd-home-underline = 下線を引く
    .tip = 文字に下線を引きます
    .aliases = 下線|アンダーライン
cmd-home-strike = 打ち消し線
    .tip = 文字に打ち消し線を引きます
    .aliases = 取り消し線
cmd-home-superscript = 上付き文字
    .tip = 文字を小さく上に付けます
    .aliases = 上付き
cmd-home-subscript = 下付き文字
    .tip = 文字を小さく下に付けます
    .aliases = 下付き
cmd-home-bullets = 記号の箇条書き
    .tip = 段落を記号付きの箇条書きにします
    .aliases = 箇条書き|行頭文字
cmd-home-numbering = 番号の箇条書き
    .tip = 段落を番号付きの箇条書きにします
    .aliases = 段落番号|番号付け
cmd-home-indent_less = 字下げを減らす
    .tip = 箇条書きの深さを一段浅くします
    .aliases = インデントを減らす
cmd-home-indent_more = 字下げを増やす
    .tip = 箇条書きの深さを一段深くします
    .aliases = インデントを増やす
cmd-home-style_body = 本文
    .tip = 普通の段落にします
    .aliases = 標準|標準スタイル
cmd-home-heading1 = 大見出し
    .tip = いちばん大きい見出しにします
    .aliases = 見出し 1|見出し1
cmd-home-heading2 = 中見出し
    .tip = 二番目の大きさの見出しにします
    .aliases = 見出し 2|見出し2
cmd-home-heading3 = 小見出し
    .tip = 三番目の大きさの見出しにします
    .aliases = 見出し 3|見出し3
cmd-home-find = 探す
    .tip = 本文から文字を探します
    .aliases = 検索|ナビゲーション
cmd-home-replace = 置き換える
    .tip = 文字を探して置き換えます
    .aliases = 置換
cmd-home-select_all = すべて選ぶ
    .tip = 本文をすべて選びます
    .aliases = すべて選択|全選択
cmd-insert-table = 表を入れる
    .tip = 表を入れます
    .aliases = 表|表の挿入
cmd-insert-image = 画像を入れる
    .tip = 画像を入れます
    .aliases = 画像|図|画像の挿入
cmd-insert-math = 数式を入れる
    .tip = LaTeX で数式を入れます
    .aliases = 数式|数式の挿入
cmd-insert-footnote = 脚注を付ける
    .tip = 脚注を付けます
    .aliases = 脚注の挿入|脚注
cmd-insert-ruby = ふりがなを付ける
    .tip = 文字にふりがなを付けます
    .aliases = ルビ|ふりがな
cmd-insert-tcy = 縦の中で横に並べる
    .tip = 縦書きの中で数字などを横に並べます
    .aliases = 縦中横
cmd-insert-page_break = 改ページ
    .tip = ここから次のページにします。
    .aliases = ページ区切り|改ページの挿入
cmd-insert-toc = 目次を作る
    .tip = 見出しから目次を作ります
    .aliases = 目次
cmd-design-theme = テーマを選ぶ
    .tip = 文書全体の見た目を選びます
    .aliases = テーマ
cmd-design-colors = 色の組み合わせ
    .tip = 見出しなどの色の組み合わせを選びます
    .aliases = 配色
cmd-design-fonts = 書体の組み合わせ
    .tip = 見出しと本文の書体を選びます
    .aliases = フォント|テーマのフォント
cmd-design-used_fonts = 使っているフォント
    .tip = 使っているフォントを一覧にし、まとめて置き換えます
    .aliases = フォントの置換|Replace fonts
cmd-design-edit_styles = スタイルを直す
    .tip = 見出しや本文のスタイルを直します
    .aliases = スタイルの変更|スタイル
cmd-layout-paper = 用紙
    .tip = 用紙の大きさを選びます
    .aliases = サイズ|用紙サイズ
cmd-layout-margins = 余白を決める
    .tip = ページの余白を決めます
    .aliases = 余白
cmd-layout-orientation = 用紙の向き
    .tip = 用紙を縦長・横長にします
    .aliases = 印刷の向き
cmd-layout-yokogaki = 横書きにする
    .tip = 文書を横書きにします
    .aliases = 文字列の方向|横書き
cmd-layout-genko = 原稿用紙で縦書き
    .tip = 原稿用紙のマス目で縦書きにします
    .aliases = 文字列の方向|縦書き|原稿用紙設定
cmd-layout-grid = マス目の設定
    .tip = 1 行の字数・行数・文字の大きさを決めます
    .aliases = 原稿用紙設定|文字数と行数
cmd-layout-columns = 段に分ける
    .tip = 本文を複数の段に分けます
    .aliases = 段組み
cmd-review-accept = 提案を受け入れる
    .tip = AI の提案を本文に入れます
    .aliases = 承諾|変更の承諾
cmd-review-reject = 提案を断る
    .tip = AI の提案を入れずに閉じます
    .aliases = 元に戻す|変更を元に戻す
cmd-review-prev = 前の提案
    .tip = 前の提案へ移ります
    .aliases = 前へ|前の変更箇所
cmd-review-next = 次の提案
    .tip = 次の提案へ移ります
    .aliases = 次へ|次の変更箇所
cmd-review-accept_all_but_delete = 削除以外を受け入れる
    .tip = 削除を除くすべての提案を本文に入れます
    .aliases = すべての変更を承諾
cmd-review-word_count = 字数を数える
    .tip = 本文の字数を数えます
    .aliases = 文字カウント|文字数
cmd-review-proofread = AI に校正を頼む
    .tip = 接続中の AI に校正を頼みます
    .aliases = スペルチェックと文章校正|エディター|校正
cmd-ai-connect = AI のつなぎ方
    .tip = AI（MCP クライアント）とのつなぎ方を設定します
    .aliases = 接続設定|MCP
cmd-ai-read_only = 読むだけ
    .tip = AI は文書を読むだけにします
    .aliases = 読み取りのみ|権限
cmd-ai-approval = 確認してから入れる
    .tip = AI の変更は確認してから本文に入れます
    .aliases = 承認制|権限
cmd-ai-auto = 自動で入れる
    .tip = AI の変更をすぐ本文に入れます
    .aliases = 自動承認|権限
cmd-ai-protect = 書き換えさせない
    .tip = 選んだ段落を AI に書き換えさせません
    .aliases = 保護範囲|編集の制限
cmd-ai-log = 操作の記録
    .tip = AI の操作の記録を見ます
    .aliases = 操作ログ
cmd-ai-revert = AI の変更をまとめて戻す
    .tip = AI が入れた変更をまとめて戻します
    .aliases = AIの変更を一括で戻す
cmd-view-edit = 書く画面
    .tip = 本文を流し組みで表示して書きます
    .aliases = 編集表示|下書き|Web レイアウト
cmd-view-page = ページで見る
    .tip = 筆者レイアウトのページで見ます（直接は編集しません）
    .aliases = ページ表示|印刷レイアウト|閲覧モード
cmd-view-outline = 見出しの一覧
    .tip = 左に見出しの一覧を出します
    .aliases = アウトライン|ナビゲーション ウィンドウ
cmd-view-proposals = 提案の一覧
    .tip = 右に AI の提案の一覧を出します
    .aliases = 提案パネル|変更履歴ウィンドウ
cmd-view-zoom_in = 大きく見る
    .tip = 本文を大きく表示します
    .aliases = ズーム|拡大
cmd-view-zoom_out = 小さく見る
    .tip = 本文を小さく表示します
    .aliases = ズーム|縮小
cmd-view-zoom_100 = 等倍で見る
    .tip = 本文を等倍で表示します
    .aliases = 100%
cmd-view-ribbon_compact = リボンを 1 行に
    .tip = リボンを 1 行の細い帯にします
    .aliases = リボンを折りたたむ|リボンの表示オプション|簡易表示
cmd-view-command_search = コマンドを探す
    .tip = コマンドを名前で探して実行します
    .aliases = 検索|操作アシスト|何をしますか

## Ribbon (tab names follow Word; group names are our own)

tab-file = ファイル
tab-home = ホーム
tab-insert = 挿入
tab-design = デザイン
tab-layout = レイアウト
tab-review = 校閲
tab-ai = AI
tab-view = 表示
group-file-document = 文書
group-file-export = 書き出し
group-file-print = 印刷
group-home-undo = 取り消し
group-home-clipboard = 切り貼り
group-home-font = 文字の見た目
group-home-paragraph = 段落の形
group-home-styles = 見出しと本文
group-home-find = 探す
group-insert-table = 表
group-insert-image = 図
group-insert-math = 数式
group-insert-notes = 注と目次
group-insert-japanese = 日本語
group-insert-page = ページ
group-design-theme = テーマ
group-design-look = 見た目
group-design-styles = スタイル
group-layout-page = ページ
group-layout-direction = 組み方向
group-layout-columns = 段
group-layout-document = 文書
group-review-proposals = AI の提案
group-review-writing = 文章
group-ai-connect = 接続
group-ai-permission = この文書の権限
group-ai-record = 記録
group-view-views = 表示のしかた
group-view-show = 出すもの
group-view-zoom = 表示の大きさ
group-view-ribbon = リボン
ribbon-expand = ▼ リボンを広げる
    .tip = リボンを通常の大きさに戻します
ribbon-collapse = ▲ 1 行にする
    .tip = リボンを 1 行の細い帯にします
ribbon-more = ほかのコマンド
command-search = コマンドを探す
    .hint = コマンドを探す（Alt+Q）
    .none = 見つかりません
    .via-alias = （{ $alias }）
# First line of a button description (when there is a shortcut)
command-with-shortcut = { $label }（{ $shortcut }）

## Main window

# Window title. $dirty is "● " when there are unsaved changes
window-title = { $dirty }{ $title } - { -brand }
proposal-apply-failed = 提案を入れられない: { $error }
status-chars = { $count } 字
status-paragraphs = { $count } 段落
# Writing view of manuscript paper: when characters are selected, number of lines with characters, the sheet
# with the caret
status-selected = { $selected } / { $count } 字
status-lines = { $count } 行
status-sheet = { $total } 枚のうち { $page } 枚目
# Tags shown above the cells in the writing view of manuscript paper
page-break = 改ページ
page-break-remove = 消す
page-break-add = 改ページを入れる
page-break-drop = 改ページを消す
page-break-before-table = 表の前で改ページしました
page-break-before-picture = 画像の前で改ページしました
sheet-table = 表
sheet-picture = 画像
sheet-picture-no-alt = （説明のない画像）
# Tags of AI proposals (spoken, and the short characters above the cells), and the top right of the card
sheet-suggestion = 提案 { $n }
sheet-suggestions = 提案 { $from }〜{ $to }
sheet-suggestion-tag = 提案 { $n }
sheet-suggestions-tag = 提案 { $from }〜{ $to }
sheet-suggestion-of = { $total } 件のうち { $n } 件目
# When a heading, bold and so on is first applied in a manuscript document
sheet-same-look = 原稿用紙では同じ見た目で出ます。横書きに戻すと、付けた見た目で出ます
status-mode-yokogaki = 横書き（書く画面）
status-mode-genko = 原稿用紙（書く画面）
status-mode-pages = 横書き（ページで見る）
status-mode-pages-genko = 原稿用紙（ページで見る）
# The bar at the bottom: whether there are changes, and the text shown on hover
status-saved = 保存済み
status-saved-tip = { $file } に保存してあります。
status-changed = 変更あり
status-changed-tip = { $file } に保存していない変更があります。押すと保存します。
status-changed-new-tip = まだファイルにしていません。押すと保存する場所を選びます。
status-never-saved = まだ保存していない
status-never-saved-tip = 新しい文書です。まだ何も書いていません。
status-saving = 保存しています
# Insert and overwrite (the Insert key), CapsLock
status-insert = 挿入
status-insert-tip = 打った字を間に入れます。Insert キーで切り替わります。
status-overwrite = 上書き
status-overwrite-tip = 打った字で後ろの字を置き換えます。Insert キーで切り替わります。
status-overwrite-on = 上書きにしました。Insert キーで戻せます
status-caps = CapsLock
status-caps-tip = 英字が大文字で入ります。CapsLock キーで切れます。日本語のキーボードでは、Shift を押しながら押します。
status-no-ime = 日本語入力を使えません
# AI apps that are connected. $policy is the permission of the AI
status-ai-none = AI: つながっていません
status-ai-none-tip = AI アプリから連筆を使うとつながります。押すと「AI のつなぎ方」を開きます。
status-ai-one = AI: { $app }（{ $policy }）
status-ai-one-tip = { $app } がつながっています。
status-ai-one-used-tip = { $app } がつながっています。最後に使ったのは { $when } です。
status-ai-many = AI: { $count } つ（{ $policy }）
status-ai-many-tip = { $apps } がつながっています。
status-ai-many-used-tip = { $apps } がつながっています。最後に使ったのは { $app }、{ $when } です。
# What goes between names in a list, and the last two
status-ai-list = 、
status-ai-and = { $a } と { $b }
status-ai-failed = AI をつなげません
status-ai-failed-tip = 連筆がもう 1 つ開いていないか確かめてください。押すと「AI のつなぎ方」を開きます。
status-pending = 承認待ち { $count } 件
outline-title = 見出しの一覧
outline-empty-heading = （空の見出し）
outline-none = 見出しを付けると、ここに並びます
ai-log-title = AI の操作の記録
ai-permission-changed = AI の権限: { $policy }
word-count-result = 字数 { $all }（空白を除くと { $no_space }）、段落 { $paragraphs }
ime-tsf = 日本語入力: TSF
ime-tsf-failed = 日本語入力: TSF を使えない（{ $error }）
ime-none = 日本語入力: なし
ime-unsupported = 日本語入力: 未対応の OS

## Connecting AI

connect-title = AI のつなぎ方
connect-manual = ほかのアプリに手で設定する
connect-listening = 受け付けています: { $address }
connect-listen-failed = AI アプリからの接続を受けられません: { $error }
connect-pipe-note = この PC の中からだけつなげます。ほかの PC からはつなげません。
connect-json-intro = アプリの MCP の設定に、次を足します。
connect-json-name = アプリに足す設定（JSON）
connect-copy-json = 設定をコピー
connect-port = ポート
connect-http-enable = URL での接続も受ける（HTTP）
connect-http-note = 127.0.0.1 だけで待ち受け、トークンを持つ要求だけを受けます。ブラウザからの要求は断ります。トークンは Windows の資格情報マネージャーに置きます。
connect-http-intro = URL とトークンをアプリの設定に足します。トークンは人に見せないでください。
connect-copy-http = HTTP の設定をコピー
connect-regenerate-token = トークンを作り直す
    .tip = トークンが漏れたと思ったときに。前のトークンを使うアプリは、設定を替えるまでつなげなくなります
connect-regenerate-failed = トークンを作り直せません: { $error }

## AI proposals

policy-read-only = 読み取りのみ
policy-approval = 承認制
policy-auto = 自動承認
connect-token-failed = トークンを用意できません: { $error }
# Puts text in brackets (full-width brackets in Japanese)
in-parens = （{ $text }）
ai-proposal = AI の提案
panel-policy-read-only = AI は読むだけです。変更の提案は断ります。
panel-policy-approval = AI の変更は、承認するまで本文に入りません。
panel-policy-auto = AI の変更はすぐ本文に入ります（Ctrl+Z で戻せます）。
panel-empty = まだ提案はありません。AI アプリから書き換えの提案が届くと、ここに出ます。
panel-reject-reason = 却下の理由
    .hint = 任意。AI に伝わります
panel-accept-all-but-delete = 削除以外をすべて承認
panel-reject-all = すべて却下
panel-reason = 理由: { $reason }
panel-jump = 本文のこの場所へ移る
panel-amended = 人が直してから承認
panel-amend-text = 直す文
panel-accept-amended = 直した文で承認
panel-cancel-amend = 直すのをやめる
panel-amend = 直す
    .tip = 提案の文を直してから承認する
panel-compare = 並べて見る
    .tip = 大きな書き換えを左右に並べて見比べる
panel-revert = この提案で入れた変更を戻す
panel-accept-proposal = この提案をすべて承認
accept = 承認
reject = 却下
compare-title = 書き換えを並べて見る
compare-current = いまの本文
compare-by = { $app } の提案
compare-by-reason = { $app } の提案。理由: { $reason }
compare-note = 承認した変更は Ctrl+Z で戻せます
ai-log-empty = まだ AI の操作はありません。
seconds-ago = { $count } 秒前
minutes-ago = { $count } 分前
state-pending = 承認待ち
state-accepted = 承認済み
state-rejected = 却下
state-stale = 古くなった
    .edit = 古くなった（対象が人の手で変わった）
state-partial = 一部承認
state-reverted = 戻した
# Result column of the activity log (made from the kind of result, not from the English text returned to the
# AI)
log-documents = { $count } 件
log-outline = { $count } ブロック
log-read = { $count } 字
log-read-more = { $count } 字（続きあり）
log-search = { $count } 件見つかった
log-search-capped = { $count } 件見つかった（上限で打ち切り）
log-layout = 体裁の情報
log-proposed-pending = 提案 1 件を承認待ちに入れた
log-proposed-applied = 提案 1 件を本文に入れた
log-proposed-confirm = 提案 1 件を確認待ちに入れた（削除が大きいため）
log-failed-not-open = その文書は開いていない
log-failed-no-block = 対象の段落がない
log-failed-no-proposal = その提案はない
log-failed-bad-request = 頼み方が正しくない
log-failed-refused = 断った（読むだけの設定、保護されたブロック、読んだ後の変更など）
# Shown when the pointer is over a failed row. $text is the English text returned to the AI
log-sent-to-ai = AI に返した文: { $text }
edit-replace = 置き換え
edit-insert = 挿入
edit-delete = 削除
edit-title = 題名
kind-change = { $from }を{ $to }にする
block-paragraph = 段落
block-heading = 見出し{ $level }
block-bullet = 箇条書き
block-numbered = 番号付き
block-cell = 表のセル

## File

file-filter-epub = EPUB（連筆の文書）
file-filter-pdf = PDF
file-filter-docx = Word 文書（docx）
file-filter-md = Markdown
# "File type" in the save dialog
file-type-both = EPUB（2 版同梱: 筆者レイアウトとリフロー）
file-type-reflow = EPUB（リフロー版だけ）
file-opened = 開きました: { $path }
file-opened-skipped = （連筆がまだ扱えないため、出していないもの: { $elements }）
file-opened-settings-lost = （この文書の設定の一部を読めなかったので、読めなかったものは既定にしました）
file-opened-auto-refused = （この文書は自動承認で保存されていますが、この PC で選んだものではないため、承認制で開きました）
autosave-failed = 自動保存できませんでした。ディスクの空きを確かめてください。30 秒ごとに、もう一度試します
file-open-failed = 開けません: { $error }
file-saved = 保存しました: { $path }{ $pages }
file-saved-pages = （筆者レイアウト { $count } ページ）
file-saved-reflow-only = （リフロー版だけ）
file-exported = 書き出しました: { $path }
file-export-failed = 書き出せません: { $error }
file-export-onto-self = いまの文書の保存先には書き出せません。別の名前を付けてください
file-save-failed = 保存できません: { $error }
# Confirmation of unsaved changes and pending proposals
confirm-save-title = 「{ $title }」を保存しますか
confirm-unsaved = 保存していない変更があります。
confirm-proposals-not-saved = 承認待ちの AI の提案 { $count } 件は、保存しても残りません。
confirm-pending-proposals = 承認待ちの提案が { $count } 件あります
confirm-save-new = 保存して新しく作る
confirm-save-open = 保存して開く
confirm-save-close = 保存して閉じる
confirm-dont-save-new = 保存せずに新しく作る
confirm-dont-save-open = 保存せずに開く
confirm-dont-save-close = 保存せずに閉じる
confirm-lose-new = 提案を消して新しく作る
confirm-lose-open = 提案を消して開く
confirm-lose-close = 提案を消して閉じる
confirm-lost-new = 新しく作ると、承認していない AI の提案は消えます。
confirm-lost-open = ほかのファイルを開くと、承認していない AI の提案は消えます。
confirm-lost-close = 閉じると、承認していない AI の提案は消えます。
confirm-cancel = やめる

## Recovery from autosave

recover-title = 保存しないまま終わった文書があります
recover-intro = 自動保存した内容から復元できます。
recover-autosaved = { $when }に自動保存
recover-discard-warning = 捨てると元に戻せません。
recover-keep = 残す
recover-later = あとで決める
recover-later-note = 次に起動したとき、もう一度お知らせします
recover-done-rest = 復元しました: { $title }（保存すると残ります）。ほかの { $count } 件は、次に起動したときにお知らせします
recover-unsaved-document = まだ保存していなかった文書
recover-restore = 復元する
recover-discard = 捨てる
recover-save-first = いまの文書を保存してから復元してください
recover-missing = ありません
recover-done = 復元しました: { $name }（保存すると残ります）
recover-done-not-copied = 復元しました: { $name }。写しを書けなかったので、元の自動保存も残してあります。早めに保存してください
recover-failed = 復元できません: { $error }
within-a-minute = 1 分以内
hours-ago = { $count } 時間前
days-ago = { $count } 日前

## Startup

ui-font-missing = 日本語の UI フォントが見つからない
log-write-failed = 記録を書けない: { $error }

## Registration with clients

client-not-registered = まだつないでいません
client-registered = つないであります。{ $note }
client-elsewhere = 別の場所の連筆につないであります
client-extension = 拡張機能でつないであります
client-doubled = 拡張機能でもつないであるので、同じ道具が 2 つずつ並びます。「外す」を押すと、拡張機能だけになります
client-unreadable = 設定を読めません（{ $error }）
client-no-command = command がない
client-config-not-object = 設定ファイルの形が違います（JSON のオブジェクトではない）
client-config-bad-servers = { $key } の形が違います
client-not-found = { $client } が見つかりません
client-old-removed = 前のつなぎ方を外したあと、新しくつなげませんでした。いまはつながっていません（{ $error }）。もう一度「つなぐ」を押してください
client-run-failed = { $client } を動かせません: { $error }
client-disconnected = 外しました。{ $client } を開き直すと反映されます
client-change-failed = 設定を変えられませんでした: { $error }
client-others = この PC に見つからないもの: { $clients }
client-definition-bad = AI アプリの定義ファイル { $file } を読めません: { $error }
client-backup-failed = 控えを作れません: { $error }
client-relay-missing = AI アプリとの間をつなぐ lenpitsu-mcp.exe が見つかりません。連筆を入れ直してください。
client-intro = お使いの AI アプリを選ぶと、必要な設定を連筆が書き足します。
client-connect = つなぐ
client-reconnect = こちらにつなぎ直す
client-disconnect = 外す
# Name for screen readers. $action is the text of the button
client-button-name = { $client }: { $action }
client-none = 連筆とつなげる AI アプリが、この PC に見つかりません。
client-changing = 設定を変えています…
# Instructions for installing the extension. $client is the name of the app
client-extension-off = 拡張機能は入っていますが、オフになっています。{ $client } の設定の「拡張機能」でオンにしてください。
client-extension-install = 拡張機能で入れる
client-extension-switch = 拡張機能に替える
client-extension-reinstall = 入れ直す、外す
client-extension-optional = 「つなぐ」を使うなら、拡張機能は要りません。
client-extension-find = フォルダーを開いて、このファイルを見つけます。
client-extension-drag = { $client } を開き、ファイルを窓の中へドラッグします。
client-extension-confirm = 確認の画面が出たら、内容を見て入れます。
client-extension-after = 入ると、この行が「拡張機能でつないであります」に変わります。
client-extension-disconnect-first = 先に「外す」を押してください。両方あると、同じ道具が 2 つずつ並びます。
client-extension-remove = { $client } の設定の「拡張機能」で、Lenpitsu を削除します。外すだけなら、ここで終わりです。
client-extension-quit = { $client } を終了します（通知領域のアイコンからも）。
client-extension-drag-again = { $client } を開き、このファイルを窓の中へドラッグします。
client-extension-missing = 拡張機能のファイル（{ $file }）が見つかりません。連筆の zip を展開し直すか、「つなぐ」を使ってください。
client-open-folder = フォルダーを開く
client-folder-failed = フォルダーを開けませんでした: { $error }

## Editing canvas

# Name of the text box told to screen readers
canvas-name = 本文
suggest-delete-paragraph = この段落を消す提案です
suggest-accept-tip = この提案を本文に入れる
suggest-reject-tip = この提案を入れない

## Display language

cmd-view-language = 画面の言語
    .tip = 画面の言語を選びます（日本語、English、言語ファイルを置いた言語）
    .aliases = 言語|Language|表示言語|言語の設定
group-view-language = 言語
language-title = 画面の言語
language-follow-system = Windows に合わせる
language-system-now = いまは{ $name }
language-intro = メニューやボタンに使う言語を選びます。文書の言語は変わりません。
language-from-user = 追加した言語ファイル
language-add = 言語を増やす
language-files-note = 言語ファイル（.ftl）を言語ごとのフォルダに入れると、上の一覧に加わります。
language-open-folder = 言語フォルダを開く
language-folder-failed = 言語フォルダを開けません: { $error }
language-save-failed = 設定を保存できません（言語は替えました）: { $error }
language-file-problems = 置いた言語ファイルに問題があります:
# $count is the number of errors. The broken parts are skipped and the other lines are used
language-file-syntax = { $path }: 書き方の誤りが { $count } か所あります（その部分は使いません）
language-file-unreadable = { $problem }

## Saving and opening (lower layer)
export-xhtml-unreadable = XHTML を読めません: { $error }
export-not-epub = EPUB として開けません: { $error }
export-package-unreadable = パッケージ文書を読めません: { $error }
export-no-rendition = レンディションがありません
export-file-unreadable = { $path } を読めません: { $error }
export-no-font = この PC に使えるフォントが 1 つもありません
# Names of the two versions written in the EPUB (a reader may show them when choosing a version)
rendition-layout = 筆者レイアウト
rendition-reflow = リフロー

## Connecting AI (listening failed)
connect-pipe-in-use = 同じ名前のパイプが既にあります（連筆が 2 つ起動しているかもしれません）
connect-port-in-use = ポート { $port } はほかのプログラムが使っています

## Document format settings

cmd-layout-document_format = 文書フォーマット
    .tip = この文書の保存の形（2 版同梱／リフロー版だけ）と、文書の言語を決めます
    .aliases = 文書フォーマット設定|リフロー|リフロー版だけで保存|固定レイアウト|保存の形式|文書の言語|校正言語の設定|reflow
doc-settings-title = 文書の設定
doc-settings-layout = 組み方
doc-settings-page = 用紙と余白
doc-settings-form = 保存の形と言語
doc-settings-meta = 題名と作者
doc-settings-apply = 決定
doc-settings-cancel = やめる
doc-settings-note = 次に保存したときファイルに入ります
doc-settings-saved-form = 保存の形
doc-settings-fixed = 固定
    .note = ページの体裁を保つ。リフロー版も一緒に入る
doc-settings-reflow = リフロー
    .note = 読む画面に合わせて文字が流れる。ページの体裁は入らない
doc-settings-language = 文書の言語
doc-settings-language-note = 電子書籍リーダーの読み上げと字形の選び方に使われます。画面の言語は変わりません。
doc-settings-other-language = ほかの言語を指定…
doc-settings-language-tag = 言語タグ
doc-settings-bad-tag = 言語タグとして読めません（例: fr、pt-BR）
doc-settings-doc-title = 題名
    .note = 空のときは、ファイル名が題名になります。
doc-settings-author = 作者
    .note = 書き出した EPUB、docx、PDF にも入ります。空のままでもかまいません。
dialog-close = 閉じる

## Paper and margins

page-paper = 用紙
page-paper-item = { $name }（{ $width } × { $height } mm）
page-paper-custom = 自由な大きさ
page-portrait = 縦長
page-landscape = 横長
page-margins = 余白
page-all-sides = まわり
page-top = 上
page-bottom = 下
page-left = 左
page-right = 右
page-capacity = 1 行 { $chars } 字 × { $lines } 行
page-paper-size = 用紙の大きさ
page-size = { $name } { $side }　{ $width } × { $height } mm
page-text = 本文の文字
page-text-size = 大きさ
page-text-pitch = 行送り
page-reset = 既定に戻す
page-now-landscape = 用紙を横長にしました
page-now-portrait = 用紙を縦長にしました
page-now-yokogaki = 横書きにしました。「原稿用紙で縦書き」で、前のマス目に戻せます

## Layout
layout-direction = 組み方向
layout-horizontal = 横書き
layout-manuscript = 原稿用紙（縦書き）
grid-title = マス目
grid-preset = { $count } 字詰め（{ $chars } 字 × { $lines } 行）
grid-custom = 自由な字数
grid-chars = 1 行
    .unit = 字
grid-lines = 1 枚
    .unit = 行
grid-size = 文字の大きさ
grid-fit = 用紙いっぱいに合わせる
grid-ruled = 線を出す
grid-edges = 行の頭と終わり
grid-hang = 「、」「。」を行の外に出す
grid-strict = 「っ」「ー」も行の頭に置かない
grid-too-large = この用紙に入る大きさは { $max } pt までです。
grid-too-small = 文字が小さすぎます。用紙を大きくするか、字数か行数を減らしてください。
genko-lost-tables = 表 { $count } 個は中の文字だけ
genko-lost-math = 数式 { $count } 個は式の文字
genko-lost-pictures = 画像 { $count } 枚は説明の文
genko-lost-two = { $a }、{ $b }
genko-lost-three = { $a }、{ $b }、{ $c }
# English uses $count to choose between "it" and "them"
genko-lost = { $list }で出ます。文書からは消えず、横書きに戻すと元どおりです。

## Settings window

settings-title = 設定
# Separator for listing names
list-separator = { "、" }
connect-http-heading = URL でつなぐアプリ
ai-log-intro = AI アプリが連筆にしたことを、新しい順に並べています。
ai-log-capped = 新しいほうから { $count } 件を出しています。
log-head-time = 時刻
log-head-app = AI アプリ
log-head-action = したこと
log-head-result = 結果
log-did-documents = 開いている文書を見た
log-did-outline = 見出しの一覧を見た
log-did-read = 本文を読んだ
log-did-search = 本文を探した
log-did-layout = ページの体裁を見た
log-did-propose = 書き換えを提案した
log-did-title = 題名を提案した
log-did-status = 提案の状態を見た

# Panel widths, and confirmation before overwriting
panel-width-save-failed = 一覧の幅を設定に残せませんでした: { $error }
outline-edge = 見出しの一覧の幅
right-panel-edge = 右の一覧の幅
overwrite-title = 上書き保存すると、消えるものがあります
overwrite-body = 「{ $file }」には、連筆がまだ扱えないものが入っています。上書き保存すると、次のものがファイルから消えます。
overwrite-changed-title = このファイルは、開いたあとにほかで変わっています
overwrite-changed-body = 「{ $file }」は、連筆で開くか保存したあとに、ほかのアプリや別の PC などで変わりました。上書き保存すると、その変更は消えます。
overwrite-hint = 別の名前で保存すると、元のファイルはそのまま残ります。
overwrite-other-name = 別の名前で保存
overwrite-anyway = 上書き保存する
loss-image = 画像・図
loss-math = 数式
loss-aside = 注・囲み
loss-rule = 区切りの線
loss-text = 段落の外に置かれた文字
loss-format = 改行や引用などの書式（文字は残ります）
loss-style = 見た目の指定（CSS）と入っているフォント
loss-media = 本文の外の画像・音声・動画（表紙など）
loss-metadata = 出版社や日付などの情報
loss-vertical = 縦書き（横書きになります）
loss-chapters = 文章ではない章
loss-links = 文書の中へのリンク

# Tables

table-size = { $cols } 列 × { $rows } 行
table-cols = 列
table-rows = 行
table-insert = 入れる
table-paste-hint = Excel や CSV の表は、本文にそのまま貼り付けられます。
table-header-row = 1 行目を見出しにする
table-rows-cols = 行と列
table-paste-as-text = 文字として貼り直す
table-row-above = 上に行を足す
table-row-below = 下に行を足す
table-col-left = 左に列を足す
table-col-right = 右に列を足す
table-delete-row = この行を消す
table-delete-col = この列を消す
table-delete = 表を消す
table-paste-too-big = 表が大きすぎるので、文字として貼り付けました
table-paste-broken = 表として読めなかったので、文字として貼り付けました
copy-text-only = 表の一部を選んでいるので、文字だけを写しました（書式、ふりがな、画像は写りません）。表の全体を選ぶと、そのまま写せます
table-not-in-genko = 表は横書きの文書で使えます。原稿用紙には入れられません。

# Math

math-insert-title = 数式を入れる
math-edit-title = 数式を直す
math-result = できあがり
math-own-line = 独立した行に置く
math-in-text = 文の中に置く
math-source = 式
math-simple = やさしい書き方
math-empty = 入力すると、ここに形が出ます
math-hint = 例: a/b
math-hint-latex = 例: \frac{"{"}a{"}"}{"{"}b{"}"}
math-ok = 決定
math-ctrl-enter = Ctrl+Enter でも決定できます
math-no-font = 数式用のフォント（{ $font }）が見つかりません。数式は入れられますが、本文では式の文字のまま表示されます。
math-latex-only = やさしい書き方では表せない部分があるので、LaTeX で直します。
math-letters = 「{ $word }」は 1 字ずつの変数として読みました。言葉にするときは "{ $word }" と書きます
math-not-in-genko = 数式は横書きの文書で使えます。原稿用紙には入れられません。
math-failed = 数式を入れられませんでした: { $error }
math-symbol-tip = { $name }　{ $how }
math-eg-frac = 分数
math-eg-sup = 上付き
math-eg-sub = 下付き
math-eg-sqrt = 平方根
math-group-common = よく使う
math-group-greek = ギリシャ文字
math-group-relations = 関係と演算
math-group-arrows = 矢印
math-group-brackets = かっこと行列
math-err-command = 「{ $name }」という命令はありません
math-err-command-name = 「\」の後ろに命令の名前を書いてください
math-err-needs = ここに「{ $what }」を足してください
math-err-unclosed = 「{ $open }」が閉じていません。「{ $close }」を足してください
math-err-extra = 「{ $close }」が余っています。消すか、対応するかっこを前に足してください
math-err-argument = 中身がありません。後ろに書いてください
math-err-denominator = 分母がありません。「/」の後ろに書いてください
math-err-base = 「{ $what }」の前に何もありません
math-err-script = 「{ $what }」の後ろに、付ける文字を書いてください
math-err-double = 上付きか下付きが 2 つ続いています。かっこで囲んでください
math-err-delimiter = ここにはかっこの記号を書いてください
math-err-matrix = 「&」と「\\」は行列の中でだけ使えます
math-err-deep = かっこなどの重なりが深すぎます
math-err-unexpected = この記号は、ここには書けません
math-sym-frac = 分数
math-sym-sup = 上付き
math-sym-sub = 下付き
math-sym-sqrt = 平方根
math-sym-root = n 乗根
math-sym-sum = 総和
math-sym-prod = 総乗
math-sym-int = 積分
math-sym-lim = 極限
math-sym-paren = かっこ
math-sym-matrix = 行列
math-sym-cases = 場合分け
math-sym-pm = プラスマイナス
math-sym-times = かける
math-sym-leq = 以下
math-sym-geq = 以上
math-sym-neq = 等しくない
math-sym-infty = 無限大
math-sym-alpha = アルファ
math-sym-beta = ベータ
math-sym-gamma = ガンマ
math-sym-delta = デルタ
math-sym-epsilon = イプシロン
math-sym-zeta = ゼータ
math-sym-eta = イータ
math-sym-theta = シータ
math-sym-iota = イオタ
math-sym-kappa = カッパ
math-sym-lambda = ラムダ
math-sym-mu = ミュー
math-sym-nu = ニュー
math-sym-xi = クサイ
math-sym-pi = パイ
math-sym-rho = ロー
math-sym-sigma = シグマ
math-sym-tau = タウ
math-sym-upsilon = ウプシロン
math-sym-phi = ファイ
math-sym-chi = カイ
math-sym-psi = プサイ
math-sym-omega = オメガ
math-sym-big-gamma = 大文字のガンマ
math-sym-big-delta = 大文字のデルタ
math-sym-big-theta = 大文字のシータ
math-sym-big-lambda = 大文字のラムダ
math-sym-big-xi = 大文字のクサイ
math-sym-big-pi = 大文字のパイ
math-sym-big-sigma = 大文字のシグマ
math-sym-big-upsilon = 大文字のウプシロン
math-sym-big-phi = 大文字のファイ
math-sym-big-psi = 大文字のプサイ
math-sym-big-omega = 大文字のオメガ
math-sym-approx = ほぼ等しい
math-sym-equiv = 合同・恒等
math-sym-sim = 相似
math-sym-propto = 比例
math-sym-in = 属する
math-sym-notin = 属さない
math-sym-subset = 部分集合
math-sym-subseteq = 部分集合（等しい場合も含む）
math-sym-cup = 和集合
math-sym-cap = 共通部分
math-sym-forall = すべての
math-sym-exists = 存在する
math-sym-therefore = ゆえに
math-sym-because = なぜならば
math-sym-div = わる
math-sym-cdot = 中点のかける
math-sym-partial = 偏微分
math-sym-nabla = ナブラ
math-sym-to = 右矢印
math-sym-leftarrow = 左矢印
math-sym-leftrightarrow = 左右の矢印
math-sym-implies = ならば
math-sym-implied = 逆向きのならば
math-sym-iff = 同値
math-sym-uparrow = 上矢印
math-sym-downarrow = 下矢印
math-sym-mapsto = 写像の矢印
math-sym-bracket = 角かっこ
math-sym-brace = 波かっこ
math-sym-abs = 絶対値
math-sym-norm = ノルム
math-sym-floor = 切り捨て
math-sym-ceil = 切り上げ
math-sym-angle = 山かっこ
math-sym-pmatrix = 丸かっこの行列
math-sym-vector = 縦のベクトル

# Fonts

font-role-body = 本文
font-role-heading = 見出し
font-role-math = 数式
font-mixed = 複数のフォント
font-missing-tip = { $name } はこの PC にありません。{ $used } で表示しています。文書の指定はそのまま残ります
font-math-tip = 数式のフォントは「使っているフォント」で変えられます
font-search = フォントを探す
font-follow-body = 本文に合わせる
font-follow-heading = 見出しに合わせる
font-section-used = この文書で使っているフォント
font-section-added = 足したフォント
font-section-pc = この PC のフォント
font-latin-only = 英数字だけ
font-none-found = 見つかりません
font-add = フォントを足す…
font-auto = おまかせ
font-with-name = { $choice }（{ $font }）
font-no-chinese = 中国語の字がない
find-title = 探す
find-word = 探す言葉
find-count = { $count } か所のうち { $at } 番目
find-none = 見つかりません
find-back-to-start = 初めに戻りました
find-moved-to-end = 終わりに移りました
find-options = 探し方
find-case = 大文字と小文字を区別する
find-width = 全角と半角を区別する
find-reading = ふりがなの読みも探す
find-turn-off = 「{ $option }」を外すと、{ $count } か所見つかります。
find-prev = 前の場所へ
find-next = 次の場所へ
find-list = 見つかった場所
find-with = 置き換える言葉
find-replace = 置き換える
find-replace-all = すべて置き換える
find-delete = 消す
find-delete-all = すべて消す
find-start = 初め
find-table = 表
find-suggestion = 提案あり
find-suggestion-warn = この段落には承認待ちの提案があります。置き換えると、その提案は使えなくなります。
find-replaced = { $count } か所を置き換えました。Ctrl+Z で戻せます
find-replaced-left = { $count } か所を置き換えました。提案がある { $left } か所は残しました。Ctrl+Z で戻せます
find-replaced-ruby = { $count } か所を置き換え、合わなくなったふりがな { $ruby } つを外しました。Ctrl+Z で戻せます
find-replaced-left-ruby = { $count } か所を置き換えました。提案がある { $left } か所は残しました。合わなくなったふりがな { $ruby } つを外しました。Ctrl+Z で戻せます
find-refused = 前後の字とつながってしまうので、ここには入れられません

font-panel-title = 使っているフォント
font-use-body = 本文 全体
font-use-heading = 見出し { $count } か所
font-use-text = 文字 { $count } か所
font-use-math = 数式 { $count } か所
font-replace = 置き換える…
font-replace-with = 置き換えるフォント
font-replace-count = { $count } か所を置き換える
font-replace-all = 置き換える
font-place-prev = 前の場所へ
font-place-next = 次の場所へ
font-place = { $count } か所のうち { $at } 番目
font-missing-here = この PC にないので、{ $used }で表示しています
font-replaced = { $count } か所を { $font } に置き換えました。Ctrl+Z で戻せます
font-replaced-body = 本文のフォントを { $font } に変えました。Ctrl+Z で戻せます
font-replaced-body-and = 本文と、ほかの { $count } か所を { $font } に置き換えました。Ctrl+Z で戻せます
font-notice = 「{ $font }」がこの PC にないので、{ $used }で表示しています。文書の指定は変えていません。
font-notice-open = 使っているフォント…
font-none-mincho = この PC に日本語の明朝のフォントがないので、本文を{ $used }で表示しています。保存も印刷もできます。
font-none-japanese = この PC に日本語のフォントがないので、ページや PDF に日本語の字が出ません。文書はそのまま保存できます。
doc-settings-fonts = フォント
doc-fonts-intro = この文書の基本のフォントを選びます。
doc-fonts-body = 本文
doc-fonts-heading = 見出し
font-none-song = この PC に中国語の宋体のフォントがないので、本文を{ $used }で表示しています。保存も印刷もできます。
font-none-chinese = この PC に中国語のフォントがないので、ページや PDF に中国語の字が出ません。文書はそのまま保存できます。
doc-fonts-sample = フォントの見本
doc-fonts-sample-heading = 春の図書室
doc-fonts-sample-1 = 窓ぎわの席で、読みかけの本を開いた。
doc-fonts-sample-2 = 雨の音が遠くなる。2026 年 4 月
font-get-title = フォントを足す
font-get-google = Google Fonts から入手する
font-get-free = 無料で使えます
font-get-note = 入手するときだけ通信します。文書の中身は送りません
font-get = 入手する
font-get-stop = 止める
font-get-noto = Noto の公式の配布元から入手する
font-get-again = もう一度
font-get-progress = { $done } / { $total } MB
font-got = 入手済み
font-on-pc = この PC にあります
font-remove = 消す
font-removed = { $font } を連筆から消しました
font-own = 持っているフォントを使う
    .note = Windows に入れたフォントは、そのまま一覧に出ます。入れていないものはファイルから足せます。
font-add-file = ファイルから足す…
file-filter-font = フォント
font-get-done = { $font } を使えるようになりました
font-get-failed = { $font } を入手できませんでした。{ $reason }
font-add-failed = 「{ $file }」を足せませんでした。{ $reason }
font-get-network = インターネットのつながりを確かめてください
font-get-status = 配布元から受け取れませんでした（{ $status }）。時間をおいて、もう一度試してください
font-get-mismatch = 受け取ったファイルが正しくなかったので、捨てました
font-get-not-a-font = フォントのファイルとして読めません
font-get-disk = PC に書き込めませんでした: { $error }
font-kind-size = { $kind }　{ $size } MB
font-kind-mincho = 明朝
font-kind-gothic = ゴシック
font-kind-maru-gothic = 丸ゴシック
font-kind-ud-mincho = UD 明朝
font-kind-ud-gothic = UD ゴシック

# Choose fonts to embed
font-embed-title = 同梱するフォントを選ぶ
font-embed-open = 同梱するフォントを選ぶ…
font-embed-intro = この文書で使っているフォントです。EPUB に入れるものを選びます。
font-embed-all = 入れられるものをすべて選ぶ
font-embed-count = { $count } 種類を同梱します
font-embed-none = 同梱しません
font-embed-done = { $count } 種類のフォントを同梱します。次に保存したときファイルに入ります
font-embed-done-none = フォントを同梱しません
font-embed-section = フォントの同梱
font-embed-off = 同梱していません
font-embed-on = { $fonts }
font-embed-why = 同梱すると、読む人の端末に同じフォントがなくても同じ字の形で読めます。
font-embed-replaced = { $from } → { $to }
font-embed-undo = 取り消す
font-embed-part = 使った字だけを入れます
font-embed-part-replace = 「決定」を押すと置き換えて、使った字だけを入れます
font-embed-whole = フォントを丸ごと入れます（{ $size } MB）
font-embed-whole-replace = 「決定」を押すと置き換えて、フォントを丸ごと入れます（{ $size } MB）
font-embed-check = ライセンスを確かめて分類を選ぶと、入れられます
font-embed-not-editable = 編集できる文書には入れられません（作った会社の設定）
font-embed-restricted = 文書に入れることが禁じられています（作った会社の設定）
font-embed-get = Google Fonts から入手…
font-embed-get-hint = この PC の版は入れられません。Google Fonts の版なら入れられます
font-embed-missing = この PC にないので、入れられません
font-embed-carried = 開いたファイルに入っていたものを、そのまま残します
font-license = ライセンス
font-license-none = フォントにライセンスの文が書かれていません
font-class = 分類
font-class-free = フリー
font-class-system = システム
font-class-commercial = 商用
font-class-unknown = 要確認
font-class-hint = 配ってよいと確かめたら、フリーか商用を選びます
font-class-save-failed = フォントの分類を設定に残せませんでした: { $error }
file-exported-fonts = { $fonts } は PDF に入れることが禁じられているので、別のフォントで書き出しました

# The small furigana window. $text is the base characters
ruby-title = 「{ $text }」のふりがな
ruby-edit-title = 「{ $text }」のふりがなを直す
ruby-whole = ひとまとまりに付ける
ruby-each = 1 字ずつ付ける
# Name for screen readers
ruby-field = 「{ $text }」の読み
ruby-ok = 決定
ruby-remove = ふりがなを消す
ruby-select-text = ふりがなを付ける文字を選んでください。
ruby-select-shorter = 1 つの段落の中で、20 字までを選んでください。

# Pictures
picture-files = 画像
picture-width = 幅
picture-small = 小
picture-medium = 中
picture-large = 大
picture-full = 幅いっぱい
picture-describe = 説明を書く
picture-edit-description = 説明を直す
picture-replace = 差し替える…
picture-delete = 消す
# Size shown while dragging
picture-size = 幅 { $percent } %
picture-coarse = この幅で印刷すると、粗く見えます
picture-title = 画像の説明
picture-note = 見えない人には、この文が読み上げられます。何が写っているかを短く書いてください。
picture-decorative = 飾りの画像なので、説明は要らない
picture-ok = 決定
picture-cancel = やめる
picture-drop-here = 線の所に入れる
picture-unshown = この画像は表示できません
picture-unshown-kept = 消さなければ、保存しても残ります。
picture-unsupported = { $file } は入れられません。JPEG か PNG に直してから入れてください。
picture-broken = { $file } は壊れているため、入れられませんでした。
picture-too-big = { $file } は大きすぎます（1 億点まで）。小さくしてから入れてください。
picture-some-failed = { $total } 枚のうち { $failed } 枚は入れられませんでした: { $files }
picture-not-in-genko = 画像は横書きの文書で使えます。原稿用紙には入れられません。
picture-not-in-table = 表の中には、画像を入れられません。
# Name for screen readers
picture-spoken = 画像: { $alt }
picture-spoken-none = 画像（説明なし）
file-exported-pictures = 表示できない画像 { $count } 枚は、枠だけを書き出しました

# See as pages
page-view-back = 書く画面に戻る
page-view-paper = { $name } { $side ->
    [portrait] 縦
   *[landscape] 横
}
page-view-of = / { $count } ページ
page-view-one = 1 ページ
page-view-two = 見開き
page-view-fit = 幅に合わせる
page-view-whole = 全体を見る
page-view-prev = 前のページ
page-view-next = 次のページ
page-view-go = ページ番号（Ctrl+G）
page-view-page = { $page } ページ目
page-view-read-only = ここでは書けません。直したい所をダブルクリックしてください。
page-view-holes = 表示できない画像が { $count } 枚あります（{ $count ->
    [1] { $page } ページ
   *[other] 最初は { $page } ページ
}）。
page-view-holes-go = そのページへ
page-view-making = ページを作っています（{ $count } ページまで）
page-view-waiting = 承認待ちの提案 { $count } 件は、このページに入っていません。
page-view-waiting-go = 提案を見る
page-view-reflow = ここに出るのは、印刷と PDF の見え方です。
page-view-reflow-go = 文書の設定
page-view-as-text = 表、数式、画像の { $count } か所は、文字で出ています。
page-view-as-text-go = 最初の場所へ
page-view-failed = ページを作れませんでした。
page-view-save-failed = ページの見方を設定に残せない: { $error }
# Shown when hovering over the button of a command that is not made yet
not-yet = この版ではまだ使えません。
only-in-writing = 書く画面で使えます。
only-in-genko = 原稿用紙の文書で使えます。
# Reasons why "Sideways in vertical" cannot be pressed
tcy-select = 2 字か 3 字を選ぶと使えます。
tcy-in-ruby = ふりがなの付いた字は、全部を選ぶと使えます。

# Printing
print-title = 印刷
print-range = 刷るページ
print-all = { $count ->
    [0] すべて
   *[other] すべて（{ $count } ページ）
}
print-current = { $page ->
    [0] いまのページ
   *[other] いまのページ（{ $page } ページ目）
}
print-choose = 選ぶ
print-choose-hint = 例: 1-3, 5
print-choose-name = 刷るページの番号
print-choose-bad = 1 から { $count } までのページを、1-3, 5 のように書いてください。
print-paper = 紙
print-paper-name = 刷る紙の大きさ
print-same = 文書と同じ（{ $paper }）
print-actual-note = もとの大きさで刷ります。
print-two = 2 ページを 1 枚に並べる
print-two-note = { $paper }に、もとの大きさで 2 つ並ぶ
print-larger = 紙に合わせて大きくする
print-smaller = 縮めて 1 枚に収める
print-percent = { $percent } %
print-centre = もとの大きさのまま、中央に置く
print-too-big = 紙からはみ出すので選べません
print-waiting = 承認待ちの提案 { $count } 件は、刷るページに入りません。
print-next-note = 部数、両面、色は、次の画面で選びます。
print-go = プリンターを選ぶ…
print-cancel = やめる
print-sheet-of = { $sheet } / { $count } 枚
print-prev = 前の紙
print-next = 次の紙
print-sent = 印刷に送りました（{ $count } ページ）
print-stopped = 印刷を止めました
print-no-printer = 使えるプリンターが見つかりません。Windows の設定でプリンターを足すか、PDF に書き出してください。
print-pdf = PDF に書き出す…
print-cut = このプリンターでは、紙の端の { $mm } mm が刷れません。文字の一部が切れます。
print-cut-smaller = 縮めて刷る
print-cut-anyway = このまま刷る
print-sending = プリンターに送っています（{ $done } / { $count } ページ）
print-stop = 止める
print-failed = プリンターに送れませんでした。
print-back = 戻る
print-save-failed = 印刷の紙を設定に残せない: { $error }
