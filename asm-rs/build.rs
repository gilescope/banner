//! Gathers `../asm/*.s` into one file for `global_asm!`, and compiles the Metal shader.
//!
//! The pure-assembly build makes one object per file, so each file has its own `L_*` label
//! namespace and its own `.include "macros.inc"`. `global_asm!` is one translation unit, so
//! here the macros are emitted once and every file's local labels get the file's name
//! appended. The hand-kept `N_*` layout constants are dropped: `src/main.rs` supplies them.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

const FILES: [&str; 6] = ["state", "objc", "msg", "cli", "daemon", "gpu"];
const FRAMEWORKS: [&str; 7] = [
    "AppKit",
    "QuartzCore",
    "Metal",
    "CoreText",
    "CoreGraphics",
    "CoreFoundation",
    "ImageIO",
];

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// Appends `_<stem>` to every assembler-local label (`L_name`, `Lx_name`), so files that
/// reuse a label name can share one translation unit.
fn uniquify(src: &str, stem: &str) -> String {
    let bytes = src.as_bytes();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = String::with_capacity(src.len() + src.len() / 8);
    let mut i = 0;
    while i < bytes.len() {
        let starts_word = i == 0 || !is_word(bytes[i - 1]);
        let rest = &bytes[i..];
        let prefix = match rest {
            [b'L', b'_', ..] => 2,
            [b'L', c, b'_', ..] if c.is_ascii_lowercase() => 3,
            _ => 0,
        };
        if starts_word && prefix > 0 {
            let end = i + rest.iter().position(|&b| !is_word(b)).unwrap_or(rest.len());
            out.push_str(&src[i..end]);
            out.push('_');
            out.push_str(stem);
            i = end;
        } else {
            // Copy one whole character: the sources carry non-ASCII glyphs in strings.
            let len = src[i..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&src[i..i + len]);
            i += len;
        }
    }
    out
}

fn run(cmd: &mut Command) {
    let status = cmd.status().unwrap_or_else(|e| panic!("cannot run {cmd:?}: {e}"));
    assert!(status.success(), "{cmd:?} failed with {status}");
}

fn main() {
    let asm = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR")).join("../asm");
    let assets = asm.join("../assets");
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR"));

    let (air, metallib) = (out.join("strip.air"), out.join("strip.metallib"));
    let shader = asm.join("strip.metal");
    run(Command::new("xcrun")
        .args(["metal", "-mmacosx-version-min=14.0", "-O2", "-c"])
        .arg(&shader)
        .arg("-o")
        .arg(&air));
    run(Command::new("xcrun").arg("metallib").arg(&air).arg("-o").arg(&metallib));

    let macros = read(&asm.join("macros.inc"));
    let mut all: String = macros
        .lines()
        .filter(|l| !l.starts_with(".set N_"))
        .flat_map(|l| [l, "\n"])
        .collect();
    let font = assets.join("AudiowideMono.ttf");
    for stem in FILES {
        let path = asm.join(format!("{stem}.s"));
        let src = read(&path)
            .replace(".include \"macros.inc\"", "")
            .replace("build/strip.metallib", &metallib.display().to_string())
            .replace("../assets/AudiowideMono.ttf", &font.display().to_string());
        all.push_str(&uniquify(&src, stem));
        all.push('\n');
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let combined = out.join("banner.s");
    fs::write(&combined, all).unwrap_or_else(|e| panic!("cannot write {}: {e}", combined.display()));

    for path in [asm.join("macros.inc"), shader, font] {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rustc-link-lib=System");
    for framework in FRAMEWORKS {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
