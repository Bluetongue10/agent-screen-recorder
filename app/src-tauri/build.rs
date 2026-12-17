fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        build_sck_helper();
    }
    tauri_build::build()
}

/// Compile `sck/main.swift` to `binaries/agentrec-sck-<target>`, where
/// tauri.macos.conf.json's `externalBin` expects it. tauri-build then copies it
/// next to the app binary in target/<profile>.
fn build_sck_helper() {
    let target = std::env::var("TARGET").unwrap();
    let arch = if target.starts_with("aarch64") { "arm64" } else { "x86_64" };
    let out = std::path::Path::new("binaries").join(format!("agentrec-sck-{target}"));
    std::fs::create_dir_all("binaries").unwrap();
    println!("cargo:rerun-if-changed=sck/main.swift");
    let status = std::process::Command::new("xcrun")
        .args(["swiftc", "-O", "-target", &format!("{arch}-apple-macos13.0"), "sck/main.swift", "-o"])
        .arg(&out)
        .status()
        .expect("run xcrun swiftc");
    assert!(status.success(), "swiftc failed for sck/main.swift");
}
