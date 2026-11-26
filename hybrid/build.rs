//! Compiles the Metal shader shared with `../asm` and names the frameworks to link.

use std::path::PathBuf;
use std::process::Command;
use std::{env, fs};

const FRAMEWORKS: [&str; 7] = [
    "AppKit",
    "QuartzCore",
    "Metal",
    "CoreText",
    "CoreGraphics",
    "CoreFoundation",
    "ImageIO",
];

fn run(cmd: &mut Command) {
    let status = cmd.status().unwrap_or_else(|e| panic!("cannot run {cmd:?}: {e}"));
    assert!(status.success(), "{cmd:?} failed with {status}");
}

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR")).join("..");
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let (shader, font) = (root.join("asm/strip.metal"), root.join("assets/AudiowideMono.ttf"));
    let (air, metallib) = (out.join("strip.air"), out.join("strip.metallib"));
    run(Command::new("xcrun")
        .args(["metal", "-mmacosx-version-min=14.0", "-O2", "-c"])
        .arg(&shader)
        .arg("-o")
        .arg(&air));
    run(Command::new("xcrun").arg("metallib").arg(&air).arg("-o").arg(&metallib));
    // include_bytes! wants a path known at compile time: copy the font beside the metallib.
    let copy = out.join("font.ttf");
    fs::copy(&font, &copy).unwrap_or_else(|e| panic!("cannot copy {} to {}: {e}", font.display(), copy.display()));

    for path in [shader, font] {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rustc-link-lib=System");
    for framework in FRAMEWORKS {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
