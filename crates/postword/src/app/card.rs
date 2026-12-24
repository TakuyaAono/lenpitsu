//! The card that shows one AI proposal in the writing view of manuscript paper. Shown to the left of the line
//! of characters, without shifting the lines on the paper.

use egui::{Id, Rect, vec2};
use pw_canvas::Suggestion;
use pw_i18n::t;
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind};

use super::App;
use super::popup::{finish, frame, place_beside};
use crate::ai::PanelAction;

const WIDTH: f32 = 300.0;
/// If the text of a proposal is taller than this, it scrolls inside the card.
const TEXT_MAX: f32 = 220.0;

/// State of the card.
pub(super) struct Card {
    key: (String, usize),
    height: f32,
}

impl App {
    /// The card of the open proposal. `view` is the visible range of the text.
    pub(super) fn suggestion_card(&mut self, ctx: &egui::Context, view: Rect) {
        let doc = self.session.doc();
        let open = self.canvas.open_card(doc).filter(|_| self.page_view.is_none() && !self.dialog_open());
        let Some((n, total, at, s)) = open.map(|(n, t, r, s)| (n, t, r, s.clone())) else {
            self.card = None;
            return;
        };
        // Pressing the mark that opened it is not taken for "pressed somewhere else"
        let opened = self.card.as_ref().is_none_or(|c| c.key != s.key);
        let mut card = self.card.take().filter(|_| !opened).unwrap_or(Card { key: s.key.clone(), height: 150.0 });
        let Suggestion { label, .. } = &s;
        let mut done = None;
        let pos = place_beside(at.expand2(vec2(8.0, 0.0)), view, vec2(WIDTH, card.height));
        let area = egui::Area::new(Id::unique("pw-suggestion")).order(egui::Order::Foreground).fixed_pos(pos).constrain(true).show(ctx, |ui| {
            theme::apply_dialog(ui.style_mut());
            frame(12.0, theme::DIALOG_RADIUS).show(ui, |ui| {
                ui.set_width(WIDTH - 24.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(theme::note(t!("sheet-suggestion-of", n = n, total = total)));
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(theme::note(label).color(theme::AI_BLUE)).truncate());
                        });
                    });
                });
                egui::ScrollArea::vertical().max_height(TEXT_MAX).show(ui, |ui| {
                    let text = s.layout(ui, ui.available_width(), 1.0);
                    ui.label(text);
                });
                ui.horizontal(|ui| {
                    if widgets::button(ui, ButtonKind::Primary, &t!("accept")).on_hover_text(t!("suggest-accept-tip")).clicked() {
                        done = Some(PanelAction::Accept(s.key.0.clone(), Some(s.key.1)));
                    }
                    if widgets::button(ui, ButtonKind::Normal, &t!("reject")).on_hover_text(t!("suggest-reject-tip")).clicked() {
                        done = Some(PanelAction::Reject(s.key.0.clone(), Some(s.key.1)));
                    }
                });
            });
        });
        finish(ctx, &area.response, label, &mut card.height);
        let outside = !opened && area.response.clicked_elsewhere();
        self.card = Some(card);
        if let Some(a) = done {
            self.canvas.next_card(self.session.doc());
            self.ai_action(a);
            self.canvas.focus();
        } else if outside {
            self.canvas.close_card();
        }
    }
}
