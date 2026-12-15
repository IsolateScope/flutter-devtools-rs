//! Embeds the icon and version info in `fdt.exe`. Does nothing for other targets.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/windows/fdt.ico");
    #[cfg(windows)]
    embed_windows_resources();
}

#[cfg(windows)]
fn embed_windows_resources() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icon/windows/fdt.ico")
        .set("ProductName", "fdt")
        .set("FileDescription", "A fast, native Flutter DevTools")
        .set("OriginalFilename", "fdt.exe");
    res.compile()
        .expect("failed to embed the Windows resources");
}
