//! The long-lived half: a borderless, non-activating panel on every Space that plays queued
//! messages one at a time. It never takes focus. A click on a link opens it; a click
//! anywhere else dismisses the message at once.
//!
//! Threads: the socket thread reads and sanitises requests, then hands each to the main
//! queue. Everything else - the queue, the playhead, drawing - is main-thread only.
//!
//! Motion belongs to the window server. Each leg of a message's path is one
//! CABasicAnimation on the text layer plus one timer for its end, so between legs this
//! process is asleep: no display link, no per-frame code, no frames of its own.

use crate::cli::{calloc_or_die, die_errno, die3, log3, path_bytes};
use crate::gpu::{self, END_W, FADE, HEIGHT};
use crate::objc::{self, C, S, class, msg, msgf, msgr, sel};
use crate::state::{LINEBUF, Node, SCRATCH, g};
use crate::sys::{self, Id};
use crate::{cli, sys::NUMBER_DOUBLE};
use banner_core::{MAX_CHARS, MAX_SOURCE_CHARS, Request, clean, parse_request, plan};
use core::ffi::{c_int, c_void};
use core::mem::size_of;
use core::ptr::{null, null_mut};

/// Seconds the strip takes to fade once the queue is dry.
const FADE_SECS: f64 = 0.35;

/// Runs until `banner quit`. Exits at once if another daemon owns the socket.
pub unsafe fn run() -> ! {
    cli::socket_path();
    if cli::sock_connect() >= 0 {
        sys::exit(0);
    }
    let path = path_bytes(&g!().sockpath);
    sys::unlink(path.as_ptr().cast()); // nobody answered: a file here is a dead daemon's leftover
    let fd = sys::socket(1, 1, 0);
    if fd < 0 {
        die_errno(b"cannot create a socket", b"");
    }
    let addr = cli::make_addr();
    if sys::bind(fd, &addr, 106) != 0 {
        die_errno(b"cannot bind ", path);
    }
    if sys::listen(fd, 16) != 0 {
        die_errno(b"cannot listen on ", path);
    }
    objc::init();
    let app = msg!(class(C::NSApplication), SharedApplication);
    msg!(app, SetActivationPolicy, 1usize); // accessory: no Dock icon
    gpu::init();
    gpu::text_init();
    window_init();
    let mut thread = 0usize;
    // The descriptor rides in the pointer argument: widening an int, not a real address.
    if sys::pthread_create(&mut thread, null(), serve, fd as usize as *mut c_void) != 0 {
        die3(b"cannot start the socket thread", b"", b"", 1);
    }
    msg!(app, Run);
    sys::exit(0)
}

/// The panel under the menu bar of the primary display and its layers: the Metal layer
/// holds the still strip; above it a track layer, masked to fade at both ends, clips the
/// text layer that moves.
unsafe fn window_init() {
    let screen = msg!(msg!(class(C::NSScreen), Screens), FirstObject);
    if screen.is_null() {
        die3(
            b"no display: NSScreen lists none, so there is nowhere to put the strip",
            b"",
            b"",
            1,
        );
    }
    let frame = msgr!(screen, Frame);
    let visible = msgr!(screen, VisibleFrame);
    let top = visible.1 + visible.3; // top of the usable area: Cocoa's origin is bottom-left
    let (w, scale) = (frame.2, msgr!(screen, BackingScaleFactor).0);
    (g!().w, g!().scale) = (w, scale);

    // borderless | non-activating panel; buffered backing
    let panel = msgf!(
        msg!(class(C::NSPanel), Alloc),
        InitPanel,
        [frame.0, top - HEIGHT, w, HEIGHT],
        128usize,
        2usize,
        0usize
    );
    g!().panel = panel;
    msg!(panel, SetLevel, 25usize); // NSStatusWindowLevel
    msg!(panel, SetCollectionBehavior, 337usize); // all Spaces | stationary | ignores cycle | beside full screen
    msg!(panel, SetOpaque, 0usize);
    msg!(panel, SetHasShadow, 0usize);
    msg!(panel, SetHidesOnDeactivate, 0usize); // a panel hides when its app is not active; this one is never active
    msg!(panel, SetAnimationBehavior, 2usize); // none: appear in place, no zoom
    msg!(panel, SetIgnoresMouseEvents, 0usize); // said outright: a see-through window may let clicks fall through
    msg!(panel, SetBackgroundColor, msg!(class(C::NSColor), ClearColor));

    // BannerView : NSView, built at run time
    let cls = sys::objc_allocateClassPair(class(C::NSView), c"BannerView".as_ptr(), 0);
    sys::class_addMethod(cls, sel(S::MouseDown), mouse_down as *const c_void, c"v@:@".as_ptr());
    sys::class_addMethod(
        cls,
        sel(S::AcceptsFirstMouse),
        accepts_first_mouse as *const c_void,
        c"B@:@".as_ptr(),
    );
    sys::objc_registerClassPair(cls);
    let view = msgf!(msg!(cls, Alloc), InitWithFrame, [0.0, 0.0, w, HEIGHT]);

    let layer = msg!(msg!(class(C::CAMetalLayer), Layer), Retain);
    g!().layer = layer;
    msg!(layer, SetDevice, g!().device);
    msg!(layer, SetPixelFormat, gpu::BGRA8);
    msg!(layer, SetOpaque, 0usize);
    msgf!(layer, SetContentsScale, [scale]);
    msgf!(layer, SetDrawableSize, [w * scale, HEIGHT * scale]);
    msg!(
        layer,
        SetColorspace,
        sys::CGColorSpaceCreateWithName(sys::kCGColorSpaceSRGB)
    );
    msg!(view, SetLayer, layer);
    msg!(view, SetWantsLayer, 1usize);
    msg!(panel, SetContentView, view);

    let track = msg!(msg!(class(C::CALayer), Layer), Retain);
    msg!(track, SetMasksToBounds, 1usize);
    let text = msg!(msg!(class(C::CALayer), Layer), Retain);
    msgf!(text, SetAnchorPoint, [0.0, 0.0]); // bottom-left, so position.x is its left edge
    msgf!(text, SetContentsScale, [scale]);
    let mask = msg!(msg!(class(C::CAGradientLayer), Layer), Retain);
    msgf!(mask, SetStartPoint, [0.0, 0.5]);
    msgf!(mask, SetEndPoint, [1.0, 0.5]);
    let (clear, opaque) = (
        sys::CGColorCreateSRGB(0.0, 0.0, 0.0, 0.0),
        sys::CGColorCreateSRGB(0.0, 0.0, 0.0, 1.0),
    );
    let colors = [clear, opaque, opaque, clear]; // from left to right
    msg!(
        mask,
        SetColors,
        sys::CFArrayCreate(null_mut(), colors.as_ptr(), 4, &raw const sys::kCFTypeArrayCallBacks)
    );
    msg!(track, SetMask, mask);
    msg!(track, AddSublayer, text);
    msg!(layer, AddSublayer, track);
    (g!().track, g!().text, g!().mask) = (track, text, mask);
    g!().kp_x = gpu::cfstr(c"position.x");
    g!().kp_opacity = gpu::cfstr(c"opacity");
    g!().live = true;
}

/// The socket thread: one connection at a time, any number of lines each.
extern "C" fn serve(arg: *mut c_void) -> *mut c_void {
    // SAFETY: `arg` is the listening descriptor run() passed; LINEBUF and SCRATCH are this
    // thread's alone.
    unsafe {
        let listener = arg as usize as c_int; // narrowing back the int that rode in the pointer
        loop {
            let fd = sys::accept(listener, null_mut(), null_mut());
            if fd < 0 {
                log3(b"accept failed", b"", b"");
                sys::usleep(100_000); // do not spin on a persistent failure
                continue;
            }
            let timeout = [2i64, 0]; // a stuck client must not wedge the queue for everyone else
            sys::setsockopt(fd, 0xffff, 0x1006, timeout.as_ptr().cast(), 16);
            let (mut len, mut overflowed, mut byte) = (0usize, false, 0u8);
            let flush = |len: &mut usize, overflowed: &mut bool| {
                match (*LINEBUF.get()).get(..*len) {
                    Some(line) if !*overflowed => process_line(line),
                    _ => log3(b"ignored a request longer than 8191 bytes", b"", b""),
                }
                (*len, *overflowed) = (0, false);
            };
            while sys::read(fd, (&raw mut byte).cast(), 1) == 1 {
                if byte == b'\n' {
                    flush(&mut len, &mut overflowed);
                } else if let Some(slot) = (*LINEBUF.get()).get_mut(len).filter(|_| len < 8191) {
                    *slot = byte;
                    len += 1;
                } else {
                    overflowed = true;
                }
            }
            if len > 0 {
                flush(&mut len, &mut overflowed); // a last line with no newline still counts
            }
            sys::close(fd);
        }
    }
}

/// True when the bytes are well-formed UTF-8, by CoreFoundation's reading.
unsafe fn utf8_ok(bytes: &[u8]) -> bool {
    let s = sys::CFStringCreateWithBytes(null_mut(), bytes.as_ptr(), bytes.len().cast_signed(), sys::UTF8, false);
    if s.is_null() {
        return false;
    }
    sys::CFRelease(s);
    true
}

/// A request off the wire. Untrusted: validated as UTF-8, stripped of control characters
/// and capped before anything else sees it.
unsafe fn process_line(line: &[u8]) {
    const MALFORMED: &[u8] = b"ignored malformed request (expected Q, or <o|w|e|r> source 0x1F text, as UTF-8)";
    match parse_request(line) {
        Request::Quit => sys::exit(0),
        Request::Show { level, source, text } if utf8_ok(source) && utf8_ok(text) => {
            let node: *mut Node = calloc_or_die(1, size_of::<Node>(), b"a message node").as_ptr().cast();
            let scratch = &mut *SCRATCH.get();
            (*node).level = u32::try_from(level.index()).unwrap_or(0);
            let n = clean(source, scratch, MAX_SOURCE_CHARS);
            if copy(&mut (*node).source, scratch, n).is_err() {
                sys::free(node.cast());
                return log3(b"source buffer too short", b"", b"");
            }
            (*node).source_len = u32::try_from(n).unwrap_or(0);
            let n = clean(text, scratch, MAX_CHARS);
            if n == 0 {
                sys::free(node.cast());
                return log3(b"ignored a message with no visible text", b"", b"");
            }
            if copy(&mut (*node).text, scratch, n).is_err() {
                sys::free(node.cast());
                return log3(b"text buffer too short", b"", b"");
            }
            (*node).text_len = u32::try_from(n).unwrap_or(0);
            sys::dispatch_async_f(&raw const sys::_dispatch_main_q, node.cast(), on_show);
        }
        _ => log3(MALFORMED, b"", b""),
    }
}

/// The first `n` bytes of `src` into `dst`. Returns `Err` if either buffer is too short.
fn copy(dst: &mut [u8], src: &[u8], n: usize) -> Result<(), ()> {
    match (dst.get_mut(..n), src.get(..n)) {
        (Some(dst), Some(src)) => {
            dst.copy_from_slice(src);
            Ok(())
        }
        _ => Err(()),
    }
}

/// Main queue. Queues the message; plays it now if the strip is idle.
extern "C" fn on_show(context: *mut c_void) {
    // SAFETY: main thread; `context` is the node process_line allocated and gave away.
    unsafe {
        let node: *mut Node = context.cast();
        match g!().tail.as_mut() {
            Some(tail) => tail.next = node,
            None => g!().head = node,
        }
        g!().tail = node;
        g!().qlen += 1;
        if g!().now.is_null() {
            start_next(); // draws a first frame, so the panel never shows a stale one
            msg!(g!().panel, OrderFrontRegardless);
        } else {
            gpu::atlas_build(); // the counter at the right changed
            draw_now();
        }
    }
}

/// Layer changes between `tx_begin` and `tx_commit` land at once, not animated.
pub unsafe fn tx_begin() {
    msg!(class(C::CATransaction), Begin);
    msg!(class(C::CATransaction), SetDisableActions, 1usize);
}

pub unsafe fn tx_commit() {
    msg!(class(C::CATransaction), Commit);
}

/// A CFNumber, owned by the caller.
unsafe fn cfnum(value: f64) -> Id {
    sys::CFNumberCreate(null_mut(), NUMBER_DOUBLE, (&raw const value).cast())
}

/// A linear CABasicAnimation. The caller sets the model value to `to`, so nothing snaps
/// back when it ends.
unsafe fn animate(layer: Id, key_path: Id, from: f64, to: f64, secs: f64) {
    let animation = msg!(class(C::CABasicAnimation), AnimationWithKeyPath, key_path);
    let (from, to) = (cfnum(from), cfnum(to));
    msg!(animation, SetFromValue, from);
    msg!(animation, SetToValue, to);
    sys::CFRelease(from);
    sys::CFRelease(to);
    msgf!(animation, SetDuration, [secs]);
    msg!(layer, AddAnimation, animation, key_path); // keyed by its path: a new one replaces the old
}

/// `leg_end` fires after `secs`, unless something bumps the generation first.
unsafe fn timer(secs: f64) {
    // Truncation intended: whole nanoseconds of a duration that is seconds long.
    let when = sys::dispatch_time(0, (secs * 1e9) as i64);
    g!().generation += 1;
    sys::dispatch_after_f(
        when,
        &raw const sys::_dispatch_main_q,
        g!().generation as *mut c_void,
        leg_end,
    );
}

/// Hands the current leg to the window server and sets a timer for its end.
unsafe fn leg_begin() {
    let Some(&leg) = g!().legs.get(g!().leg) else { return };
    tx_begin();
    msgf!(g!().text, SetPosition, [leg.to, 0.0]);
    if leg.from != leg.to {
        animate(g!().text, g!().kp_x, leg.from, leg.to, leg.secs); // a rest moves nothing: only the timer runs
    }
    tx_commit();
    timer(leg.secs);
}

/// Main queue, when a leg or the fade-out is due to end.
/// Advances the playhead: next leg, next message, or fade the strip out when dry.
extern "C" fn leg_end(context: *mut c_void) {
    // SAFETY: main thread; `context` is a generation number, never dereferenced.
    unsafe {
        if context as usize != g!().generation {
            return; // stale: a click or a new message got there first
        }
        let now = g!().now;
        if now.is_null() {
            return hide(); // the fade-out has run its course
        }
        if g!().leg + 1 < g!().nlegs {
            g!().leg += 1;
            return leg_begin();
        }
        sys::free(now.cast()); // the message has played out
        g!().now = null_mut();
        if start_next() {
            return;
        }
        tx_begin(); // queue dry: fade the whole strip, then hide
        msgf!(g!().layer, SetOpacity, [0.0f32]);
        animate(g!().layer, g!().kp_opacity, 1.0, 0.0, FADE_SECS);
        tx_commit();
        timer(FADE_SECS);
    }
}

/// True when a queued message became the one on screen, drawn and moving.
unsafe fn start_next() -> bool {
    let Some(node) = g!().head.as_mut() else { return false };
    g!().head = node.next;
    if node.next.is_null() {
        g!().tail = null_mut();
    }
    node.next = null_mut();
    g!().qlen -= 1;
    g!().now = node;
    g!().level = usize::try_from(node.level).unwrap_or(0);
    gpu::atlas_build();
    let track_w = g!().w - g!().tag_w - END_W; // the track is what the tag and the counter leave
    g!().nlegs = plan(g!().text_w, track_w, &mut g!().legs);
    g!().leg = 0;

    tx_begin(); // lay the track out for this tag's width
    msg!(g!().layer, RemoveAllAnimations); // a fade-out may have been under way
    msgf!(g!().layer, SetOpacity, [1.0f32]);
    msg!(g!().text, RemoveAllAnimations);
    msgf!(g!().track, SetFrame, [g!().tag_w, 0.0, track_w, HEIGHT]);
    msgf!(g!().mask, SetFrame, [0.0, 0.0, track_w, HEIGHT]);
    let fade = FADE / track_w;
    let stops = [cfnum(0.0), cfnum(fade), cfnum(1.0 - fade), cfnum(1.0)];
    let locations = sys::CFArrayCreate(null_mut(), stops.as_ptr(), 4, &raw const sys::kCFTypeArrayCallBacks);
    for stop in stops {
        sys::CFRelease(stop);
    }
    msg!(g!().mask, SetLocations, locations);
    sys::CFRelease(locations);
    tx_commit();
    draw_now();
    leg_begin();
    true
}

/// Off screen now, every timer void, ready to show again.
unsafe fn hide() {
    g!().generation += 1;
    msg!(g!().panel, OrderOut, 0usize);
}

/// One frame of the still strip to the Metal layer.
unsafe fn draw_now() {
    let drawable = msg!(g!().layer, NextDrawable);
    if !drawable.is_null() {
        gpu::frame(msg!(drawable, Texture), drawable);
    }
}

/// -[BannerView acceptsFirstMouse:] a click lands though the panel is never key.
extern "C" fn accepts_first_mouse(_this: Id, _cmd: Id, _event: Id) -> bool {
    true
}

/// -[BannerView mouseDown:]
extern "C" fn mouse_down(_this: Id, _cmd: Id, event: Id) {
    // SAFETY: main thread, called by AppKit with a live NSEvent.
    unsafe {
        if g!().now.is_null() {
            return;
        }
        let x = msgr!(event, LocationInWindow).0; // from the strip's left
        if x >= g!().tag_w && x < g!().w - END_W {
            // Where the window server has the text this instant: links are clickable
            // where the eye sees them.
            let shown = msg!(g!().text, PresentationLayer);
            let text = if shown.is_null() { g!().text } else { shown };
            let tx = x - g!().tag_w - msgr!(text, Position).0;
            let links = g!().links.get(..g!().nlinks).unwrap_or(&[]);
            if let Some(link) = links.iter().find(|l| tx >= l.x0 && tx < l.x1) {
                let url = g!()
                    .segbuf
                    .get(link.url_off..link.url_off + link.url_len)
                    .unwrap_or(&[]);
                open_url(url);
                return log3(b"opened a link by a click", b"", b"");
            }
        }
        // In the log, so a message that vanished early can be told from one cut short by a bug.
        log3(b"dismissed by a click", b"", b"");
        sys::free(g!().now.cast());
        g!().now = null_mut();
        if !start_next() {
            hide();
        }
    }
}

/// Only ever called with an http(s) URL banner_core::segments split out.
unsafe fn open_url(url: &[u8]) {
    let string = sys::CFStringCreateWithBytes(null_mut(), url.as_ptr(), url.len().cast_signed(), sys::UTF8, false);
    if string.is_null() {
        return;
    }
    let url = msg!(class(C::NSUrl), UrlWithString, string);
    if url.is_null() {
        log3(b"refused to open a link that is not a valid URL", b"", b"");
    } else {
        msg!(msg!(class(C::NSWorkspace), SharedWorkspace), OpenUrl, url);
    }
    sys::CFRelease(string);
}
