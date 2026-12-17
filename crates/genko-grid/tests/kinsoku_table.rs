//! Table-driven tests of kinsoku.
//!
//! Expected values are the text of each line. A hanging character is preceded by `|`, one sharing the last
//! cell by `+`.

use genko_grid::{GridLayout, GridSpec, KinsokuRules, Paragraph, SlotPosition, Warning, layout};

fn render(out: &GridLayout) -> Vec<String> {
    let mut lines = vec![String::new(); out.line_count as usize];
    for p in &out.placements {
        let l = &mut lines[out.global_line(p) as usize];
        match p.position {
            SlotPosition::Cell => {}
            SlotPosition::Hanging => l.push('|'),
            SlotPosition::Shared => l.push('+'),
        }
        l.push_str(&p.text);
    }
    lines
}

fn spec(cpl: u16) -> GridSpec {
    GridSpec { chars_per_line: cpl, lines_per_page: 20, ..GridSpec::default() }
}

struct Case {
    name: &'static str,
    spec: GridSpec,
    text: &'static str,
    expect: &'static [&'static str],
}

fn cases() -> Vec<Case> {
    let no_burasage = GridSpec { burasage: false, ..spec(5) };
    let hang_closing =
        GridSpec { kinsoku: KinsokuRules { hang_closing: true, ..KinsokuRules::default() }, ..spec(5) };
    let strong = GridSpec { kinsoku: KinsokuRules::strong(), ..spec(5) };
    vec![
        Case { name: "禁則なしの折り返し", spec: spec(5), text: "あいうえおかきく", expect: &["あいうえお", "かきく"] },
        Case { name: "句点のぶら下げ", spec: spec(5), text: "あいうえお。かき", expect: &["あいうえお|。", "かき"] },
        Case { name: "読点のぶら下げ", spec: spec(5), text: "あいうえお、かき", expect: &["あいうえお|、", "かき"] },
        Case { name: "段落末の句点のぶら下げ", spec: spec(5), text: "あいうえお。", expect: &["あいうえお|。"] },
        Case {
            name: "ぶら下げしない（最後のマスに同居）",
            spec: no_burasage,
            text: "あいうえお。かき",
            expect: &["あいうえお+。", "かき"],
        },
        Case { name: "閉じ括弧は追い出し", spec: spec(5), text: "あいうえお」かき", expect: &["あいうえ", "お」かき"] },
        Case {
            name: "閉じ括弧のぶら下げ（設定）",
            spec: hang_closing,
            text: "あいうえお」かき",
            expect: &["あいうえお|」", "かき"],
        },
        Case { name: "開き括弧は行末に置かない", spec: spec(5), text: "あいうえ「おか」", expect: &["あいうえ", "「おか」"] },
        Case {
            name: "句点の次が閉じ括弧ならぶら下げず追い出す",
            spec: spec(5),
            text: "あいうえお。」かき",
            expect: &["あいうえ", "お。」かき"],
        },
        Case {
            name: "読点の後の開き括弧は行頭に置ける",
            spec: spec(5),
            text: "あいうえお、「か」",
            expect: &["あいうえお|、", "「か」"],
        },
        Case { name: "閉じ括弧の連続", spec: spec(5), text: "あいうえお」』）", expect: &["あいうえ", "お」』）"] },
        Case { name: "中点・感嘆符は行頭禁則", spec: spec(5), text: "あいうえお！か", expect: &["あいうえ", "お！か"] },
        Case { name: "繰り返し記号は行頭禁則", spec: spec(3), text: "人々人々", expect: &["人々", "人々"] },
        Case { name: "弱: 小書き仮名は行頭に置ける", spec: spec(5), text: "あいうえおっか", expect: &["あいうえお", "っか"] },
        Case { name: "強: 小書き仮名は追い出し", spec: strong.clone(), text: "あいうえおっか", expect: &["あいうえ", "おっか"] },
        Case { name: "強: 長音は追い出し", spec: strong, text: "あいうえおーか", expect: &["あいうえ", "おーか"] },
        Case { name: "ダッシュは分離しない", spec: spec(5), text: "あいうえ――か", expect: &["あいうえ", "――か"] },
        Case { name: "三点リーダーは分離しない", spec: spec(5), text: "あいうえ……か", expect: &["あいうえ", "……か"] },
        Case { name: "空の段落も1行", spec: spec(5), text: "", expect: &[""] },
        Case {
            name: "全角空白は入力どおり1マス",
            spec: spec(5),
            text: "　あいうえおか",
            expect: &["　あいうえ", "おか"],
        },
        Case { name: "半角英字も1字1マス", spec: spec(5), text: "abcdefg", expect: &["abcde", "fg"] },
        Case { name: "結合文字は1マス", spec: spec(3), text: "か\u{3099}きくけ", expect: &["か\u{3099}きく", "け"] },
    ]
}

#[test]
fn kinsoku_table() {
    let mut failures = Vec::new();
    for c in cases() {
        let out = layout(&c.spec, &[Paragraph::new(c.text)]);
        let got = render(&out);
        if got != c.expect {
            failures.push(format!("{}: 期待 {:?} / 結果 {:?}", c.name, c.expect, got));
        }
        assert!(out.warnings.is_empty(), "{}: 警告 {:?}", c.name, out.warnings);
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn tate_chu_yoko_uses_one_cell() {
    let text = "令和12年";
    let start = text.find("12").unwrap();
    let para = Paragraph::new(text).with_tcy(start..start + 2);
    let out = layout(&spec(3), &[para]);
    assert_eq!(render(&out), vec!["令和12", "年"]);
    // The character count is the actual number of characters (the contents of tate-chu-yoko count too)
    assert_eq!(out.char_count, 5);
}

#[test]
fn push_out_limit_breaks_rule_with_warning() {
    let out = layout(&spec(5), &[Paragraph::new("」」」」」」」")]);
    assert_eq!(render(&out), vec!["」」」」」", "」」"]);
    assert_eq!(out.warnings.len(), 1);
    assert!(matches!(out.warnings[0], Warning::KinsokuBroken { para: 0, .. }));
}

#[test]
fn pages_and_counts() {
    let spec = GridSpec { chars_per_line: 5, lines_per_page: 2, ..GridSpec::default() };
    let paras = [Paragraph::new("あいうえおかき"), Paragraph::new(""), Paragraph::new("あいうえお」")];
    let out = layout(&spec, &paras);
    // 2 + 1 + 2 = 5 lines → 3 pages
    assert_eq!(out.line_count, 5);
    assert_eq!(out.page_count, 3);
    assert_eq!(out.char_count, 13); // 7 + 0 + 6
    let last = out.placements.last().unwrap();
    assert_eq!((last.page, last.line, last.slot), (2, 0, 1));
}

/// For any input, every character is placed exactly once and in order, and the cells inside the frame never
/// exceed the characters per line.
#[test]
fn invariants_on_mixed_text() {
    let samples = [
        "「吾輩は猫である。」名前はまだ無い。どこで生れたかとんと見当がつかぬ。",
        "……そうか――。わかった、「明日」（あした）にしよう！　いいね？",
        "ぁぃぅぇぉっゃゅょー」」」、、、。。。「「「",
        "abc, def. (ghi) [jkl] 123!?",
    ];
    for cpl in 1..=12u16 {
        for strong in [false, true] {
            for burasage in [false, true] {
                let spec = GridSpec {
                    chars_per_line: cpl,
                    lines_per_page: 4,
                    burasage,
                    kinsoku: if strong { KinsokuRules::strong() } else { KinsokuRules::default() },
                };
                for s in samples {
                    let out = layout(&spec, &[Paragraph::new(s)]);
                    let joined: String = out.placements.iter().map(|p| p.text.as_str()).collect();
                    assert_eq!(joined, s, "cpl={cpl} strong={strong} burasage={burasage}");
                    for p in &out.placements {
                        if p.position == SlotPosition::Cell && cpl >= 2 {
                            assert!(p.slot + p.span <= cpl, "マス超過 {p:?} cpl={cpl}");
                        }
                        assert!(p.line < 4);
                    }
                }
            }
        }
    }
}
