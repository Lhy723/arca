//! Embeds the window icon and version metadata into the Windows executable.
//!
//! Explorer, the taskbar and the Alt-Tab switcher read the icon and product
//! strings from the PE resources, not from the window itself, so a store app
//! needs them compiled in. Non-Windows builds have nothing to do.

fn main() {
    println!("cargo:rerun-if-changed=resources/arca.ico");

    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("resources/arca.ico")
            .set("ProductName", "Arca")
            .set("FileDescription", "Arca application store")
            .set("OriginalFilename", "arca-app.exe")
            .set("LegalCopyright", "AGPL-3.0-only")
            .set("FileVersion", "0.1.0.0")
            .set("ProductVersion", "0.1.0.0");
        resource.set_version_info(winresource::VersionInfo::FILEVERSION, 0x0000_0001_0000_0000);
        resource.set_version_info(
            winresource::VersionInfo::PRODUCTVERSION,
            0x0000_0001_0000_0000,
        );
        resource
            .compile()
            .expect("compiling the Windows resource file");
    }
}
