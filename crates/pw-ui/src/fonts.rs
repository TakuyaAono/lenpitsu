//! Loads the fonts for the application frame (ribbon, panels) from the running system.
//!
//! The product bundles no fonts. The default fonts of egui are not used either
//! (they include one under the Ubuntu Font License).
//!
//! The order of fonts depends on the UI language. The Japanese UI uses only Japanese fonts. The UI in other
//! languages puts fonts for that language first and adds Japanese fonts after them (to draw 「連筆」 in the
//! product name and kanji in documents). Japanese fonts (Yu Gothic UI and so on) draw `\` as a yen sign, so
//! this also keeps paths in the English UI from showing "¥".

/// Candidate Japanese UI fonts (from the first, whichever is on the running system).
pub const UI_FONT_CANDIDATES: &[&str] = &[
    "Yu Gothic UI",
    "Meiryo UI",
    "Yu Gothic",
    "Meiryo",
    "Noto Sans JP",
    "Noto Sans CJK JP",
    "MS UI Gothic",
    // Mac and Linux
    "Hiragino Sans",
    "IPAexGothic",
    "IPAPGothic",
    "IPAGothic",
];

/// Candidates for the fonts put first on screens other than Japanese. When adding a language, add candidates
/// here for those with different characters.
pub fn first_candidates(lang: &str) -> &'static [&'static str] {
    if is_chinese(lang) {
        return &["Microsoft YaHei UI", "Microsoft YaHei", "Noto Sans SC", "Noto Sans CJK SC", "PingFang SC", "Hiragino Sans GB", "Heiti SC"];
    }
    &["Segoe UI", "Arial", "Noto Sans"]
}

/// Whether it is a Chinese screen (`zh-Hans` and so on).
fn is_chinese(lang: &str) -> bool {
    lang == "zh" || lang.starts_with("zh-")
}

/// Whether the UI is Japanese (`ja`, `ja-JP` and so on).
fn is_japanese(lang: &str) -> bool {
    lang == "ja" || lang.starts_with("ja-")
}

/// The Mincho family (used where document text is shown; installed by [`install_ui_font_for`]).
pub fn serif_family() -> egui::FontFamily {
    egui::FontFamily::Name("pw-serif".into())
}

/// Candidates for Mincho (in the same order as the editing canvas).
const SERIF_CANDIDATES: &[&str] = &["Yu Mincho", "Noto Serif JP", "MS Mincho", "Hiragino Mincho ProN", "Noto Serif CJK JP"];

/// What corresponds to Mincho (Song), looked for first on the Chinese screen.
const SONG_CANDIDATES: &[&str] = &["SimSun", "Noto Serif SC", "Songti SC"];

/// How far Mincho characters are lowered (relative to the character size). To align baselines with other
/// text, raise them by this amount.
pub const SERIF_DROP: f32 = 0.2;

/// The bold family (installed by [`install_ui_font_for`]).
pub fn bold_family() -> egui::FontFamily {
    egui::FontFamily::Name("pw-bold".into())
}

/// Where to look for characters missing from the fonts of the screen (「简体中文」 and 「한국어」 on the Japanese
/// screen, headings of Chinese documents and so on). The first one that has the character is used.
const OTHER_CANDIDATES: &[&str] = &[
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "Malgun Gothic",
    "Microsoft JhengHei UI",
    "Microsoft JhengHei",
    "Segoe UI",
    "Segoe UI Symbol",
    "SimSun-ExtB",
    // Mac and Linux
    "PingFang SC",
    // PingFang is sometimes not in the usual folders
    "Hiragino Sans GB",
    "Heiti SC",
    "PingFang TC",
    "Heiti TC",
    "Apple SD Gothic Neo",
    "Noto Sans CJK SC",
    "Noto Sans SC",
    "Noto Sans KR",
    "Noto Sans",
];

/// A font that has `c`. Fonts that were read are reused until the program ends (not read again when the fonts
/// of the screen are replaced).
fn font_with(c: char) -> Option<(&'static str, egui::FontData)> {
    use skrifa::MetadataProvider;
    use std::sync::{LazyLock, Mutex};
    static DB: LazyLock<fontdb::Database> = LazyLock::new(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        db
    });
    static READ: Mutex<Vec<Option<egui::FontData>>> = Mutex::new(Vec::new());
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    OTHER_CANDIDATES.iter().enumerate().find_map(|(i, name)| {
        if i == read.len() {
            read.push(load(&DB, name, fontdb::Weight::NORMAL));
        }
        let fd = read[i].as_ref()?;
        let font = skrifa::FontRef::from_index((*fd.font).as_ref(), fd.index).ok()?;
        font.charmap().map(c).filter(|g| g.to_u32() != 0)?;
        Some((*name, fd.clone()))
    })
}

/// Adds a font for characters missing from the fonts of the screen (called when egui finds a character it
/// cannot draw).
fn other_font(request: &egui::epaint::text::FallbackRequest<'_>) -> Option<egui::epaint::text::FontInsert> {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    let (name, fd) = font_with(request.cluster.chars().next()?)?;
    let family = InsertFontFamily { family: request.family.clone(), priority: FontPriority::Lowest };
    Some(FontInsert::new(&format!("{name} (other)"), fd, vec![family]))
}

/// Whether the system has a font with all the letters of `text`.
#[cfg(not(windows))]
pub fn system_can_draw(text: &str) -> bool {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    any_font(&db, text).is_some()
}

/// A font with all the letters of `text`. Among upright faces of normal weight, those with Sans in the name
/// come first and monospaced ones last.
#[cfg(any(not(windows), test))]
fn any_font(db: &fontdb::Database, text: &str) -> Option<(String, egui::FontData)> {
    use skrifa::MetadataProvider;
    let mut faces: Vec<_> = db.faces().filter(|f| f.weight == fontdb::Weight::NORMAL && f.style == fontdb::Style::Normal).collect();
    faces.sort_by_key(|f| (f.monospaced, !f.families.iter().any(|n| n.0.contains("Sans"))));
    faces.into_iter().find_map(|f| {
        let has = db.with_face_data(f.id, |data, index| {
            let map = skrifa::FontRef::from_index(data, index).ok()?.charmap();
            text.chars().all(|c| map.map(c).is_some_and(|g| g.to_u32() != 0)).then_some(())
        });
        has.flatten()?;
        let name = &f.families.first()?.0;
        Some((name.clone(), load(db, name, fontdb::Weight::NORMAL)?))
    })
}

fn load(db: &fontdb::Database, name: &str, weight: fontdb::Weight) -> Option<egui::FontData> {
    use skrifa::MetadataProvider;
    let q = fontdb::Query {
        families: &[fontdb::Family::Name(name)],
        weight,
        ..Default::default()
    };
    let id = db.query(&q)?;
    let (src, index) = db.face_source(id)?;
    let data = match src {
        fontdb::Source::File(p) => std::fs::read(p).ok(),
        fontdb::Source::Binary(b) | fontdb::Source::SharedFile(_, b) => Some((*b).as_ref().to_vec()),
    }?;
    // The default weight of a variable font can be the thinnest, so the weight is set when it is used
    let variable = skrifa::FontRef::from_index(&data, index).is_ok_and(|f| f.axes().iter().any(|a| a.tag() == skrifa::Tag::new(b"wght") && a.max_value() >= f32::from(weight.0)));
    // A substitute with a nearby weight may be returned. If bold was asked for and the result is not bold,
    // treat it as missing
    if weight >= fontdb::Weight::SEMIBOLD && db.face(id)?.weight < fontdb::Weight::SEMIBOLD && !variable {
        return None;
    }
    let mut fd = egui::FontData::from_owned(data);
    fd.index = index;
    if variable {
        fd.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", f32::from(weight.0))]);
    }
    Some(fd)
}

/// Finds UI fonts on the running system and installs them in egui (replacing those installed before). Returns
/// the family name of the Japanese font. `lang` is the tag of the UI language.
pub fn install_ui_font_for(ctx: &egui::Context, lang: &str) -> Option<String> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut defs = egui::FontDefinitions::empty();
    let mut order: Vec<String> = Vec::new();
    let mut bold: Vec<String> = Vec::new();
    let normal = fontdb::Weight::NORMAL;
    if !is_japanese(lang)
        && let Some((name, fd)) = first_candidates(lang).iter().find_map(|n| load(&db, n, normal).map(|f| (*n, f)))
    {
        defs.font_data.insert(name.to_string(), fd.into());
        order.push(name.to_string());
    }
    let ja = UI_FONT_CANDIDATES.iter().find_map(|n| load(&db, n, normal).map(|f| (*n, f)));
    if let Some((name, fd)) = &ja {
        defs.font_data.insert(name.to_string(), fd.clone().into());
        order.push(name.to_string());
    }
    // If there is none, at least make letters and digits readable (Windows always has one of them)
    #[cfg(not(windows))]
    if order.is_empty()
        && let Some((name, fd)) = any_font(&db, "Aa0")
    {
        defs.font_data.insert(name.clone(), fd.into());
        order.push(name);
    }
    // Bold uses the bold face of the font chosen for regular text. What is missing is filled in by the
    // regular weight after it
    for name in &order {
        if let Some(fd) = load(&db, name, fontdb::Weight::SEMIBOLD) {
            let key = format!("{name} (bold)");
            defs.font_data.insert(key.clone(), fd.into());
            bold.push(key);
        }
    }
    bold.extend(order.iter().cloned());
    defs.families.insert(bold_family(), bold);
    // Without a Mincho font, use the UI font instead
    let mut serif = order.clone();
    let song = if is_chinese(lang) { SONG_CANDIDATES } else { &[] };
    if let Some((name, mut fd)) = song.iter().chain(SERIF_CANDIDATES).find_map(|n| load(&db, n, normal).map(|f| (*n, f))) {
        // Yu Mincho sits high in the line. Lower it so that colored backgrounds and strikethroughs come at
        // the middle of the characters
        fd.tweak.y_offset_factor = SERIF_DROP;
        defs.font_data.insert(name.to_string(), fd.into());
        serif.insert(0, name.to_string());
    }
    defs.families.insert(serif_family(), serif);
    defs.families.insert(egui::FontFamily::Proportional, order.clone());
    // Boxes for formulas and codes (Consolas for alphanumerics, BIZ UDGothic for Japanese, the screen font
    // for Chinese). If missing, the screen font is used
    let mut mono = order;
    let names: &[&str] = if is_chinese(lang) { &["Consolas"] } else { &["Consolas", "BIZ UDGothic"] };
    for (at, name) in names.iter().copied().enumerate() {
        if let Some(fd) = load(&db, name, normal) {
            defs.font_data.insert(name.to_string(), fd.into());
            mono.insert(at.min(mono.len()), name.to_string());
        }
    }
    defs.families.insert(egui::FontFamily::Monospace, mono);
    ctx.set_fonts(defs);
    ctx.set_font_providers(vec![std::sync::Arc::new(other_font)]);
    ja.map(|(n, _)| n.to_string())
}

/// Calls [`install_ui_font_for`] with the current UI language.
pub fn install_ui_font(ctx: &egui::Context) -> Option<String> {
    install_ui_font_for(ctx, &pw_i18n::language())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// A font that has the letters is found even if its name is not among the candidates. If no font has one
    /// of the letters, there is none.
    #[test]
    fn any_font_is_found_by_its_letters() {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        for s in ["Aa0", "日本語のフォント"] {
            assert!(any_font(&db, s).is_some(), "{s}");
        }
        assert!(any_font(&db, "A\u{0378}").is_none());
    }

    /// Variable fonts are used in the weight asked for.
    #[cfg(windows)]
    #[test]
    fn variable_fonts_have_a_weight() {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        for (w, v) in [(fontdb::Weight::NORMAL, 400.0), (fontdb::Weight::SEMIBOLD, 600.0)] {
            let coords = |n: &str| load(&db, n, w).map(|f| f.tweak.coords);
            if let Some(c) = coords("Noto Sans JP") {
                assert_eq!(c, egui::epaint::text::VariationCoords::new([(b"wght", v)]));
            }
            assert_eq!(coords("Yu Gothic UI").unwrap(), Default::default());
        }
    }

    /// Characters missing from the fonts of the screen are drawn with fonts for other languages. Characters
    /// that are nowhere stay undrawn.
    #[test]
    fn letters_of_other_languages_are_drawn() {
        for lang in ["ja", "en", "zh-Hans"] {
            let ctx = egui::Context::default();
            install_ui_font_for(&ctx, lang);
            ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
            let has = |f: egui::FontFamily, s: &str| ctx.fonts_mut(|fonts| fonts.has_glyphs(&egui::FontId::new(13.0, f), s));
            for f in [egui::FontFamily::Proportional, egui::FontFamily::Monospace, bold_family(), serif_family()] {
                assert!(has(f.clone(), "简体中文 繁體中文 한국어 日本語 連筆 Français"), "{lang} {f:?}");
                assert!(!has(f, "\u{0378}"), "まだ字の決まっていない番号");
            }
        }
    }
}
