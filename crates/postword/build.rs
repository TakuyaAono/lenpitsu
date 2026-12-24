//! Puts the icon and the version information (the "Details" tab of Properties) into the exe.

#[path = "version.rs"]
mod version;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const ICON: &str = "../../docs/screens/app-icon/lenpitsu.ico";
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=version.rs");
    let cargo = std::env::var("CARGO_PKG_VERSION")?;
    let (parts, shown) = version::parts(&cargo).zip(version::shown(&cargo)).ok_or("版の番号は 2026.1225.1 の形で書く")?;
    println!("cargo:rustc-env=LENPITSU_VERSION={shown}");
    // Version of the Rust standard library, shown in "About Lenpitsu"
    let rustc = std::process::Command::new(std::env::var("RUSTC")?).arg("--version").output()?;
    let version = String::from_utf8(rustc.stdout)?;
    println!("cargo:rustc-env=LENPITSU_RUST_VERSION={}", version.split_whitespace().nth(1).ok_or("rustc --version")?);
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let number = parts.iter().fold(0, |n, p| n << 16 | u64::from(*p));
        winresource::WindowsResource::new()
            .set_version_info(winresource::VersionInfo::FILEVERSION, number)
            .set_version_info(winresource::VersionInfo::PRODUCTVERSION, number)
            .set("FileVersion", &parts.map(|p| p.to_string()).join("."))
            .set("ProductVersion", &shown)
            .set_icon(ICON)
            .set("ProductName", "Lenpitsu (連筆)")
            .set("FileDescription", "Lenpitsu (連筆)")
            .set("OriginalFilename", "lenpitsu.exe")
            .set("InternalName", "lenpitsu.exe")
            .set("LegalCopyright", "Copyright (c) 2026 TakuyaAono. MIT License")
            .compile()?;
    }
    Ok(())
}
