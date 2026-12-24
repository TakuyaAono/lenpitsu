//! Puts the icon and the version information (the "Details" tab of Properties) into the exe.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const ICON: &str = "../../docs/screens/app-icon/lenpitsu.ico";
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon(ICON)
            .set("ProductName", "Lenpitsu (連筆)")
            .set("FileDescription", "Lenpitsu (連筆) MCP relay")
            .set("OriginalFilename", "lenpitsu-mcp.exe")
            .set("InternalName", "lenpitsu-mcp.exe")
            .set("LegalCopyright", "Copyright (c) 2026 TakuyaAono. MIT License")
            .compile()?;
    }
    Ok(())
}
