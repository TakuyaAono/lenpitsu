//! The list of third-party software in the distribution (`crates/postword/assets/third-party.json`), and the
//! license texts bundled with it.
//!
//! The list is made for Windows, Linux and Mac together, with marks for the OS each item goes into. The
//! result is the same on whichever OS it is made.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Res, cargo};

/// The list kept in git. The "About Lenpitsu" window reads it too.
pub const JSON: &str = "crates/postword/assets/third-party.json";
/// Notices of the Rust standard library, put in the zip.
pub const RUST: &str = "RUST-LIBRARY-LICENSES.html";
const TARGETS: [(&str, &str); 3] =
    [("windows", "x86_64-pc-windows-msvc"), ("linux", "x86_64-unknown-linux-gnu"), ("macos", "aarch64-apple-darwin")];

#[derive(Serialize, Deserialize, PartialEq)]
pub struct List {
    pub packages: Vec<Package>,
    pub texts: Vec<String>,
}

#[derive(Serialize, Deserialize, PartialEq)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub license: String,
    /// The license chosen, where any one of several can be chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<String>,
    /// Authors (without mail addresses).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub repository: String,
    pub os: Vec<String>,
    /// Numbers in `texts`.
    pub texts: Vec<usize>,
    /// It comes without a text, so the standard text of the same license is used.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub standard: bool,
}

/// Those that offer a choice between GPL and another license. The GPL text is not included.
const CHOSEN: [(&str, &str, &str); 1] = [("self_cell", "1.3.0", "Apache-2.0")];

/// Crates without a text file inside. Uses the text taken from the repository of the source (checked
/// 2026-12-24). When the version changes, check that the text has not changed and correct the version here.
const FROM_REPOSITORY: &[(&str, &str, &[&str])] = &[
    ("accesskit", "0.25.2", ACCESSKIT),
    ("accesskit_atspi_common", "0.21.2", ACCESSKIT),
    ("accesskit_consumer", "0.39.3", ACCESSKIT),
    ("accesskit_macos", "0.27.3", ACCESSKIT),
    ("accesskit_unix", "0.24.2", ACCESSKIT),
    ("accesskit_windows", "0.35.3", ACCESSKIT),
    ("accesskit_winit", "0.34.3", ACCESSKIT),
    ("clipboard-win", "5.5.0", &["clipboard-win__LICENSE"]),
    ("ecolor", "0.38.1", EGUI),
    ("eframe", "0.38.1", EGUI),
    ("egui", "0.38.1", EGUI),
    ("egui-wgpu", "0.38.1", EGUI),
    ("egui-winit", "0.38.1", EGUI),
    ("emath", "0.38.1", EGUI),
    ("epaint", "0.38.1", EGUI),
    ("fluent-langneg", "0.13.1", &["fluent-langneg__LICENSE-MIT"]),
    ("fontcull", "2.0.1", &["fontcull__LICENSE"]),
    ("fontcull-klippa", "0.1.2", &["fontcull__LICENSE", "fontcull-klippa__fontations-LICENSE-MIT"]),
    ("math-core", "0.9.1", &["math-core__LICENSE"]),
    ("math-core-renderer-internal", "0.9.1", &["math-core__LICENSE"]),
    ("profiling", "1.0.18", &["profiling__LICENSE-MIT"]),
    ("spirv", "0.4.0+sdk-1.4.341.0", &["spirv__LICENSE"]),
];
const ACCESSKIT: &[&str] = &["accesskit__LICENSE-MIT", "accesskit__LICENSE.chromium", "accesskit__AUTHORS"];
const EGUI: &[&str] = &["egui__LICENSE-MIT"];

/// Notices of code copied from elsewhere that are only at the top of source files and the like (checked
/// 2026-12-24).
const NOTICES: &[(&str, &str, &str)] = &[
    ("color_quant", "1.1.0", "notice__color_quant-neuquant"),
    ("cursor-icon", "1.2.0", "notice__cursor-icon-w3c"),
    ("dtoa", "1.0.11", "notice__dtoa-tencent"),
    ("futures-channel", "0.3.34", "notice__futures-channel-vyukov"),
    ("image", "0.25.10", "notice__image-ijg"),
    ("libm", "0.2.16", "notice__libm-schultz"),
    ("regex-syntax", "0.8.12", "notice__regex-syntax-unicode"),
    ("winit", "0.30.13", "notice__winit-w3c"),
];

/// Makes the list from the current dependencies.
pub fn collect(root: &Path) -> Res<List> {
    let meta: Value = serde_json::from_slice(&cargo(root, &["metadata", "--format-version", "1", "--locked"])?)?;
    let mut used: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for (os, target) in TARGETS {
        // Leave out what is used only for building and testing, since it does not go into the exe
        let args = ["tree", "--locked", "-p", "postword", "-p", "postword-mcp", "-e", "normal", "--target", target, "--prefix", "none", "-f", "{p}"];
        let tree = String::from_utf8(cargo(root, &args)?)?;
        let ids: BTreeSet<_> = tree
            .lines()
            .filter_map(|l| {
                let mut w = l.split_whitespace();
                Some((w.next()?.to_string(), w.next()?.trim_start_matches('v').to_string()))
            })
            .collect();
        for id in ids {
            used.entry(id).or_default().push(os.to_string());
        }
    }
    let mut table = Table::new(root)?;
    let (mut texts, mut packages) = (Vec::new(), Vec::new());
    for p in meta["packages"].as_array().ok_or("packages がない")? {
        let get = |k: &str| p[k].as_str().unwrap_or_default().to_string();
        let (name, version) = (get("name"), get("version"));
        // Without a source, it is a crate of this repository or a patched copy of another crate (vendor)
        let vendored = Path::new(p["manifest_path"].as_str().unwrap_or_default()).starts_with(root.join("vendor"));
        let Some(os) = used.get(&(name.clone(), version.clone())).filter(|_| vendored || !p["source"].is_null()) else { continue };
        let dir = PathBuf::from(get("manifest_path")).parent().ok_or("manifest_path")?.to_path_buf();
        let license = get("license").replace(" / ", "/").replace('/', " OR ");
        let chosen = table.chosen(&name, &version);
        if chosen.is_none() && strong(&license) {
            table.problems.push(format!("{name} {version}: ライセンスが {license}。使ってよいか確かめ、選べるものなら CHOSEN に足す"));
        }
        let mut found = Vec::new();
        for f in license_files(&dir)? {
            let file = f.file_name().unwrap_or_default().to_string_lossy().to_string();
            if !file.to_ascii_uppercase().contains("GPL") {
                found.push(String::from_utf8_lossy(&std::fs::read(&f)?).into_owned());
            } else if chosen.is_none() {
                table.problems.push(format!("{name} {version}: {file} がある。使ってよいか確かめ、選べるものなら CHOSEN に足す"));
            }
        }
        if found.is_empty() {
            found = table.upstream(&name, &version)?;
        }
        let standard = found.is_empty();
        if standard {
            match license.split(" OR ").find(|l| ["MIT", "Apache-2.0"].contains(l)) {
                Some(l) => found.push(table.text(&format!("standard-{l}"))?),
                None => table.problems.push(format!("{name} {version}: ライセンス（{license}）の文がない。FROM_REPOSITORY に足す")),
            }
            // For systems other than Windows, the original texts are to be found before distributing
            if os.iter().any(|o| o == "windows") && name != "intl_pluralrules" {
                table.problems.push(format!("{name} {version}: 文のファイルがない。配布元にあれば FROM_REPOSITORY に足す"));
            }
        }
        found.extend(table.notice(&name, &version)?);
        let mut ids = Vec::new();
        for t in found {
            let t = t.replace("\r\n", "\n").trim().to_string();
            let i = texts.iter().position(|x| *x == t).unwrap_or_else(|| {
                texts.push(t);
                texts.len() - 1
            });
            if !ids.contains(&i) {
                ids.push(i);
            }
        }
        let authors = p["authors"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let authors = authors.map(|a| a.split('<').next().unwrap_or_default().trim().to_string()).filter(|a| !a.is_empty() && !a.contains('@'));
        packages.push(Package { name, version, license, chosen, authors: authors.collect(), repository: get("repository"), os: os.clone(), texts: ids, standard });
    }
    let problems = table.finish();
    if !problems.is_empty() {
        return Err(format!("ライセンスの一覧を作れません（experiments/make-dist/src/licenses.rs）:\n{}", problems.join("\n")).into());
    }
    Ok(List { packages, texts })
}

/// Whether it includes the GPL family or MPL.
fn strong(license: &str) -> bool {
    license.split(" OR ").all(|l| l.contains("GPL") || l.contains("MPL")) || (license.contains("GPL-") && !license.contains("LGPL"))
}

/// Looks up the hand-written tables. Remembers the rows that were not used and those with a different
/// version.
struct Table {
    dir: PathBuf,
    used: BTreeSet<&'static str>,
    problems: Vec<String>,
}

impl Table {
    fn new(root: &Path) -> Res<Table> {
        Ok(Table { dir: root.join("experiments/make-dist/texts"), used: BTreeSet::new(), problems: Vec::new() })
    }

    fn text(&self, file: &str) -> Res<String> {
        let p = self.dir.join(format!("{file}.txt"));
        Ok(std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?)
    }

    fn check(&mut self, name: &'static str, version: &str, expected: &str) {
        self.used.insert(name);
        if version != expected {
            self.problems.push(format!("{name}: 確かめた版は {expected}、いまは {version}。文が変わっていないかを見て、表の版を直す"));
        }
    }

    fn chosen(&mut self, name: &str, version: &str) -> Option<String> {
        let (n, v, license) = CHOSEN.iter().find(|x| x.0 == name)?;
        self.check(n, version, v);
        Some(license.to_string())
    }

    fn upstream(&mut self, name: &str, version: &str) -> Res<Vec<String>> {
        let Some((n, v, files)) = FROM_REPOSITORY.iter().find(|x| x.0 == name) else { return Ok(Vec::new()) };
        self.check(n, version, v);
        files.iter().map(|f| self.text(f)).collect()
    }

    fn notice(&mut self, name: &str, version: &str) -> Res<Option<String>> {
        let Some((n, v, file)) = NOTICES.iter().find(|x| x.0 == name) else { return Ok(None) };
        self.check(n, version, v);
        self.text(file).map(Some)
    }

    fn finish(mut self) -> Vec<String> {
        let all = CHOSEN.iter().map(|x| x.0).chain(FROM_REPOSITORY.iter().map(|x| x.0)).chain(NOTICES.iter().map(|x| x.0));
        for n in all.filter(|n| !self.used.contains(n)) {
            self.problems.push(format!("{n}: もう使っていないか、文のファイルが付いた。表から外す"));
        }
        self.problems
    }
}

/// Files with license texts at the top of a crate (and in folders such as `LICENSES` there) and in `src`.
fn license_files(dir: &Path) -> Res<Vec<PathBuf>> {
    let hit = |p: &Path| {
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_ascii_uppercase();
        !n.ends_with(".RS") && ["LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE"].iter().any(|k| n.starts_with(k))
    };
    let mut v = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() && hit(&p) {
            v.extend(std::fs::read_dir(&p)?.flatten().map(|e| e.path()).filter(|p| p.is_file()));
        } else if p.is_file() && hit(&p) {
            v.push(p);
        }
    }
    let src = dir.join("src");
    if src.is_dir() {
        v.extend(crate::files(&src)?.into_iter().filter(|p| hit(p)));
    }
    v.sort();
    Ok(v)
}

/// The form kept in git.
pub fn json(list: &List) -> Res<String> {
    Ok(serde_json::to_string_pretty(list)? + "\n")
}

/// Whether the list in git is the same as one made from the current dependencies.
pub fn check(root: &Path, list: &List) -> Res<()> {
    let old: Option<List> = std::fs::read(root.join(JSON)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    if old.as_ref() == Some(list) {
        return Ok(());
    }
    Err(format!("{JSON} が、いまの依存と合っていません。`cargo run -p make-dist -- --licenses` を動かして入れ直してください").into())
}

/// Contents of `THIRD-PARTY-LICENSES.txt` for what is distributed for `os`.
pub fn text(list: &List, os: &str) -> Res<String> {
    let line = "=".repeat(78);
    let mut out = format!(
        "Third-party software in Lenpitsu\n\n\
        Lenpitsu itself is under the MIT License (LICENSE.txt). It contains the open source\n\
        software listed here, and parts of the Rust standard library (MIT OR Apache-2.0,\n\
        https://github.com/rust-lang/rust). The notices of the Rust standard library are in\n\
        {RUST}. That file covers every system Rust supports; r-efi and\n\
        fortanix-sgx-abi, which it also names, are not part of Lenpitsu.\n\n\
        lenpitsu-mcp.exe and the Claude Desktop extension (lenpitsu.mcpb) contain only some of\n\
        the packages in the list.\n\n\
        This software is based in part on the work of the Independent JPEG Group.\n\n\
        The license texts follow the list.\n\n"
    );
    let packages: Vec<&Package> = list.packages.iter().filter(|p| p.os.iter().any(|o| o == os)).collect();
    for p in &packages {
        let chosen = p.chosen.as_ref().map(|c| format!("; used under {c}")).unwrap_or_default();
        writeln!(out, "{} {}  [{}{chosen}]  {}", p.name, p.version, p.license, p.repository)?;
    }
    let standard: Vec<&&Package> = packages.iter().filter(|p| p.standard).collect();
    if !standard.is_empty() {
        write!(out, "\nThese packages have no license file. The standard text of their license is below.\nThe copyright holders are the authors:\n\n")?;
        for p in standard {
            writeln!(out, "{} {}: {}", p.name, p.version, p.authors.join(", "))?;
        }
    }
    for (i, text) in list.texts.iter().enumerate() {
        let names: Vec<String> = packages.iter().filter(|p| p.texts.contains(&i)).map(|p| format!("{} {}", p.name, p.version)).collect();
        if !names.is_empty() {
            write!(out, "\n{line}\n{}\n{line}\n\n{text}\n", names.join(", "))?;
        }
    }
    Ok(out.replace('\n', "\r\n"))
}

/// Notices of the standard library that come with the Rust used for the build.
pub fn rust_library() -> Res<Vec<u8>> {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let o = Command::new(rustc).args(["--print", "sysroot"]).output()?;
    let p = Path::new(String::from_utf8(o.stdout)?.trim()).join("share/doc/rust/COPYRIGHT-library.html");
    Ok(std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copyleft_needs_a_choice() {
        for (l, want) in [
            ("MIT OR Apache-2.0", false),
            ("Apache-2.0 OR GPL-2.0-only", true),
            ("GPL-3.0-only", true),
            ("MPL-2.0", true),
            ("MIT OR Apache-2.0 OR LGPL-2.1-or-later", false),
            ("LGPL-2.1-only", true),
        ] {
            assert_eq!(strong(l), want, "{l}");
        }
    }

    /// When the dependencies change, the list is made again too. The result is the same with any version of
    /// Rust.
    #[test]
    fn the_list_in_git_is_current() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
        let list = collect(root).unwrap();
        check(root, &list).unwrap();
        assert!(list.packages.iter().all(|p| !p.texts.is_empty()));
        assert!(!list.texts.iter().any(|t| t.contains("GNU GENERAL PUBLIC LICENSE")));
        let win = text(&list, "windows").unwrap();
        for s in ["used under Apache-2.0", "Independent JPEG Group", "Dmitry Vyukov", "Emil Ernerfeldt", "David Schultz"] {
            assert!(win.contains(s), "{s}");
        }
    }
}
