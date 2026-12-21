# ja-diff

Character-level diff for Japanese. The diff is taken by grapheme cluster and grouped to roughly phrase level for display (at changes of script, punctuation and brackets).
No morphological dictionary is used. MIT license.

```rust
let d = ja_diff::diff("今日は晴れです。", "今日は雨です。");
assert_eq!(d.hunks[0].old_text, "晴れです");
assert_eq!(d.hunks[0].new_text, "雨です");
```

- The character-level diff is the Myers algorithm of [similar](https://crates.io/crates/similar)
- Grouping boundaries: changes of script (hiragana after kanji, katakana or alphanumerics continues the same phrase), punctuation, brackets and spaces. A change is widened by at most 8 characters on each side
- When the change exceeds 60% of the original text, `rewrite` is set (better compared side by side)
