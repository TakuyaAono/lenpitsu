// The form of the version number. It comes only from `version` of `[workspace.package]` in the Cargo.toml of
// the workspace. The internal number is `year.monthday.number of the day` (2026.1225.1; January 5 is
// 2026.105.1), and the number shown to people is 2026.12.25.01. build.rs (of Lenpitsu and of the relay) and
// make-dist include this same file.

/// Splits the internal number into year, month, day and number of the day. `None` if the form is wrong.
pub fn parts(cargo: &str) -> Option<[u16; 4]> {
    let v: Vec<u16> = cargo.split('.').map(|s| s.parse().ok()).collect::<Option<_>>()?;
    let [year, day, number] = v[..] else { return None };
    let v = [year, day / 100, day % 100, number];
    (year >= 2026 && (1..=12).contains(&v[1]) && (1..=31).contains(&v[2]) && (1..=99).contains(&number)).then_some(v)
}

/// The number shown to people.
pub fn shown(cargo: &str) -> Option<String> {
    parts(cargo).map(|[y, m, d, n]| format!("{y}.{m:02}.{d:02}.{n:02}"))
}
