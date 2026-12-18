//! Embeds the icon and version info in `traceflare.exe`. Does nothing for other targets.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/windows/traceflare.ico");
    #[cfg(windows)]
    embed_windows_resources();
}

#[cfg(windows)]
fn embed_windows_resources() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icon/windows/traceflare.ico")
        .set("ProductName", "TraceFlare")
        .set("FileDescription", "A native profiler for Flutter apps")
        .set("OriginalFilename", "traceflare.exe");
    res.compile()
        .expect("failed to embed the Windows resources");
}
