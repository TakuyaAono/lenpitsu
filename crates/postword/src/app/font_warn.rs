//! The window that tells which fonts could not be included when a document was saved
//! (`docs/screens/dialogs/EmbedWarn.dc.html`).
//!
//! It appears after the document has been written (so that the app cannot crash with the document unsaved
//! while it asks). What has been told is kept in the settings of the PC for each document identifier. It is
//! not written in the document (so that the message does not stop on the PC of a person who receives it).

use std::path::PathBuf;

use pw_export::embed;
use pw_export::fonts::FontBook;
use pw_i18n::t;
use pw_model::FontEmbedding;
use pw_ui::dialog::{Dialog, FooterButton, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind};

use super::App;
use super::files::Pending;
use super::font_embed::{Class, chip, classify};
use super::font_get::{Batch, Fetch};
use super::font_list;
use super::font_use;
use crate::font_catalog::{Entry, catalog};
use crate::settings::EmbedPrefs;

/// One font that could not be included.
#[derive(Clone)]
pub(super) struct Left {
    /// The English family name.
    pub family: String,
    /// It is not known whether it may be redistributed (if false, it may not).
    unknown: bool,
    /// Where it is used.
    note: String,
    /// What to do.
    hint: String,
    /// The version that can be included.
    entry: Option<&'static Entry>,
}

/// What continues after saving.
#[derive(Clone)]
struct Next {
    path: PathBuf,
    then: Option<Pending>,
}

pub(super) struct FontWarn {
    left: Vec<Left>,
    next: Next,
    /// "Do not show font warnings for this document".
    quiet: bool,
    getting: Option<Batch>,
    /// Why it could not be downloaded.
    failed: Option<String>,
}

/// After "OK" in "Choose", save again and continue.
#[derive(Clone)]
pub(super) struct AfterChoice(Next);

/// The message after getting fonts and saving again.
#[derive(Clone)]
pub(super) struct Got {
    fonts: Vec<String>,
    pages: Option<usize>,
    /// Why some could not be downloaded.
    failed: Option<String>,
}

fn join(names: &[String]) -> String {
    names.join(&t!("list-separator"))
}

impl App {
    /// Fonts the user marked as free after checking (fonts that come with Windows are left out even if the
    /// mark remains).
    pub(super) fn free_fonts(&self) -> std::collections::BTreeSet<String> {
        if self.font_classes.is_empty() {
            return Default::default();
        }
        let book = pw_export::fonts::book();
        let free = |n: &&String| book.family(n).is_some_and(|f| classify(f, &book, &self.font_classes).0 == Class::Free);
        self.font_classes.keys().filter(free).cloned().collect()
    }

    /// Those of `names` that may not be redistributed or are not known.
    pub(super) fn left_fonts(&self, names: &[String]) -> Vec<Left> {
        let book: std::sync::Arc<FontBook> = pw_export::fonts::book();
        let doc = self.session.doc();
        let used = if names.is_empty() { Vec::new() } else { font_use::used(doc, &book) };
        let mut out: Vec<Left> = Vec::new();
        for n in names {
            let Some(f) = book.family(n) else {
                // A font included by an earlier version that shows other characters. It is not on this PC, so
                // it could not be made again and was left out If the document refers to it by another name,
                // this PC cannot tell whether it is the same one. If some font is missing, take it to be that
                // one
                let other = |u: &&font_use::Used| u.missing && !names.contains(&u.name);
                if let Some(u) = used.iter().find(|u| u.name == *n).or_else(|| used.iter().find(other))
                    && !out.iter().any(|l| l.family == *n)
                {
                    out.push(Left { unknown: true, note: u.note(), hint: t!("font-embed-missing"), entry: None, family: n.clone() });
                }
                continue;
            };
            let family = f.names[0].clone();
            if out.iter().any(|l| l.family == family) {
                continue;
            }
            let may: Vec<_> = [400, 700].into_iter().filter_map(|w| book.get(&family, w)).map(|l| embed::may_embed(&l)).collect();
            let (restricted, epub) = (may.iter().any(|m| m.restricted), may.iter().all(|m| m.epub));
            let class = classify(f, &book, &self.font_classes).0;
            if epub && class == Class::Free {
                continue;
            }
            let entry = if self.font_dir.is_some() { f.names.iter().find_map(|n| catalog().entry_for(n)) } else { None };
            let hint = match entry {
                Some(e) => t!("embed-get-hint", source = e.source.name.as_str(), size = super::font_get::mb(e.bytes())),
                None if restricted => t!("font-embed-restricted"),
                None if !epub => t!("font-embed-not-editable"),
                None if class == Class::Unknown => t!("font-embed-check"),
                None => t!("embed-may-choose"),
            };
            let note = used.iter().find(|u| !u.math && f.is(&u.name)).map(font_use::Used::note).unwrap_or_default();
            out.push(Left { unknown: epub && class == Class::Unknown, note, hint, entry, family });
        }
        out
    }

    /// Whether font warnings are off for this document.
    pub fn font_warnings_off(&self) -> bool {
        self.embed_prefs.quiet.contains(&self.session.doc().meta.identifier)
    }

    /// Turns the font warnings of this document on or off. The document does not change (remembered only on
    /// this PC).
    pub fn set_font_warnings_off(&mut self, off: bool) {
        if off == self.font_warnings_off() {
            return;
        }
        let meta = &mut self.session.doc_for_ops().meta;
        if meta.identifier.is_empty() {
            meta.identifier = pw_export::new_uuid_urn();
        }
        let id = meta.identifier.clone();
        self.change_embed_prefs(|p| {
            if off {
                p.quiet.insert(id.clone());
            } else {
                p.quiet.remove(&id);
                p.told.retain(|t| t.0 != id);
            }
        });
    }

    /// Changes what is remembered and keeps it. What is in the file is changed in the same way, so that a
    /// choice made in another Lenpitsu window is not lost.
    fn change_embed_prefs(&mut self, change: impl Fn(&mut EmbedPrefs)) {
        change(&mut self.embed_prefs);
        if self.settings_path.is_some()
            && let Err(e) = self.update_settings(|s| change(&mut s.embed))
        {
            self.notify(t!("embed-save-failed", error = e.to_string()));
        }
    }

    /// Remembers the fonts that were told.
    fn remember_told(&mut self, fonts: Vec<String>) {
        let id = self.session.doc().meta.identifier.clone();
        if self.embed_prefs.told_of(&id) != fonts {
            self.change_embed_prefs(|p| p.tell(&id, fonts.clone()));
        }
    }

    /// After saving, shows the window if some fonts could not be included (true if shown; what was going on
    /// continues after the window closes). With `again`, it appears even if everything was told before.
    pub(super) fn warn_left_fonts(&mut self, again: bool, path: PathBuf, then: Option<Pending>) -> bool {
        let embedding = self.session.doc().embedding;
        // With only the reflow version, only those that had been chosen and included
        let watched = if self.reflow_only { embedding == FontEmbedding::Chosen } else { !self.layout_cache.failed() && embedding != FontEmbedding::Never };
        if !watched {
            return false;
        }
        let mut left = self.left_fonts(self.layout_cache.left_out());
        // Fonts still being downloaded are included if the document is saved after that
        let coming: Vec<Left> = left.extract_if(.., |l| l.entry.is_some_and(|e| self.waiting_for(e))).collect();
        if left.is_empty() && !coming.is_empty() && !self.font_warnings_off() {
            let mut names: Vec<&str> = coming.iter().filter_map(|l| l.entry).map(Entry::name).collect();
            names.sort_unstable();
            names.dedup();
            self.notify(t!("font-first-saving", fonts = names.join(&t!("list-separator"))));
        }
        let told = self.embed_prefs.told_of(&self.session.doc().meta.identifier).to_vec();
        // Fonts no longer in use are forgotten (if they are used again, they are told again)
        let still: Vec<String> = told.iter().filter(|n| left.iter().any(|l| l.family == **n)).cloned().collect();
        let new = left.iter().any(|l| !told.contains(&l.family));
        if left.is_empty() || !(new || again) || self.font_warnings_off() {
            if still != told {
                self.remember_told(still);
            }
            return false;
        }
        self.font_warn = Some(FontWarn { left, next: Next { path, then }, quiet: false, getting: None, failed: None });
        true
    }

    /// The text added to the bottom bar after exporting.
    pub(super) fn left_fonts_note(&self) -> Option<String> {
        if self.session.doc().embedding == FontEmbedding::Never {
            return None;
        }
        let names: Vec<String> = self.left_fonts(self.layout_cache.left_out()).iter().map(|l| font_list::shown_name(&l.family)).collect();
        (!names.is_empty()).then(|| t!("embed-left-out", fonts = join(&names)))
    }

    fn close_font_warn(&mut self, w: FontWarn) -> Next {
        self.remember_told(w.left.iter().map(|l| l.family.clone()).collect());
        if w.quiet {
            self.set_font_warnings_off(true);
        }
        w.next
    }

    fn go_on(&mut self, next: Next) {
        match next.then {
            // A change by the AI may have come in while the window was open. Confirm instead of dropping it
            // silently
            Some(p) if self.is_dirty() => self.pending = Some(p),
            Some(p) => self.do_pending(p),
            None => {}
        }
        if !self.dialog_open() {
            self.canvas.focus();
        }
    }

    /// After the "Choose" window closes. Saves again if `chosen`.
    pub(super) fn after_choice(&mut self, a: AfterChoice, chosen: bool) {
        if chosen {
            self.save_checked(a.0.path, self.reflow_only, a.0.then);
        } else {
            self.go_on(a.0);
        }
    }

    /// The message after getting fonts and saving again.
    pub(super) fn tell_got(&mut self, got: &Got) {
        let fonts = join(&got.fonts);
        let now = self.layout_cache.pages();
        self.notify(match (got.pages, now) {
            (Some(old), Some(new)) if old != new => t!("embed-got-pages", fonts = fonts, old = old, new = new),
            _ => t!("embed-got", fonts = fonts),
        });
    }

    /// If some could not be downloaded, the reason is shown in the window that remains.
    pub(super) fn show_get_failure(&mut self, got: Got) {
        if let Some(w) = &mut self.font_warn {
            w.failed = got.failed;
        }
    }

    pub(super) fn font_warn_window(&mut self, ctx: &egui::Context) {
        if self.font_embed.is_some() || self.overwrite.is_some() || self.pending.is_some() {
            return;
        }
        let Some(mut w) = self.font_warn.take() else { return };
        if let Some(mut g) = w.getting.take() {
            let ended = self.step_batch(&mut g, ctx);
            let failed = g.failed.first().map(|f| f.1.clone());
            if !ended {
                w.getting = Some(g);
            } else if g.got.is_empty() {
                w.failed = failed;
            } else {
                let got = Got {
                    fonts: g.got.iter().map(|e| e.name().to_string()).collect(),
                    pages: self.layout_cache.pages(),
                    failed,
                };
                // In a document set to "Choose", a font goes in only if it is added to the fonts to include
                let doc = self.session.doc_for_ops();
                if doc.embedding == FontEmbedding::Chosen {
                    for l in w.left.iter().filter(|l| l.entry.is_some_and(|e| g.got.iter().any(|x| x.id == e.id))) {
                        if !doc.embed_fonts.contains(&l.family) {
                            doc.embed_fonts.push(l.family.clone());
                        }
                    }
                }
                let n = self.close_font_warn(w);
                self.save_with_got(n.path, n.then, got);
                return;
            }
        }
        let entries: Vec<&'static Entry> = {
            // One download can add two fonts (with other fonts between them in the list)
            let mut seen = std::collections::BTreeSet::new();
            w.left.iter().filter_map(|l| l.entry).filter(|e| seen.insert(&e.id)).collect()
        };
        let busy = w.getting.is_some();
        let (title, note) = (t!("embed-warn"), if busy { t!("font-get-note") } else { t!("embed-warn-once") });
        let texts = [if w.failed.is_some() { t!("font-get-again") } else { t!("embed-get") }, t!("embed-pick"), t!("embed-leave"), t!("font-get-stop")];
        let b = |kind, i: usize| FooterButton { kind, text: &texts[i], enabled: true };
        let buttons: Vec<FooterButton> = if busy {
            vec![b(ButtonKind::Normal, 3)]
        } else if entries.is_empty() {
            vec![b(ButtonKind::Primary, 1), b(ButtonKind::Normal, 2)]
        } else {
            vec![b(ButtonKind::Primary, 0), b(ButtonKind::Normal, 1), b(ButtonKind::Normal, 2)]
        };
        let d = Dialog {
            id: egui::Id::unique("pw-font-warn"),
            title: &title,
            header: Header::Bar,
            width: 700.0,
            body: None,
            note: &note,
            left_button: None,
            buttons: &buttons,
            // Enter after Ctrl+S does not start a large download
            focus_button: Some(buttons.len() - 1),
        };
        let progress = w.getting.as_ref().and_then(|g| {
            let e = g.list.get(g.at)?;
            let before: u64 = g.list[..g.at].iter().map(|e| e.bytes()).sum();
            let now = if let Fetch::Running(n) = self.fetch_state(e) { n } else { 0 };
            Some((e.name().to_string(), before + now, g.list.iter().map(|e| e.bytes()).sum::<u64>()))
        });
        let name = self.title.clone();
        let out = show(ctx, &d, |ui, _| {
            ui.add(egui::Label::new(theme::body(t!("embed-warn-body", title = name))).wrap());
            ui.add_space(12.0);
            // Scroll so that the buttons at the bottom are visible even in a low window. With more than 5
            // rows, only the list scrolls
            let room = (ui.ctx().content_rect().height() - 360.0).clamp(62.0, 62.0 * 5.0);
            widgets::row_list(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("pw-font-warn-list").max_height(room).show(ui, |ui| {
                    for (i, l) in w.left.iter().enumerate() {
                        let id = ui.scope_id().with(("font-warn", i));
                        widgets::row(ui, id, i == 0, theme::PAPER, |ui| left_line(ui, l), |_| ());
                    }
                });
            });
            ui.add_space(12.0);
            if let Some((font, done, total)) = progress {
                ui.horizontal(|ui| {
                    ui.label(theme::body(t!("embed-getting", font = font)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(theme::note(t!("font-get-progress", done = super::font_get::mb(done.min(total)), total = super::font_get::mb(total))));
                    });
                });
                let (bar, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), egui::Sense::hover());
                ui.painter().rect_filled(bar, 3, theme::RULE);
                let part = done.min(total) as f32 / total.max(1) as f32;
                ui.painter().rect_filled(egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * part, bar.height())), 3, theme::AI_BLUE);
                return;
            }
            if let Some(reason) = &w.failed {
                widgets::notice(ui, widgets::NoticeKind::Warn, &t!("embed-get-failed", reason = reason.as_str()));
                ui.add_space(12.0);
            }
            quiet_check(ui, &mut w.quiet, &t!("embed-quiet-back"));
        });
        if busy {
            if (out.button.is_some() || out.cancelled)
                && let Some(g) = &mut w.getting
            {
                self.stop_batch(g);
            }
            self.font_warn = Some(w);
            return;
        }
        // Without "Get and include" the numbers shift
        let pressed = out.button.map(|i| if entries.is_empty() { i + 1 } else { i });
        match pressed {
            Some(0) => {
                if w.quiet {
                    self.set_font_warnings_off(true);
                }
                w.failed = None;
                w.getting = Some(self.start_batch(entries, ctx));
                self.font_warn = Some(w);
            }
            Some(1) => {
                let next = self.close_font_warn(w);
                self.open_font_embed_after(AfterChoice(next));
            }
            Some(_) => {
                let next = self.close_font_warn(w);
                self.go_on(next);
            }
            None if out.cancelled => {
                let next = self.close_font_warn(w);
                self.go_on(next);
            }
            None => self.font_warn = Some(w),
        }
    }
}

/// "Do not show font warnings for this document" and the note below it.
pub(super) fn quiet_check(ui: &mut egui::Ui, on: &mut bool, note: &str) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.spacing_mut().interact_size.y = 0.0;
        if widgets::checkbox(ui, *on, &t!("embed-quiet")).clicked() {
            *on = !*on;
        }
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            ui.add(egui::Label::new(theme::note(note)).wrap());
        });
    });
}

fn left_line(ui: &mut egui::Ui, l: &Left) {
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 2.0);
        ui.label(theme::heading(font_list::shown_name(&l.family)));
        if l.unknown {
            chip(ui, &t!("embed-unknown"), theme::WARN_INK, theme::WARN_TINT);
        } else {
            chip(ui, &t!("embed-no"), theme::DELETE_RED, theme::DELETE_TINT);
        }
        if !l.note.is_empty() {
            ui.label(theme::note(&l.note));
        }
    });
    ui.add(egui::Label::new(theme::note(&l.hint)).wrap());
}
