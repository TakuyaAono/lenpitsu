//! Puts the icon and the version information (the "Details" tab of Properties) into the exe.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const ICON: &str = "../../docs/screens/app-icon/lenpitsu.ico";
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed=build.rs");
    // Version of the Rust standard library, shown in "About Lenpitsu"
    let rustc = std::process::Command::new(std::env::var("RUSTC")?).arg("--version").output()?;
    let version = String::from_utf8(rustc.stdout)?;
    println!("cargo:rustc-env=LENPITSU_RUST_VERSION={}", version.split_whitespace().nth(1).ok_or("rustc --version")?);
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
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
