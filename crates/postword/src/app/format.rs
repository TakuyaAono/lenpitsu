//! Document format settings: the save format per document (fixed = both versions, or the reflowable version
//! only) and the document language.
//!
//! The save format is the same value as "File type" in the Save As dialog (a change in one shows in the
//! other). This is not text, so it is not covered by undo, but a change counts as an unsaved change.

use egui::RichText;
use pw_i18n::t;
use pw_ui::theme;

use super::App;

/// Values of the document format settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocFormat {
    /// Save the reflowable version only (if false, both versions).
    pub reflow_only: bool,
    /// Document language (`dc:language` of EPUB).
    pub language: String,
    /// Paper and margins (the page setup window). `None` is the default.
    pub page: Option<pw_model::PageSetup>,
}

impl App {
    /// The current document format settings.
    pub fn format(&self) -> DocFormat {
        let doc = self.session.doc();
        DocFormat { reflow_only: self.reflow_only, language: doc.meta.language.clone(), page: doc.page }
    }

    /// Whether to save the reflowable version only.
    pub fn reflow_only(&self) -> bool {
        self.reflow_only
    }

    /// Changes whether to save the reflowable version only.
    pub fn set_reflow_only(&mut self, on: bool) {
        self.reflow_only = on;
    }

    /// Changes the document language. If it cannot be read as a language tag, changes nothing and returns
    /// false.
    pub fn set_document_language(&mut self, tag: &str) -> bool {
        let Some(tag) = pw_i18n::normalize_tag(tag) else { return false };
        self.session.doc_for_ops().meta.language = tag;
        true
    }

    /// The document format settings window.
    pub(super) fn format_window(&mut self, ctx: &egui::Context) {
        if !self.show_format {
            return;
        }
        let mut open = true;
        let now = self.format();
        let mut reflow = now.reflow_only;
        let mut language: Option<String> = None;
        egui::Window::new(t!("document-format-title"))
            .id(egui::Id::unique("pw-document-format"))
            .open(&mut open)
            .default_width(420.0)
            .show(ctx, |ui| {
                let note = |s: String| RichText::new(s).size(12.0).color(theme::INK_SOFT);
                ui.label(RichText::new(t!("document-format-form")).strong());
                ui.radio_value(&mut reflow, false, t!("document-format-both"));
                ui.label(note(t!("document-format-both.note")));
                ui.radio_value(&mut reflow, true, t!("document-format-reflow"));
                ui.label(note(t!("document-format-reflow.note")));
                ui.add_space(8.0);
                ui.separator();

                ui.label(RichText::new(t!("document-format-language")).strong());
                let known = crate::lang::DOCUMENT_LANGUAGES;
                let item = |tag: &str| match known.iter().find(|(t, _)| *t == tag) {
                    Some((_, name)) => t!("document-format-language-item", name = *name, tag = tag),
                    None => tag.to_string(),
                };
                egui::ComboBox::from_id_salt("pw-document-language")
                    .width(240.0)
                    .selected_text(item(&now.language))
                    .show_ui(ui, |ui| {
                        // For a document that uses a language not in the list, show that language too
                        let current = (!known.iter().any(|(t, _)| *t == now.language)).then_some(now.language.as_str());
                        for tag in current.into_iter().chain(known.iter().map(|(t, _)| *t)) {
                            if ui.selectable_label(tag == now.language, item(tag)).clicked() {
                                language = Some(tag.to_string());
                            }
                        }
                    });
                ui.horizontal(|ui| {
                    ui.label(t!("document-format-other"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.language_input)
                            .desired_width(90.0)
                            .hint_text("pt-BR")
                            .background_color(egui::Color32::WHITE),
                    );
                    let ok = pw_i18n::normalize_tag(&self.language_input).is_some();
                    if ui.add_enabled(ok, egui::Button::new(t!("document-format-use"))).clicked() {
                        language = Some(std::mem::take(&mut self.language_input));
                    }
                });
                if !self.language_input.trim().is_empty() && pw_i18n::normalize_tag(&self.language_input).is_none() {
                    ui.label(RichText::new(t!("document-format-bad-tag")).size(12.0).color(theme::DELETE_RED));
                }
                ui.label(note(t!("document-format-language-note")));
                ui.add_space(6.0);
                ui.label(note(t!("document-format-saved-next")));
            });
        self.show_format = open;
        self.reflow_only = reflow;
        if let Some(l) = language {
            self.set_document_language(&l);
        }
    }
}
