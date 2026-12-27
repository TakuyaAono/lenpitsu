//! The "About Lenpitsu" window: version, license of Lenpitsu, software used.
//!
//! The list of software used is `assets/third-party.json`, made by `make-dist -- --licenses` (the same source
//! as `THIRD-PARTY-LICENSES.txt` in the zip). Only the Rust standard library is added here, at the top.

use std::sync::LazyLock;

use egui::text::LayoutJob;
use egui::{Align2, CornerRadius, FontId, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use pw_i18n::t;
use pw_ui::dialog::{Dialog, Header, show};
use pw_ui::theme;
use pw_ui::widgets::{self, ButtonKind, Icon};
use serde::Deserialize;

use super::App;

/// The list on the left of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Version,
    License,
    Software,
}

const TABS: [Tab; 3] = [Tab::Version, Tab::License, Tab::Software];
const VERSION: &str = env!("LENPITSU_VERSION");
const AUTHOR: &str = "TakuyaAono";
const LICENSE: &str = include_str!("../../../../LICENSE");
/// Height of a row in the list.
const ROW: f32 = 34.0;
/// Width of the column with the item names.
const NAMES: f32 = 124.0;

/// One item of the software used.
#[derive(Deserialize)]
struct Package {
    name: String,
    version: String,
    license: String,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    repository: String,
    os: Vec<String>,
    texts: Vec<usize>,
    /// It comes without a text, so the standard text of the same license is used.
    #[serde(default)]
    standard: bool,
}

#[derive(Deserialize)]
struct List {
    packages: Vec<Package>,
    texts: Vec<String>,
}

/// The list of what goes into the version for this OS. The first (number 0) is the Rust standard library (its
/// name is empty, and is shown in the UI language).
static LIST: LazyLock<List> = LazyLock::new(|| {
    let mut l: List = serde_json::from_str(include_str!("../../assets/third-party.json")).expect("third-party.json の形");
    l.packages.retain(|p| p.os.iter().any(|o| o == std::env::consts::OS));
    let at = l.texts.len();
    l.texts.extend([include_str!("../../assets/rust-license-mit.txt"), include_str!("../../assets/rust-license-apache.txt")].map(str::to_string));
    let rust = Package {
        name: String::new(),
        version: env!("LENPITSU_RUST_VERSION").into(),
        license: "MIT OR Apache-2.0".into(),
        authors: vec!["The Rust Project contributors".into()],
        repository: "https://github.com/rust-lang/rust".into(),
        os: Vec::new(),
        texts: vec![at, at + 1],
        standard: false,
    };
    l.packages.insert(0, rust);
    l
});

impl Package {
    fn title(&self) -> String {
        if self.name.is_empty() { t!("about-software-rust") } else { self.name.clone() }
    }

    /// Whether the name or the license contains `find` (lower case).
    fn matches(&self, find: &str) -> bool {
        self.title().to_lowercase().contains(find) || self.license.to_lowercase().contains(find)
    }
}

/// Details for reporting a problem. What cannot be found out is `None`.
pub(super) struct Report {
    os: Option<Os>,
    scale: String,
    screen: Option<String>,
}

/// Name and version of the OS (`11`, `26100.4652`).
struct Os {
    name: String,
    build: String,
}

/// The open window.
pub(super) struct State {
    tab: Tab,
    os: Option<Os>,
    copied: bool,
    /// "Check for updates" was pressed.
    updates: bool,
    find: String,
    /// The item being looked at in detail (number in the list).
    open: Option<usize>,
    /// Scroll position of the list, and the position to scroll to next.
    top: f32,
    go: Option<f32>,
    /// The row to select next.
    focus: Option<usize>,
}

impl App {
    /// Opens the "About Lenpitsu" window. Always starts from "Version".
    pub fn open_about(&mut self) {
        self.about = Some(State {
            tab: Tab::Version,
            os: os_version(),
            copied: false,
            updates: false,
            find: String::new(),
            open: None,
            top: 0.0,
            go: Some(0.0),
            focus: None,
        });
    }

    /// The way of drawing and the name of the graphics (passed at startup).
    pub fn set_graphics(&mut self, method: &str, name: &str) {
        self.graphics = Some((method.into(), name.into()));
    }

    /// The "About Lenpitsu" window.
    pub(super) fn about_window(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.about.take() else { return };
        let (title, close) = (t!("about-title"), t!("dialog-close"));
        let d = Dialog {
            id: egui::Id::unique("pw-about"),
            title: &title,
            header: Header::Closable(&close),
            width: 860.0,
            body: Some(543.0),
            note: "",
            left_button: None,
            buttons: &[],
            focus_button: None,
        };
        let out = show(ctx, &d, |ui, _| {
            let names = [t!("about-tab-version"), t!("about-tab-license"), t!("about-tab-software")];
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let at = TABS.iter().position(|t| *t == state.tab).unwrap_or(0);
            let (picked, ()) = widgets::with_nav(ui, at, &names, true, |ui| match state.tab {
                Tab::Version => widgets::padded(ui, "pw-about-version", |ui| self.version_tab(ui, &mut state)),
                Tab::License => widgets::padded(ui, "pw-about-license", license_tab),
                Tab::Software => software_tab(ui, &mut state),
            });
            if let Some(i) = picked {
                state.tab = TABS[i];
                state.copied = false;
                state.open = None;
                state.go = Some(state.top);
            }
        });
        if state.updates {
            self.open_settings(super::SettingsTab::Update);
        } else if !out.cancelled {
            self.about = Some(state);
        }
    }

    fn version_tab(&mut self, ui: &mut Ui, state: &mut State) {
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
            let logo = self.logo.get_or_insert_with(|| logo(ui.ctx()));
            ui.painter().image(logo.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.add_space(10.0);
                ui.label(theme::title(t!("app-title")));
                ui.add_space(4.0);
                ui.add(egui::Label::new(theme::note(t!("about-tagline"))).wrap());
            });
        });
        ui.add_space(16.0);
        fact_with(ui, &t!("about-version"), |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.add(egui::Label::new(theme::body(VERSION)).selectable(true));
                if super::settings_window::HAS_UPDATES && widgets::link(ui, &t!("about-check-update")).clicked() {
                    state.updates = true;
                }
            });
        });
        fact(ui, &t!("about-author"), AUTHOR);
        fact(ui, &t!("about-license"), &t!("about-license-mit"));
        ui.add_space(12.0);
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, theme::RULE));
        ui.add_space(16.0);
        ui.label(theme::heading(t!("about-report")));
        ui.add_space(8.0);
        let unknown = t!("about-unknown");
        let pair = |a: &str, b: &str| t!("about-pair", first = a, second = b);
        let report = self.report(ui.ctx(), state.os.take());
        fact(ui, &t!("about-build"), &build().map_or_else(|| t!("about-build-dev"), |(day, id)| format!("{day}\u{3000}{id}")));
        let os = report.os.as_ref().map(|o| {
            let v = pair_brackets(&o.name, &o.build);
            if cfg!(target_pointer_width = "64") { t!("about-os-64", version = v) } else { v }
        });
        fact(ui, os_family(), os.as_deref().unwrap_or(&unknown));
        let language = crate::lang::name(&pw_i18n::language());
        fact(ui, &t!("about-language"), &language);
        let screen = report.screen.as_ref().map(|s| s.replace('x', " × "));
        fact(ui, &t!("about-scale"), &screen.map_or_else(|| report.scale.clone(), |s| pair(&report.scale, &s)));
        let graphics = self.graphics.as_ref().map(|(m, n)| if n.is_empty() { m.clone() } else { pair(m, n) });
        fact(ui, &t!("about-graphics"), graphics.as_deref().unwrap_or(&unknown));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, ButtonKind::Normal, &t!("about-copy")).clicked() {
                ui.ctx().copy_text(self.report_text(&report));
                state.copied = true;
            }
            if state.copied {
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.add_space(7.0);
                    widgets::icon_text(ui, Icon::Check, theme::INSERT_GREEN, theme::note(t!("about-copied")));
                });
            }
        });
        state.os = report.os;
        ui.add_space(12.0);
        ui.add(egui::Label::new(theme::note(t!("about-copy-note"))).wrap());
    }

    fn report(&self, ctx: &egui::Context, os: Option<Os>) -> Report {
        let (per_point, native, size) =
            ctx.input(|i| (i.pixels_per_point, i.viewport().native_pixels_per_point, i.viewport().monitor_size));
        let screen = size.filter(|s| s.x > 0.0).map(|s| {
            let s = s * per_point;
            format!("{}x{}", s.x.round(), s.y.round())
        });
        Report { os, scale: format!("{}%", (native.unwrap_or(per_point) * 100.0).round()), screen }
    }

    /// The text that is copied. In English whatever the UI language, with only what is shown on screen.
    fn report_text(&self, r: &Report) -> String {
        let unknown = || "unknown".to_string();
        let build = build().map_or_else(|| "development build".into(), |(day, id)| format!("{day} {id}"));
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            other => other,
        };
        let os = r.os.as_ref().map_or_else(unknown, |o| format!("{} {} ({}) {arch}", os_family(), o.name, o.build));
        let screen = r.screen.as_ref().map_or_else(|| r.scale.clone(), |s| format!("{}, {s}", r.scale));
        let graphics = self.graphics.as_ref().map_or_else(unknown, |(m, n)| if n.is_empty() { m.clone() } else { format!("{m}, {n}") });
        let language = pw_i18n::language();
        format!("Lenpitsu {VERSION}\nBuild: {build}\nOS: {os}\nDisplay language: {language}\nDisplay: {screen}\nGraphics: {graphics}\n")
    }
}

/// Whether this is a released build (if false, a development build).
pub fn is_release() -> bool {
    build().is_some()
}

/// The date the distribution was made and the short git number (passed by `make-dist`).
fn build() -> Option<(&'static str, &'static str)> {
    option_env!("LENPITSU_BUILD")?.split_once(' ')
}

fn pair_brackets(a: &str, b: &str) -> String {
    if b.is_empty() { a.to_string() } else { t!("about-brackets", main = a, inside = b) }
}

fn os_family() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    }
}

#[cfg(windows)]
fn os_version() -> Option<Os> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::{HSTRING, w};
    const KEY: windows::core::PCWSTR = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let mut text = [0u16; 32];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: writes into our own array, whose size is passed
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, KEY, &HSTRING::from("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) }.ok().ok()?;
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    let number: u32 = String::from_utf16_lossy(&text[..end]).parse().ok()?;
    let mut patch = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: writes into our own 4 bytes
    let found = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, KEY, &HSTRING::from("UBR"), RRF_RT_REG_DWORD, None, Some((&raw mut patch).cast()), Some(&mut size)) }.is_ok();
    let name = if number >= 22000 { "11" } else { "10" };
    Some(Os { name: name.into(), build: if found { format!("{number}.{patch}") } else { number.to_string() } })
}

/// The name of the distribution, and the display system (Wayland or X11, and the name of the desktop).
#[cfg(target_os = "linux")]
fn os_version() -> Option<Os> {
    let text = std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).ok()?;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let screen = if env("WAYLAND_DISPLAY").is_some() { "Wayland" } else { "X11" };
    Some(Os { name: distribution(&text)?, build: env("XDG_CURRENT_DESKTOP").map_or_else(|| screen.to_string(), |d| format!("{screen}, {d}")) })
}

/// `PRETTY_NAME` of `os-release`.
#[cfg(target_os = "linux")]
fn distribution(os_release: &str) -> Option<String> {
    let v = os_release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME="))?;
    Some(v.trim().trim_matches(['"', '\'']).to_string()).filter(|v| !v.is_empty())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn os_version() -> Option<Os> {
    None
}

fn logo(ctx: &egui::Context) -> egui::TextureHandle {
    let png = include_bytes!("../../../../docs/screens/app-icon/lenpitsu-256.png");
    let side = (64.0 * ctx.pixels_per_point()).round() as u32;
    let p = pw_image::decode(png, Some(side)).expect("アイコンの絵");
    let image = egui::ColorImage::from_rgba_unmultiplied([p.width as usize, p.height as usize], &p.rgba);
    ctx.load_texture("pw-about-logo", image, egui::TextureOptions::LINEAR)
}

/// The name of an item, and a value that can be selected and copied.
pub(super) fn fact(ui: &mut Ui, name: &str, value: &str) {
    fact_with(ui, name, |ui| {
        ui.add(egui::Label::new(theme::body(value)).wrap().selectable(true));
    });
}

fn fact_with(ui: &mut Ui, name: &str, value: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let from = ui.cursor().left();
        ui.label(theme::note(name));
        ui.add_space((from + NAMES - ui.cursor().left()).max(8.0));
        ui.vertical(value);
    });
    ui.add_space(6.0);
}

/// License text (can be selected and copied).
fn license_text(ui: &mut Ui, text: &str, name: &str) {
    let r = ui.add(
        egui::TextEdit::multiline(&mut &*text)
            .font(FontId::monospace(12.0))
            .margin(egui::Margin::symmetric(12, 10))
            .background_color(theme::FOOTER)
            .desired_rows(1)
            .desired_width(f32::INFINITY),
    );
    ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
}

fn license_tab(ui: &mut Ui) {
    ui.add(egui::Label::new(theme::body(t!("about-license-intro"))).wrap());
    ui.add_space(6.0);
    ui.add(egui::Label::new(theme::note(t!("about-license-note"))).wrap());
    ui.add_space(12.0);
    license_text(ui, LICENSE.trim_end(), &t!("about-tab-license"));
}

fn software_tab(ui: &mut Ui, state: &mut State) {
    let area = ui.max_rect().shrink2(vec2(24.0, 0.0));
    if let Some(p) = state.open.and_then(|i| LIST.packages.get(i)) {
        let mut top = ui.new_child(egui::UiBuilder::new().max_rect(area.with_min_y(area.top() + 16.0)));
        if back_button(&mut top).clicked() {
            state.focus = state.open.take();
            state.go = Some(state.top);
        }
        let rest = ui.max_rect().with_min_y(top.min_rect().bottom());
        let mut rest = ui.new_child(egui::UiBuilder::new().max_rect(rest));
        rest.set_clip_rect(rest.max_rect().intersect(ui.clip_rect()));
        // Each item opened is shown from the very top
        widgets::padded(&mut rest, &format!("pw-about-package {} {}", p.name, p.version), |ui| package(ui, p));
        return;
    }
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area.shrink2(vec2(0.0, 20.0))));
    let ui = &mut ui;
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.add(egui::Label::new(theme::note(t!("about-software-intro"))).wrap());
    ui.add_space(10.0);
    let find = state.find.trim().to_lowercase();
    let mut shown: Vec<usize> = (0..LIST.packages.len()).filter(|i| LIST.packages[*i].matches(&find)).collect();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let hint = t!("about-software-find");
        let width = ui.available_width() - 84.0;
        if widgets::text_field(ui, width, &mut state.find, &hint, &hint, false).changed() {
            state.go = Some(0.0);
            let find = state.find.trim().to_lowercase();
            shown = (0..LIST.packages.len()).filter(|i| LIST.packages[*i].matches(&find)).collect();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(theme::note(t!("about-software-count", count = shown.len())));
        });
    });
    ui.add_space(10.0);
    let frame = ui.available_rect_before_wrap();
    ui.painter().rect_stroke(frame, CornerRadius::same(8), Stroke::new(1.0, theme::RULE), StrokeKind::Inside);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(frame.shrink(1.0)));
    let ui = &mut ui;
    if shown.is_empty() {
        let at = frame.shrink(12.0);
        ui.new_child(egui::UiBuilder::new().max_rect(at)).label(theme::note(t!("about-software-none")));
        return;
    }
    let height = ui.max_rect().height();
    move_by_key(ui, state, &shown, height);
    let mut scroll = egui::ScrollArea::vertical().id_salt("pw-about-list").auto_shrink(false);
    if let Some(y) = state.go.take() {
        scroll = scroll.vertical_scroll_offset(y);
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    let out = scroll.show_rows(ui, ROW, shown.len(), |ui, rows| {
        for n in rows {
            if row(ui, shown[n], n > 0).clicked() {
                state.open = Some(shown[n]);
            }
        }
    });
    state.top = out.state.clamped_offset().y;
    if let Some(i) = state.focus.take() {
        ui.memory_mut(|m| m.request_focus(row_id(i)));
    }
}

fn row_id(package: usize) -> egui::Id {
    egui::Id::unique(("pw-about-row", package))
}

/// The up and down arrows move the selected row, scrolling to rows that are not visible.
fn move_by_key(ui: &Ui, state: &mut State, shown: &[usize], height: f32) {
    let Some(focused) = ui.memory(|m| m.focused()) else { return };
    let Some(at) = shown.iter().position(|i| row_id(*i) == focused) else { return };
    let filter = egui::EventFilter { vertical_arrows: true, ..Default::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(focused, filter));
    let (up, down) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown)));
    let to = match (up, down) {
        (true, false) => at.saturating_sub(1),
        (false, true) => (at + 1).min(shown.len() - 1),
        _ => return,
    };
    let y = to as f32 * ROW;
    let top = state.top.min(y).max(y + ROW - height);
    if top != state.top {
        state.go = Some(top);
    }
    state.focus = Some(shown[to]);
}

/// Text with its end cut off so that it fits in one line.
fn cut(ui: &Ui, text: &str, font: FontId, color: egui::Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

fn row(ui: &mut Ui, package: usize, line: bool) -> egui::Response {
    let p = &LIST.packages[package];
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let mut r = ui.interact(rect, row_id(package), Sense::click());
    let title = p.title();
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{title}, {}, {}", p.version, p.license)));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, theme::KINARI);
    }
    if line {
        ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, theme::RULE));
    }
    // When narrow, the license column is not shown (it can be seen by opening the item)
    let wide = rect.width() >= 480.0;
    let (left, right) = (rect.left() + 12.0, rect.right() - 32.0);
    let version_at = if wide { left + rect.width() * 0.44 } else { right - 92.0 };
    let license_at = version_at + 96.0;
    let mut cells = vec![
        (left, cut(ui, &title, theme::bold(14.0), theme::INK, version_at - left - 12.0)),
        (version_at, cut(ui, &p.version, FontId::proportional(13.0), theme::INK_SOFT, 88.0)),
    ];
    if wide {
        cells.push((license_at, cut(ui, &p.license, FontId::proportional(13.0), theme::INK, right - license_at)));
    }
    let elided = cells.iter().any(|(_, g)| g.elided);
    for (x, g) in cells {
        let at = Align2::LEFT_CENTER.anchor_size(pos2(x, rect.center().y), g.size()).min;
        ui.painter().galley(at, g, theme::INK);
    }
    Icon::Right.paint(ui.painter(), pos2(rect.right() - 24.0, rect.center().y - 6.0), theme::INK_SOFT);
    if r.has_focus() {
        widgets::focus_ring(ui, rect.shrink(3.0));
    }
    if elided {
        r = r.on_hover_text(format!("{title} {}\n{}", p.version, p.license));
    }
    r
}

fn back_button(ui: &mut Ui) -> egui::Response {
    widgets::small_icon_button(ui, Icon::Left, Some(&t!("about-software-back")), &t!("about-software-back"))
}

/// The detailed view of one item.
fn package(ui: &mut Ui, p: &Package) {
    ui.add(egui::Label::new(theme::title(format!("{} {}", p.title(), p.version))).wrap().selectable(true));
    ui.add_space(12.0);
    fact(ui, &t!("about-license"), &p.license);
    if !p.authors.is_empty() {
        fact(ui, &t!("about-author"), &p.authors.join(", "));
    }
    if !p.repository.is_empty() {
        fact_with(ui, &t!("about-software-source"), |ui| {
            if p.repository.starts_with("https://") {
                ui.add(egui::Hyperlink::from_label_and_url(theme::body(&p.repository).color(theme::AI_BLUE), &p.repository).open_in_new_tab(true));
            } else {
                ui.add(egui::Label::new(theme::body(&p.repository)).wrap().selectable(true));
            }
        });
    }
    ui.add_space(6.0);
    if p.standard {
        ui.add(egui::Label::new(theme::note(t!("about-software-standard"))).wrap());
        ui.add_space(8.0);
    }
    for (n, i) in p.texts.iter().enumerate() {
        if n > 0 {
            ui.add_space(12.0);
            ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, theme::RULE_STRONG));
            ui.add_space(12.0);
        }
        license_text(ui, &LIST.texts[*i], &t!("about-license"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn distribution_name() {
        let name = super::distribution;
        assert_eq!(name("NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 24.04.5 LTS\"\n").as_deref(), Some("Ubuntu 24.04.5 LTS"));
        assert_eq!(name("PRETTY_NAME=Arch\n").as_deref(), Some("Arch"));
        assert_eq!(name("ID=x\nPRETTY_NAME=\n"), None);
    }

    /// Every item in the list has a text, and its name and version are in `Cargo.lock`.
    #[test]
    fn every_package_has_a_text_and_is_in_the_lock_file() {
        let lock: toml::Table = include_str!("../../../../Cargo.lock").parse().unwrap();
        let locked: Vec<(&str, &str)> =
            lock["package"].as_array().unwrap().iter().map(|p| (p["name"].as_str().unwrap(), p["version"].as_str().unwrap())).collect();
        assert!(LIST.packages.len() > 200);
        for p in &LIST.packages {
            assert!(!p.texts.is_empty() && p.texts.iter().all(|i| !LIST.texts[*i].trim().is_empty()), "{}", p.name);
            assert!(!p.version.is_empty() && !p.license.contains('/'), "{}", p.name);
            assert!(!p.authors.iter().any(|a| a.contains('@')), "{}", p.name);
            if !p.name.is_empty() {
                assert!(locked.contains(&(&p.name, &p.version)), "{} {}", p.name, p.version);
            }
        }
        let names: Vec<_> = LIST.packages.iter().map(|p| p.name.to_lowercase()).collect();
        assert!(names.is_sorted());
    }

    #[test]
    fn the_author_is_in_the_license() {
        assert!(LICENSE.contains(AUTHOR));
    }
}
