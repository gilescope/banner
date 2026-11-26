// Drawing. CoreText rasterises the three labels into one bitmap (CPU, once per change).
// Metal composes the still parts of the strip from it in a single fragment shader, once per
// change. The message row becomes the contents of a layer, and the window server moves
// that layer: this process draws no frames while a message scrolls.

.include "macros.inc"

.section __TEXT,__const
.globl metallib_start, metallib_end, font_start, font_end
.p2align 4
metallib_start: .incbin "build/strip.metallib"
metallib_end:
.p2align 4
font_start:     .incbin "../assets/AudiowideMono.ttf"
font_end:

.section __DATA,__const
.p2align 3
tag_tbl:        .quad L_tag_ok, L_tag_warn, L_tag_err, L_tag_run

.section __TEXT,__cstring,cstring_literals
L_tag_ok:     .asciz "◈ OK"
L_tag_warn:   .asciz "⚠︎ WARN"        // U+26A0 U+FE0E: the text glyph, never the emoji
L_tag_err:    .asciz "✗ ERR"
L_tag_run:    .asciz "⟳ RUN"
L_slashes:    .asciz " // "
L_end_idle:   .asciz "▸▸▸"
L_end_more:   .asciz " ▸▸"
L_space:      .asciz " "
L_vs:         .asciz "vs"
L_fs:         .asciz "fs"
L_julia:      .asciz "JuliaMono"
L_menlo:      .asciz "Menlo"
L_png:        .asciz "public.png"
L_snapfrom:   .asciz "snap"
L_empty:      .asciz ""
L_e_device:   .asciz "no Metal device: MTLCreateSystemDefaultDevice returned nil"
L_e_lib:      .asciz "the embedded Metal library did not load (built for another OS version?)"
L_e_fn:       .asciz "the embedded Metal library has no `vs` / `fs` function"
L_e_pipe:     .asciz "Metal refused the strip's render pipeline"
L_e_font:     .asciz "the embedded Audiowide Mono font did not load"
L_e_snapuse:  .asciz "usage: banner snap OUT.png [OPTIONS] <TEXT>..."
L_e_snapout:  .asciz "cannot write the PNG to "

.text

// cfstr(cstr) -> CFString, owned by the caller
.globl _cfstr
.p2align 2
_cfstr:
    mov x1, x0
    mov x0, #0
    UTF8 w2
    b _CFStringCreateWithCString

// mkcolor(const double rgb[3]) -> opaque sRGB CGColor
.p2align 2
_mkcolor:
    ldp d0, d1, [x0]
    ldr d2, [x0, #16]
    fmov d3, #1.0
    b _CGColorCreateSRGB

.p2align 2
Lg_die:
    LA x1, L_empty
    LA x2, L_empty
    mov w3, #1
    bl _die3

// gpu_init(): device, command queue, and the one pipeline, from the embedded metallib.
.globl _gpu_init
.p2align 2
_gpu_init:
    ENTER
    sub sp, sp, #16                 // NSError *
    bl _MTLCreateSystemDefaultDevice
    mov x19, x0
    LA x0, L_e_device
    cbz x19, Lg_die
    SG x19, g_device, x9
    mov x0, x19
    MSG S_newCommandQueue
    SG x0, g_cmdq, x9
    LA x0, metallib_start
    LA x1, metallib_end
    sub x1, x1, x0
    mov x2, #0
    mov x3, #0                      // default destructor: dispatch copies the bytes
    bl _dispatch_data_create
    mov x2, x0
    str xzr, [sp]
    mov x0, x19
    mov x3, sp
    MSG S_newLibraryWithData
    mov x21, x0
    LA x0, L_e_lib
    cbz x21, Lg_die
    LA x0, L_vs
    bl _cfstr
    mov x2, x0
    mov x0, x21
    MSG S_newFunctionWithName
    mov x22, x0
    LA x0, L_fs
    bl _cfstr
    mov x2, x0
    mov x0, x21
    MSG S_newFunctionWithName
    mov x23, x0
    LA x0, L_e_fn
    cbz x22, Lg_die
    cbz x23, Lg_die
    LG x0, C_MTLRenderPipelineDescriptor
    MSG S_alloc
    MSG S_init
    mov x24, x0
    mov x2, x22
    MSG S_setVertexFunction
    mov x0, x24
    mov x2, x23
    MSG S_setFragmentFunction
    mov x0, x24
    MSG S_colorAttachments
    mov x2, #0
    MSG S_objectAtIndexedSubscript
    mov x2, #80                     // MTLPixelFormatBGRA8Unorm
    MSG S_setPixelFormat
    str xzr, [sp]
    mov x0, x19
    mov x2, x24
    mov x3, sp
    MSG S_newRenderPipelineState
    mov x20, x0
    LA x0, L_e_pipe
    cbz x20, Lg_die
    SG x20, g_pipeline, x9
    LEAVE

// text_init(): the two fonts and the fixed colours.
// The font is Audiowide Mono from this binary, falling back to JuliaMono then Menlo for
// the glyphs it lacks (the level marks, the arrows).
.globl _text_init
.p2align 2
_text_init:
    ENTER
    sub sp, sp, #32                 // 0 two descriptors, 16 the key, 24 the array
    mov x0, #0
    LA x1, font_start
    LA x2, font_end
    sub x2, x2, x1
    GOT x3, _kCFAllocatorNull       // the bytes are ours, and immortal
    ldr x3, [x3]
    bl _CFDataCreateWithBytesNoCopy
    bl _CTFontManagerCreateFontDescriptorFromData
    mov x19, x0
    LA x0, L_e_font
    cbz x19, Lg_die
    LA x0, L_julia
    bl _cfstr
    fmov d0, xzr
    bl _CTFontDescriptorCreateWithNameAndSize
    str x0, [sp]
    LA x0, L_menlo
    bl _cfstr
    fmov d0, xzr
    bl _CTFontDescriptorCreateWithNameAndSize
    str x0, [sp, #8]
    mov x0, #0
    mov x1, sp
    mov x2, #2
    GOT x3, _kCFTypeArrayCallBacks
    bl _CFArrayCreate
    str x0, [sp, #24]
    GOT x8, _kCTFontCascadeListAttribute
    ldr x8, [x8]
    str x8, [sp, #16]
    mov x0, #0
    add x1, sp, #16
    add x2, sp, #24
    mov x3, #1
    GOT x4, _kCFTypeDictionaryKeyCallBacks
    GOT x5, _kCFTypeDictionaryValueCallBacks
    bl _CFDictionaryCreate
    mov x1, x0
    mov x0, x19
    bl _CTFontDescriptorCreateCopyWithAttributes
    mov x19, x0
    LDD d0, K_BODY_PT
    mov x1, #0
    bl _CTFontCreateWithFontDescriptor
    SG x0, g_font_body, x9
    mov x0, x19
    LDD d0, K_TAG_PT
    mov x1, #0
    bl _CTFontCreateWithFontDescriptor
    SG x0, g_font_tag, x9
    LA x0, K_ink
    bl _mkcolor
    SG x0, g_col_ink, x9
    LA x0, K_linkcol
    bl _mkcolor
    SG x0, g_col_link, x9
    mov x20, #0
    LA x21, K_accent
    LA x22, K_onaccent
    LA x23, g_col_accent
    LA x24, g_col_onaccent
1:  mov x0, x21
    bl _mkcolor
    str x0, [x23, x20, lsl #3]
    mov x0, x22
    bl _mkcolor
    str x0, [x24, x20, lsl #3]
    add x21, x21, #24
    add x22, x22, #24
    add x20, x20, #1
    cmp x20, #4
    b.lo 1b
    LEAVE

// attr_append(attributed, bytes, len) -> x0, x1: the UTF-16 range the text now occupies
.p2align 2
_attr_append:
    ENTER
    mov x19, x0
    mov x0, #0
    UTF8 w3
    mov w4, #0
    bl _CFStringCreateWithBytes
    mov x20, x0
    mov x0, x19
    bl _CFAttributedStringGetLength
    mov x21, x0
    cbz x20, 1f                     // not UTF-8: append nothing
    mov x0, x19
    mov x1, x21
    mov x2, #0
    mov x3, x20
    bl _CFAttributedStringReplaceString
    mov x0, x20
    bl _CFRelease
1:  mov x0, x19
    bl _CFAttributedStringGetLength
    mov x1, x0
    mov x0, x21
    LEAVE

// attr_set(attributed, start, end, name, value)
.p2align 2
_attr_set:
    sub x2, x2, x1
    b _CFAttributedStringSetAttribute

// attr_base(attributed, font, colour, kern: d0): one style over the whole string
.p2align 2
_attr_base:
    ENTER
    sub sp, sp, #16
    mov x19, x0
    mov x20, x1
    mov x21, x2
    str d0, [sp]
    bl _CFAttributedStringGetLength
    mov x22, x0
    mov x0, x19
    mov x1, #0
    mov x2, x22
    GOT x3, _kCTFontAttributeName
    ldr x3, [x3]
    mov x4, x20
    bl _CFAttributedStringSetAttribute
    mov x0, x19
    mov x1, #0
    mov x2, x22
    GOT x3, _kCTForegroundColorAttributeName
    ldr x3, [x3]
    mov x4, x21
    bl _CFAttributedStringSetAttribute
    mov x0, #0
    mov x1, #13                     // kCFNumberDoubleType
    mov x2, sp
    bl _CFNumberCreate
    mov x23, x0
    mov x0, x19
    mov x1, #0
    mov x2, x22
    GOT x3, _kCTKernAttributeName
    ldr x3, [x3]
    mov x4, x23
    bl _CFAttributedStringSetAttribute
    mov x0, x23
    bl _CFRelease
    LEAVE

// line_simple(bytes, len, font, colour, kern: d0) -> CTLine in one style
.p2align 2
_line_simple:
    ENTER
    mov x19, x0
    mov x20, x1
    mov x21, x2
    mov x22, x3
    fmov d8, d0
    mov x0, #0
    mov x1, #0
    bl _CFAttributedStringCreateMutable
    mov x23, x0
    mov x1, x19
    mov x2, x20
    bl _attr_append
    mov x0, x23
    mov x1, x21
    mov x2, x22
    fmov d0, d8
    bl _attr_base
    mov x0, x23
    bl _CTLineCreateWithAttributedString
    mov x24, x0
    mov x0, x23
    bl _CFRelease
    mov x0, x24
    LEAVE

// end_label(buf, waiting) -> length. "▸▸▸" when nothing waits, else "+N ▸▸".
.p2align 2
_end_label:
    mov x2, #0
    cbnz x1, 2f
    LA x3, L_end_idle
1:  ldrb w4, [x3, x2]
    cbz w4, 6f
    strb w4, [x0, x2]
    add x2, x2, #1
    b 1b
2:  mov w4, #43                     // +
    strb w4, [x0]
    mov x2, #1
    mov x5, #1                      // the largest power of ten not above N
    mov x6, #10
3:  mul x7, x5, x6
    cmp x7, x1
    b.hi 4f
    mov x5, x7
    b 3b
4:  udiv x7, x1, x5
    msub x1, x7, x5, x1
    add w7, w7, #48
    strb w7, [x0, x2]
    add x2, x2, #1
    udiv x5, x5, x6
    cbnz x5, 4b
    LA x3, L_end_more
5:  ldrb w4, [x3], #1
    cbz w4, 6f
    strb w4, [x0, x2]
    add x2, x2, #1
    b 5b
6:  mov x0, x2
    ret

// msg_line() -> CTLine of the message on screen: plain runs and links a space apart.
// Leaves each link's extent, in points from the text's left, in g_links for the click test.
.p2align 2
_msg_line:
    ENTER
    sub sp, sp, #16
    LG x19, g_now
    add x0, x19, #N_TEXT
    ldr w1, [x19, #N_TEXT_LEN]
    LA x2, g_segs
    mov x3, #2048
    LA x4, g_segbuf
    mov x5, #16384
    bl _banner_segments
    mov x20, x0
    mov x0, #0
    mov x1, #0
    bl _CFAttributedStringCreateMutable
    mov x21, x0
    mov x22, #0                     // segment
    LA x23, g_segs
    mov x24, #0                     // links kept
    LA x25, g_links
    LA x26, g_segbuf
1:  cmp x22, x20
    b.hs 4f
    cbz x22, 2f
    mov x0, x21
    LA x1, L_space
    mov x2, #1
    bl _attr_append
2:  ldp w8, w2, [x23, #4]
    add x1, x26, x8
    mov x0, x21
    bl _attr_append
    ldr w8, [x23]
    cbz w8, 3f
    cmp x24, #128
    b.hs 3f
    stp x0, x1, [x25]               // UTF-16 range for now; points once the line exists
    ldp w8, w9, [x23, #12]
    add x8, x26, x8
    stp x8, x9, [x25, #16]
    add x25, x25, #32
    add x24, x24, #1
3:  add x23, x23, #20
    add x22, x22, #1
    b 1b
4:  mov x0, x21
    LG x1, g_font_body
    LG x2, g_col_ink
    LDD d0, K_BODY_KERN
    bl _attr_base
    mov w8, #1                      // kCTUnderlineStyleSingle
    str w8, [sp]
    mov x0, #0
    mov x1, #3                      // kCFNumberSInt32Type
    mov x2, sp
    bl _CFNumberCreate
    mov x27, x0
    mov x22, #0
    LA x25, g_links
5:  cmp x22, x24
    b.hs 6f
    mov x0, x21
    ldp x1, x2, [x25]
    GOT x3, _kCTForegroundColorAttributeName
    ldr x3, [x3]
    LG x4, g_col_link
    bl _attr_set
    mov x0, x21
    ldp x1, x2, [x25]
    GOT x3, _kCTUnderlineStyleAttributeName
    ldr x3, [x3]
    mov x4, x27
    bl _attr_set
    add x25, x25, #32
    add x22, x22, #1
    b 5b
6:  mov x0, x27
    bl _CFRelease
    mov x0, x21
    bl _CTLineCreateWithAttributedString
    mov x28, x0
    mov x0, x21
    bl _CFRelease
    mov x22, #0
    LA x25, g_links
7:  cmp x22, x24
    b.hs 8f
    mov x0, x28
    ldr x1, [x25]
    mov x2, #0
    bl _CTLineGetOffsetForStringIndex
    fmov d8, d0
    mov x0, x28
    ldr x1, [x25, #8]
    mov x2, #0
    bl _CTLineGetOffsetForStringIndex
    stp d8, d0, [x25]
    add x25, x25, #32
    add x22, x22, #1
    b 7b
8:  SG x24, g_nlinks, x9
    mov x0, x28
    LEAVE

// draw_row(ctx, line, ascent: d0, descent: d1, base y: d2): the line, centred in its row
.p2align 2
_draw_row:
    ENTER
    mov x19, x0
    mov x20, x1
    fadd d3, d0, d1
    LDD d4, K_H
    fsub d3, d4, d3
    fmov d5, #0.5
    fmul d3, d3, d5
    fadd d3, d3, d1
    fadd d1, d3, d2
    fmov d0, xzr
    bl _CGContextSetTextPosition
    mov x0, x20
    mov x1, x19
    bl _CTLineDraw
    LEAVE

// atlas_build(): rasterises the tag, the queue counter and the message on screen into
// g_atlas, one row each, and measures them. Call when any of the three changes.
.globl _atlas_build
.p2align 2
_atlas_build:
    ENTER
    sub sp, sp, #240                // 0 ascent, 8 descent, 16 leading, 24 MTLRegion, 72 label[160]
    LG x19, g_now
    LDD d8, g_scale

    add x20, sp, #72                // tag: "<mark> LEVEL // source"
    ldr w8, [x19, #N_LEVEL]
    LA x9, tag_tbl
    ldr x1, [x9, x8, lsl #3]
    mov x0, x20
    mov x2, #160
    bl _strlcpy
    ldr w8, [x19, #N_SOURCE_LEN]
    cbz w8, 1f
    mov x0, x20
    LA x1, L_slashes
    mov x2, #160
    bl _strlcat
    mov x0, x20
    add x1, x19, #N_SOURCE
    mov x2, #160
    bl _strlcat
1:  mov x0, x20
    bl _strlen
    mov x1, x0
    mov x0, x20
    LG x2, g_font_tag
    ldr w8, [x19, #N_LEVEL]
    LA x9, g_col_onaccent
    ldr x3, [x9, x8, lsl #3]
    LDD d0, K_TAG_KERN
    bl _line_simple
    mov x20, x0
    mov x1, sp
    add x2, sp, #8
    add x3, sp, #16
    bl _CTLineGetTypographicBounds
    STD d0, g_tagtex_w
    LDD d1, K_TAGPAD2
    fadd d1, d0, d1
    frintp d1, d1                   // whole points, so the track starts on a pixel
    STD d1, g_tag_w
    ldp d9, d10, [sp]

    add x0, sp, #72                 // counter
    LG x1, g_qlen
    bl _end_label
    mov x1, x0
    add x0, sp, #72
    LG x2, g_font_tag
    ldr w8, [x19, #N_LEVEL]
    LA x9, g_col_accent
    ldr x3, [x9, x8, lsl #3]
    LDD d0, K_TAG_KERN
    bl _line_simple
    mov x21, x0
    mov x1, sp
    add x2, sp, #8
    add x3, sp, #16
    bl _CTLineGetTypographicBounds
    STD d0, g_endtex_w
    ldp d11, d12, [sp]

    bl _msg_line                    // message
    mov x22, x0
    mov x1, sp
    add x2, sp, #8
    add x3, sp, #16
    bl _CTLineGetTypographicBounds
    STD d0, g_text_w
    ldp d13, d14, [sp]

    LDD d0, g_tagtex_w              // atlas: as wide as the widest row, three rows high
    LDD d1, g_endtex_w
    fmax d0, d0, d1
    LDD d1, g_text_w
    fmax d0, d0, d1
    fmul d0, d0, d8
    frintp d0, d0
    fcvtzu x26, d0
    add x26, x26, #2
    mov x9, #16384                  // Metal's limit; a longer line loses its tail
    cmp x26, x9
    csel x26, x26, x9, lo
    SG x26, g_atlas_w, x9
    LDD d0, K_H
    fmul d0, d0, d8
    frintp d0, d0
    fcvtzu x28, d0
    add x27, x28, x28, lsl #1
    mul x1, x26, x27
    lsl x1, x1, #2
    mov x0, #1
    bl _calloc
    mov x25, x0
    GOT x0, _kCGColorSpaceSRGB
    ldr x0, [x0]
    bl _CGColorSpaceCreateWithName
    mov x23, x0
    mov x0, x25
    mov x1, x26
    mov x2, x27
    mov x3, #8
    lsl x4, x26, #2
    mov x5, x23
    mov w6, #0x2002                 // premultiplied alpha first, little-endian: BGRA in memory
    bl _CGBitmapContextCreate
    mov x24, x0
    mov x0, x23
    bl _CGColorSpaceRelease
    mov x0, x24
    fmov d0, d8
    fmov d1, d8
    bl _CGContextScaleCTM

    LDD d15, K_H                    // CoreGraphics counts rows from the bottom
    mov x0, x24
    mov x1, x20
    fmov d0, d9
    fmov d1, d10
    fadd d2, d15, d15
    bl _draw_row
    mov x0, x24
    mov x1, x21
    fmov d0, d11
    fmov d1, d12
    fmov d2, d15
    bl _draw_row
    mov x0, x24
    mov x1, x22
    fmov d0, d13
    fmov d1, d14
    fmov d2, xzr
    bl _draw_row

    LG x0, g_atlas
    cbz x0, 2f
    MSG S_release
2:  LG x0, C_MTLTextureDescriptor
    mov x2, #80
    mov x3, x26
    mov x4, x27
    mov x5, #0
    MSG S_tex2DDesc
    mov x2, x0
    LG x0, g_device
    MSG S_newTextureWithDescriptor
    SG x0, g_atlas, x9
    stp xzr, xzr, [sp, #24]         // MTLRegion { origin 0,0,0; size w,h,1 }, passed by reference
    str xzr, [sp, #40]
    stp x26, x27, [sp, #48]
    mov x8, #1
    str x8, [sp, #64]
    add x2, sp, #24
    mov x3, #0
    mov x4, x25
    lsl x5, x26, #2
    MSG S_replaceRegion

    LG x8, g_live
    cbz x8, 3f
    LDD d0, g_text_w                // the message row, cropped out, is the text layer's contents
    fmul d0, d0, d8
    frintp d0, d0
    fmov d1, #2.0
    fadd d0, d0, d1
    ucvtf d1, x26
    fmin d9, d0, d1                 // crop width, pixels
    ucvtf d10, x28                  // row height, pixels
    mov x0, x24
    bl _CGBitmapContextCreateImage
    mov x23, x0
    fmov d0, xzr
    fadd d1, d10, d10
    fmov d2, d9
    fmov d3, d10
    bl _CGImageCreateWithImageInRect
    mov x19, x0
    mov x0, x23
    bl _CGImageRelease
    bl _tx_begin
    LG x0, g_text
    fmov d0, xzr
    fmov d1, xzr
    fdiv d2, d9, d8
    LDD d3, K_H
    MSG S_setBounds
    LG x0, g_text
    mov x2, x19
    MSG S_setContents
    bl _tx_commit
    mov x0, x19
    bl _CGImageRelease
3:
    mov x0, x24
    bl _CGContextRelease
    mov x0, x25
    bl _free
    mov x0, x20
    bl _CFRelease
    mov x0, x21
    bl _CFRelease
    mov x0, x22
    bl _CFRelease
    LEAVE

// frame(target texture, drawable or 0): encode one frame. With a drawable it is presented;
// without, the call returns once the GPU has finished, so the texture can be read back.
.globl _frame
.p2align 2
_frame:
    ENTER
    mov x19, x0
    mov x20, x1
    LA x21, g_uni
    LG x8, g_curlevel
    LA x9, K_accent_f
    add x9, x9, x8, lsl #4
    ldp x10, x11, [x9]
    stp x10, x11, [x21]             // accent
    LA x9, K_bg_f
    ldp x10, x11, [x9]
    stp x10, x11, [x21, #16]        // bg
    LDD d8, g_scale                 // the shader works in pixels
    LDD d0, g_W
    fmul d0, d0, d8
    fcvt s0, d0
    str s0, [x21, #32]
    LDD d0, K_H
    fmul d0, d0, d8
    fcvt s0, d0
    str s0, [x21, #36]
    str s0, [x21, #76]
    LDD d0, g_tag_w
    fmul d0, d0, d8
    fcvt s0, d0
    str s0, [x21, #40]
    LDD d0, K_END
    fmul d0, d0, d8
    fcvt s0, d0
    str s0, [x21, #44]
    LDD d0, g_text_x
    fmul d0, d0, d8
    fcvt s0, d0
    str s0, [x21, #48]
    LDD d0, g_text_w
    fmul d0, d0, d8
    LG x8, g_atlas_w                // never sample past the atlas
    sub x8, x8, #1
    ucvtf d1, x8
    fmin d0, d0, d1
    LG x8, g_live                   // live, the text is a layer above this one: draw none
    cmp x8, #0
    fmov d1, xzr
    fcsel d0, d0, d1, eq
    fcvt s0, d0
    str s0, [x21, #52]
    LDD d0, g_tagtex_w
    fmul d0, d0, d8
    fcvt s0, d0
    str s0, [x21, #56]
    LDD d0, g_endtex_w
    fmul d0, d0, d8
    fcvt s0, d0
    str s0, [x21, #60]
    LDD d0, K_FADE
    fmul d0, d0, d8
    fcvt s0, d0
    str s0, [x21, #64]
    fcvt s0, d8
    str s0, [x21, #68]
    fmov s0, #1.0
    str s0, [x21, #72]

    LG x0, C_MTLRenderPassDescriptor
    MSG S_renderPassDescriptor
    mov x22, x0
    MSG S_colorAttachments
    mov x2, #0
    MSG S_objectAtIndexedSubscript
    mov x23, x0
    mov x2, x19
    MSG S_setTexture
    mov x0, x23
    mov x2, #0                      // MTLLoadActionDontCare: the quad covers every pixel
    MSG S_setLoadAction
    mov x0, x23
    mov x2, #1                      // MTLStoreActionStore
    MSG S_setStoreAction
    LG x0, g_cmdq
    MSG S_commandBuffer
    mov x24, x0
    mov x2, x22
    MSG S_renderCommandEncoder
    mov x25, x0
    LG x2, g_pipeline
    MSG S_setRenderPipelineState
    mov x0, x25
    mov x2, x21
    mov x3, #80
    mov x4, #0
    MSG S_setFragmentBytes
    mov x0, x25
    LG x2, g_atlas
    mov x3, #0
    MSG S_setFragmentTexture
    mov x0, x25
    mov x2, #4                      // MTLPrimitiveTypeTriangleStrip
    mov x3, #0
    mov x4, #4
    MSG S_drawPrimitives
    mov x0, x25
    MSG S_endEncoding
    cbz x20, 1f
    mov x0, x24
    mov x2, x20
    MSG S_presentDrawable
    mov x0, x24
    MSG S_commit
    LEAVE
1:  mov x0, x24
    MSG S_commit
    mov x0, x24
    MSG S_waitUntilCompleted
    LEAVE

// snap_main(count, argv): `banner snap OUT.png [OPTIONS] <TEXT>...`
// Renders the strip with the message at rest into an offscreen texture, through the same
// pipeline as the screen, and writes it out. No window, no daemon.
.globl _snap_main
.p2align 2
_snap_main:
    ENTER
    sub sp, sp, #64                 // 0 MTLRegion
    cbnz x0, 1f
    LA x0, L_e_snapuse
    LA x1, L_empty
    LA x2, L_empty
    mov w3, #2
    bl _die3
1:  ldr x19, [x1]                   // output path
    sub x0, x0, #1
    add x1, x1, #8
    bl _parse_say
    bl _objc_autoreleasePoolPush
    bl _objc_init
    bl _gpu_init
    bl _text_init
    LDD d0, K_W_DEFAULT
    STD d0, g_W
    fmov d0, #2.0
    STD d0, g_scale

    mov x0, #1
    mov x1, #N_SIZE
    bl _calloc
    mov x20, x0
    LG x8, g_level
    str w8, [x20, #N_LEVEL]
    SG x8, g_curlevel, x9
    bl _default_source
    mov x21, x0
    bl _strlen
    mov x1, #4096
    cmp x0, x1
    csel x1, x0, x1, lo
    mov x0, x21
    LA x2, g_line
    mov x3, #32
    bl _banner_clean
    str w0, [x20, #N_SOURCE_LEN]
    mov x2, x0
    add x0, x20, #N_SOURCE
    LA x1, g_line
    bl _memcpy
    LA x0, g_raw
    LG x1, g_rawlen
    LA x2, g_line
    mov x3, #400
    bl _banner_clean
    str w0, [x20, #N_TEXT_LEN]
    mov x2, x0
    add x0, x20, #N_TEXT
    LA x1, g_line
    bl _memcpy
    SG x20, g_now, x9
    bl _atlas_build
    LDD d0, K_REST
    STD d0, g_text_x

    LDD d0, g_W
    LDD d1, g_scale
    fmul d0, d0, d1
    fcvtzu x22, d0                  // width, pixels
    LDD d0, K_H
    fmul d0, d0, d1
    fcvtzu x23, d0                  // height
    LG x0, C_MTLTextureDescriptor
    mov x2, #80
    mov x3, x22
    mov x4, x23
    mov x5, #0
    MSG S_tex2DDesc
    mov x24, x0
    mov x2, #5                      // shader read | render target
    MSG S_setUsage
    LG x0, g_device
    mov x2, x24
    MSG S_newTextureWithDescriptor
    mov x24, x0
    mov x1, #0
    bl _frame

    mul x0, x22, x23
    lsl x0, x0, #2
    bl _malloc
    mov x25, x0
    stp xzr, xzr, [sp]
    str xzr, [sp, #16]
    stp x22, x23, [sp, #24]
    mov x8, #1
    str x8, [sp, #40]
    mov x0, x24
    mov x2, x25
    lsl x3, x22, #2
    mov x4, sp
    mov x5, #0
    MSG S_getBytes

    GOT x0, _kCGColorSpaceSRGB
    ldr x0, [x0]
    bl _CGColorSpaceCreateWithName
    mov x5, x0
    mov x0, x25
    mov x1, x22
    mov x2, x23
    mov x3, #8
    lsl x4, x22, #2
    mov w6, #0x2002
    bl _CGBitmapContextCreate
    bl _CGBitmapContextCreateImage
    mov x26, x0
    mov x0, x19
    bl _strlen
    mov x2, x0
    mov x0, #0
    mov x1, x19
    mov w3, #0
    bl _CFURLCreateFromFileSystemRepresentation
    mov x27, x0
    LA x0, L_png
    bl _cfstr
    mov x1, x0
    mov x0, x27
    mov x2, #1
    mov x3, #0
    bl _CGImageDestinationCreateWithURL
    mov x28, x0
    cbz x28, 2f
    mov x1, x26
    mov x2, #0
    bl _CGImageDestinationAddImage
    mov x0, x28
    bl _CGImageDestinationFinalize
    cbz w0, 2f
    mov w0, #0
    bl _exit
2:  LA x0, L_e_snapout
    mov x1, x19
    LA x2, L_empty
    mov w3, #1
    bl _die3
