use super::*;

fn workspace_crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

#[test]
fn embedded_files_parse_and_have_the_same_keys() {
    let c = Catalog::embedded();
    assert!(c.syntax_errors().is_empty(), "{:?}", c.syntax_errors());
    let ja = c.keys("ja");
    for (tag, _) in EMBEDDED {
        let other = c.keys(tag);
        let missing: Vec<_> = ja.iter().filter(|k| !other.contains(k)).collect();
        let extra: Vec<_> = other.iter().filter(|k| !ja.contains(k)).collect();
        assert!(missing.is_empty() && extra.is_empty(), "{tag} にない: {missing:?}\n{tag} だけ: {extra:?}");
    }
}

/// Every `t!("<key>")` in the code exists in all the built-in language files.
#[test]
fn every_key_used_in_code_exists() {
    let c = Catalog::embedded();
    let all: Vec<_> = EMBEDDED.iter().map(|(tag, _)| c.keys(tag)).collect();
    let re = regex::Regex::new(r#"\b(?:t!|tr)\(\s*"([A-Za-z0-9_.-]+)""#).unwrap();
    let mut missing = Vec::new();
    let mut used = 0;
    let mut stack = vec![workspace_crates()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if p.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    stack.push(p);
                }
            } else if name.ends_with(".rs") && !p.ends_with("pw-i18n/src/tests.rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                for cap in re.captures_iter(&text) {
                    used += 1;
                    let k = cap[1].to_string();
                    if all.iter().any(|keys| !keys.contains(&k)) {
                        missing.push(format!("{}: {k}", p.display()));
                    }
                }
            }
        }
    }
    assert!(used > 0);
    assert!(missing.is_empty(), "言語ファイルにない鍵:\n{}", missing.join("\n"));
}

#[test]
fn product_name_follows_the_language() {
    let c = Catalog::embedded();
    assert_eq!(c.localizer("ja").get("app-title", None), "連筆 Lenpitsu");
    // The product name in the English UI
    assert_eq!(c.localizer("en").get("app-title", None), "Lenpitsu (連筆)");
}

#[test]
fn negotiation_picks_the_closest_language() {
    let dir = std::env::temp_dir().join(format!("pw-i18n-neg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("fr")).unwrap();
    std::fs::write(dir.join("fr").join("a.ftl"), "language-name = Français\n").unwrap();
    let c = Catalog::embedded().with_user_dir(&dir);
    assert_eq!(c.negotiate("ja-JP"), "ja");
    assert_eq!(c.negotiate("en-US"), "en");
    assert_eq!(c.negotiate("EN"), "en");
    assert_eq!(c.negotiate("fr-FR"), "fr");
    assert_eq!(c.negotiate("zh-Hans-CN"), "zh-Hans");
    assert_eq!(c.negotiate("zh-CN"), "zh-Hans");
    assert_eq!(c.negotiate("not a tag!"), "en");
    assert_eq!(c.negotiate("de-DE"), "en");
    let langs = c.languages();
    assert_eq!(langs.iter().map(|l| l.tag.as_str()).collect::<Vec<_>>(), ["ja", "en", "zh-Hans", "fr"]);
    assert_eq!(langs[2].name, "简体中文");
    assert!(langs[3].from_user && !langs[2].from_user);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn user_files_add_languages_and_fall_back_to_english() {
    let dir = std::env::temp_dir().join(format!("pw-i18n-user-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("fr")).unwrap();
    std::fs::create_dir_all(dir.join("ja")).unwrap();
    std::fs::write(dir.join("fr").join("lenpitsu.ftl"), "language-name = Français\nbrand-short = Lenpitsu (FR)\n    .icon = F\n").unwrap();
    // With the same tag as an embedded language, the text of the placed file takes precedence
    std::fs::write(dir.join("ja").join("fix.ftl"), "brand-short = れんぴつ\n").unwrap();
    // Folders that are not language tags, and syntax errors, do not stop startup
    std::fs::create_dir_all(dir.join("not a tag")).unwrap();
    std::fs::write(dir.join("fr").join("broken.ftl"), "this is = = not fluent {\nok-key = 大丈夫\n").unwrap();
    let c = Catalog::embedded().with_user_dir(&dir);
    assert_eq!(c.problems.len(), 1, "{:?}", c.problems);
    assert_eq!(c.syntax_errors().len(), 1);
    let fr = c.localizer("fr");
    assert_eq!(fr.tag(), "fr");
    // A leftover `.icon` in language files of earlier versions (no longer used) is ignored
    assert_eq!(fr.get("brand-short", None), "Lenpitsu (FR)");
    // Missing text is filled in from English
    assert_eq!(fr.get("app-title", None), "Lenpitsu (連筆)");
    assert!(!fr.has_own("app-title"));
    // The parts without errors can be used
    assert_eq!(fr.get("ok-key", None), "大丈夫");
    assert_eq!(c.localizer("ja").get("brand-short", None), "れんぴつ");
    // A key found nowhere stays the key
    assert_eq!(fr.get("no-such-key", None), "no-such-key");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn variables_and_plurals() {
    let dir = std::env::temp_dir().join(format!("pw-i18n-var-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("en")).unwrap();
    std::fs::write(
        dir.join("en").join("t.ftl"),
        "t-count = { $count ->\n    [one] { $count } proposal\n   *[other] { $count } proposals\n}\nt-name = Hello, { $name }\n    .tip = Tip for { $name }\n",
    )
    .unwrap();
    let c = Catalog::embedded().with_user_dir(&dir);
    let en = c.localizer("en");
    let mut a = FluentArgs::new();
    a.set("count", 1);
    assert_eq!(en.get("t-count", Some(&a)), "1 proposal");
    a.set("count", 3);
    assert_eq!(en.get("t-count", Some(&a)), "3 proposals");
    let mut a = FluentArgs::new();
    a.set("name", "連筆");
    // No directional control characters
    assert_eq!(en.get("t-name", Some(&a)), "Hello, 連筆");
    assert_eq!(en.get("t-name.tip", Some(&a)), "Tip for 連筆");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn macro_uses_the_installed_language() {
    let _g = override_for_thread(Catalog::embedded().localizer("en"));
    assert_eq!(language(), "en");
    assert_eq!(crate::t!("app-title"), "Lenpitsu (連筆)");
    let _g = override_for_thread(Catalog::embedded().localizer("ja"));
    assert_eq!(crate::t!("app-title"), "連筆 Lenpitsu");
}

#[test]
fn thread_override_does_not_leak() {
    let c = Catalog::embedded();
    {
        let _g = override_for_thread(c.localizer("en"));
        assert_eq!(tr("app-title"), "Lenpitsu (連筆)");
        let other = std::thread::spawn(language).join().unwrap();
        // No effect on other threads (this test does not change the global language, so it is the default
        // Japanese)
        assert_eq!(other, "ja");
    }
    // Dropping the return value goes back to the global language
    let _g = override_for_thread(c.localizer("ja"));
    assert_eq!(tr("app-title"), "連筆 Lenpitsu");
}

#[test]
fn system_language_is_a_tag() {
    if let Some(s) = system_language() {
        assert!(s.parse::<LanguageIdentifier>().is_ok(), "{s}");
    }
}

#[test]
fn locale_name_becomes_document_language() {
    for (name, want) in [
        ("ja-JP", Some("ja")),
        ("en-US", Some("en")),
        ("de-DE_phoneb", Some("de")),
        ("zh-CN", Some("zh-Hans")),
        ("zh-TW", Some("zh-Hant")),
        ("zh-Hant-HK", Some("zh-Hant")),
        ("sr-Latn-RS", Some("sr-Latn")),
        ("", None),
        ("C.UTF-8", None),
    ] {
        assert_eq!(language_of_locale(name).as_deref(), want, "{name}");
    }
    if let Some(s) = system_locale_language() {
        assert!(s.parse::<LanguageIdentifier>().is_ok(), "{s}");
    }
}

#[test]
fn language_comes_from_the_posix_variables() {
    let lang = |vars: &[(&str, &str)]| {
        let env = |k: &str| vars.iter().find(|v| v.0 == k).map(|v| v.1.to_string());
        posix_language(&env)
    };
    assert_eq!(lang(&[("LANG", "ja_JP.UTF-8")]).as_deref(), Some("ja-JP"));
    assert_eq!(lang(&[("LANG", "ja_JP.UTF-8"), ("LC_ALL", ""), ("LC_MESSAGES", "en_US")]).as_deref(), Some("en-US"));
    assert_eq!(lang(&[("LANG", "en_US.UTF-8"), ("LANGUAGE", "zh_CN:en")]).as_deref(), Some("zh-CN"));
    assert_eq!(lang(&[("LANG", "de_DE@euro")]).as_deref(), Some("de-DE"));
    assert_eq!(lang(&[("LANG", "C.UTF-8"), ("LANGUAGE", "ja")]), None);
    assert_eq!(lang(&[]), None);
}

#[test]
fn typed_tag_is_normalized() {
    assert_eq!(normalize_tag(" JA-jp ").as_deref(), Some("ja-JP"));
    assert_eq!(normalize_tag("zh-hant").as_deref(), Some("zh-Hant"));
    assert_eq!(normalize_tag("日本語"), None);
    assert_eq!(normalize_tag(""), None);
}
