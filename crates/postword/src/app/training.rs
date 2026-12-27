//! The guide to the setting that keeps your input from being used for training. Shown before going on when
//! "Connect" or the login to ChatGPT is pressed. It can be opened from the link any number of times.
//!
//! Lenpitsu can neither change that setting nor read it. It only shows the steps, and does not say "it is not
//! used".

use egui::Id;
use pw_i18n::t;
use pw_ui::dialog::{Dialog, FooterButton, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind};

use super::App;
use crate::clients::Definition;
use crate::clients::def::Training;

/// The date the steps were checked (year, month, day). When the steps or links are corrected, correct this
/// too.
const CHECKED: (i64, i64, i64) = (2026, 12, 26);

impl Training {
    /// The page where the setting is changed. No link that opens the setting of ChatGPT directly has been
    /// found.
    fn page(self) -> &'static str {
        match self {
            Self::Claude => "https://claude.ai/settings/data-privacy-controls",
            Self::ChatGpt => "https://chatgpt.com/",
        }
    }

    fn official(self) -> &'static str {
        match self {
            Self::Claude => "https://privacy.claude.com/en/articles/12109829-how-do-i-change-my-model-improvement-privacy-settings",
            Self::ChatGpt => "https://help.openai.com/ja-jp/articles/7730893-how-do-i-manage-my-data-in-chatgpt",
        }
    }

    fn steps(self) -> [String; 2] {
        match self {
            Self::Claude => [t!("training-claude-1"), t!("training-claude-2")],
            Self::ChatGpt => [t!("training-chatgpt-1"), t!("training-chatgpt-2")],
        }
    }
}

/// The guidance that is open.
pub(super) struct Guide {
    side: Training,
    /// What to do when going on. `None` when opened from the link.
    next: Option<Next>,
}

enum Next {
    /// Connects to this app.
    Connect(Box<Definition>),
    /// Logs in to ChatGPT.
    SignIn,
}

impl Guide {
    pub(super) fn look(side: Training) -> Self {
        Self { side, next: None }
    }

    pub(super) fn before(side: Training, d: Definition) -> Self {
        Self { side, next: Some(Next::Connect(Box::new(d))) }
    }

    pub(super) fn before_sign_in() -> Self {
        Self { side: Training::ChatGpt, next: Some(Next::SignIn) }
    }
}

impl App {
    /// If "Connect" was pressed in "Connecting AI", shows the guidance before registering.
    pub(super) fn guide_asked_client(&mut self) {
        if let Some(d) = self.clients.take_asked() {
            let side = d.training.unwrap_or(Training::Claude);
            self.guide = Some(Guide::before(side, d));
        }
    }

    pub(super) fn training_window(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        let Some(mut g) = self.guide.take() else { return };
        let (title, close) = (t!("training-title"), t!("dialog-close"));
        let signing_in = matches!(g.next, Some(Next::SignIn));
        let (ok, note) = if signing_in { (t!("training-sign-in"), t!("proof-note-browser")) } else { (t!("client-connect"), String::new()) };
        let cancel = t!("confirm-cancel");
        let button = |kind, text| FooterButton { kind, text, enabled: true };
        let (two, one) = ([button(ButtonKind::Primary, &ok), button(ButtonKind::Normal, &cancel)], [button(ButtonKind::Primary, &close)]);
        let d = Dialog {
            id: Id::unique("pw-training"),
            title: &title,
            header: Header::Closable(&close),
            width: 560.0,
            body: None,
            note: &note,
            left_button: None,
            buttons: if g.next.is_some() { &two } else { &one },
            focus_button: Some(0),
        };
        let out = show(ctx, &d, |ui, _| {
            widgets::fitted(ui, "pw-training", |ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                let intro = if g.next.is_some() { t!("training-intro") + &t!("training-first") } else { t!("training-intro") };
                ui.add(egui::Label::new(theme::body(intro)).wrap());
                if g.next.is_none() {
                    let now = usize::from(g.side == Training::ChatGpt);
                    if let Some(i) = widgets::segmented_fit(ui, now, &["Claude", "ChatGPT"]) {
                        g.side = if i == 1 { Training::ChatGpt } else { Training::Claude };
                    }
                }
                for (i, text) in g.side.steps().into_iter().enumerate() {
                    crate::clients::step(ui, i + 1, |ui| {
                        ui.add(egui::Label::new(theme::body(text)).wrap());
                    });
                }
                // It does apply to conversations in Codex, so it is not shown when connecting
                if g.side == Training::ChatGpt && !matches!(g.next, Some(Next::Connect(_))) {
                    ui.add(egui::Label::new(theme::note(t!("training-chatgpt-note"))).wrap());
                }
                let date = t!("history-date-year", year = CHECKED.0.to_string(), month = CHECKED.1, day = CHECKED.2);
                ui.add(egui::Label::new(theme::note(t!("training-checked", date = date))).wrap());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let page = if g.side == Training::Claude { t!("training-open") } else { t!("training-open-chatgpt") };
                    let mut open = None;
                    if widgets::button(ui, ButtonKind::Normal, &page).clicked() {
                        open = Some(g.side.page());
                    }
                    if widgets::link(ui, &t!("training-official")).clicked() {
                        open = Some(g.side.official());
                    }
                    if let Some(url) = open {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                });
            });
        });
        match (out.button, g.next.take()) {
            (Some(0), Some(Next::Connect(d))) => self.clients.connect(ctx, *d),
            (Some(0), Some(Next::SignIn)) => self.sign_in_after_guide(),
            (None, next) if !out.cancelled => self.guide = Some(Guide { next, ..g }),
            _ => {}
        }
    }
}
