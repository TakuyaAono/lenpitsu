//! Makes the zip for distribution, for the OS it runs on (Windows x64, Linux x64, Mac with Apple silicon).
//!
//! `cargo run -p make-dist` (also makes the release build)
//! `cargo run -p make-dist -- --licenses` (makes only the bundled license texts, without building)
//!
//! Puts a folder, a zip and the SHA-256 of the zip in `out/dist/`. Does not sign or publish.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use sha2::{Digest, Sha256};

/// Build target, and the name of the OS used in the name of the zip.
#[cfg(all(windows, target_arch = "x86_64"))]
const TARGET: (&str, &str) = ("x86_64-pc-windows-msvc", "windows-x64");
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const TARGET: (&str, &str) = ("x86_64-unknown-linux-gnu", "linux-x64");
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const TARGET: (&str, &str) = ("aarch64-apple-darwin", "macos-arm64");
const APP: &str = if cfg!(windows) { "lenpitsu.exe" } else { "lenpitsu" };
const RELAY: &str = if cfg!(windows) { "lenpitsu-mcp.exe" } else { "lenpitsu-mcp" };
/// The standard text of MIT (for crates without a license file).
const MIT: &str = "\
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
";
type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn main() -> Res<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("ワークスペース").to_path_buf();
    let dist = root.join("out").join("dist");
    std::fs::create_dir_all(&dist)?;
    let meta: Value = serde_json::from_slice(&cargo(&root, &["metadata", "--format-version", "1", "--locked"])?)?;
    let (licenses, missing) = third_party(&root, &meta)?;
    for m in &missing {
        println!("注意: ライセンス文のファイルが入っていないクレート: {m}");
    }
    if std::env::args().any(|a| a == "--licenses") {
        let p = dist.join("THIRD-PARTY-LICENSES.txt");
        std::fs::write(&p, licenses)?;
        println!("{}", p.display());
        return Ok(());
    }

    println!("製品版をビルドします");
    let private = private_folders(&root)?;
    // Different flags would make this and the usual release build rebuild each other, so use a separate
    // location
    let target = PathBuf::from(meta["target_directory"].as_str().ok_or("target_directory がない")?).join("dist");
    let mut build = command(&root, &["build", "--release", "--locked", "-p", "postword", "-p", "postword-mcp", "--target-dir"]);
    build.arg(&target).env("CARGO_ENCODED_RUSTFLAGS", rust_flags(&private));
    if !build.status()?.success() {
        return Err("製品版のビルドが失敗しました".into());
    }
    let built = target.join("release");
    let version = package(&meta, "postword").and_then(|p| p["version"].as_str()).ok_or("postword がない")?;
    let name = format!("Lenpitsu-{version}-{}", TARGET.1);
    let dir = dist.join(&name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(dir.join("languages").join("en"))?;
    for f in [APP, RELAY] {
        std::fs::copy(built.join(f), dir.join(f)).map_err(|e| format!("{f}: {e}"))?;
    }
    let copies = [
        ("LICENSE", "LICENSE.txt"),
        ("docs/dist/README.ja.txt", "README.ja.txt"),
        ("docs/dist/README.en.txt", "README.en.txt"),
        ("docs/locales.md", "languages/locales.md"),
        ("crates/pw-i18n/locales/en/lenpitsu.ftl", "languages/en/lenpitsu.ftl"),
    ];
    for (from, to) in copies {
        std::fs::copy(root.join(from), dir.join(to)).map_err(|e| format!("{from}: {e}"))?;
    }
    std::fs::write(dir.join("THIRD-PARTY-LICENSES.txt"), licenses)?;
    // The extension for Claude Desktop, with the relay just built (the relay works only on Windows for now)
    let (relay, mcpb) = (dir.join(RELAY), dir.join("lenpitsu.mcpb"));
    if cfg!(windows) {
        run(&root, &["run", "--locked", "-p", "postword-mcp", "--example", "make_mcpb", "--", &relay.to_string_lossy(), &mcpb.to_string_lossy()])?;
    }

    let left = leaks(&dir, &private)?;
    if !left.is_empty() {
        return Err(format!("この PC のフォルダーの名前が残っているので、zip を作りません:\n{}", left.join("\n")).into());
    }

    let zip = dist.join(format!("{name}.zip"));
    pack(&dir, &name, &zip)?;
    let sum: String = Sha256::digest(std::fs::read(&zip)?).iter().map(|b| format!("{b:02x}")).collect();
    std::fs::write(dist.join(format!("{name}.zip.sha256")), format!("{sum}  {name}.zip\n"))?;
    println!("{}（{:.1} MB）\nSHA-256: {sum}", zip.display(), std::fs::metadata(&zip)?.len() as f64 / 1e6);
    Ok(())
}

/// Folders of this PC that must not go into the distribution (they contain the user name and so on), and the
/// names written instead. Later ones are more specific.
fn private_folders(root: &Path) -> Res<Vec<(PathBuf, &'static str)>> {
    let home = std::env::home_dir().ok_or("ホームフォルダーが分からない")?;
    let or = |key: &str, name: &str| std::env::var_os(key).map_or_else(|| home.join(name), PathBuf::from);
    let (cargo, rustup) = (or("CARGO_HOME", ".cargo"), or("RUSTUP_HOME", ".rustup"));
    Ok(vec![(home, "home"), (rustup, "rustup"), (cargo, "cargo"), (root.to_path_buf(), "lenpitsu")])
}

/// Flags that replace folder names in the build (in the form of `CARGO_ENCODED_RUSTFLAGS`).
fn rust_flags(private: &[(PathBuf, &str)]) -> String {
    let mut flags: Vec<String> = private.iter().map(|(p, to)| format!("--remap-path-prefix={}={to}", p.display())).collect();
    if cfg!(windows) {
        // The location of the debug information (.pdb) written in the exe is reduced to the file name too
        flags.push("-Clink-arg=/PDBALTPATH:%_PDB%".into());
    } else {
        // The table of debug names goes into the executable, so it is removed
        flags.push("-Cstrip=symbols".into());
    }
    flags.join("\x1f")
}

/// Files in `dir` (including the contents of zip and .mcpb files) in which the name of a `private` folder
/// remains.
fn leaks(dir: &Path, private: &[(PathBuf, &str)]) -> Res<Vec<String>> {
    let needles = needles(private);
    let mut out = Vec::new();
    let mut check = |name: String, data: &[u8]| {
        let n = count(data, &needles);
        if n > 0 {
            out.push(format!("{name}（{n} か所）"));
        }
    };
    for f in files(dir)? {
        let name = f.strip_prefix(dir)?.display().to_string();
        let data = std::fs::read(&f)?;
        check(name.clone(), &data);
        if data.starts_with(b"PK") {
            let mut z = zip::ZipArchive::new(std::io::Cursor::new(data))?;
            for i in 0..z.len() {
                let mut e = z.by_index(i)?;
                let mut inner = Vec::new();
                std::io::Read::read_to_end(&mut e, &mut inner)?;
                check(format!("{name} の {}", e.name()?), &inner);
            }
        }
    }
    Ok(out)
}

/// Byte sequences to look for: 3 ways of writing separators, in UTF-8 and UTF-16. The drive letter is left
/// out, since it may be written differently.
fn needles(private: &[(PathBuf, &str)]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for (p, _) in private {
        let p = p.to_string_lossy().to_ascii_lowercase();
        let p = p.split_once(':').map_or(p.as_str(), |x| x.1);
        for s in [p.to_string(), p.replace('\\', "/"), p.replace('\\', "\\\\")] {
            out.push(s.encode_utf16().flat_map(u16::to_le_bytes).collect());
            out.push(s.into_bytes());
        }
    }
    out.sort();
    out.dedup();
    out
}

fn count(data: &[u8], needles: &[Vec<u8>]) -> usize {
    let data = data.to_ascii_lowercase();
    needles.iter().map(|n| memchr::memmem::find_iter(&data, n).count()).sum()
}

fn files(dir: &Path) -> Res<Vec<PathBuf>> {
    let mut todo = vec![dir.to_path_buf()];
    let mut files = Vec::new();
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d)? {
            let p = e?.path();
            if p.is_dir() { todo.push(p) } else { files.push(p) }
        }
    }
    files.sort();
    Ok(files)
}

fn command(root: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    c.args(args).current_dir(root);
    c
}

fn cargo(root: &Path, args: &[&str]) -> Res<Vec<u8>> {
    let o = command(root, args).output()?;
    if !o.status.success() {
        return Err(format!("cargo {}: {}", args.join(" "), String::from_utf8_lossy(&o.stderr)).into());
    }
    Ok(o.stdout)
}

fn run(root: &Path, args: &[&str]) -> Res<()> {
    if command(root, args).status()?.success() { Ok(()) } else { Err(format!("cargo {} が失敗しました", args.join(" ")).into()) }
}

fn package<'a>(meta: &'a Value, name: &str) -> Option<&'a Value> {
    meta["packages"].as_array()?.iter().find(|p| p["name"] == name)
}

/// Lists the license texts of the external crates in the distributed exe, with identical texts grouped. The
/// 2nd value is the crates without a license file.
fn third_party(root: &Path, meta: &Value) -> Res<(String, Vec<String>)> {
    // Leave out what is used only for building and testing, since it does not go into the exe
    let tree = cargo(root, &["tree", "--locked", "-p", "postword", "-p", "postword-mcp", "-e", "normal", "--target", TARGET.0, "--prefix", "none", "-f", "{p}"])?;
    let used: BTreeSet<(String, String)> = String::from_utf8(tree)?
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            Some((w.next()?.to_string(), w.next()?.trim_start_matches('v').to_string()))
        })
        .collect();
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut list = String::new();
    let mut missing = Vec::new();
    for p in meta["packages"].as_array().ok_or("packages がない")? {
        let get = |k: &str| p[k].as_str().unwrap_or_default().to_string();
        let (name, version) = (get("name"), get("version"));
        // Those without a source are the crates of this repository
        if p["source"].is_null() || !used.contains(&(name.clone(), version.clone())) {
            continue;
        }
        let title = format!("{name} {version}");
        writeln!(list, "{title}  [{}]  {}", get("license"), get("repository"))?;
        let dir = PathBuf::from(get("manifest_path")).parent().ok_or("manifest_path")?.to_path_buf();
        let found = license_files(&dir)?;
        if found.is_empty() {
            let authors: Vec<&str> = p["authors"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            missing.push(format!("{title} [{}] {}", get("license"), authors.join(", ")));
        }
        for f in found {
            let text = String::from_utf8_lossy(&std::fs::read(&f)?).replace("\r\n", "\n");
            texts.entry(text.trim().to_string()).or_default().push(title.clone());
        }
    }
    let line = "=".repeat(78);
    let mut out = format!(
        "Third-party software in Lenpitsu\n\nLenpitsu itself is under the MIT License (LICENSE.txt). It contains the open source\nsoftware listed here, and parts of the Rust standard library (MIT OR Apache-2.0,\nhttps://github.com/rust-lang/rust). The license texts follow the list.\n\n{list}"
    );
    if !missing.is_empty() {
        write!(out, "\nThese packages do not contain a license file. Their license and authors are:\n\n")?;
        for m in &missing {
            writeln!(out, "{m}")?;
        }
        // The full text of Apache-2.0 is included below for other crates. BSL-1.0 does not require its text
        // when only executables are distributed
        write!(out, "\nFor those under MIT, this text applies (copyright: the authors above). The Apache\nLicense 2.0 is below.\n\n{MIT}")?;
    }
    for (text, names) in &texts {
        write!(out, "\n{line}\n{}\n{line}\n\n{text}\n", names.join(", "))?;
    }
    Ok((out.replace('\n', "\r\n"), missing))
}

fn license_files(dir: &Path) -> Res<Vec<PathBuf>> {
    let hit = |p: &Path| {
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_ascii_uppercase();
        ["LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE"].iter().any(|k| n.starts_with(k))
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
    v.sort();
    Ok(v)
}

/// Zips a folder (the zip contains the single folder `top`).
fn pack(dir: &Path, top: &str, to: &Path) -> Res<()> {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(to)?);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for f in files(dir)? {
        let rel = f.strip_prefix(dir)?.to_string_lossy().replace('\\', "/");
        // On Mac and Linux, marks the files as executable so that they run right after extracting
        let mode = if [APP, RELAY].contains(&rel.as_str()) { 0o755 } else { 0o644 };
        zip.start_file(format!("{top}/{rel}"), opt.unix_permissions(mode))?;
        zip.write_all(&std::fs::read(&f)?)?;
    }
    zip.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_are_found_in_every_form() {
        let n = needles(&[(PathBuf::from(r"C:\Users\taro"), "home")]);
        let wide: Vec<u8> = r"c:\users\Taro\x".encode_utf16().flat_map(u16::to_le_bytes).collect();
        for s in [&br"..C:\Users\taro\.cargo.."[..], b"/users/taro/x", br#""C:\\Users\\taro\\x""#, &wide] {
            assert_eq!(count(s, &n), 1, "{}", String::from_utf8_lossy(s));
        }
        assert_eq!(count(br"home\.cargo\registry C:\Users\Public", &n), 0);
    }
}
