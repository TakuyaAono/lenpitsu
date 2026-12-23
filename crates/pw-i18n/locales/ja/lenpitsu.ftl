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
    .tip = ここでページを改めます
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
group-home-font = 文字の飾り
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
status-mode-yokogaki = 横書き（書く画面）
status-saved = 保存済み: { $file }
status-unsaved-changes = 未保存の変更あり: { $file }
status-never-saved = まだ保存していない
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
ai-status-listening = AI 待ち受け中
ai-status-failed = AI 待ち受けできない
ai-status-none = AI 未接続
ai-status-pending = 承認待ち { $count }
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
export-no-mincho = 本文に使う明朝のフォントが見つかりません
export-no-gothic = 見出しに使うゴシックのフォントが見つかりません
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
list-separator = 、
overwrite-title = 上書き保存すると、消えるものがあります
overwrite-body = 「{ $file }」には、連筆がまだ扱えないものが入っています。上書き保存すると、次のものがファイルから消えます。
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
table-not-in-genko = 表は横書きの文書で使えます。原稿用紙には入れられません。
