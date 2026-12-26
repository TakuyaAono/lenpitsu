# About this winit

A copy of [winit](https://github.com/rust-windowing/winit) 0.30.13 (Apache-2.0, see `LICENSE`) with one fix. The `[patch.crates-io]` section of the root `Cargo.toml` uses it in place of the version on crates.io.

- **What was changed** (2026-12-26): `ImeEvent::Update` in `src/platform_impl/linux/x11/event_processor.rs`. The changed line is marked with a comment
  - With IBus on X11, the text being composed stopped arriving after the first commit: IBus does not send the start of a composition from the second one on, and winit then drops the composition string. Now a composition string means that a composition is in progress
  - Nothing changes on Windows, Wayland or Mac (only the file for X11 was touched)
- **What was left out**: `examples`, `tests`, `docs`, `Cargo.lock`, and their entries and the development dependencies in `Cargo.toml`
- **When it can go**: when this is fixed upstream, or when eframe moves to a newer winit. Remove `[patch.crates-io]` and this folder, then compose text twice in a row with IBus and check that the composition string is shown
