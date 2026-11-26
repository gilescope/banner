// Pure message logic: sanitising, link splitting, scroll planning. No calls out, no state.
// Everything a client sends is untrusted, so every routine here is bounded by its lengths.

.include "macros.inc"

.section __TEXT,__const
.p2align 3
// Trailing sentence punctuation below 64, as a bitmap: ! " ' ) , . : ; > ?   (']' is tested apart)
punct_lo:  .quad (1<<33)|(1<<34)|(1<<39)|(1<<41)|(1<<44)|(1<<46)|(1<<58)|(1<<59)|(1<<62)|(1<<63)
// Points per second: scrolling in, crawling a long message, resting text read, leaving.
P_SCROLL:  .double 420.0
P_READ:    .double 170.0
P_STILL:   .double 180.0
P_ZOOM:    .double 2600.0
P_REST:    .double 18.0
P_MIN:     .double 0.05

.text

// size_t banner_clean(const u8 *in, size_t len, u8 *out, size_t max_chars)
//
// Collapses every run of whitespace and control characters to one space, trims both ends,
// and caps the result at max_chars characters, the last being an ellipsis when cut.
// `out` needs len + 3 bytes. Malformed UTF-8 is copied through, never read past `len`.
.globl _banner_clean
.p2align 2
_banner_clean:
    mov x4, #0                      // i: input offset
    mov x5, #0                      // o: output offset
    mov x6, #0                      // characters written
    mov x7, #0                      // output offset after max_chars - 1 characters
    mov x8, #0                      // a separator is pending
    sub x16, x3, #1
Lc_loop:
    cmp x4, x1
    b.hs Lc_done
    ldrb w9, [x0, x4]
    mov x10, #1                     // sequence length
    mov w11, w9                     // code point
    cmp w9, #0xC0
    b.lo Lc_class
    sub x12, x1, x4                 // bytes left
    add x13, x0, x4
    cmp w9, #0xE0
    b.hs 1f
    cmp x12, #2
    b.lo Lc_class
    mov x10, #2
    ldrb w14, [x13, #1]
    and w11, w9, #0x1f
    and w14, w14, #0x3f
    orr w11, w14, w11, lsl #6
    b Lc_class
1:  cmp w9, #0xF0
    b.hs 2f
    cmp x12, #3
    b.lo Lc_class
    mov x10, #3
    ldrb w14, [x13, #1]
    ldrb w15, [x13, #2]
    and w11, w9, #0x0f
    and w14, w14, #0x3f
    and w15, w15, #0x3f
    orr w11, w14, w11, lsl #6
    orr w11, w15, w11, lsl #6
    b Lc_class
2:  mov w11, #0x10000               // astral: never a separator
    mov x10, #4
    cmp x12, #4
    csel x10, x10, x12, hs
Lc_class:
    cmp w11, #0x20                  // C0 controls and space
    b.ls Lc_sep
    cmp w11, #0x7f
    b.lo Lc_emit
    cmp w11, #0xa0                  // DEL, C1 controls (NEL among them), NBSP
    b.ls Lc_sep
    mov w12, #0x1680
    cmp w11, w12
    b.eq Lc_sep
    mov w12, #0x2000
    sub w13, w11, w12
    cmp w13, #0x0a                  // U+2000..200A
    b.ls Lc_sep
    cmp w13, #0x28
    b.eq Lc_sep
    cmp w13, #0x29
    b.eq Lc_sep
    cmp w13, #0x2f
    b.eq Lc_sep
    cmp w13, #0x5f
    b.eq Lc_sep
    mov w12, #0x3000
    cmp w11, w12
    b.ne Lc_emit
Lc_sep:
    cmp x6, #0
    csinc x8, x8, xzr, eq           // pending only once something is written
    add x4, x4, x10
    b Lc_loop
Lc_emit:
    cbz x8, 3f
    mov w12, #0x20
    strb w12, [x2, x5]
    add x5, x5, #1
    add x6, x6, #1
    cmp x6, x16
    csel x7, x5, x7, eq
    mov x8, #0
3:  mov x12, #0
4:  add x13, x4, x12
    ldrb w14, [x0, x13]
    strb w14, [x2, x5]
    add x5, x5, #1
    add x12, x12, #1
    cmp x12, x10
    b.lo 4b
    add x6, x6, #1
    cmp x6, x16
    csel x7, x5, x7, eq
    add x4, x4, x10
    b Lc_loop
Lc_done:
    cmp x6, x3
    b.ls 5f
    mov x5, x7                      // cut, then U+2026
    mov w12, #0xe2
    strb w12, [x2, x5]
    add x13, x2, x5
    mov w12, #0x80
    strb w12, [x13, #1]
    mov w12, #0xa6
    strb w12, [x13, #2]
    add x5, x5, #3
5:  mov x0, x5
    ret

// size_t banner_segments(const u8 *text, size_t len, Seg *segs, size_t max_segs, u8 *buf, size_t cap)
// Seg = { u32 kind (0 text, 1 link), off, len, url_off, url_len }, offsets into buf.
//
// Splits text into plain runs and http(s):// links. Trailing sentence punctuation stays
// outside the link, so "see https://x.io/a." opens https://x.io/a. A word that would not
// fit in buf or segs ends the split: the tail is dropped, nothing is written out of bounds.
.globl _banner_segments
.p2align 2
_banner_segments:
    ENTER
    mov x6, #0                      // i
    mov x7, #0                      // segments written
    mov x8, #0                      // o: buf offset
    mov x9, #0                      // start of the open plain run
    LA x19, punct_lo
    ldr x19, [x19]
Ls_word:
    cmp x6, x1
    b.hs Ls_end
    ldrb w13, [x0, x6]
    cmp w13, #0x20
    b.ne 1f
    add x6, x6, #1
    b Ls_word
1:  mov x10, x6                     // word start
2:  add x6, x6, #1
    cmp x6, x1
    b.hs 3f
    ldrb w13, [x0, x6]
    cmp w13, #0x20
    b.ne 2b
3:  mov x11, x6                     // word end
    sub x13, x11, x10               // room: a word costs at most 2 x its length + 8 bytes, 2 segments
    add x13, x8, x13, lsl #1
    add x13, x13, #8
    cmp x13, x5
    b.hi Ls_end
    add x13, x7, #2
    cmp x13, x3
    b.hi Ls_end
    mov x12, x11                    // url end: trim trailing punctuation
4:  cmp x12, x10
    b.ls 5f
    sub x13, x12, #1
    ldrb w14, [x0, x13]
    cmp w14, #93                    // ]
    b.eq 6f
    cmp w14, #64
    b.hs 5f
    lsr x15, x19, x14
    tbz x15, #0, 5f
6:  mov x12, x13
    b 4b
5:  sub x20, x12, x10               // url length
    mov x21, #0                     // scheme length, 0 = not a link
    cmp x20, #8
    b.lo Ls_plain
    ldr x14, [x0, x10]              // 8 bytes are there: the url is at least 8 long
    mov x15, #0x7468                // "http://" in the low 7 bytes
    movk x15, #0x7074, lsl #16
    movk x15, #0x2f3a, lsl #32
    movk x15, #0x002f, lsl #48
    and x16, x14, #0x00ffffffffffffff
    cmp x16, x15
    b.ne 7f
    mov x21, #7
    b Ls_link
7:  cmp x20, #8
    b.ls Ls_plain
    mov x15, #0x7468                // "https://"
    movk x15, #0x7074, lsl #16
    movk x15, #0x3a73, lsl #32
    movk x15, #0x2f2f, lsl #48
    cmp x14, x15
    b.ne Ls_plain
    mov x21, #8
Ls_link:
    cmp x8, x9
    b.eq 8f
    mov w15, #0
    mov x16, x9
    sub x17, x8, x9
    mov x22, #0
    mov x23, #0
    bl Ls_emit
8:  mov x22, x8                     // url
    mov x13, x10
    mov x14, x12
    bl Ls_copy
    mov x23, x20
    mov x24, x8                     // label: after the scheme, trailing slashes trimmed
    add x13, x10, x21
    mov x14, x12
9:  cmp x14, x13
    b.ls 10f
    sub x15, x14, #1
    ldrb w16, [x0, x15]
    cmp w16, #47
    b.ne 10f
    mov x14, x15
    b 9b
10: bl Ls_copy
    add x13, x4, x8                 // " ↗"
    mov w14, #0xe220
    movk w14, #0x9786, lsl #16
    str w14, [x13]
    add x8, x8, #4
    mov w15, #1
    mov x16, x24
    sub x17, x8, x24
    bl Ls_emit
    mov x9, x8                      // the trimmed punctuation opens the next plain run
    mov x13, x12
    mov x14, x11
    bl Ls_copy
    b Ls_word
Ls_plain:
    cmp x8, x9
    b.eq 11f
    mov w13, #0x20
    strb w13, [x4, x8]
    add x8, x8, #1
11: mov x13, x10
    mov x14, x11
    bl Ls_copy
    b Ls_word
Ls_end:
    cmp x8, x9
    b.eq 12f
    cmp x7, x3
    b.hs 12f
    mov w15, #0
    mov x16, x9
    sub x17, x8, x9
    mov x22, #0
    mov x23, #0
    bl Ls_emit
12: mov x0, x7
    LEAVE

// text[x13..x14) -> buf at o
Ls_copy:
    cmp x13, x14
    b.hs 1f
    ldrb w15, [x0, x13]
    strb w15, [x4, x8]
    add x8, x8, #1
    add x13, x13, #1
    b Ls_copy
1:  ret

// append Seg { w15, w16, w17, w22, w23 }
Ls_emit:
    mov x25, #20
    madd x25, x7, x25, x2
    stp w15, w16, [x25]
    stp w17, w22, [x25, #8]
    str w23, [x25, #16]
    add x7, x7, #1
    ret

// size_t banner_plan(double text_w, double track_w, double *legs)
// A leg is { from, to, seconds }: one straight move of the text's left edge, in points from
// the track's left. At most five are written.
//
// The text scrolls in until its start reaches the left, rests long enough to be read (a
// second at least) plus a two-second linger, then zooms off left. One too wide to show
// whole rests a second, crawls at reading speed until its end is on screen, and lingers
// there instead, so the tail is never zoomed away unread.
.globl _banner_plan
.p2align 2
_banner_plan:
    mov x9, x30
    mov x1, x0                      // cursor
    mov x8, x0
    fmov d16, d0                    // text_w
    fmov d17, d1                    // track_w
    LDD d18, P_REST
    fmov d2, d17
    fmov d3, d18
    LDD d4, P_SCROLL
    bl Lp_go
    fsub d19, d17, d18              // tail_x: where the text sits with its end on screen
    fsub d19, d19, d16
    fcmp d19, d18
    b.ge Lp_fits
    fmov d2, d18
    fmov d3, #1.0
    bl Lp_pause
    fmov d2, d18                    // the crawl is the reading time
    fmov d3, d19
    LDD d4, P_READ
    bl Lp_go
    fmov d2, d19
    fmov d3, #3.0                   // a second, plus the linger
    bl Lp_pause
    fmov d20, d19
    b Lp_exit
Lp_fits:
    LDD d4, P_STILL
    fdiv d3, d16, d4
    fmov d5, #1.0
    fmaxnm d3, d3, d5
    fmov d5, #2.0                   // the linger: the eye has to find the strip first
    fadd d3, d3, d5
    fmov d2, d18
    bl Lp_pause
    fmov d20, d18
Lp_exit:
    fmov d2, d20
    fneg d3, d16
    LDD d4, P_ZOOM
    bl Lp_go
    sub x0, x1, x8
    mov x10, #24
    udiv x0, x0, x10
    ret x9

// leg from d2 to d3 at d4 points a second
Lp_go:
    fsub d5, d2, d3
    fabs d5, d5
    fdiv d5, d5, d4
    LDD d6, P_MIN
    fmaxnm d5, d5, d6
    stp d2, d3, [x1]
    str d5, [x1, #16]
    add x1, x1, #24
    ret

// rest at d2 for d3 seconds
Lp_pause:
    stp d2, d2, [x1]
    str d3, [x1, #16]
    add x1, x1, #24
    ret
