# About this winit

A copy of [winit](https://github.com/rust-windowing/winit) 0.30.13 (Apache-2.0, see `LICENSE`) with two fixes. The `[patch.crates-io]` section of the root `Cargo.toml` uses it in place of the version on crates.io.

- **What was changed** (2026-12-26): `ImeEvent::Update` in `src/platform_impl/linux/x11/event_processor.rs`. The changed line is marked with a comment
  - With IBus on X11, the text being composed stopped arriving after the first commit: IBus does not send the start of a composition from the second one on, and winit then drops the composition string. Now a composition string means that a composition is in progress
  - Nothing changes on Windows, Wayland or Mac (only the file for X11 was touched)
- **What was changed** (2026-12-27): `src/platform_impl/windows/event_loop.rs` and `event_loop/runner.rs`. The changed places are marked with "Lenpitsu"
  - When typing went on while the screen was frozen, the letters of Japanese input overtook a line break or other key typed before them, or erased it: Japanese input (TSF) rewrites the text when a key arrives, while egui receives keys when it draws
  - If a key, a mouse button or a switch of windows has not been drawn yet, it is drawn before the next key is handed over. Repeats of a key that is held down do not wait for the drawing
  - The test is `crates/postword/tests/input_order.rs`
- **What was left out**: `examples`, `tests`, `docs`, `Cargo.lock`, and their entries and the development dependencies in `Cargo.toml`
- **When it can go**: the fix for X11, when it is fixed upstream or when eframe moves to a newer winit. The fix for Windows is for the needs of Lenpitsu, so carry it over when winit is updated. When neither is needed, remove `[patch.crates-io]` and this folder, then compose text twice in a row with IBus and check that the composition string is shown
