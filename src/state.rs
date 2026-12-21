//! Every global, in one struct. One writer for all of it: the main thread (`linebuf` and
//! `scratch` belong to the socket thread; the client is single-threaded).

use crate::sys::Id;
use banner_core::{Leg, Seg};
use core::cell::UnsafeCell;
use core::mem::MaybeUninit;

/// A global the program promises to touch from one thread at a time.
pub struct Global<T>(UnsafeCell<T>);

// SAFETY: not enforced by the type. Each Global is documented with the one thread that
// uses it, and the program keeps to that, exactly as the assembly did with its .bss.
unsafe impl<T> Sync for Global<T> {}

impl<T> Global<T> {
    /// All-zero, so the static lands in .bss and costs nothing on disk.
    pub const fn zeroed() -> Global<T> {
        // SAFETY: only instantiated with types for which all-zero is a valid value:
        // integers, floats, bools, raw pointers, and arrays and structs of those.
        Global(UnsafeCell::new(unsafe { MaybeUninit::zeroed().assume_init() }))
    }

    pub const fn get(&self) -> *mut T {
        self.0.get()
    }
}

/// A queued message, calloc'd. `source` and `text` are sanitised, NUL-terminated UTF-8.
#[repr(C)]
pub struct Node {
    pub next: *mut Node,
    pub level: u32,
    pub source_len: u32,
    pub text_len: u32,
    pub source: [u8; 136],
    pub text: [u8; 1608],
}

/// Where a link sits, in points from the text's left, and the URL a click on it opens.
#[derive(Clone, Copy)]
pub struct Link {
    pub x0: f64,
    pub x1: f64,
    pub url_off: usize,
    pub url_len: usize,
}

pub struct State {
    pub sockpath: [u8; 1024],
    pub logpath: [u8; 1024],
    pub exe: [u8; 1024],
    pub cwd: [u8; 1024],
    /// The message as typed: argv words joined with spaces.
    pub raw: [u8; 65536],
    /// One request line.
    pub line: [u8; 72000],
    /// Socket thread: the line being read.
    pub linebuf: [u8; 8192],
    /// Socket thread: sanitised output.
    pub scratch: [u8; 8200],

    pub device: Id,
    pub cmdq: Id,
    pub pipeline: Id,
    /// Three rows: tag label, counter, message.
    pub atlas: Id,
    pub atlas_w: usize,
    /// CAMetalLayer: the still strip.
    pub layer: Id,
    pub panel: Id,
    /// Clips the text to the track, masked to fade at both ends.
    pub track: Id,
    pub mask: Id,
    /// The message, moved by the window server.
    pub text: Id,
    /// True in the daemon: the text is a layer. False for snap: the shader draws it.
    pub live: bool,
    pub kp_x: Id,
    pub kp_opacity: Id,
    pub font_body: Id,
    pub font_tag: Id,
    pub col_ink: Id,
    pub col_link: Id,
    pub col_accent: [Id; 4],
    pub col_onaccent: [Id; 4],

    /// Strip width in points, and pixels per point.
    pub w: f64,
    pub scale: f64,

    /// Waiting messages, oldest first.
    pub head: *mut Node,
    pub tail: *mut Node,
    pub qlen: u64,
    /// The message on screen, or null.
    pub now: *mut Node,
    /// Its level; outlives it for the fade-out.
    pub level: usize,
    pub legs: [Leg; 5],
    pub nlegs: usize,
    pub leg: usize,
    /// snap only: the text's left edge from the track's left.
    pub text_x: f64,
    pub text_w: f64,
    pub tag_w: f64,
    pub tagtex_w: f64,
    pub endtex_w: f64,
    /// Bumped whenever a timer is set or voided; a stale one compares and drops.
    pub generation: usize,
    pub nlinks: usize,
    pub links: [Link; 128],
    pub segs: [Seg; 2048],
    pub segbuf: [u8; 16384],
    /// The fragment shader's uniforms.
    pub uni: [f32; 20],
}

pub static G: Global<State> = Global::zeroed();

/// The state, as a place: `g!().field`. Never held as a reference across a call.
macro_rules! g {
    () => {
        (*$crate::state::G.get())
    };
}
pub(crate) use g;
