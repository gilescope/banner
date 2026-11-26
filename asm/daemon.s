// The long-lived half: a borderless, non-activating panel on every Space that plays queued
// messages one at a time. It never takes focus. A click on a link opens it; a click
// anywhere else dismisses the message at once.
//
// Threads: the socket thread reads and sanitises requests, then hands each to the main
// queue. Everything else - the queue, the playhead, drawing - is main-thread only.

.include "macros.inc"

.section __TEXT,__cstring,cstring_literals
L_sockname:   .asciz "banner-asm.sock"
L_empty:      .asciz ""
L_clsname:    .asciz "BannerView"
L_types_v:    .asciz "v@:@"
L_types_b:    .asciz "B@:@"
L_e_sock:     .asciz "cannot create a socket"
L_e_bind:     .asciz "cannot bind "
L_e_listen:   .asciz "cannot listen on "
L_e_screen:   .asciz "no display: NSScreen lists none, so there is nowhere to put the strip"
L_e_thread:   .asciz "cannot start the socket thread"
L_e_accept:   .asciz "accept failed"
L_e_long:     .asciz "ignored a request longer than 8191 bytes"
L_e_bad:      .asciz "ignored malformed request (expected Q, or <o|w|e|r> source 0x1F text, as UTF-8)"
L_e_blank:    .asciz "ignored a message with no visible text"
L_e_url:      .asciz "refused to open a link that is not a valid URL"

.text

// daemon_run(): runs until `banner quit`. Exits at once if another daemon owns the socket.
.globl _daemon_run
.p2align 2
_daemon_run:
    ENTER
    sub sp, sp, #128                // 0 sockaddr_un, 112 pthread_t
    LA x0, g_sockpath
    LA x1, L_sockname
    bl _state_path
    bl _sock_connect
    tbnz w0, #31, 1f
    mov w0, #0
    bl _exit
1:  LA x0, g_sockpath               // nobody answered: a file here is a dead daemon's leftover
    bl _unlink
    mov w0, #1
    mov w1, #1
    mov w2, #0
    bl _socket
    mov w19, w0
    tbz w19, #31, 2f
    LA x0, L_e_sock
    LA x1, L_empty
    bl _die_errno
2:  mov x0, sp
    bl _make_addr
    mov w0, w19
    mov x1, sp
    mov w2, #106
    bl _bind
    cbz w0, 3f
    LA x0, L_e_bind
    LA x1, g_sockpath
    bl _die_errno
3:  mov w0, w19
    mov w1, #16
    bl _listen
    cbz w0, 4f
    LA x0, L_e_listen
    LA x1, g_sockpath
    bl _die_errno
4:  bl _objc_init
    LG x0, C_NSApplication
    MSG S_sharedApplication
    mov x20, x0
    mov x2, #1                      // NSApplicationActivationPolicyAccessory: no Dock icon
    MSG S_setActivationPolicy
    bl _gpu_init
    bl _text_init
    bl _window_init
    add x0, sp, #112
    mov x1, #0
    LA x2, _serve_thread
    sxtw x3, w19
    bl _pthread_create
    cbz w0, 5f
    LA x0, L_e_thread
    LA x1, L_empty
    LA x2, L_empty
    mov w3, #1
    bl _die3
5:  mov x0, x20
    MSG S_run
    mov w0, #0
    bl _exit

// The panel under the menu bar of the primary display, its Metal layer and display link.
.p2align 2
_window_init:
    ENTER
    LG x0, C_NSScreen
    MSG S_screens
    MSG S_firstObject
    mov x19, x0
    cbnz x19, 1f
    LA x0, L_e_screen
    LA x1, L_empty
    LA x2, L_empty
    mov w3, #1
    bl _die3
1:  MSG S_frame                     // d0..d3 = x, y, width, height
    fmov d8, d0
    fmov d10, d2
    mov x0, x19
    MSG S_visibleFrame
    fadd d12, d1, d3                // top of the usable area: Cocoa's origin is bottom-left
    mov x0, x19
    MSG S_backingScaleFactor
    STD d0, g_scale
    STD d10, g_W
    LDD d13, K_H

    LG x0, C_NSPanel
    MSG S_alloc
    fmov d0, d8
    fsub d1, d12, d13
    fmov d2, d10
    fmov d3, d13
    mov x2, #128                    // borderless | NSWindowStyleMaskNonactivatingPanel
    mov x3, #2                      // NSBackingStoreBuffered
    mov x4, #0
    MSG S_initPanel
    mov x20, x0
    SG x20, g_panel, x9
    mov x2, #25                     // NSStatusWindowLevel
    MSG S_setLevel
    mov x0, x20
    mov x2, #337                    // all Spaces | stationary | ignores cycle | beside full screen
    MSG S_setCollectionBehavior
    mov x0, x20
    mov x2, #0
    MSG S_setOpaque
    mov x0, x20
    mov x2, #0
    MSG S_setHasShadow
    mov x0, x20
    mov x2, #0                      // a panel hides when its app is not active; this one is never active
    MSG S_setHidesOnDeactivate
    mov x0, x20
    mov x2, #2                      // NSWindowAnimationBehaviorNone: appear in place, no zoom
    MSG S_setAnimationBehavior
    mov x0, x20
    mov x2, #0                      // said outright: a see-through window may otherwise let clicks fall through
    MSG S_setIgnoresMouseEvents
    LG x0, C_NSColor
    MSG S_clearColor
    mov x2, x0
    mov x0, x20
    MSG S_setBackgroundColor

    LG x0, C_NSView                 // BannerView : NSView, built at run time
    LA x1, L_clsname
    mov x2, #0
    bl _objc_allocateClassPair
    mov x21, x0
    LG x1, S_mouseDown
    LA x2, _view_mouse_down
    LA x3, L_types_v
    bl _class_addMethod
    mov x0, x21
    LG x1, S_tick
    LA x2, _view_tick
    LA x3, L_types_v
    bl _class_addMethod
    mov x0, x21
    LG x1, S_acceptsFirstMouse
    LA x2, _view_accepts_first_mouse
    LA x3, L_types_b
    bl _class_addMethod
    mov x0, x21
    bl _objc_registerClassPair
    mov x0, x21
    MSG S_alloc
    fmov d0, xzr
    fmov d1, xzr
    fmov d2, d10
    fmov d3, d13
    MSG S_initWithFrame
    mov x22, x0
    SG x22, g_view, x9

    LG x0, C_CAMetalLayer
    MSG S_layer
    MSG S_retain
    mov x23, x0
    SG x23, g_layer, x9
    LG x2, g_device
    MSG S_setDevice
    mov x0, x23
    mov x2, #80                     // MTLPixelFormatBGRA8Unorm
    MSG S_setPixelFormat
    mov x0, x23
    mov x2, #0
    MSG S_setOpaque
    mov x0, x23
    LDD d0, g_scale
    MSG S_setContentsScale
    mov x0, x23
    LDD d2, g_scale
    fmul d0, d10, d2
    fmul d1, d13, d2
    MSG S_setDrawableSize
    GOT x0, _kCGColorSpaceSRGB
    ldr x0, [x0]
    bl _CGColorSpaceCreateWithName
    mov x2, x0
    mov x0, x23
    MSG S_setColorspace
    mov x0, x22
    mov x2, x23
    MSG S_setLayer
    mov x0, x22
    mov x2, #1
    MSG S_setWantsLayer
    mov x0, x20
    mov x2, x22
    MSG S_setContentView

    mov x0, x22                     // paused until there is something to play
    mov x2, x22
    LG x3, S_tick
    MSG S_displayLink
    MSG S_retain
    mov x24, x0
    SG x24, g_link, x9
    mov x2, #1
    MSG S_setPaused
    LG x0, C_NSRunLoop
    MSG S_mainRunLoop
    mov x2, x0
    GOT x3, _NSRunLoopCommonModes
    ldr x3, [x3]
    mov x0, x24
    MSG S_addToRunLoop
    LEAVE

// serve_thread(fd): one connection at a time, any number of lines each.
.p2align 2
_serve_thread:
    ENTER
    sub sp, sp, #32                 // 0 timeval, 16 the byte just read
    mov w19, w0
    LA x21, g_linebuf
Lv_accept:
    mov w0, w19
    mov x1, #0
    mov x2, #0
    bl _accept
    mov w20, w0
    tbz w20, #31, 1f
    LA x0, L_e_accept
    LA x1, L_empty
    LA x2, L_empty
    bl _log3
    mov w0, #0x86a0                 // 100 ms: do not spin on a persistent failure
    movk w0, #1, lsl #16
    bl _usleep
    b Lv_accept
1:  mov x8, #2                      // a stuck client must not wedge the queue for everyone else
    stp x8, xzr, [sp]
    mov w0, w20
    mov w1, #0xffff                 // SOL_SOCKET
    mov w2, #0x1006                 // SO_RCVTIMEO
    mov x3, sp
    mov w4, #16
    bl _setsockopt
    mov x22, #0                     // bytes in the line
    mov x23, #0                     // the line overflowed
Lv_read:
    mov w0, w20
    add x1, sp, #16
    mov x2, #1
    bl _read
    cmp x0, #1
    b.ne Lv_eof
    ldrb w8, [sp, #16]
    cmp w8, #10
    b.eq Lv_line
    mov x9, #8191
    cmp x22, x9
    b.hs 2f
    strb w8, [x21, x22]
    add x22, x22, #1
    b Lv_read
2:  mov x23, #1
    b Lv_read
Lv_line:
    bl Lv_flush
    b Lv_read
Lv_eof:
    cbz x22, 3f                     // a last line with no newline still counts
    bl Lv_flush
3:  mov w0, w20
    bl _close
    b Lv_accept
Lv_flush:
    stp x29, x30, [sp, #-16]!
    cbnz x23, 4f
    mov x0, x21
    mov x1, x22
    bl _process_line
    b 5f
4:  LA x0, L_e_long
    LA x1, L_empty
    LA x2, L_empty
    bl _log3
5:  mov x22, #0
    mov x23, #0
    ldp x29, x30, [sp], #16
    ret

// process_line(buf, len): a request off the wire. Untrusted: validated as UTF-8, stripped
// of control characters and capped before anything else sees it.
.p2align 2
_process_line:
    ENTER
    mov x19, x0
    mov x20, x1
    cbz x20, Ll_bad
    ldrb w8, [x19]
    cmp w8, #81                     // Q
    b.ne 1f
    cmp x20, #1
    b.ne Ll_bad
    mov w0, #0
    bl _exit
1:  mov x21, #0
    cmp w8, #111                    // o
    b.eq 2f
    mov x21, #1
    cmp w8, #119                    // w
    b.eq 2f
    mov x21, #2
    cmp w8, #101                    // e
    b.eq 2f
    mov x21, #3
    cmp w8, #114                    // r
    b.ne Ll_bad
2:  add x23, x19, #1                // source
    mov x0, x23
    mov w1, #0x1f
    sub x2, x20, #1
    bl _memchr
    cbz x0, Ll_bad
    sub x24, x0, x23                // source length
    add x25, x0, #1                 // text
    add x8, x19, x20
    sub x26, x8, x25                // text length
    mov x0, x23
    mov x1, x24
    bl _utf8_ok
    cbz w0, Ll_bad
    mov x0, x25
    mov x1, x26
    bl _utf8_ok
    cbz w0, Ll_bad
    mov x0, #1
    mov x1, #1768
    bl _calloc
    mov x27, x0
    str w21, [x27, #8]
    mov x0, x23
    mov x1, x24
    LA x2, g_scratch
    mov x3, #32
    bl _banner_clean
    str w0, [x27, #12]
    mov x2, x0
    add x0, x27, #24
    LA x1, g_scratch
    bl _memcpy
    mov x0, x25
    mov x1, x26
    LA x2, g_scratch
    mov x3, #400
    bl _banner_clean
    cbz x0, Ll_blank
    str w0, [x27, #16]
    mov x2, x0
    add x0, x27, #160
    LA x1, g_scratch
    bl _memcpy
    GOT x0, __dispatch_main_q
    mov x1, x27
    LA x2, _on_show
    bl _dispatch_async_f
    LEAVE
Ll_blank:
    mov x0, x27
    bl _free
    LA x0, L_e_blank
    b 3f
Ll_bad:
    LA x0, L_e_bad
3:  LA x1, L_empty
    LA x2, L_empty
    bl _log3
    LEAVE

// utf8_ok(bytes, len) -> 1 when the bytes are well-formed UTF-8
.globl _utf8_ok
.p2align 2
_utf8_ok:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    mov x2, x1
    mov x1, x0
    mov x0, #0
    UTF8 w3
    mov w4, #0
    bl _CFStringCreateWithBytes
    cbz x0, 1f
    bl _CFRelease
    mov w0, #1
1:  ldp x29, x30, [sp], #16
    ret

// on_show(msg): main queue. Queues the message; plays it now if the strip is idle.
.p2align 2
_on_show:
    ENTER
    mov x19, x0
    LG x8, g_tail
    cbz x8, 1f
    str x19, [x8]
    b 2f
1:  SG x19, g_head, x9
2:  SG x19, g_tail, x9
    LG x8, g_qlen
    add x8, x8, #1
    SG x8, g_qlen, x9
    LG x8, g_now
    cbnz x8, 3f
    bl _CACurrentMediaTime
    bl _start_next
    bl _draw_now                    // a first frame before the panel shows, not a stale one
    LG x0, g_panel
    MSG S_orderFrontRegardless
    LG x0, g_link
    mov x2, #0
    MSG S_setPaused
    LEAVE
3:  bl _atlas_build                 // the counter at the right changed
    bl _draw_now                    // by hand: the display link may be parked on a rest
    LEAVE

// start_next(now: d0) -> 1 when a queued message became the one on screen
.p2align 2
_start_next:
    ENTER
    fmov d8, d0
    LG x19, g_head
    cbnz x19, 1f
    mov w0, #0
    LEAVE
1:  ldr x8, [x19]
    SG x8, g_head, x9
    cbnz x8, 2f
    SG xzr, g_tail, x9
2:  str xzr, [x19]
    LG x8, g_qlen
    sub x8, x8, #1
    SG x8, g_qlen, x9
    SG x19, g_now, x9
    ldr w8, [x19, #8]
    SG x8, g_curlevel, x9
    bl _atlas_build
    LDD d0, g_text_w
    LDD d1, g_W                     // the track is what the tag and the counter leave
    LDD d2, g_tag_w
    fsub d1, d1, d2
    LDD d2, K_END
    fsub d1, d1, d2
    LA x0, g_legs
    bl _banner_plan
    SG x0, g_nlegs, x9
    SG xzr, g_leg, x9
    SG xzr, g_fading, x9
    STD d8, g_leg_start
    LG x8, g_gen
    add x8, x8, #1
    SG x8, g_gen, x9
    LA x8, g_legs
    ldr d0, [x8]
    STD d0, g_text_x
    fmov d0, #1.0
    STD d0, g_alpha
    mov w0, #1
    LEAVE

// hide(): off screen now, and stop ticking.
.p2align 2
_hide:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    SG xzr, g_fading, x9
    LG x8, g_gen
    add x8, x8, #1
    SG x8, g_gen, x9
    LG x0, g_panel
    mov x2, #0
    MSG S_orderOut
    LG x0, g_link
    mov x2, #1
    MSG S_setPaused
    ldp x29, x30, [sp], #16
    ret

// draw_now(): one frame to the layer.
.p2align 2
_draw_now:
    ENTER
    LG x0, g_layer
    MSG S_nextDrawable
    cbz x0, 1f
    mov x19, x0
    MSG S_texture
    mov x1, x19
    bl _frame
1:  LEAVE

// -[BannerView tick:] once per display refresh while a message plays or the strip fades.
// Advances the playhead: next leg, next message, or fade the strip out when dry.
.p2align 2
_view_tick:
    ENTER
    bl _objc_autoreleasePoolPush
    mov x19, x0
    bl _CACurrentMediaTime
    fmov d8, d0
    mov x20, #0                     // park after drawing: set on a leg that does not move
    LG x8, g_now
    cbnz x8, Lt_leg
    LG x8, g_fading
    cbz x8, Lt_hide
    LDD d1, g_fade_start
    fsub d0, d8, d1
    LDD d2, K_FADE_T
    fdiv d0, d0, d2
    fmov d1, #1.0
    fsub d0, d1, d0
    fcmp d0, #0.0
    b.le Lt_hide
    STD d0, g_alpha
    b Lt_draw
Lt_hide:
    bl _hide
    b Lt_out
Lt_leg:
    LG x9, g_leg
    LA x10, g_legs
    mov x11, #24
    madd x10, x9, x11, x10
    ldp d1, d2, [x10]               // from, to
    ldr d3, [x10, #16]              // seconds
    LDD d4, g_leg_start
    fsub d5, d8, d4
    fcmp d5, d3
    b.lt Lt_move
    LG x12, g_nlegs
    add x9, x9, #1
    cmp x9, x12
    b.hs Lt_done
    SG x9, g_leg, x13               // a leg starts when the last one is seen to end, so a
    STD d8, g_leg_start             // stall never eats into the time a message rests
    b Lt_leg
Lt_done:
    STD d2, g_text_x
    LG x0, g_now
    bl _free
    SG xzr, g_now, x9
    fmov d0, d8
    bl _start_next
    cbnz w0, Lt_draw
    mov x8, #1
    SG x8, g_fading, x9
    STD d8, g_fade_start
    b Lt_draw
Lt_move:
    fsub d9, d3, d5                 // seconds left in the leg
    fcmp d1, d2
    cset x20, eq
    fdiv d5, d5, d3
    fsub d6, d2, d1
    fmadd d0, d6, d5, d1
    STD d0, g_text_x
Lt_draw:
    bl _draw_now
    cbz x20, Lt_out
    // A rest: the frame just drawn stays right until the leg ends, so stop the display
    // link and sleep. Nothing runs, on CPU or GPU, while a message is simply being read.
    LG x0, g_link
    mov x2, #1
    MSG S_setPaused
    LDD d0, K_NS
    fmul d0, d9, d0
    fcvtzs x1, d0
    mov x0, #0                      // DISPATCH_TIME_NOW
    bl _dispatch_time
    GOT x1, __dispatch_main_q
    LG x2, g_gen
    LA x3, _wake
    bl _dispatch_after_f
Lt_out:
    mov x0, x19
    bl _objc_autoreleasePoolPop
    LEAVE

// -[BannerView acceptsFirstMouse:] a click lands though the panel is never key.
.p2align 2
_view_accepts_first_mouse:
    mov w0, #1
    ret

// -[BannerView mouseDown:]
.p2align 2
_view_mouse_down:
    ENTER
    LG x8, g_now
    cbz x8, Lc_out
    mov x0, x2
    MSG S_locationInWindow          // d0 = x from the strip's left
    fmov d8, d0
    LDD d1, g_tag_w
    fcmp d8, d1
    b.lt Lc_dismiss
    LDD d2, g_W
    LDD d3, K_END
    fsub d2, d2, d3
    fcmp d8, d2
    b.ge Lc_dismiss
    fsub d8, d8, d1                 // into the text: links are where the eye sees them
    LDD d1, g_text_x
    fsub d8, d8, d1
    LG x19, g_nlinks
    LA x20, g_links
1:  cbz x19, Lc_dismiss
    ldp d1, d2, [x20]
    fcmp d8, d1
    b.lt 2f
    fcmp d8, d2
    b.ge 2f
    ldp x0, x1, [x20, #16]
    bl _open_url
    b Lc_out
2:  add x20, x20, #32
    sub x19, x19, #1
    b 1b
Lc_dismiss:
    LG x0, g_now
    bl _free
    SG xzr, g_now, x9
    bl _CACurrentMediaTime
    bl _start_next
    cbz w0, 3f
    LG x0, g_link                   // the next tick draws it
    mov x2, #0
    MSG S_setPaused
    b Lc_out
3:  bl _hide
Lc_out:
    LEAVE

// wake(generation): main queue, when a rest is due to end. Resumes ticking, unless the
// playhead has jumped since (a click, a new message) and this wake-up is stale.
.p2align 2
_wake:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    LG x8, g_gen
    cmp x8, x0
    b.ne 1f
    LG x8, g_now
    cbz x8, 1f
    LG x0, g_link
    mov x2, #0
    MSG S_setPaused
1:  ldp x29, x30, [sp], #16
    ret

// open_url(bytes, len): only ever called with an http(s) URL banner_segments split out.
.p2align 2
_open_url:
    ENTER
    mov x2, x1
    mov x1, x0
    mov x0, #0
    UTF8 w3
    mov w4, #0
    bl _CFStringCreateWithBytes
    mov x19, x0
    cbz x19, 1f
    LG x0, C_NSURL
    mov x2, x19
    MSG S_URLWithString
    mov x20, x0
    cbz x20, 2f
    LG x0, C_NSWorkspace
    MSG S_sharedWorkspace
    mov x2, x20
    MSG S_openURL
    b 3f
2:  LA x0, L_e_url
    LA x1, L_empty
    LA x2, L_empty
    bl _log3
3:  mov x0, x19
    bl _CFRelease
1:  LEAVE
