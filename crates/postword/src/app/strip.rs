//! The strip of a notice above the text. It stays until it is closed. Blue for what is not urgent, yellow for
//! what causes trouble if it is left.

use egui::Ui;
use egui::text::LayoutJob;
use pw_i18n::t;
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};

use super::App;
use crate::update::News;

/// The number of strips shown at a time.
const MOST: usize = 2;

pub(super) struct Strip<'a> {
    pub id: &'static str,
    pub urgent: bool,
    /// The bold text at the start (empty if there is none).
    pub bold: &'a str,
    pub text: &'a str,
    pub go: &'a str,
}

impl Strip<'_> {
    /// Returns whether the `go` button and "Close" were pressed.
    pub fn show(self, ui: &mut Ui) -> (bool, bool) {
        let (mut open, mut close) = (false, false);
        let (fill, icon, mark, ink) =
            if self.urgent { (theme::WARN_TINT, Icon::Warn, theme::WARN, theme::WARN_INK) } else { (theme::AI_TINT, Icon::Info, theme::AI_BLUE, theme::AI_DEEP) };
        egui::Panel::top(self.id)
            .frame(egui::Frame::new().fill(fill).inner_margin(egui::Margin::symmetric(12, 10)))
            .show(ui, |ui| {
                theme::apply_dialog(ui.style_mut());
                ui.horizontal(|ui| {
                    let right = widgets::button_width(ui, ButtonKind::Normal, self.go) + 56.0;
                    let w = (ui.available_width() - right).max(120.0);
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        let mut job = LayoutJob::default();
                        let plain = |font| egui::TextFormat::simple(font, ink);
                        job.append(self.bold, 0.0, plain(theme::bold(13.0)));
                        let gap = if self.bold.is_empty() || !self.bold.ends_with('.') { 0.0 } else { 4.0 };
                        job.append(self.text, gap, plain(egui::FontId::proportional(13.0)));
                        // When it is one line, align its vertical center with the buttons on the right
                        let one = ui.painter().layout_job(LayoutJob { wrap: egui::text::TextWrapping::no_max_width(), ..job.clone() }).size();
                        if one.x + 24.0 < w {
                            ui.add_space((theme::CONTROL_HEIGHT - one.y) / 2.0);
                        }
                        let r = widgets::marked_text(ui, icon, mark, job);
                        // Told to screen readers once, when it appears
                        ui.ctx().accesskit_node_builder(r.id, |n| n.set_live(egui::accesskit::Live::Polite));
                    });
                    open = widgets::button(ui, ButtonKind::Normal, self.go).clicked();
                    close = widgets::icon_button(ui, Icon::Close, &t!("dialog-close")).clicked();
                });
            });
        (open, close)
    }
}

enum Kind {
    Update(News),
    Font,
    Elsewhere,
    Extension,
}

impl App {
    /// The notices above the text. Shows up to two, the most important first.
    pub(super) fn strips(&mut self, ui: &mut Ui) {
        let before = ui.available_rect_before_wrap().top();
        let update = self.update_notice();
        let guard = update.is_some_and(|n| n.guard);
        let all = [
            update.filter(|_| guard).map(Kind::Update),
            self.font_notice_shown().then_some(Kind::Font),
            self.told_elsewhere().then_some(Kind::Elsewhere),
            // Updating Lenpitsu first means the extension has to be updated only once
            update.filter(|_| !guard).map(Kind::Update),
            self.told_old_extension().then_some(Kind::Extension),
        ];
        for k in all.into_iter().flatten().take(MOST) {
            match k {
                Kind::Update(n) => self.update_strip(ui, n),
                Kind::Font => self.font_notice_bar(ui),
                Kind::Elsewhere => self.connection_strip(ui, false),
                Kind::Extension => self.connection_strip(ui, true),
            }
        }
        // Do not move the line being written
        let height = ui.available_rect_before_wrap().top() - before;
        let moved = height - std::mem::replace(&mut self.strips_height, height);
        if moved != 0.0 {
            match &mut self.page_view {
                Some(v) => v.keep_place(moved),
                None => self.canvas.keep_place(self.session.doc(), moved),
            }
        }
    }
}
