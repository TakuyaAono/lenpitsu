//! Loads Japanese fonts for the application frame (ribbon, panels) from the running system.
//!
//! The product bundles no fonts. The default fonts of egui are not used either
//! (they include one under the Ubuntu Font License).

/// Candidate fonts for the UI of the frame (from the first, whichever is on the running system).
pub const UI_FONT_CANDIDATES: &[&str] = &[
    "Yu Gothic UI",
    "Meiryo UI",
    "Yu Gothic",
    "Meiryo",
    "Noto Sans JP",
    "Noto Sans CJK JP",
    "MS UI Gothic",
];

/// Finds a UI font on the running system and installs it in egui. Returns the family name of the installed
/// font.
pub fn install_ui_font(ctx: &egui::Context) -> Option<String> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    for name in UI_FONT_CANDIDATES {
        let q = fontdb::Query {
            families: &[fontdb::Family::Name(name)],
            ..Default::default()
        };
        let Some(id) = db.query(&q) else { continue };
        let Some((src, index)) = db.face_source(id) else {
            continue;
        };
        let data = match src {
            fontdb::Source::File(p) => std::fs::read(p).ok(),
            fontdb::Source::Binary(b) => {
                Some((*b).as_ref().to_vec())
            }
        };
        let Some(data) = data else { continue };
        let mut fd = egui::FontData::from_owned(data);
        fd.index = index;
        ctx.add_font(egui::epaint::text::FontInsert::new(
            name,
            fd,
            vec![
                egui::epaint::text::InsertFontFamily {
                    family: egui::FontFamily::Proportional,
                    priority: egui::epaint::text::FontPriority::Highest,
                },
                egui::epaint::text::InsertFontFamily {
                    family: egui::FontFamily::Monospace,
                    priority: egui::epaint::text::FontPriority::Lowest,
                },
            ],
        ));
        return Some((*name).to_string());
    }
    None
}
