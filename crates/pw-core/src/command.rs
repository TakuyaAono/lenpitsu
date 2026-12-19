//! The list of commands.
//!
//! Buttons, shortcuts, context menus, command search and operations from MCP all execute the same command
//! through its [`CommandId`].
//!
//! The display names (`label`) are Renpitsu's own. The names used in Word are kept in `aliases`
//! so that command search finds them (tab names and arrangement follow Word;
//! command names are our own).

use std::fmt;

/// Command ID. A "tab.name" string such as `"home.bold"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CommandId(pub &'static str);

impl fmt::Display for CommandId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// Keys (only those used in shortcuts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// A letter (written in upper case).
    Letter(char),
    /// A digit.
    Digit(u8),
    Enter,
    Equals,
    /// A function key (1 to 12).
    F(u8),
}

/// A shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

impl Shortcut {
    pub const fn ctrl(key: Key) -> Self {
        Self {
            ctrl: true,
            shift: false,
            alt: false,
            key,
        }
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        match self.key {
            Key::Letter(c) => write!(f, "{c}"),
            Key::Digit(d) => write!(f, "{d}"),
            Key::Enter => f.write_str("Enter"),
            Key::Equals => f.write_str("="),
            Key::F(n) => write!(f, "F{n}"),
        }
    }
}

/// Description of a command.
#[derive(Clone, Copy, Debug)]
pub struct CommandInfo {
    pub id: CommandId,
    /// Display name (our own name).
    pub label: &'static str,
    /// Icon characters (1 or 2 characters drawn in a frame; our own design).
    pub icon: &'static str,
    /// Aliases for search (names used in Word, common wordings).
    pub aliases: &'static [&'static str],
    pub shortcut: Option<Shortcut>,
    /// Text shown when the mouse is over the button.
    pub tip: &'static str,
}

macro_rules! cmds {
    ($( $name:ident = $id:literal, $label:literal, $icon:literal, [$($alias:literal),*], $sc:expr, $tip:literal; )*) => {
        /// Constants of command IDs.
        pub mod ids {
            use super::CommandId;
            $( pub const $name: CommandId = CommandId($id); )*
        }
        /// All commands.
        pub const COMMANDS: &[CommandInfo] = &[
            $( CommandInfo { id: ids::$name, label: $label, icon: $icon, aliases: &[$($alias),*], shortcut: $sc, tip: $tip }, )*
        ];
    };
}

const fn c(k: char) -> Option<Shortcut> {
    Some(Shortcut::ctrl(Key::Letter(k)))
}

const fn ctrl_alt_digit(d: u8) -> Option<Shortcut> {
    Some(Shortcut {
        ctrl: true,
        shift: false,
        alt: true,
        key: Key::Digit(d),
    })
}

cmds! {
    // File
    NEW = "file.new", "新しく作る", "新", ["新規", "新規作成", "白紙の文書"], c('N'), "新しい文書を作ります";
    OPEN = "file.open", "ファイルを開く", "開", ["開く"], c('O'), "EPUB の文書を開きます";
    SAVE = "file.save", "保存する", "保", ["上書き保存", "保存"], c('S'), "文書を保存します";
    SAVE_AS = "file.save_as", "別の名前で保存", "別", ["名前を付けて保存"], None, "名前や場所を変えて保存します";
    EXPORT_PDF = "file.export_pdf", "PDF に書き出す", "P", ["PDF/XPS の作成", "エクスポート", "PDF"], None, "PDF を作ります";
    EXPORT_DOCX = "file.export_docx", "docx に書き出す", "W", ["エクスポート", "ファイルの種類の変更", "docx"], None, "docx を作ります";
    EXPORT_MD = "file.export_md", "Markdown に書き出す", "M", ["エクスポート", "Markdown"], None, "Markdown を作ります";
    EXPORT_EPUB_FIXED = "file.export_epub_fixed", "固定 EPUB に書き出す", "E", ["エクスポート", "固定レイアウト"], None, "筆者レイアウト版だけの EPUB を作ります";
    PRINT = "file.print", "印刷する", "印", ["印刷"], c('P'), "印刷します";

    // Home
    UNDO = "home.undo", "取り消す", "戻", ["元に戻す", "アンドゥ"], c('Z'), "直前の操作を取り消します";
    REDO = "home.redo", "やり直す", "進", ["やり直し", "繰り返し", "リドゥ"], c('Y'), "取り消した操作をやり直します";
    PASTE = "home.paste", "貼り付ける", "貼", ["貼り付け", "ペースト"], c('V'), "クリップボードの内容を入れます";
    CUT = "home.cut", "切り取る", "切", ["切り取り", "カット"], c('X'), "選んだ範囲を切り取ります";
    COPY = "home.copy", "写し取る", "写", ["コピー"], c('C'), "選んだ範囲をクリップボードに写します";
    BOLD = "home.bold", "太く", "B", ["太字", "ボールド"], c('B'), "文字を太くします";
    ITALIC = "home.italic", "斜めに", "I", ["斜体", "イタリック"], c('I'), "文字を斜めにします";
    UNDERLINE = "home.underline", "下線を引く", "U", ["下線", "アンダーライン"], c('U'), "文字に下線を引きます";
    STRIKE = "home.strike", "打ち消し線", "S", ["取り消し線"], None, "文字に打ち消し線を引きます";
    SUPERSCRIPT = "home.superscript", "上付き文字", "上", ["上付き"], None, "文字を小さく上に付けます";
    SUBSCRIPT = "home.subscript", "下付き文字", "下", ["下付き"], None, "文字を小さく下に付けます";
    BULLETS = "home.bullets", "記号の箇条書き", "・", ["箇条書き", "行頭文字"], None, "段落を記号付きの箇条書きにします";
    NUMBERING = "home.numbering", "番号の箇条書き", "1.", ["段落番号", "番号付け"], None, "段落を番号付きの箇条書きにします";
    INDENT_LESS = "home.indent_less", "字下げを減らす", "←", ["インデントを減らす"], None, "箇条書きの深さを一段浅くします";
    INDENT_MORE = "home.indent_more", "字下げを増やす", "→", ["インデントを増やす"], None, "箇条書きの深さを一段深くします";
    STYLE_BODY = "home.style_body", "本文", "本", ["標準", "標準スタイル"], None, "普通の段落にします";
    HEADING1 = "home.heading1", "大見出し", "大", ["見出し 1", "見出し1"], ctrl_alt_digit(1), "いちばん大きい見出しにします";
    HEADING2 = "home.heading2", "中見出し", "中", ["見出し 2", "見出し2"], ctrl_alt_digit(2), "二番目の大きさの見出しにします";
    HEADING3 = "home.heading3", "小見出し", "小", ["見出し 3", "見出し3"], ctrl_alt_digit(3), "三番目の大きさの見出しにします";
    FIND = "home.find", "探す", "探", ["検索", "ナビゲーション"], c('F'), "本文から文字を探します";
    REPLACE = "home.replace", "置き換える", "換", ["置換"], c('H'), "文字を探して置き換えます";
    SELECT_ALL = "home.select_all", "すべて選ぶ", "全", ["すべて選択", "全選択"], c('A'), "本文をすべて選びます";

    // Insert
    INSERT_TABLE = "insert.table", "表を入れる", "表", ["表", "表の挿入"], None, "表を入れます";
    INSERT_IMAGE = "insert.image", "画像を入れる", "画", ["画像", "図", "画像の挿入"], None, "画像を入れます";
    INSERT_MATH = "insert.math", "数式を入れる", "式", ["数式", "数式の挿入"], Some(Shortcut { ctrl: false, shift: true, alt: true, key: Key::Equals }), "LaTeX で数式を入れます";
    INSERT_FOOTNOTE = "insert.footnote", "脚注を付ける", "注", ["脚注の挿入", "脚注"], None, "脚注を付けます";
    INSERT_RUBY = "insert.ruby", "ふりがなを付ける", "ル", ["ルビ", "ふりがな"], None, "文字にふりがなを付けます";
    INSERT_TCY = "insert.tcy", "縦の中で横に並べる", "縦", ["縦中横"], None, "縦書きの中で数字などを横に並べます";
    PAGE_BREAK = "insert.page_break", "改ページ", "改", ["ページ区切り", "改ページの挿入"], Some(Shortcut { ctrl: true, shift: false, alt: false, key: Key::Enter }), "ここでページを改めます";
    INSERT_TOC = "insert.toc", "目次を作る", "目", ["目次"], None, "見出しから目次を作ります";

    // Design
    THEME = "design.theme", "テーマを選ぶ", "テ", ["テーマ"], None, "文書全体の見た目を選びます";
    COLORS = "design.colors", "色の組み合わせ", "色", ["配色"], None, "見出しなどの色の組み合わせを選びます";
    FONTS = "design.fonts", "書体の組み合わせ", "字", ["フォント", "テーマのフォント"], None, "見出しと本文の書体を選びます";
    EDIT_STYLES = "design.edit_styles", "スタイルを直す", "式", ["スタイルの変更", "スタイル"], None, "見出しや本文のスタイルを直します";

    // Layout
    PAPER = "layout.paper", "用紙", "紙", ["サイズ", "用紙サイズ"], None, "用紙の大きさを選びます";
    MARGINS = "layout.margins", "余白を決める", "余", ["余白"], None, "ページの余白を決めます";
    ORIENTATION = "layout.orientation", "用紙の向き", "向", ["印刷の向き"], None, "用紙を縦長・横長にします";
    YOKOGAKI = "layout.yokogaki", "横書きにする", "横", ["文字列の方向", "横書き"], None, "文書を横書きにします";
    GENKO = "layout.genko", "原稿用紙で縦書き", "縦", ["文字列の方向", "縦書き", "原稿用紙設定"], None, "原稿用紙のマス目で縦書きにします";
    GRID = "layout.grid", "マス目の設定", "升", ["原稿用紙設定", "文字数と行数"], None, "1 行の字数・行数・文字の大きさを決めます";
    COLUMNS = "layout.columns", "段に分ける", "段", ["段組み"], None, "本文を複数の段に分けます";

    // Review
    ACCEPT = "review.accept", "提案を受け入れる", "承", ["承諾", "変更の承諾"], None, "AI の提案を本文に入れます";
    REJECT = "review.reject", "提案を断る", "却", ["元に戻す", "変更を元に戻す"], None, "AI の提案を入れずに閉じます";
    PREV_PROPOSAL = "review.prev", "前の提案", "前", ["前へ", "前の変更箇所"], None, "前の提案へ移ります";
    NEXT_PROPOSAL = "review.next", "次の提案", "次", ["次へ", "次の変更箇所"], None, "次の提案へ移ります";
    ACCEPT_ALL_BUT_DELETE = "review.accept_all_but_delete", "削除以外を受け入れる", "全", ["すべての変更を承諾"], None, "削除を除くすべての提案を本文に入れます";
    WORD_COUNT = "review.word_count", "字数を数える", "数", ["文字カウント", "文字数"], None, "本文の字数を数えます";
    PROOFREAD = "review.proofread", "AI に校正を頼む", "校", ["スペルチェックと文章校正", "エディター", "校正"], Some(Shortcut { ctrl: false, shift: false, alt: false, key: Key::F(7) }), "接続中の AI に校正を頼みます";

    // AI
    AI_CONNECT = "ai.connect", "AI のつなぎ方", "接", ["接続設定", "MCP"], None, "AI（MCP クライアント）とのつなぎ方を設定します";
    AI_READ_ONLY = "ai.read_only", "読むだけ", "読", ["読み取りのみ", "権限"], None, "AI は文書を読むだけにします";
    AI_APPROVAL = "ai.approval", "確認してから入れる", "承", ["承認制", "権限"], None, "AI の変更は確認してから本文に入れます";
    AI_AUTO = "ai.auto", "自動で入れる", "自", ["自動承認", "権限"], None, "AI の変更をすぐ本文に入れます";
    AI_PROTECT = "ai.protect", "書き換えさせない", "守", ["保護範囲", "編集の制限"], None, "選んだ段落を AI に書き換えさせません";
    AI_LOG = "ai.log", "操作の記録", "録", ["操作ログ"], None, "AI の操作の記録を見ます";
    AI_REVERT = "ai.revert", "AI の変更をまとめて戻す", "戻", ["AIの変更を一括で戻す"], None, "AI が入れた変更をまとめて戻します";

    // View
    VIEW_EDIT = "view.edit", "書く画面", "書", ["編集表示", "下書き", "Web レイアウト"], None, "本文を流し組みで表示して書きます";
    VIEW_PAGE = "view.page", "ページで見る", "頁", ["ページ表示", "印刷レイアウト", "閲覧モード"], None, "筆者レイアウトのページで見ます（直接は編集しません）";
    VIEW_OUTLINE = "view.outline", "見出しの一覧", "覧", ["アウトライン", "ナビゲーション ウィンドウ"], None, "左に見出しの一覧を出します";
    VIEW_PROPOSALS = "view.proposals", "提案の一覧", "提", ["提案パネル", "変更履歴ウィンドウ"], None, "右に AI の提案の一覧を出します";
    ZOOM_IN = "view.zoom_in", "大きく見る", "＋", ["ズーム", "拡大"], None, "本文を大きく表示します";
    ZOOM_OUT = "view.zoom_out", "小さく見る", "－", ["ズーム", "縮小"], None, "本文を小さく表示します";
    ZOOM_100 = "view.zoom_100", "等倍で見る", "1", ["100%"], None, "本文を等倍で表示します";
    RIBBON_COMPACT = "view.ribbon_compact", "リボンを 1 行に", "畳", ["リボンを折りたたむ", "リボンの表示オプション", "簡易表示"], None, "リボンを 1 行の細い帯にします";
    COMMAND_SEARCH = "view.command_search", "コマンドを探す", "？", ["検索", "操作アシスト", "何をしますか"], Some(Shortcut { ctrl: false, shift: false, alt: true, key: Key::Letter('Q') }), "コマンドを名前で探して実行します";
}

/// Looks up the description of a command by ID.
pub fn info(id: CommandId) -> Option<&'static CommandInfo> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// Normalizes a string for search: letters to lower case, full-width alphanumerics to half-width, katakana to
/// hiragana, spaces removed.
pub fn normalize_for_search(s: &str) -> String {
    s.chars()
        .filter_map(|c| {
            let c = match c {
                '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
                '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
                _ => c,
            };
            (!c.is_whitespace()).then(|| c.to_lowercase().next().unwrap_or(c))
        })
        .collect()
}

/// A search match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub id: CommandId,
    /// The alias, when an alias matched (`None` when the display name matched).
    pub via_alias: Option<&'static str>,
}

/// Finds commands by name, in the order: prefix of the display name → part of the display name → prefix of an
/// alias → part of an alias.
pub fn search(query: &str) -> Vec<SearchHit> {
    let q = normalize_for_search(query);
    if q.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(u8, usize, SearchHit)> = Vec::new();
    for (i, c) in COMMANDS.iter().enumerate() {
        let label = normalize_for_search(c.label);
        let score = if label.starts_with(&q) {
            Some((0, None))
        } else if label.contains(&q) {
            Some((1, None))
        } else {
            c.aliases.iter().find_map(|a| {
                let n = normalize_for_search(a);
                if n.starts_with(&q) {
                    Some((2, Some(*a)))
                } else if n.contains(&q) {
                    Some((3, Some(*a)))
                } else {
                    None
                }
            })
        };
        if let Some((s, via)) = score {
            scored.push((
                s,
                i,
                SearchHit {
                    id: c.id,
                    via_alias: via,
                },
            ));
        }
    }
    scored.sort_by_key(|(s, i, _)| (*s, *i));
    scored.into_iter().map(|(_, _, h)| h).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_unique() {
        let mut v: Vec<_> = COMMANDS.iter().map(|c| c.id).collect();
        v.sort();
        let n = v.len();
        v.dedup();
        assert_eq!(v.len(), n);
    }

    #[test]
    fn shortcuts_unique() {
        let mut v: Vec<_> = COMMANDS.iter().filter_map(|c| c.shortcut).collect();
        let n = v.len();
        v.sort_by_key(|s| s.to_string());
        v.dedup();
        assert_eq!(v.len(), n);
    }

    #[test]
    fn search_by_word_name() {
        // Found by the name used in Word
        let hits = search("太字");
        assert_eq!(hits[0].id, ids::BOLD);
        assert_eq!(hits[0].via_alias, Some("太字"));
        // Found by our own display name
        assert_eq!(search("太く")[0].id, ids::BOLD);
        // Ignores the difference between katakana and hiragana, and between full and half width
        assert_eq!(search("ぺーすと")[0].id, ids::PASTE);
        assert_eq!(search("ＰＤＦ")[0].id, ids::EXPORT_PDF);
        assert_eq!(search("見出し 2")[0].id, ids::HEADING2);
        assert!(search("   ").is_empty());
    }

    #[test]
    fn labels_differ_from_word_names() {
        // Display names must be our own (never the names used in Word as they are)
        for c in COMMANDS {
            assert!(
                !c.aliases.contains(&c.label),
                "{}: 表示名 {} が別名（Word の機能名）と同じ",
                c.id,
                c.label
            );
        }
    }
}
