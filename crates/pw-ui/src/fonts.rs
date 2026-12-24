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

/// Candidate fonts put first in a UI other than Japanese. When adding Chinese and so on, add candidates per
/// language tag here.
pub fn latin_candidates(lang: &str) -> &'static [&'static str] {
    let _ = lang;
    &["Segoe UI", "Arial", "Noto Sans"]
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

/// How far Mincho characters are lowered (relative to the character size). To align baselines with other
/// text, raise them by this amount.
pub const SERIF_DROP: f32 = 0.2;

/// The bold family (installed by [`install_ui_font_for`]).
pub fn bold_family() -> egui::FontFamily {
    egui::FontFamily::Name("pw-bold".into())
}

fn load(db: &fontdb::Database, name: &str, weight: fontdb::Weight) -> Option<egui::FontData> {
    let q = fontdb::Query {
        families: &[fontdb::Family::Name(name)],
        weight,
        ..Default::default()
    };
    let id = db.query(&q)?;
    // A substitute with a nearby weight may be returned. If bold was asked for and the result is not bold,
    // treat it as missing
    if weight >= fontdb::Weight::SEMIBOLD && db.face(id)?.weight < fontdb::Weight::SEMIBOLD {
        return None;
    }
    let (src, index) = db.face_source(id)?;
    let data = match src {
        fontdb::Source::File(p) => std::fs::read(p).ok(),
        fontdb::Source::Binary(b) | fontdb::Source::SharedFile(_, b) => Some((*b).as_ref().to_vec()),
    }?;
    let mut fd = egui::FontData::from_owned(data);
    fd.index = index;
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
        && let Some((name, fd)) = latin_candidates(lang).iter().find_map(|n| load(&db, n, normal).map(|f| (*n, f)))
    {
        defs.font_data.insert(name.to_string(), fd.into());
        order.push(name.to_string());
    }
    let ja = UI_FONT_CANDIDATES.iter().find_map(|n| load(&db, n, normal).map(|f| (*n, f)));
    if let Some((name, fd)) = &ja {
        defs.font_data.insert(name.to_string(), fd.clone().into());
        order.push(name.to_string());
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
    if let Some((name, mut fd)) = SERIF_CANDIDATES.iter().find_map(|n| load(&db, n, normal).map(|f| (*n, f))) {
        // Yu Mincho sits high in the line. Lower it so that colored backgrounds and strikethroughs come at
        // the middle of the characters
        fd.tweak.y_offset_factor = SERIF_DROP;
        defs.font_data.insert(name.to_string(), fd.into());
        serif.insert(0, name.to_string());
    }
    defs.families.insert(serif_family(), serif);
    defs.families.insert(egui::FontFamily::Proportional, order.clone());
    // Boxes for formulas and code (Consolas for alphanumerics, BIZ UDGothic for Japanese). Without them, the
    // UI font fills in
    let mut mono = order;
    for (at, name) in ["Consolas", "BIZ UDGothic"].into_iter().enumerate() {
        if let Some(fd) = load(&db, name, normal) {
            defs.font_data.insert(name.to_string(), fd.into());
            mono.insert(at.min(mono.len()), name.to_string());
        }
    }
    defs.families.insert(egui::FontFamily::Monospace, mono);
    ctx.set_fonts(defs);
    ja.map(|(n, _)| n.to_string())
}

/// Calls [`install_ui_font_for`] with the current UI language.
pub fn install_ui_font(ctx: &egui::Context) -> Option<String> {
    install_ui_font_for(ctx, &pw_i18n::language())
}
