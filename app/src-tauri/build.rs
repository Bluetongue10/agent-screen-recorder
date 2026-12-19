fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        build_sck_helper();
    }
    tauri_build::build()
}

/// Compile `sck/main.swift` to `binaries/showtell-sck-<target>`, where
/// tauri.macos.conf.json's `externalBin` expects it, and copy it next to the
/// binaries in target/<profile> so `cargo run` and the CLI find it there.
fn build_sck_helper() {
    let target = std::env::var("TARGET").unwrap();
    let arch = if target.starts_with("aarch64") { "arm64" } else { "x86_64" };
    let out = std::path::Path::new("binaries").join(format!("showtell-sck-{target}"));
    std::fs::create_dir_all("binaries").unwrap();
    println!("cargo:rerun-if-changed=sck/main.swift");
    let status = std::process::Command::new("xcrun")
        .args(["swiftc", "-O", "-target", &format!("{arch}-apple-macos13.0"), "sck/main.swift", "-o"])
        .arg(&out)
        .status()
        .expect("run xcrun swiftc");
    assert!(status.success(), "swiftc failed for sck/main.swift");
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let build_dir = out_dir.ancestors().find(|p| p.file_name().is_some_and(|n| n == "build")).unwrap();
    std::fs::copy(&out, build_dir.parent().unwrap().join("showtell-sck")).unwrap();
}
