//! `banner`, fourth arm: the assembly of `../asm` moved into Rust wherever Rust can say it.
//!
//! Behaviour is the assembly's, call for call. What changed is who keeps the books:
//!
//! - Logic (sanitising, link splitting, scroll planning, option and wire parsing) is the
//!   `banner_core` library: safe Rust that forbids `unsafe` and has tests.
//! - System and framework calls are typed `extern` declarations (`sys`).
//! - Objective-C sends stay assembly - inline `asm!` (`objc`), with the operands declared
//!   so the compiler allocates registers around each one.
//!
//! No std, no allocator of its own, no unwinding. Same socket and wire format as `../asm`,
//! so the two are interchangeable.

#![no_std]
#![no_main]
#![deny(missing_docs)]
// The bodies below are sequences of foreign calls: one `unsafe fn` per routine states the
// contract once, instead of a block around every line.
#![allow(unsafe_op_in_unsafe_fn)]

mod cli;
mod daemon;
mod gpu;
mod objc;
mod state;
mod sys;

use core::ffi::{c_char, c_int};
use core::panic::PanicInfo;

/// The C entry point.
///
/// # Safety
/// Called once by the C runtime, with `argv` pointing at `argc` NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    cli::main(cli::Args::new(argc, argv))
}

/// Nothing here panics by construction; if that is ever wrong, die loudly, not quietly.
#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    // SAFETY: abort takes no arguments and does not return.
    unsafe { sys::abort() }
}
