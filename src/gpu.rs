//! Drawing. CoreText rasterises the three labels into one bitmap (CPU, once per change).
//! Metal composes the still parts of the strip from it in a single fragment shader, once per
//! change. The message row becomes the contents of a layer, and the window server moves
//! that layer: this process draws no frames while a message scrolls.

use crate::cli::{self, Args, calloc_or_die, die3};
use crate::daemon::{tx_begin, tx_commit};
use crate::objc::{self, C, class, msg, msgf};
use crate::safety::{allocation_size, copy_exact};
use crate::state::{Link, Node, g};
use crate::sys::{self, BITMAP_BGRA, Id, NUMBER_DOUBLE, NUMBER_SINT32, Range, Rect, UTF8};
use banner_core::{Level, MAX_CHARS, MAX_SOURCE_CHARS, REST_X, clean, end_label, segments};
use core::ffi::CStr;
use core::mem::size_of;
use core::ptr::null_mut;

/// Strip height, in points.
pub const HEIGHT: f64 = 34.0;
/// Width of the queue counter at the right.
pub const END_W: f64 = 76.0;
/// Width of the fade at each end of the track.
pub const FADE: f64 = 28.0;
/// Padding either side of the tag label, summed.
const TAG_PAD: f64 = 32.0;
const BODY: (f64, f64) = (15.0, 0.8); // point size, tracking
const TAG: (f64, f64) = (13.0, 1.4);
/// MTLPixelFormatBGRA8Unorm
pub const BGRA8: usize = 80;
/// Metal's widest texture; a longer line loses its tail.
const MAX_TEXTURE: usize = 16384;

static METALLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/strip.metallib"));
static FONT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/font.ttf"));

/// sRGB, by level: ok #1a7fc1, warn #ffb000, err #b2185f, run #1a7fc1
const ACCENT: [[f64; 3]; 4] = [
    [0.10196078431372549, 0.4980392156862745, 0.7568627450980392],
    [1.0, 0.6901960784313725, 0.0],
    [0.6980392156862745, 0.09411764705882353, 0.37254901960784315],
    [0.10196078431372549, 0.4980392156862745, 0.7568627450980392],
];
/// Text on the accent: #f4faff, but #140d00 on amber.
const ON_ACCENT: [[f64; 3]; 4] = [
    [0.9568627450980393, 0.9803921568627451, 1.0],
    [0.0784313725490196, 0.050980392156862744, 0.0],
    [0.9568627450980393, 0.9803921568627451, 1.0],
    [0.9568627450980393, 0.9803921568627451, 1.0],
];
const INK: [f64; 3] = [0.8509803921568627, 0.9254901960784314, 0.9803921568627451]; // #d9ecfa
const LINK: [f64; 3] = [1.0, 0.8117647058823529, 0.3607843137254902]; // #ffcf5c
/// #05080d at 0.9, premultiplied.
const BG: [f32; 4] = [0.017_647_06, 0.028_235_294, 0.045_882_35, 0.9];
const LEVELS: [Level; 4] = [Level::Ok, Level::Warn, Level::Err, Level::Run];

/// A CFString, owned by the caller.
pub unsafe fn cfstr(s: &CStr) -> Id {
    sys::CFStringCreateWithCString(null_mut(), s.as_ptr(), UTF8)
}

unsafe fn color(rgb: [f64; 3]) -> Id {
    sys::CGColorCreateSRGB(rgb[0], rgb[1], rgb[2], 1.0)
}

fn die(why: &[u8]) -> ! {
    die3(why, b"", b"", 1)
}

/// Rounds up to whole units. Truncation intended: the values are small positive lengths.
fn ceil(x: f64) -> usize {
    let whole = x as usize;
    if (whole as f64) < x { whole + 1 } else { whole }
}

/// Device, command queue, and the one pipeline, from the embedded metallib.
pub unsafe fn init() {
    let device = sys::MTLCreateSystemDefaultDevice();
    if device.is_null() {
        die(b"no Metal device: MTLCreateSystemDefaultDevice returned nil");
    }
    g!().device = device;
    g!().cmdq = msg!(device, NewCommandQueue);
    // default destructor: dispatch copies the bytes
    let data = sys::dispatch_data_create(METALLIB.as_ptr().cast(), METALLIB.len(), null_mut(), null_mut());
    let mut error: Id = null_mut();
    let library = msg!(device, NewLibraryWithData, data, &raw mut error);
    if library.is_null() {
        die(b"the embedded Metal library did not load (built for another OS version?)");
    }
    let vs = msg!(library, NewFunctionWithName, cfstr(c"vs"));
    let fs = msg!(library, NewFunctionWithName, cfstr(c"fs"));
    if vs.is_null() || fs.is_null() {
        die(b"the embedded Metal library has no `vs` / `fs` function");
    }
    let descriptor = msg!(msg!(class(C::MTLRenderPipelineDescriptor), Alloc), Init);
    msg!(descriptor, SetVertexFunction, vs);
    msg!(descriptor, SetFragmentFunction, fs);
    msg!(
        msg!(msg!(descriptor, ColorAttachments), ObjectAtIndexedSubscript, 0usize),
        SetPixelFormat,
        BGRA8
    );
    let pipeline = msg!(device, NewRenderPipelineState, descriptor, &raw mut error);
    if pipeline.is_null() {
        die(b"Metal refused the strip's render pipeline");
    }
    g!().pipeline = pipeline;
}

/// The two fonts and the fixed colours.
/// The font is Audiowide Mono from this binary, falling back to JuliaMono then Menlo for
/// the glyphs it lacks (the level marks, the arrows).
pub unsafe fn text_init() {
    // kCFAllocatorNull: the bytes are ours, and immortal
    let data = sys::CFDataCreateWithBytesNoCopy(
        null_mut(),
        FONT.as_ptr(),
        FONT.len().cast_signed(),
        sys::kCFAllocatorNull,
    );
    let embedded = sys::CTFontManagerCreateFontDescriptorFromData(data);
    if embedded.is_null() {
        die(b"the embedded Audiowide Mono font did not load");
    }
    let fallbacks = [
        sys::CTFontDescriptorCreateWithNameAndSize(cfstr(c"JuliaMono"), 0.0),
        sys::CTFontDescriptorCreateWithNameAndSize(cfstr(c"Menlo"), 0.0),
    ];
    let cascade = sys::CFArrayCreate(null_mut(), fallbacks.as_ptr(), 2, &raw const sys::kCFTypeArrayCallBacks);
    let attributes = sys::CFDictionaryCreate(
        null_mut(),
        &raw const sys::kCTFontCascadeListAttribute,
        &raw const cascade,
        1,
        &raw const sys::kCFTypeDictionaryKeyCallBacks,
        &raw const sys::kCFTypeDictionaryValueCallBacks,
    );
    let descriptor = sys::CTFontDescriptorCreateCopyWithAttributes(embedded, attributes);
    g!().font_body = sys::CTFontCreateWithFontDescriptor(descriptor, BODY.0, null_mut());
    g!().font_tag = sys::CTFontCreateWithFontDescriptor(descriptor, TAG.0, null_mut());
    g!().col_ink = color(INK);
    g!().col_link = color(LINK);
    for level in LEVELS {
        let i = level.index();
        if let (Some(accent), Some(on)) = (g!().col_accent.get_mut(i), g!().col_onaccent.get_mut(i)) {
            (*accent, *on) = (color(ACCENT[i & 3]), color(ON_ACCENT[i & 3]));
        }
    }
}

/// Appends text; returns the UTF-16 range it now occupies. Not UTF-8: appends nothing.
unsafe fn append(attributed: Id, bytes: &[u8]) -> (isize, isize) {
    let string = sys::CFStringCreateWithBytes(null_mut(), bytes.as_ptr(), bytes.len().cast_signed(), UTF8, false);
    let start = sys::CFAttributedStringGetLength(attributed);
    if !string.is_null() {
        sys::CFAttributedStringReplaceString(attributed, Range(start, 0), string);
        sys::CFRelease(string);
    }
    (start, sys::CFAttributedStringGetLength(attributed))
}

/// One style over the whole string.
unsafe fn base_style(attributed: Id, font: Id, colour: Id, kern: f64) {
    let all = || Range(0, sys::CFAttributedStringGetLength(attributed));
    sys::CFAttributedStringSetAttribute(attributed, all(), sys::kCTFontAttributeName, font);
    sys::CFAttributedStringSetAttribute(attributed, all(), sys::kCTForegroundColorAttributeName, colour);
    let kern = sys::CFNumberCreate(null_mut(), NUMBER_DOUBLE, (&raw const kern).cast());
    sys::CFAttributedStringSetAttribute(attributed, all(), sys::kCTKernAttributeName, kern);
    sys::CFRelease(kern);
}

/// A CTLine in one style.
unsafe fn line_simple(bytes: &[u8], font: Id, colour: Id, kern: f64) -> Id {
    let attributed = sys::CFAttributedStringCreateMutable(null_mut(), 0);
    append(attributed, bytes);
    base_style(attributed, font, colour, kern);
    let line = sys::CTLineCreateWithAttributedString(attributed);
    sys::CFRelease(attributed);
    line
}

/// The CTLine of the message on screen: plain runs and links a space apart. Leaves each
/// link's extent, in points from the text's left, in `g.links` for the click test.
unsafe fn msg_line(node: &Node) -> Id {
    let text = node
        .text
        .get(..usize::try_from(node.text_len).unwrap_or(0))
        .unwrap_or(&[]);
    let nseg = segments(text, &mut g!().segs, &mut g!().segbuf);
    let attributed = sys::CFAttributedStringCreateMutable(null_mut(), 0);
    let mut ranges = [(0isize, 0isize); 128]; // UTF-16 range of each link kept
    let mut nlinks = 0;
    for (i, seg) in g!().segs.iter().take(nseg).enumerate() {
        if i > 0 {
            append(attributed, b" ");
        }
        let range = append(attributed, g!().segbuf.get(seg.off..seg.off + seg.len).unwrap_or(&[]));
        if let (true, Some(slot), Some(link)) = (seg.link, ranges.get_mut(nlinks), g!().links.get_mut(nlinks)) {
            *slot = range;
            *link = Link {
                x0: 0.0,
                x1: 0.0,
                url_off: seg.url_off,
                url_len: seg.url_len,
            };
            nlinks += 1;
        }
    }
    base_style(attributed, g!().font_body, g!().col_ink, BODY.1);
    let single = 1i32; // kCTUnderlineStyleSingle
    let underline = sys::CFNumberCreate(null_mut(), NUMBER_SINT32, (&raw const single).cast());
    for &(start, end) in ranges.iter().take(nlinks) {
        let range = || Range(start, end - start);
        sys::CFAttributedStringSetAttribute(attributed, range(), sys::kCTForegroundColorAttributeName, g!().col_link);
        sys::CFAttributedStringSetAttribute(attributed, range(), sys::kCTUnderlineStyleAttributeName, underline);
    }
    sys::CFRelease(underline);
    let line = sys::CTLineCreateWithAttributedString(attributed);
    sys::CFRelease(attributed);
    for (link, &(start, end)) in g!().links.iter_mut().zip(&ranges).take(nlinks) {
        link.x0 = sys::CTLineGetOffsetForStringIndex(line, start, null_mut());
        link.x1 = sys::CTLineGetOffsetForStringIndex(line, end, null_mut());
    }
    g!().nlinks = nlinks;
    line
}

/// Width, ascent and descent of a line.
unsafe fn measure(line: Id) -> (f64, f64, f64) {
    let (mut ascent, mut descent, mut leading) = (0.0, 0.0, 0.0);
    let width = sys::CTLineGetTypographicBounds(line, &mut ascent, &mut descent, &mut leading);
    (width, ascent, descent)
}

/// The line, centred in the row whose bottom is `base_y`. CoreGraphics counts from the bottom.
unsafe fn draw_row(context: Id, line: Id, (_, ascent, descent): (f64, f64, f64), base_y: f64) {
    sys::CGContextSetTextPosition(context, 0.0, (HEIGHT - (ascent + descent)) * 0.5 + descent + base_y);
    sys::CTLineDraw(line, context);
}

/// Rasterises the tag, the queue counter and the message on screen into `g.atlas`, one
/// row each, and measures them. Call when any of the three changes.
pub unsafe fn atlas_build() {
    let Some(node) = g!().now.as_ref() else { return };
    let (scale, level) = (g!().scale, g!().level & 3);

    // tag: "<mark> LEVEL // source"
    let mut label = [0u8; 160];
    let mut len = 0;
    let source = node
        .source
        .get(..usize::try_from(node.source_len).unwrap_or(0))
        .unwrap_or(&[]);
    let slashes: &[u8] = if source.is_empty() { b"" } else { b" // " };
    for &b in LEVELS[level].tag().as_bytes().iter().chain(slashes).chain(source) {
        if let Some(slot) = label.get_mut(len) {
            *slot = b;
            len += 1;
        }
    }
    let tag = line_simple(
        label.get(..len).unwrap_or(&[]),
        g!().font_tag,
        g!().col_onaccent[level],
        TAG.1,
    );
    let tag_m = measure(tag);
    g!().tagtex_w = tag_m.0;
    g!().tag_w = ceil(tag_m.0 + TAG_PAD) as f64; // whole points, so the track starts on a pixel

    let len = end_label(&mut label, g!().qlen);
    let end = line_simple(
        label.get(..len).unwrap_or(&[]),
        g!().font_tag,
        g!().col_accent[level],
        TAG.1,
    );
    let end_m = measure(end);
    g!().endtex_w = end_m.0;

    let message = msg_line(node);
    let message_m = measure(message);
    g!().text_w = message_m.0;

    // The bitmap: as wide as the widest row, three rows high.
    let widest = tag_m.0.max(end_m.0).max(message_m.0);
    let w = (ceil(widest * scale) + 2).min(MAX_TEXTURE);
    let row = ceil(HEIGHT * scale);
    let h = 3 * row;
    g!().atlas_w = w;
    let Some(buffer_len) = allocation_size(w, h) else {
        die(b"image dimensions are too large");
    };
    let Some(row_bytes) = w.checked_mul(4) else {
        die(b"image dimensions are too large");
    };
    let data = calloc_or_die(1, buffer_len, b"the atlas bitmap").as_ptr();
    let space = sys::CGColorSpaceCreateWithName(sys::kCGColorSpaceSRGB);
    let context = sys::CGBitmapContextCreate(data, w, h, 8, row_bytes, space, BITMAP_BGRA);
    sys::CGColorSpaceRelease(space);
    sys::CGContextScaleCTM(context, scale, scale);
    draw_row(context, tag, tag_m, 2.0 * HEIGHT);
    draw_row(context, end, end_m, HEIGHT);
    draw_row(context, message, message_m, 0.0);

    if !g!().atlas.is_null() {
        msg!(g!().atlas, Release);
    }
    let descriptor = msg!(class(C::MTLTextureDescriptor), Tex2DDesc, BGRA8, w, h, 0usize);
    g!().atlas = msg!(g!().device, NewTextureWithDescriptor, descriptor);
    let region = [0, 0, 0, w, h, 1]; // MTLRegion { origin; size }, passed by reference
    msg!(g!().atlas, ReplaceRegion, region.as_ptr(), 0usize, data, row_bytes);

    if g!().live {
        // The message row, cropped out, is the text layer's contents.
        let crop_w = ((ceil(message_m.0 * scale) + 2).min(w)) as f64;
        let image = sys::CGBitmapContextCreateImage(context);
        let cropped = sys::CGImageCreateWithImageInRect(image, Rect(0.0, 2.0 * row as f64, crop_w, row as f64));
        sys::CGImageRelease(image);
        tx_begin();
        msgf!(g!().text, SetBounds, [0.0, 0.0, crop_w / scale, HEIGHT]);
        msg!(g!().text, SetContents, cropped);
        tx_commit();
        sys::CGImageRelease(cropped);
    }
    sys::CGContextRelease(context);
    sys::free(data);
    for line in [tag, end, message] {
        sys::CFRelease(line);
    }
}

/// Encodes one frame. With a drawable it is presented; without, the call returns once the
/// GPU has finished, so the texture can be read back.
pub unsafe fn frame(target: Id, drawable: Id) {
    let (scale, level) = (g!().scale, g!().level & 3);
    // live, the text is a layer above this one: the shader draws none. Never sample past the atlas.
    let text_w = if g!().live {
        0.0
    } else {
        (g!().text_w * scale).min((g!().atlas_w.saturating_sub(1)) as f64)
    };
    // The shader works in pixels. Narrowing to f32 is what the shader takes.
    let px = |points: f64| (points * scale) as f32;
    let accent = ACCENT[level].map(|c| c as f32);
    g!().uni = [
        accent[0],
        accent[1],
        accent[2],
        1.0,
        BG[0],
        BG[1],
        BG[2],
        BG[3],
        px(g!().w),
        px(HEIGHT),
        px(g!().tag_w),
        px(END_W),
        px(g!().text_x),
        text_w as f32,
        px(g!().tagtex_w),
        px(g!().endtex_w),
        px(FADE),
        scale as f32,
        1.0,
        px(HEIGHT),
    ];

    let pass = msg!(class(C::MTLRenderPassDescriptor), RenderPassDescriptor);
    let attachment = msg!(msg!(pass, ColorAttachments), ObjectAtIndexedSubscript, 0usize);
    msg!(attachment, SetTexture, target);
    msg!(attachment, SetLoadAction, 0usize); // don't care: the quad covers every pixel
    msg!(attachment, SetStoreAction, 1usize); // store
    let commands = msg!(g!().cmdq, CommandBuffer);
    let encoder = msg!(commands, RenderCommandEncoder, pass);
    msg!(encoder, SetRenderPipelineState, g!().pipeline);
    msg!(
        encoder,
        SetFragmentBytes,
        g!().uni.as_ptr(),
        size_of::<[f32; 20]>(),
        0usize
    );
    msg!(encoder, SetFragmentTexture, g!().atlas, 0usize);
    msg!(encoder, DrawPrimitives, 4usize, 0usize, 4usize); // triangle strip
    msg!(encoder, EndEncoding);
    if drawable.is_null() {
        msg!(commands, Commit);
        msg!(commands, WaitUntilCompleted);
    } else {
        msg!(commands, PresentDrawable, drawable);
        msg!(commands, Commit);
    }
}

/// `banner snap OUT.png [OPTIONS] <TEXT>...`
/// Renders the strip with the message at rest into an offscreen texture, through the same
/// pipeline as the screen, and writes it out. No window, no daemon.
pub unsafe fn snap(mut args: Args) -> ! {
    let Some(path) = args.next() else {
        die3(b"usage: banner snap OUT.png [OPTIONS] <TEXT>...", b"", b"", 2);
    };
    let say = cli::parse(args);
    sys::objc_autoreleasePoolPush(); // never drained: the process exits
    objc::init();
    init();
    text_init();
    (g!().w, g!().scale) = (1512.0, 2.0);

    let node: *mut Node = calloc_or_die(1, size_of::<Node>(), b"a snap message node")
        .as_ptr()
        .cast();
    g!().level = say.level.index();
    let scratch = &mut g!().line;
    let source = cli::default_source(say.from);
    let n = clean(source, scratch, MAX_SOURCE_CHARS);
    if copy_exact(&mut (*node).source, scratch, n).is_err() {
        sys::free(node.cast());
        die3(b"source buffer too short", b"", b"", 1);
    }
    (*node).source_len = u32::try_from(n).unwrap_or(0);
    let raw = g!().raw.get(..say.len).unwrap_or(&[]);
    let n = clean(raw, scratch, MAX_CHARS);
    if copy_exact(&mut (*node).text, scratch, n).is_err() {
        sys::free(node.cast());
        die3(b"text buffer too short", b"", b"", 1);
    }
    (*node).text_len = u32::try_from(n).unwrap_or(0);
    g!().now = node;
    atlas_build();
    g!().text_x = REST_X;

    let (w, h) = (ceil(g!().w * g!().scale), ceil(HEIGHT * g!().scale));
    let descriptor = msg!(class(C::MTLTextureDescriptor), Tex2DDesc, BGRA8, w, h, 0usize);
    msg!(descriptor, SetUsage, 5usize); // shader read | render target
    let texture = msg!(g!().device, NewTextureWithDescriptor, descriptor);
    frame(texture, null_mut());

    let Some(buffer_len) = allocation_size(w, h) else {
        die(b"image dimensions are too large");
    };
    let Some(row_bytes) = w.checked_mul(4) else {
        die(b"image dimensions are too large");
    };
    let pixels = calloc_or_die(1, buffer_len, b"the snap pixel buffer").as_ptr();
    let region = [0, 0, 0, w, h, 1];
    msg!(texture, GetBytes, pixels, row_bytes, region.as_ptr(), 0usize);
    let space = sys::CGColorSpaceCreateWithName(sys::kCGColorSpaceSRGB);
    let bitmap = sys::CGBitmapContextCreate(pixels, w, h, 8, row_bytes, space, BITMAP_BGRA);
    let image = sys::CGBitmapContextCreateImage(bitmap);
    let url = sys::CFURLCreateFromFileSystemRepresentation(null_mut(), path.as_ptr(), path.len().cast_signed(), false);
    let destination = sys::CGImageDestinationCreateWithURL(url, cfstr(c"public.png"), 1, null_mut());
    if !destination.is_null() {
        sys::CGImageDestinationAddImage(destination, image, null_mut());
        if sys::CGImageDestinationFinalize(destination) {
            sys::exit(0);
        }
    }
    die3(b"cannot write the PNG to ", path, b"", 1)
}
