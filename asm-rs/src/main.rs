//! `banner`, third way: the hand-written assembly of `../asm`, hosted in a Rust crate.
//!
//! There is no Rust code at run time. The entry point, the client, the daemon and the
//! drawing are all the assembly; `core` is linked only for the panic handler the language
//! demands, and nothing can reach it. What Rust contributes is at build time:
//!
//! - [`Node`], the queued-message record, is a `#[repr(C)]` struct, and the offsets the
//!   assembly indexes it with are `offset_of!` on that struct - derived, not hand-kept.
//! - The assembly is assembled by rustc itself, so a typo fails `cargo build`.
//!
//! What Rust does not do: `global_asm!` is opaque to the compiler. It checks no register
//! use, no calling convention, no stack discipline and no memory access.

#![no_std]
#![no_main]
#![deny(missing_docs)]

use core::arch::global_asm;
use core::mem::{offset_of, size_of};
use core::panic::PanicInfo;

/// Bytes kept for a message's sanitised source: 32 characters of up to 4 bytes, and a NUL.
const SOURCE_BYTES: usize = 136;
/// Bytes kept for a message's sanitised text: 400 characters of up to 4 bytes, and a NUL.
const TEXT_BYTES: usize = 1608;

/// One queued message, exactly as the assembly allocates and reads it.
///
/// Never constructed in Rust: it exists so the compiler, not a person, computes the
/// layout the assembly depends on.
#[repr(C)]
#[allow(dead_code)]
struct Node {
    /// The message behind this one in the queue.
    next: *mut Node,
    /// 0 ok, 1 warn, 2 err, 3 run.
    level: u32,
    source_len: u32,
    text_len: u32,
    _pad: u32,
    source: [u8; SOURCE_BYTES],
    text: [u8; TEXT_BYTES],
}

// A 32-character source of 4-byte characters must fit with its NUL, and likewise the text.
const _: () = assert!(SOURCE_BYTES > 32 * 4 && TEXT_BYTES > 400 * 4);

global_asm!(
    ".set N_NEXT, {next}",
    ".set N_LEVEL, {level}",
    ".set N_SOURCE_LEN, {source_len}",
    ".set N_TEXT_LEN, {text_len}",
    ".set N_SOURCE, {source}",
    ".set N_TEXT, {text}",
    ".set N_SIZE, {size}",
    next = const offset_of!(Node, next),
    level = const offset_of!(Node, level),
    source_len = const offset_of!(Node, source_len),
    text_len = const offset_of!(Node, text_len),
    source = const offset_of!(Node, source),
    text = const offset_of!(Node, text),
    size = const size_of::<Node>(),
);

// `raw`: the assembly's comments use braces, which are not format placeholders here.
global_asm!(include_str!(concat!(env!("OUT_DIR"), "/banner.s")), options(raw));

/// Unreachable: no Rust code runs, so nothing can panic.
#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    loop {}
}
