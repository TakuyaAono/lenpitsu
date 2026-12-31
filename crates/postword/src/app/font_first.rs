//! The window that suggests getting fonts on the first start (`docs/screens/dialogs/FontFirst.dc.html`),
//! and "Fonts" in the settings (`FontSettings.dc.html`).

use std::collections::BTreeSet;
use std::path::Path;

use pw_i18n::t;
use pw_ui::dialog::{Dialog, FooterButton, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, NoticeKind};

use super::App;
use super::font_get::{Act, Batch, Fetch, Look, all_picked, entry_row, list_problems, mb, own_fonts, own_row, pick, source_heading, usable};
use crate::font_catalog::{Entry, Source, catalog};

/// The open window.
#[derive(Default)]
pub(super) struct FontFirst {
    /// The selected ones.
    picked: BTreeSet<String>,
    /// Finished downloads.
    ended: Option<Batch>,
    height: f32,
}

type Groups = Vec<(&'static Source, Vec<&'static Entry>)>;

/// The fonts for the UI language.
fn offered() -> Groups {
    let lang = pw_i18n::language();
    let mut g = catalog().groups(&lang, &lang);
    for x in &mut g {
        x.1.retain(|e| e.languages.contains(&lang));
    }
    g.retain(|x| !x.1.is_empty());
    g
}

fn total<'a>(list: impl IntoIterator<Item = &'a &'static Entry>) -> String {
    mb(list.into_iter().map(|e| e.bytes()).sum())
}

/// "A and B".
fn listed(names: &[&str]) -> String {
    match names {
        [a, b] => t!("font-first-two", a = *a, b = *b),
        _ => names.join(&t!("list-separator")),
    }
}

impl App {
    /// Called on start. `file`: whether the app was started with a file to open. Shows the window if it was
    /// not suggested before and some suggested fonts are missing.
    pub fn offer_fonts(&mut self, file: bool) {
        let ready = super::settings_window::HAS_UPDATES && self.settings_path.is_some() && !self.fonts_offered && !file && self.recoverable.is_empty();
        let Some(dir) = self.font_dir.as_deref().filter(|_| ready) else { return };
        let picked: BTreeSet<String> = offered().iter().flat_map(|g| &g.1).filter(|e| e.is_recommended() && !usable(dir, e)).map(|e| e.id.clone()).collect();
        if !picked.is_empty() {
            self.font_first = Some(FontFirst { picked, ..FontFirst::default() });
        }
    }

    /// Remembers that it was suggested (it does not appear again). Even if the settings cannot be written, it
    /// does not appear again until the app closes.
    pub(super) fn mark_fonts_offered(&mut self) {
        if !std::mem::replace(&mut self.fonts_offered, true)
            && self.settings_path.is_some()
            && let Err(e) = self.update_settings(|s| s.fonts_offered = true)
        {
            self.notify(t!("embed-save-failed", error = e.to_string()));
        }
    }

    /// A batch of downloads finished. It is shown in the window if it is open, or else in the bottom bar.
    pub(super) fn batch_ended(&mut self, b: Batch) {
        if let Some(w) = &mut self.font_first {
            // After stopping, what was downloaded stays, and the first list comes back
            if !b.stopped {
                w.ended = Some(b);
            }
            return;
        }
        let names = |v: Vec<&Entry>| v.iter().map(|e| e.name()).collect::<Vec<_>>().join(&t!("list-separator"));
        let mut msg = Vec::new();
        if !b.got.is_empty() {
            msg.push(t!("font-get-done", font = names(b.got)));
        }
        if !b.failed.is_empty() {
            msg.push(t!("font-first-failed", fonts = names(b.failed.iter().map(|f| f.0).collect())));
        }
        if !msg.is_empty() {
            self.notify(msg.join(" / "));
        }
    }

    pub(super) fn font_first_window(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        let Some(mut w) = self.font_first.take() else { return };
        let Some(dir) = self.font_dir.clone() else { return };
        let running = self.font_get.batch.as_ref().map(|b| b.list.clone());
        let ended = if running.is_some() { None } else { w.ended.as_ref() };
        let failed: Vec<&'static Entry> = ended.iter().flat_map(|b| &b.failed).map(|f| f.0).collect();
        let choosing = running.is_none() && ended.is_none();
        let groups: Groups = match running.as_ref().or(ended.map(|b| &b.list)) {
            // Only the selected ones stay
            Some(list) => offered().into_iter().map(|(s, v)| (s, v.into_iter().filter(|e| list.iter().any(|x| x.id == e.id)).collect::<Vec<_>>())).filter(|g| !g.1.is_empty()).collect(),
            None => offered(),
        };
        let picked: Vec<&'static Entry> = groups.iter().flat_map(|g| &g.1).copied().filter(|e| w.picked.contains(&e.id) && !usable(&dir, e)).collect();

        let net = t!("font-get-note");
        let (phase, note, texts) = if running.is_some() {
            (1, t!("font-first-goes-on"), vec![t!("font-first-close"), t!("font-get-stop")])
        } else if choosing {
            let get = if picked.is_empty() { t!("font-get") } else { t!("font-first-get", count = picked.len(), size = total(&picked)) };
            (0, net, vec![get, t!("font-first-later")])
        } else if failed.is_empty() {
            (2, String::new(), vec![t!("font-first-start")])
        } else {
            (3, net, vec![t!("font-first-again", size = total(&failed)), t!("dialog-close")])
        };
        let kind = |i| if i == 0 { ButtonKind::Primary } else { ButtonKind::Normal };
        let buttons: Vec<FooterButton> = texts.iter().enumerate().map(|(i, x)| FooterButton { kind: kind(i), text: x, enabled: i > 0 || !choosing || !picked.is_empty() }).collect();
        let title = t!("font-first");
        let d = Dialog {
            // When the window changes its form, choose the first focus again
            id: egui::Id::unique(("pw-font-first", phase)),
            title: &title,
            header: Header::Bar,
            width: 760.0,
            body: Some(w.height),
            note: &note,
            left_button: None,
            buttons: &buttons,
            // Do not start a large download when Enter is pressed by accident
            focus_button: Some(if phase == 0 || phase == 3 { 1 } else { 0 }),
        };
        let mut act = None;
        let g = &mut self.font_get;
        let out = show(ctx, &d, |ui, _| {
            let r = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 18, bottom: 18 }).show(ui, |ui| {
                    let wrapped = |ui: &mut egui::Ui, s: egui::RichText| drop(ui.add(egui::Label::new(s).wrap()));
                    match phase {
                        0 => {
                            let names: Vec<&str> = groups.iter().flat_map(|g| &g.1).filter(|e| e.is_recommended() && !usable(&dir, e)).map(|e| e.name()).collect();
                            // If nothing is left, for example after stopping, show the name of what is
                            // selected now
                            let names = if names.is_empty() { picked.iter().map(|e| e.name()).collect() } else { names };
                            wrapped(ui, theme::body(t!("font-first-body", fonts = listed(&names))));
                            ui.add_space(4.0);
                            wrapped(ui, theme::note(t!("font-first-later-note")));
                        }
                        1 => wrapped(ui, theme::body(t!("font-first-getting"))),
                        2 => wrapped(ui, theme::body(t!("font-first-done"))),
                        _ => {
                            let none = ended.is_some_and(|b| b.got.is_empty());
                            let text = if none { t!("font-first-none") } else { t!("font-first-some", count = failed.len()) };
                            widgets::notice(ui, NoticeKind::Warn, &text);
                        }
                    }
                    for (source, list) in &groups {
                        let all = if choosing { all_picked(&dir, list, &w.picked) } else { None };
                        if source_heading(ui, source, true, all) {
                            act = Some(Act::PickAll(list.clone(), all == Some(false)));
                        }
                        widgets::row_list(ui, |ui| {
                            for (i, e) in list.iter().copied().enumerate() {
                                let look = Look { rule: i > 0, buttons: false, waiting: running.is_some(), pick: choosing.then(|| w.picked.contains(&e.id)), ..Look::FULL };
                                act = entry_row(ui, g, &dir, e, look).or(act.take());
                            }
                        });
                    }
                });
            });
            r.content_size.y
        });
        if (out.inner - w.height).abs() > 0.5 {
            w.height = out.inner;
            ctx.request_discard("font first height");
        }
        if let Some(a) = &act {
            pick(&dir, &mut w.picked, a);
        }
        // "Try again" downloads only the rest
        let start = match (phase, out.button) {
            (0, Some(0)) => Some(picked),
            (3, Some(0)) => Some(failed),
            _ => None,
        };
        if let Some(list) = start {
            self.mark_fonts_offered();
            w.ended = None;
            self.start_offered(list, ctx);
        } else if (phase, out.button) == (1, Some(1)) {
            self.stop_offered();
        } else if out.cancelled || out.button.is_some() {
            self.mark_fonts_offered();
            if !self.dialog_open() {
                self.canvas.focus();
            }
            return;
        }
        self.font_first = Some(w);
    }

    /// "Fonts" in the settings.
    pub(super) fn font_tab(&mut self, ui: &mut egui::Ui) {
        let mut all = self.font_get.all_problems;
        list_problems(ui, &mut all);
        self.font_get.all_problems = all;
        if !catalog().problems.is_empty() {
            ui.add_space(12.0);
        }
        let text = t!("font-add");
        let w = ui.available_width() - widgets::button_width(ui, ButtonKind::Normal, &text) - 16.0;
        let mut open = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.vertical(|ui| {
                ui.set_width(w);
                ui.add(egui::Label::new(theme::body(t!("settings-font-intro"))).wrap());
            });
            open = widgets::button(ui, ButtonKind::Normal, &text).clicked();
        });
        if open {
            self.open_font_get();
        }
        ui.add_space(12.0);
        let Some(dir) = self.font_dir.clone() else { return };
        let shown = |a: &Self, e: &Entry| !matches!(a.fetch_state(e), Fetch::Idle) || a.waiting_for(e);
        let lang = pw_i18n::language();
        let mut groups: Groups = catalog().groups(&lang, &lang);
        for g in &mut groups {
            g.1.retain(|e| shown(self, e));
        }
        groups.retain(|g| !g.1.is_empty());
        let mine: Vec<&'static Entry> = catalog().own().into_iter().filter(|e| shown(self, e)).collect();
        let own = own_fonts(&dir);
        let sum: u64 = groups.iter().flat_map(|g| &g.1).chain(&mine).filter(|e| crate::font_store::installed(&dir, e)).map(|e| e.bytes()).sum::<u64>()
            + own.iter().map(|f| size_of(&f.path)).sum::<u64>();
        ui.horizontal(|ui| {
            ui.label(theme::heading(t!("settings-font-added")));
            if sum > 0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(theme::note(t!("settings-font-size", size = mb(sum)))));
            }
        });
        let look = |i: usize| Look { rule: i > 0, tags: false, name: 170.0, ..Look::FULL };
        let mut act = None;
        let g = &mut self.font_get;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (source, list) in &groups {
                source_heading(ui, source, false, None);
                widgets::row_list(ui, |ui| {
                    for (i, e) in list.iter().copied().enumerate() {
                        act = entry_row(ui, g, &dir, e, Look { waiting: g.waits(e), ..look(i) }).or(act.take());
                    }
                });
            }
            if !mine.is_empty() || !own.is_empty() {
                ui.add_space(12.0);
                ui.label(theme::heading(t!("font-own-group")));
                ui.add_space(8.0);
                widgets::row_list(ui, |ui| {
                    for (i, e) in mine.iter().copied().enumerate() {
                        act = entry_row(ui, g, &dir, e, look(i)).or(act.take());
                    }
                    for (i, f) in own.iter().enumerate() {
                        act = own_row(ui, g, f, i + mine.len() > 0).or(act.take());
                    }
                });
            } else if groups.is_empty() {
                ui.add_space(8.0);
                widgets::row_list(ui, |ui| {
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 18)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(theme::note(t!("settings-font-empty")));
                    });
                });
            }
            if let Some(e) = &g.file_error {
                ui.add_space(8.0);
                widgets::notice(ui, NoticeKind::Error, e);
            }
        });
        ui.add_space(8.0);
        ui.add(egui::Label::new(theme::note(t!("settings-font-where"))).wrap());
        let ctx = ui.ctx().clone();
        self.font_act(act, &dir, &ctx);
    }
}

/// The size of a file, or of the files in a folder.
fn size_of(p: &Path) -> u64 {
    match std::fs::read_dir(p) {
        Ok(d) => d.flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum(),
        Err(_) => std::fs::metadata(p).map_or(0, |m| m.len()),
    }
}
