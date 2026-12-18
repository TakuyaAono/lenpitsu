//! M0 technical validation: a minimal canvas for finding out how far egui/winit can handle a Japanese IME.
//!
//! Like our own canvas (pw-canvas), it does not use the TextEdit of egui, but
//! receives key and IME events directly and draws by itself. Points to check:
//!
//! 1. Can the composition string be received and shown provisionally at the caret with an underline
//! 2. Can the committed string be received (without the commit key arriving twice)
//! 3. Can clause boundaries and the focused clause be known (winit passes only a "cursor range")
//! 4. Can the candidate window appear beside the caret (horizontal) or to the right of the column (vertical)
//! 5. Does reconversion work (select committed characters and press the Convert key)
//!
//! A log of events is shown on the right.
//!
//! Arguments for automated trials: `--log <file>` also appends events to a file, and
//! `--vertical` starts in vertical writing. The canvas gets focus at startup.
//! `--raw` records every event that arrives, whether or not the canvas has focus (for diagnosis).
//!
//! With `--tsf`, input is received with our own `tsf-ime` (which handles TSF on Windows directly) instead of
//! the IME support of winit. This checks clause boundaries (the thin underline breaks at each clause), the
//! position of the candidate window in vertical writing, and reconversion.

use std::collections::VecDeque;
use std::time::Instant;

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 700.0]).with_title("連筆 M0 IME 検証"),
        ..Default::default()
    };
    eframe::run_native("renpitsu-ime-probe", options, Box::new(|cc| Ok(Box::new(Probe::new(cc)))))
}

fn arg_value(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn install_japanese_font(ctx: &egui::Context) -> String {
    // For validation. The product will use the bundled Noto (SIL OFL)
    for (path, index) in [
        // egui does not handle the axes of variable fonts and draws the default instance (very thin in Noto
        // Sans JP), so prefer Yu Gothic
        ("C:/Windows/Fonts/YuGothM.ttc", 0),
        ("C:/Windows/Fonts/NotoSansJP-VF.ttf", 0),
        ("C:/Windows/Fonts/msgothic.ttc", 0),
    ] {
        if let Ok(data) = std::fs::read(path) {
            let mut fd = egui::FontData::from_owned(data);
            fd.index = index;
            ctx.add_font(egui::epaint::text::FontInsert::new(
                "ja",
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
            return path.to_string();
        }
    }
    "（日本語フォントが見つからない）".into()
}

struct Probe {
    font_path: String,
    /// Text (handled in chars).
    text: Vec<char>,
    caret: usize,
    /// The composition string and the focused range (in chars).
    preedit: String,
    preedit_range: Option<std::ops::Range<usize>>,
    vertical: bool,
    font_size: f32,
    log: VecDeque<String>,
    started: Instant,
    commits: usize,
    text_events_while_composing: usize,
    /// File to append events to (`--log`).
    log_file: Option<std::fs::File>,
    /// Puts focus on the canvas in the first frame.
    focus_on_start: bool,
    /// For diagnosis (`--raw`): records every key, text and IME event that arrives, whether or not the canvas
    /// has focus.
    raw: bool,
    /// Window focus of the OS (recorded when it changes).
    os_focused: Option<bool>,
    /// Whether IME output (the condition for egui-winit to call set_ime_allowed(true)) was given for the
    /// first time.
    ime_output_sent: bool,
    /// `--tsf`: input that handles TSF directly (tsf-ime).
    #[cfg(windows)]
    tsf: Option<tsf_ime::TsfIme>,
    /// Explanation when tsf-ime failed to initialize.
    tsf_error: Option<String>,
}

#[cfg(windows)]
fn create_tsf(cc: &eframe::CreationContext<'_>) -> Result<tsf_ime::TsfIme, String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = cc.window_handle().map_err(|e| format!("ウィンドウハンドルが取れない: {e}"))?;
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return Err("Win32 のウィンドウではない".into());
    };
    tsf_ime::TsfIme::new(h.hwnd.get()).map_err(|e| e.to_string())
}

impl Probe {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let font_path = install_japanese_font(&cc.egui_ctx);
        let use_tsf = std::env::args().any(|a| a == "--tsf");
        #[cfg(windows)]
        let (tsf, tsf_error) = if use_tsf {
            match create_tsf(cc) {
                Ok(t) => (Some(t), None),
                Err(e) => (None, Some(e)),
            }
        } else {
            (None, None)
        };
        #[cfg(not(windows))]
        let tsf_error = use_tsf.then(|| "tsf-ime は Windows 専用".to_string());
        let mut probe = Self {
            font_path,
            text: "ここに入力して確かめる。".chars().collect(),
            caret: 12,
            preedit: String::new(),
            preedit_range: None,
            vertical: false,
            font_size: 26.0,
            log: VecDeque::new(),
            started: Instant::now(),
            commits: 0,
            text_events_while_composing: 0,
            log_file: arg_value("--log").map(|p| {
                std::fs::OpenOptions::new().create(true).append(true).open(&p).unwrap_or_else(|e| panic!("{p} を開けない: {e}"))
            }),
            focus_on_start: true,
            raw: std::env::args().any(|a| a == "--raw"),
            os_focused: None,
            ime_output_sent: false,
            #[cfg(windows)]
            tsf,
            tsf_error,
        }
        .with_vertical(std::env::args().any(|a| a == "--vertical"));
        #[cfg(windows)]
        if let Some(t) = &probe.tsf {
            // Put the initial text into the TSF document
            let _ = t.replace(0..0, &probe.text.iter().collect::<String>());
            let _ = t.take_events();
            probe.log("tsf-ime を使う（winit の IME は使わない）".into());
        }
        if let Some(e) = probe.tsf_error.clone() {
            probe.log(format!("tsf-ime を初期化できない: {e}"));
        }
        probe
    }

    fn with_vertical(mut self, v: bool) -> Self {
        self.vertical = v;
        self
    }

    fn log(&mut self, s: String) {
        let t = self.started.elapsed().as_secs_f32();
        if let Some(f) = &mut self.log_file {
            use std::io::Write as _;
            let _ = writeln!(f, "{t:8.2}s  {s}");
        }
        self.log.push_front(format!("{t:8.2}s  {s}"));
        self.log.truncate(200);
    }

    fn insert(&mut self, s: &str) {
        for c in s.chars() {
            if c == '\r' {
                continue;
            }
            self.text.insert(self.caret, c);
            self.caret += 1;
        }
    }

    /// Returns the position (top left) of each character of the text, and the caret position at the end.
    fn layout(&self, area: Rect, chars: &[char]) -> (Vec<Pos2>, Pos2) {
        let s = self.font_size * 1.15;
        let mut out = Vec::with_capacity(chars.len());
        let (mut col, mut row) = (0f32, 0f32);
        let per_line = if self.vertical {
            ((area.height() - 20.0) / s).floor().max(1.0)
        } else {
            ((area.width() - 20.0) / s).floor().max(1.0)
        };
        let pos = |col: f32, row: f32| {
            if self.vertical {
                // From the top right downward, columns going left
                Pos2::new(area.right() - 10.0 - (col + 1.0) * s * 1.5, area.top() + 10.0 + row * s)
            } else {
                Pos2::new(area.left() + 10.0 + row * s, area.top() + 10.0 + col * s * 1.5)
            }
        };
        for &c in chars {
            if c == '\n' {
                out.push(pos(col, row));
                col += 1.0;
                row = 0.0;
                continue;
            }
            if row >= per_line {
                col += 1.0;
                row = 0.0;
            }
            out.push(pos(col, row));
            row += 1.0;
        }
        if row >= per_line {
            col += 1.0;
            row = 0.0;
        }
        (out, pos(col, row))
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        #[cfg(windows)]
        if let Some(tsf) = self.tsf.take() {
            self.editor_tsf(ui, &tsf);
            self.tsf = Some(tsf);
            return;
        }
        let id = ui.make_persistent_id("probe-editor");
        let size = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::Text);
        if response.clicked() || self.focus_on_start {
            ui.memory_mut(|m| m.request_focus(id));
        }
        ui.ctx().check_for_id_clash(id, rect, "probe");
        let resp = ui.interact(rect, id, Sense::focusable_noninteractive());
        let focused = ui.memory(|m| m.has_focus(id));
        let (os_focused, raw_events) = ui.input(|i| (i.focused, if self.raw { i.events.clone() } else { Vec::new() }));
        if self.os_focused != Some(os_focused) {
            self.os_focused = Some(os_focused);
            self.log(format!("OS のウィンドウフォーカス: {os_focused}"));
        }
        for ev in raw_events {
            match ev {
                egui::Event::Key { key, pressed: true, .. } => self.log(format!("raw Key {key:?}")),
                egui::Event::Text(t) => self.log(format!("raw Text {t:?}")),
                egui::Event::Ime(e) => self.log(format!("raw Ime {e:?}")),
                egui::Event::WindowFocused(b) => self.log(format!("raw WindowFocused {b}")),
                _ => {}
            }
        }
        if focused && self.focus_on_start {
            self.focus_on_start = false;
            self.log("編集面にフォーカス".into());
        } else if self.focus_on_start {
            ui.ctx().request_repaint();
        }
        if focused {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false },
                )
            });
            let events = ui.input(|i| i.events.clone());
            let composing = !self.preedit.is_empty();
            for ev in events {
                match ev {
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, active_range_chars }) => {
                        self.log(format!("Preedit {text:?} 注目範囲 {active_range_chars:?}"));
                        self.preedit = text;
                        self.preedit_range = active_range_chars;
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                        self.commits += 1;
                        self.log(format!("Commit {text:?}"));
                        self.insert(&text);
                        self.preedit.clear();
                        self.preedit_range = None;
                    }
                    egui::Event::Ime(other) => self.log(format!("IME {other:?}")),
                    egui::Event::Text(t) => {
                        if composing {
                            self.text_events_while_composing += 1;
                            self.log(format!("Text {t:?}（変換中に届いた。二重入力の恐れ）"));
                        } else {
                            self.log(format!("Text {t:?}"));
                            self.insert(&t);
                        }
                    }
                    egui::Event::Key { key, pressed: true, modifiers, .. } => {
                        if !self.preedit.is_empty() {
                            self.log(format!("Key {key:?}（変換中、無視）"));
                            continue;
                        }
                        match key {
                            egui::Key::ArrowLeft if !self.vertical => self.caret = self.caret.saturating_sub(1),
                            egui::Key::ArrowRight if !self.vertical => self.caret = (self.caret + 1).min(self.text.len()),
                            egui::Key::ArrowUp if self.vertical => self.caret = self.caret.saturating_sub(1),
                            egui::Key::ArrowDown if self.vertical => self.caret = (self.caret + 1).min(self.text.len()),
                            egui::Key::Backspace if self.caret > 0 => {
                                self.caret -= 1;
                                self.text.remove(self.caret);
                            }
                            egui::Key::Delete if self.caret < self.text.len() => {
                                self.text.remove(self.caret);
                            }
                            egui::Key::Enter => self.insert("\n"),
                            egui::Key::Home => self.caret = 0,
                            egui::Key::End => self.caret = self.text.len(),
                            _ => {}
                        }
                        let _ = modifiers;
                    }
                    _ => {}
                }
            }
        }

        // Drawing
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::from_rgb(252, 251, 247));
        painter.rect_stroke(
            rect,
            4.0,
            Stroke::new(if focused { 2.0 } else { 1.0 }, if focused { Color32::from_rgb(60, 110, 200) } else { Color32::GRAY }),
            egui::StrokeKind::Inside,
        );
        let mut shown: Vec<char> = self.text[..self.caret].to_vec();
        let pre: Vec<char> = self.preedit.chars().collect();
        shown.extend(&pre);
        shown.extend(&self.text[self.caret..]);
        let (pos, end) = self.layout(rect, &shown);
        let font = FontId::proportional(self.font_size);
        let s = self.font_size * 1.15;
        for (i, (&c, &p)) in shown.iter().zip(&pos).enumerate() {
            if c == '\n' {
                continue;
            }
            let in_pre = i >= self.caret && i < self.caret + pre.len();
            let color = if in_pre { Color32::from_rgb(20, 60, 160) } else { Color32::BLACK };
            painter.text(p + Vec2::splat(s / 2.0), egui::Align2::CENTER_CENTER, c, font.clone(), color);
            if in_pre {
                let k = i - self.caret;
                let active = self.preedit_range.as_ref().is_some_and(|r| r.contains(&k));
                let w = if active { 3.0 } else { 1.0 };
                let (a, b) = if self.vertical {
                    (p + Vec2::new(s + 2.0, 0.0), p + Vec2::new(s + 2.0, s))
                } else {
                    (p + Vec2::new(0.0, s + 2.0), p + Vec2::new(s, s + 2.0))
                };
                painter.line_segment([a, b], Stroke::new(w, Color32::from_rgb(20, 60, 160)));
            }
        }
        // Caret (the start of the focused range during a composition, or else the end of the composition
        // string)
        let caret_index = self.caret
            + match &self.preedit_range {
                Some(r) => r.start,
                None => pre.len(),
            };
        let caret_pos = pos.get(caret_index).copied().unwrap_or(end);
        let caret_rect = if self.vertical {
            Rect::from_min_size(caret_pos, Vec2::new(s, 2.0))
        } else {
            Rect::from_min_size(caret_pos, Vec2::new(2.0, s))
        };
        if focused {
            painter.rect_filled(caret_rect, 0.0, Color32::from_rgb(200, 40, 40));
            // Position of the candidate window: wanted at the caret in horizontal writing, and to the right
            // of the column in vertical writing
            let cursor_rect = if self.vertical {
                Rect::from_min_size(caret_pos + Vec2::new(s + 4.0, 0.0), Vec2::new(2.0, s))
            } else {
                caret_rect
            };
            let to_global = ui.ctx().layer_transform_to_global(ui.layer_id()).unwrap_or_default();
            if !self.ime_output_sent {
                self.ime_output_sent = true;
                self.log("IME 出力を設定（egui-winit が set_ime_allowed(true) を呼ぶ条件）".into());
            }
            ui.output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    purpose: egui::IMEPurpose::Normal,
                    rect: to_global * rect,
                    cursor_rect: to_global * cursor_rect,
                    should_interrupt_composition: false,
                });
            });
        }
        let _ = resp;
    }
}

#[cfg(windows)]
impl Probe {
    /// Canvas for `--tsf`. The master copy of the text is the document of tsf-ime (the IME writes to it
    /// directly).
    fn editor_tsf(&mut self, ui: &mut egui::Ui, tsf: &tsf_ime::TsfIme) {
        use tsf_ime::{Layout, PxRect};
        let id = ui.make_persistent_id("probe-editor");
        let size = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::Text);
        if response.clicked() || self.focus_on_start {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let _ = ui.interact(rect, id, Sense::focusable_noninteractive());
        let focused = ui.memory(|m| m.has_focus(id));
        let (os_focused, events) = ui.input(|i| (i.focused, i.events.clone()));
        if self.os_focused != Some(os_focused) {
            self.os_focused = Some(os_focused);
            self.log(format!("OS のウィンドウフォーカス: {os_focused}"));
            if os_focused && let Err(e) = tsf.focus() {
                self.log(format!("TSF のフォーカスを移せない: {e}"));
            }
        }
        if focused && self.focus_on_start {
            self.focus_on_start = false;
            self.log("編集面にフォーカス".into());
        } else if self.focus_on_start {
            ui.ctx().request_repaint();
        }
        if focused {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false },
                )
            });
            for ev in events {
                let composing = tsf.composition().is_some();
                match ev {
                    egui::Event::Text(t) => {
                        if composing {
                            self.text_events_while_composing += 1;
                            self.log(format!("Text {t:?}（変換中に届いた。二重入力の恐れ）"));
                        } else {
                            self.log(format!("Text {t:?}"));
                            let sel = tsf.selection();
                            if let Err(e) = tsf.replace(sel, &t) {
                                self.log(format!("書き換え失敗: {e}"));
                            }
                        }
                    }
                    egui::Event::Ime(e) => self.log(format!("egui Ime {e:?}（TSF モードでは届かないはず）")),
                    egui::Event::Key { key, pressed: true, .. } => {
                        if self.raw {
                            self.log(format!("raw Key {key:?}"));
                        }
                        if composing {
                            continue;
                        }
                        let sel = tsf.selection();
                        let len = tsf.text_utf16().len();
                        let c = sel.end;
                        let (back, fwd) = if self.vertical {
                            (egui::Key::ArrowUp, egui::Key::ArrowDown)
                        } else {
                            (egui::Key::ArrowLeft, egui::Key::ArrowRight)
                        };
                        let r = match key {
                            k if k == back => tsf.set_selection(c.saturating_sub(1)..c.saturating_sub(1)),
                            k if k == fwd => tsf.set_selection((c + 1).min(len)..(c + 1).min(len)),
                            egui::Key::Backspace if sel.is_empty() && c > 0 => tsf.replace(c - 1..c, ""),
                            egui::Key::Delete if sel.is_empty() && c < len => tsf.replace(c..c + 1, ""),
                            egui::Key::Backspace | egui::Key::Delete if !sel.is_empty() => tsf.replace(sel, ""),
                            egui::Key::Enter => tsf.replace(sel, "\n"),
                            egui::Key::Home => tsf.set_selection(0..0),
                            egui::Key::End => tsf.set_selection(len..len),
                            _ => Ok(()),
                        };
                        if let Err(e) = r {
                            self.log(format!("編集失敗: {e}"));
                        }
                    }
                    _ => {}
                }
            }
        }
        for e in tsf.take_events() {
            if matches!(e, tsf_ime::ImeEvent::CompositionEnded) {
                self.commits += 1;
            }
            self.log(format!("TSF {e:?}"));
        }

        // Drawing
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::from_rgb(252, 251, 247));
        painter.rect_stroke(
            rect,
            4.0,
            Stroke::new(if focused { 2.0 } else { 1.0 }, if focused { Color32::from_rgb(60, 110, 200) } else { Color32::GRAY }),
            egui::StrokeKind::Inside,
        );
        // For validation: assumes only BMP characters in the text, treating UTF-16 positions as character
        // positions
        let shown: Vec<char> = tsf.text().chars().collect();
        let comp = tsf.composition();
        let clauses = tsf.clauses();
        let (pos, end) = self.layout(rect, &shown);
        let font = FontId::proportional(self.font_size);
        let s = self.font_size * 1.15;
        let blue = Color32::from_rgb(20, 60, 160);
        for (i, (&c, &p)) in shown.iter().zip(&pos).enumerate() {
            if c == '\n' {
                continue;
            }
            let in_comp = comp.as_ref().is_some_and(|r| r.contains(&i));
            painter.text(p + Vec2::splat(s / 2.0), egui::Align2::CENTER_CENTER, c, font.clone(), if in_comp { blue } else { Color32::BLACK });
            if in_comp {
                // Break the underline at each clause (leave 3px at the start of a clause). Thick for the
                // focused clause
                let clause = clauses.iter().find(|cl| cl.range.contains(&i));
                let w = if clause.is_some_and(|cl| cl.kind.is_target()) { 3.0 } else { 1.0 };
                let gap = if clause.is_some_and(|cl| cl.range.start == i) && i != comp.as_ref().map_or(0, |r| r.start) { 3.0 } else { 0.0 };
                let (a, b) = if self.vertical {
                    (p + Vec2::new(s + 2.0, gap), p + Vec2::new(s + 2.0, s))
                } else {
                    (p + Vec2::new(gap, s + 2.0), p + Vec2::new(s, s + 2.0))
                };
                painter.line_segment([a, b], Stroke::new(w, blue));
            }
        }
        let caret = tsf.selection().end;
        let caret_pos = pos.get(caret).copied().unwrap_or(end);
        let caret_rect = if self.vertical {
            Rect::from_min_size(caret_pos, Vec2::new(s, 2.0))
        } else {
            Rect::from_min_size(caret_pos, Vec2::new(2.0, s))
        };
        if focused {
            painter.rect_filled(caret_rect, 0.0, Color32::from_rgb(200, 40, 40));
        }
        // Pass the character rectangles to TSF in physical pixels (the IME decides the position of the
        // candidate window)
        let to_global = ui.ctx().layer_transform_to_global(ui.layer_id()).unwrap_or_default();
        let ppp = ui.ctx().pixels_per_point();
        let px = |r: Rect| {
            let r = to_global * r;
            PxRect::new((r.left() * ppp).round() as i32, (r.top() * ppp).round() as i32, (r.right() * ppp).round() as i32, (r.bottom() * ppp).round() as i32)
        };
        let end_rect = if self.vertical { Rect::from_min_size(end, Vec2::new(s, 2.0)) } else { Rect::from_min_size(end, Vec2::new(2.0, s)) };
        tsf.set_vertical(self.vertical);
        tsf.set_layout(Layout {
            char_rects: pos.iter().map(|&p| px(Rect::from_min_size(p, Vec2::splat(s)))).collect(),
            caret: px(end_rect),
            editor: px(rect),
        });
        let _ = caret_rect;
    }
}

impl eframe::App for Probe {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("top").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.vertical, "縦書き");
                ui.add(egui::Slider::new(&mut self.font_size, 14.0..=48.0).text("文字サイズ"));
                if ui.button("消去").clicked() {
                    self.text.clear();
                    self.caret = 0;
                    #[cfg(windows)]
                    if let Some(t) = &self.tsf {
                        let n = t.text_utf16().len();
                        let _ = t.replace(0..n, "");
                    }
                }
                ui.label(format!("フォント: {}", self.font_path));
            });
            ui.label("編集面をクリックしてから IME で入力。変換中の注目文節は太い下線、キャレットは赤。");
        });
        egui::Panel::right("log").default_size(420.0).show(ui, |ui| {
            ui.heading("イベント記録");
            ui.label(format!(
                "確定 {} 回 / 変換中に届いた Text {} 件（0 が正常）",
                self.commits, self.text_events_while_composing
            ));
            ui.label("確認: ①変換中表示 ②確定 ③文節移動で注目範囲が動くか ④候補窓の位置 ⑤再変換");
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                for l in &self.log {
                    ui.monospace(l);
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| self.editor(ui));
    }
}
