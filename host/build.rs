fn main() {
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    println!("cargo:rerun-if-changed=../web/dist");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let profile = std::env::var("PROFILE").unwrap_or_default();

    // Embed icon and UAC requireAdministrator manifest only on release Windows builds
    // so debug `cargo test` runs unprivileged without Windows error 740.
    if target_os == "windows" && profile == "release" {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/icon.ico");
        res.set("ProductName", "ESP32 Hardware Monitor");
        res.set("FileDescription", "ESP32 Hardware Monitor Host Daemon");
        res.set("CompanyName", "RD-MN");
        res.set("LegalCopyright", "Copyright (c) 2026 RD-MN (MIT License)");
        res.set("OriginalFilename", "esp32-hwm-host.exe");
        res.set("InternalName", "esp32-hwm-host");
        res.set_manifest(
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>"#,
        );
        res.compile().expect("failed to compile Windows resources");
    }
}
