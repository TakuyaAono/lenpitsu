# About this zbus

A copy of [zbus](https://github.com/z-galaxy/zbus) 5.19.0 (MIT, see `LICENSE`) with one fix. It is used in place of the version on crates.io, through `[patch.crates-io]` in the root `Cargo.toml`. Only the Linux version contains it.

- **What was changed** (2026-12-28): `src/message/fields.rs`, `src/message/field_code.rs` and `src/message/header.rs`. The changed places are marked "Lenpitsu"
  - One message with a field of an unknown code, or with an unknown flag, left the connection to D-Bus cut off ([RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724)). Both are now skipped
  - zbus itself has the fix from 6.9.0 (PR 2251). The accessibility parts (accesskit_unix and atspi) use zbus 5, so it cannot move to 6 yet. The request to bring the fix to version 5 is issue 2264
  - The test is `crates/postword/tests/dbus_unknown.rs`
- **What was left out**: `examples`, `tests`, `benches`, `Cargo.lock`, and their entries and the development dependencies in `Cargo.toml`
- **When to go back**: when a version 5 with the fix is released, or after moving to zbus 6. Remove the `[patch.crates-io]` line and this folder, and check that the test above passes
