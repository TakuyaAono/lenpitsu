//! Makes the distribution (zip for Windows).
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

const TARGET: &str = "x86_64-pc-windows-msvc";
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
    run(&root, &["build", "--release", "--locked", "-p", "postword", "-p", "postword-mcp"])?;
    let built = PathBuf::from(meta["target_directory"].as_str().ok_or("target_directory がない")?).join("release");
    let version = package(&meta, "postword").and_then(|p| p["version"].as_str()).ok_or("postword がない")?;
    let name = format!("Lenpitsu-{version}-windows-x64");
    let dir = dist.join(&name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(dir.join("languages").join("en"))?;
    for f in ["lenpitsu.exe", "lenpitsu-mcp.exe"] {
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
    // The Claude Desktop extension, containing the relay just built
    let (relay, mcpb) = (dir.join("lenpitsu-mcp.exe"), dir.join("lenpitsu.mcpb"));
    run(&root, &["run", "--locked", "-p", "postword-mcp", "--example", "make_mcpb", "--", &relay.to_string_lossy(), &mcpb.to_string_lossy()])?;

    let zip = dist.join(format!("{name}.zip"));
    pack(&dir, &name, &zip)?;
    let sum: String = Sha256::digest(std::fs::read(&zip)?).iter().map(|b| format!("{b:02x}")).collect();
    std::fs::write(dist.join(format!("{name}.zip.sha256")), format!("{sum}  {name}.zip\n"))?;
    println!("{}（{:.1} MB）\nSHA-256: {sum}", zip.display(), std::fs::metadata(&zip)?.len() as f64 / 1e6);
    Ok(())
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
    let tree = cargo(root, &["tree", "--locked", "-p", "postword", "-p", "postword-mcp", "-e", "normal", "--target", TARGET, "--prefix", "none", "-f", "{p}"])?;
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
    let mut todo = vec![dir.to_path_buf()];
    let mut files = Vec::new();
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d)? {
            let p = e?.path();
            if p.is_dir() { todo.push(p) } else { files.push(p) }
        }
    }
    files.sort();
    for f in files {
        let rel = f.strip_prefix(dir)?.to_string_lossy().replace('\\', "/");
        zip.start_file(format!("{top}/{rel}"), opt)?;
        zip.write_all(&std::fs::read(&f)?)?;
    }
    zip.finish()?;
    Ok(())
}
