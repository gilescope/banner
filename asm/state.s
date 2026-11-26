// Every global, and the layout constants. One writer for all of it: the main thread
// (g_linebuf and g_scratch belong to the socket thread; the client is single-threaded).

.include "macros.inc"

// A queued message: { next:8, level:4, source_len:4, text_len:4, pad:4, source:136, text:1608 }
// = 1768 bytes, calloc'd. source and text are sanitised, NUL-terminated UTF-8.

BSS g_sockpath, 1024
BSS g_logpath, 1024
BSS g_exe, 1024
BSS g_cwd, 1024
BSS g_raw, 65536            // the message as typed: argv words joined with spaces
BSS g_rawlen, 8
BSS g_line, 72000           // one request line
BSS g_level, 8
BSS g_from, 8

BSS g_linebuf, 8192         // socket thread: the line being read
BSS g_scratch, 8200         // socket thread: banner_clean output

BSS g_device, 8             // id<MTLDevice>
BSS g_cmdq, 8               // id<MTLCommandQueue>
BSS g_pipeline, 8           // id<MTLRenderPipelineState>
BSS g_atlas, 8              // id<MTLTexture>: three rows - tag label, end label, message
BSS g_atlas_w, 8            // its width in pixels
BSS g_layer, 8              // CAMetalLayer
BSS g_panel, 8
BSS g_view, 8
BSS g_track, 8              // CALayer: clips the text to the track, masked to fade at both ends
BSS g_mask, 8               // CAGradientLayer
BSS g_text, 8               // CALayer: the message, moved by the window server
BSS g_live, 8               // 1 in the daemon: the text is a layer. 0 for snap: the shader draws it
BSS g_kp_x, 8               // CFString "position.x"
BSS g_kp_opacity, 8         // CFString "opacity"
BSS g_font_body, 8          // CTFont
BSS g_font_tag, 8
BSS g_col_ink, 8            // CGColor
BSS g_col_link, 8
BSS g_col_accent, 32        // CGColor per level
BSS g_col_onaccent, 32

BSS g_W, 8                  // strip width, points (double)
BSS g_scale, 8              // pixels per point (double)

BSS g_head, 8               // waiting messages, oldest first
BSS g_tail, 8
BSS g_qlen, 8
BSS g_now, 8                // the message on screen, or 0
BSS g_curlevel, 8           // its level; outlives it for the fade-out
BSS g_legs, 120             // 5 x { from, to, seconds } doubles
BSS g_nlegs, 8
BSS g_leg, 8
BSS g_text_x, 8             // snap only: text's left edge from the track's left, points (double)
BSS g_text_w, 8             // (double)
BSS g_tag_w, 8              // (double)
BSS g_tagtex_w, 8           // tag label's own width (double)
BSS g_endtex_w, 8           // (double)
BSS g_gen, 8                // bumped whenever a timer is set or voided; a stale one compares and drops
BSS g_nlinks, 8
BSS g_links, 4096           // 128 x { x0, x1 (doubles, points into the text), url ptr, url len }
BSS g_segs, 40960           // 2048 x Seg
BSS g_segbuf, 16384
BSS g_uni, 80               // the fragment shader's uniforms

.section __TEXT,__const
.p2align 3
.globl K_H, K_END, K_TAGPAD2, K_FADE, K_FADE_T, K_BODY_PT, K_TAG_PT, K_BODY_KERN, K_TAG_KERN
.globl K_NS, K_HALF, K_REST, K_W_DEFAULT, K_accent, K_onaccent, K_ink, K_linkcol, K_accent_f, K_bg_f
K_H:         .double 34.0       // strip height
K_END:       .double 76.0       // width of the queue counter at the right
K_TAGPAD2:   .double 32.0       // padding either side of the tag label, summed
K_FADE:      .double 28.0       // width of the fade at each end of the track
K_FADE_T:    .double 0.35       // seconds the strip takes to fade once the queue is dry
K_BODY_PT:   .double 15.0
K_TAG_PT:    .double 13.0
K_BODY_KERN: .double 0.8
K_TAG_KERN:  .double 1.4
K_REST:      .double 18.0
K_NS:        .double 1e9
K_HALF:      .double 0.5
K_W_DEFAULT: .double 1512.0

// sRGB, by level: ok #1a7fc1, warn #ffb000, err #b2185f, run #1a7fc1
K_accent:
    .double 0.10196078431372549, 0.4980392156862745, 0.7568627450980392
    .double 1.0, 0.6901960784313725, 0.0
    .double 0.6980392156862745, 0.09411764705882353, 0.37254901960784315
    .double 0.10196078431372549, 0.4980392156862745, 0.7568627450980392
// text on the accent: #f4faff, but #140d00 on amber
K_onaccent:
    .double 0.9568627450980393, 0.9803921568627451, 1.0
    .double 0.0784313725490196, 0.050980392156862744, 0.0
    .double 0.9568627450980393, 0.9803921568627451, 1.0
    .double 0.9568627450980393, 0.9803921568627451, 1.0
K_ink:       .double 0.8509803921568627, 0.9254901960784314, 0.9803921568627451    // #d9ecfa
K_linkcol:   .double 1.0, 0.8117647058823529, 0.3607843137254902                   // #ffcf5c
// the same accents as the shader takes them
K_accent_f:
    .float 0.101960784, 0.498039216, 0.756862745, 1.0
    .float 1.0, 0.690196078, 0.0, 1.0
    .float 0.698039216, 0.094117647, 0.372549020, 1.0
    .float 0.101960784, 0.498039216, 0.756862745, 1.0
K_bg_f:      .float 0.017647059, 0.028235294, 0.045882353, 0.9      // #05080d at 0.9, premultiplied
