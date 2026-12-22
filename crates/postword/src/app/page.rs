//! Page setup: paper and margins of the author's layout version, PDF and docx (per document).
//!
//! Like the document format settings, it is not covered by undo, but a change counts as an unsaved change.

use egui::RichText;
use pw_i18n::t;
use pw_model::{Mode, PAPERS, PageSetup};
use pw_ui::theme;

use super::App;

/// Input box for lengths in units of 0.1mm (shown in mm).
fn length(ui: &mut egui::Ui, label: String, v: &mut u16) {
    let mut mm = f32::from(*v) / 10.0;
    let l = ui.label(label);
    let r = ui
        .add(egui::DragValue::new(&mut mm).range(0.0..=600.0).speed(0.5).max_decimals(1).suffix(" mm"))
        .labelled_by(l.id);
    if r.changed() {
        *v = (mm * 10.0).round() as u16;
    }
}

impl App {
    /// Changes the paper and margins. Values that cannot be laid out are brought into the possible range, and
    /// values equal to the default go back to "not specified".
    pub fn set_page_setup(&mut self, p: PageSetup) {
        let doc = self.session.doc_for_ops();
        let p = p.normalized();
        doc.page = (p != PageSetup::default_for(doc.mode)).then_some(p);
    }

    /// Switches between portrait and landscape. The writing view does not show it, so report it in the bottom
    /// bar.
    pub(super) fn rotate_page(&mut self) {
        self.set_page_setup(self.session.doc().page_setup().rotated());
        let p = self.session.doc().page_setup();
        let msg = if p.is_landscape() { t!("page-now-landscape") } else { t!("page-now-portrait") };
        self.notify(msg);
    }

    /// The page setup window.
    pub(super) fn page_window(&mut self, ctx: &egui::Context) {
        if !self.show_page_setup {
            return;
        }
        let mut open = true;
        let mode = self.session.doc().mode;
        let before = self.session.doc().page_setup();
        let mut p = before;
        egui::Window::new(t!("page-title"))
            .id(egui::Id::unique("pw-page-setup"))
            .open(&mut open)
            .default_width(360.0)
            // Show it where it does not cover the button that opened it (the ribbon)
            .default_pos([180.0, 200.0])
            .show(ctx, |ui| {
                let note = |s: String| RichText::new(s).size(12.0).color(theme::INK_SOFT);
                ui.label(RichText::new(t!("page-paper")).strong());
                let item = |name: &str, w: u16, h: u16| {
                    t!("page-paper-item", name = name, width = f64::from(w) / 10.0, height = f64::from(h) / 10.0)
                };
                let shown = p.paper_name().map_or_else(|| t!("page-paper-custom"), str::to_string);
                egui::ComboBox::from_id_salt("pw-page-paper").width(220.0).selected_text(shown).show_ui(ui, |ui| {
                    for &(name, w, h) in PAPERS {
                        if ui.selectable_label(p.paper_name() == Some(name), item(name, w, h)).clicked() {
                            p = p.with_paper(name);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    length(ui, t!("page-width"), &mut p.width);
                    length(ui, t!("page-height"), &mut p.height);
                });
                ui.horizontal(|ui| {
                    let mut landscape = p.is_landscape();
                    ui.radio_value(&mut landscape, false, t!("page-portrait"));
                    ui.radio_value(&mut landscape, true, t!("page-landscape"));
                    if landscape != p.is_landscape() {
                        p = p.rotated();
                    }
                });
                ui.add_space(6.0);
                ui.separator();
                ui.label(RichText::new(t!("page-margins")).strong());
                egui::Grid::new("pw-page-margins").num_columns(4).show(ui, |ui| {
                    length(ui, t!("page-top"), &mut p.top);
                    length(ui, t!("page-bottom"), &mut p.bottom);
                    ui.end_row();
                    length(ui, t!("page-left"), &mut p.left);
                    length(ui, t!("page-right"), &mut p.right);
                    ui.end_row();
                });
                ui.add_space(4.0);
                match mode {
                    Mode::Yokogaki => {
                        let (chars, lines) = pw_export::layout::yokogaki_capacity(p.normalized());
                        ui.label(t!("page-capacity", chars = chars, lines = lines));
                    }
                    Mode::Genko => {
                        ui.label(t!("page-genko"));
                    }
                }
                if ui
                    .add_enabled(p != PageSetup::default_for(mode), egui::Button::new(t!("page-reset")))
                    .clicked()
                {
                    p = PageSetup::default_for(mode);
                }
                ui.add_space(4.0);
                ui.label(note(t!("page-note")));
            });
        self.show_page_setup = open;
        if p != before {
            self.set_page_setup(p);
        }
    }
}
