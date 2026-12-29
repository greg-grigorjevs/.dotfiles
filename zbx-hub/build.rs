use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=src/chrome_tab.m");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let obj_path = out_dir.join("chrome_tab.o");
    let lib_path = out_dir.join("libchrome_tab.a");

    let status = Command::new("clang")
        .args(["-c", "-O2", "-fobjc-arc", "-fPIC", "src/chrome_tab.m", "-o"])
        .arg(&obj_path)
        .status()
        .expect("failed to invoke clang");
    assert!(status.success(), "clang failed to compile src/chrome_tab.m");

    let status = Command::new("ar")
        .args(["rcs"])
        .arg(&lib_path)
        .arg(&obj_path)
        .status()
        .expect("failed to invoke ar");
    assert!(status.success(), "ar failed to create libchrome_tab.a");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=chrome_tab");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=Carbon");
    println!("cargo:rustc-link-lib=framework=Foundation");
}
