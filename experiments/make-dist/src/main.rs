//! Makes the package for distribution, for the OS it runs on (Windows x64, Linux x64, Mac with Apple
//! silicon). It is a zip, except on Linux: there it is a `.tar.gz`, which reliably keeps the executable bits
//! and can be opened everywhere.
//!
//! `cargo run -p make-dist` (also makes the release build)
//! `cargo run -p make-dist -- --licenses` (makes only the list of third-party software and the bundled
//! license texts, without building. Run it when the dependencies change, and commit
//! `crates/postword/assets/third-party.json`)
//!
//! Puts a folder, a zip (or `.tar.gz`) and its SHA-256 in `out/dist/`. Does not sign or publish.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use sha2::{Digest, Sha256};

mod licenses;
#[path = "../../../crates/postword/version.rs"]
mod version;

/// Build target, and the name of the OS used in the name of the package.
#[cfg(all(windows, target_arch = "x86_64"))]
const TARGET: (&str, &str) = ("x86_64-pc-windows-msvc", "windows-x64");
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const TARGET: (&str, &str) = ("x86_64-unknown-linux-gnu", "linux-x64");
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const TARGET: (&str, &str) = ("aarch64-apple-darwin", "macos-arm64");
const APP: &str = if cfg!(windows) { "lenpitsu.exe" } else { "lenpitsu" };
const RELAY: &str = if cfg!(windows) { "lenpitsu-mcp.exe" } else { "lenpitsu-mcp" };
/// Adds the app to the applications menu on Linux.
const MENU: &str = "add-to-menu.sh";
type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn main() -> Res<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("ワークスペース").to_path_buf();
    let dist = root.join("out").join("dist");
    std::fs::create_dir_all(&dist)?;
    let meta: Value = serde_json::from_slice(&cargo(&root, &["metadata", "--format-version", "1", "--locked"])?)?;
    let list = licenses::collect(&root)?;
    let os = TARGET.1.split('-').next().unwrap_or_default();
    let notices = [("THIRD-PARTY-LICENSES.txt", licenses::text(&list, os)?.into_bytes()), (licenses::RUST, licenses::rust_library()?)];
    if std::env::args().any(|a| a == "--licenses") {
        std::fs::write(root.join(licenses::JSON), licenses::json(&list)?)?;
        for (name, data) in &notices {
            std::fs::write(dist.join(name), data)?;
        }
        println!("{}（{} 件）", licenses::JSON, list.packages.len());
        return Ok(());
    }
    licenses::check(&root, &list)?;

    println!("製品版をビルドします");
    let private = private_folders(&root)?;
    // Different flags would make this and the usual release build rebuild each other, so use a separate
    // location
    let target = PathBuf::from(meta["target_directory"].as_str().ok_or("target_directory がない")?).join("dist");
    let mut build = command(&root, &["build", "--release", "--locked", "-p", "postword", "-p", "postword-mcp", "--target-dir"]);
    build.arg(&target).env("CARGO_ENCODED_RUSTFLAGS", rust_flags(&private));
    // Shown in "About Lenpitsu". When made from source without git, it is a "development build"
    match commit(&root) {
        Some(c) => build.env("LENPITSU_BUILD", c),
        None => build.env_remove("LENPITSU_BUILD"),
    };
    if !build.status()?.success() {
        return Err("製品版のビルドが失敗しました".into());
    }
    let built = target.join("release");
    let version = package(&meta, "postword").and_then(|p| p["version"].as_str()).ok_or("postword がない")?;
    let version = version::shown(version).ok_or("版の番号の形が違う")?;
    let name = format!("Lenpitsu-{version}-{}", TARGET.1);
    let dir = dist.join(&name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(dir.join("languages").join("en"))?;
    for f in [APP, RELAY] {
        std::fs::copy(built.join(f), dir.join(f)).map_err(|e| format!("{f}: {e}"))?;
    }
    let linux = cfg!(target_os = "linux");
    let mut copies = vec![
        ("LICENSE", "LICENSE.txt"),
        (if linux { "docs/dist/linux/README.ja.txt" } else { "docs/dist/README.ja.txt" }, "README.ja.txt"),
        (if linux { "docs/dist/linux/README.en.txt" } else { "docs/dist/README.en.txt" }, "README.en.txt"),
        ("crates/postword/assets/fonts.toml", "fonts.toml"),
        ("docs/locales.md", "languages/locales.md"),
        ("crates/pw-i18n/locales/en/lenpitsu.ftl", "languages/en/lenpitsu.ftl"),
    ];
    if linux {
        copies.extend([("docs/dist/linux/add-to-menu.sh", MENU), ("docs/screens/app-icon/lenpitsu-256.png", "lenpitsu.png")]);
    }
    for (from, to) in copies {
        std::fs::copy(root.join(from), dir.join(to)).map_err(|e| format!("{from}: {e}"))?;
    }
    for (name, data) in &notices {
        std::fs::write(dir.join(name), data)?;
    }
    // The extension for Claude Desktop, with the relay that was just built (Windows only: whether it can be
    // installed in Claude Desktop on Linux has not been checked)
    let (relay, mcpb) = (dir.join(RELAY), dir.join("lenpitsu.mcpb"));
    if cfg!(windows) {
        run(&root, &["run", "--locked", "-p", "postword-mcp", "--example", "make_mcpb", "--", &relay.to_string_lossy(), &mcpb.to_string_lossy(), &dir.to_string_lossy()])?;
    }

    let left = leaks(&dir, &private)?;
    if !left.is_empty() {
        return Err(format!("この PC のフォルダーの名前が残っているので、配布物を作りません:\n{}", left.join("\n")).into());
    }

    let file = format!("{name}.{}", if linux { "tar.gz" } else { "zip" });
    let packed = dist.join(&file);
    if linux { pack_tar(&dir, &name, &packed)? } else { pack(&dir, &name, &packed)? }
    let sum: String = Sha256::digest(std::fs::read(&packed)?).iter().map(|b| format!("{b:02x}")).collect();
    std::fs::write(dist.join(format!("{file}.sha256")), format!("{sum}  {file}\n"))?;
    println!("{}（{:.1} MB）\nSHA-256: {sum}", packed.display(), std::fs::metadata(&packed)?.len() as f64 / 1e6);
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

/// The date and short number of the current commit (`2026-12-24 7ef9b10`). If there are uncommitted changes,
/// `+` is added after the number.
fn commit(root: &Path) -> Option<String> {
    let git = |args: &[&str]| {
        let o = Command::new("git").args(args).current_dir(root).output().ok()?;
        o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let c = git(&["show", "-s", "--format=%cs %h", "HEAD"])?;
    let changed = !git(&["status", "--porcelain", "--untracked-files=no"])?.is_empty();
    Some(if changed { c + "+" } else { c })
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

/// Packs the folder into a `.tar.gz` (with the single folder `top` inside), using the tar of the OS. The
/// owner's name is left out, and the times are set to that of the last commit.
#[cfg(unix)]
fn pack_tar(dir: &Path, top: &str, to: &Path) -> Res<()> {
    use std::os::unix::fs::PermissionsExt as _;
    for f in files(dir)? {
        let run = [APP, RELAY, MENU].iter().any(|n| f == dir.join(n));
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(if run { 0o755 } else { 0o644 }))?;
    }
    let parent = dir.parent().ok_or("置き場所がない")?;
    let time = Command::new("git").args(["show", "-s", "--format=%ct", "HEAD"]).current_dir(parent).output().ok().filter(|o| o.status.success());
    let time = time.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|t| !t.is_empty());
    let mut tar = Command::new("tar");
    tar.args(["--sort=name", "--owner=0", "--group=0", "--numeric-owner", "--mode=u+rwX,go+rX,go-w"]);
    if let Some(t) = time {
        tar.arg(format!("--mtime=@{t}"));
    }
    let st = tar.arg("-czf").arg(to).arg("-C").arg(parent).arg(top).status().map_err(|e| format!("tar: {e}"))?;
    if st.success() { Ok(()) } else { Err("tar が失敗しました".into()) }
}

#[cfg(not(unix))]
fn pack_tar(_: &Path, _: &str, _: &Path) -> Res<()> {
    Err("Linux でだけ使う".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_dates() {
        for (cargo, shown) in [("2026.1225.1", "2026.12.25.01"), ("2027.105.12", "2027.01.05.12")] {
            assert_eq!(version::shown(cargo).as_deref(), Some(shown));
        }
        for bad in ["0.1.0", "2026.1325.1", "2026.1200.1", "2026.1225.0", "2026.1225.100", "2026.12.25.1", "2026.1225.1-a"] {
            assert_eq!(version::shown(bad), None, "{bad}");
        }
    }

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
