//! Everything this program asks of the system, declared once. No logic here.
//!
//! Signatures are the C prototypes from the macOS SDK. None of these is variadic: on
//! Apple arm64 a variadic callee reads its extra arguments from the stack, so declaring
//! one as fixed-arity would pass them in the wrong place.

#![allow(non_upper_case_globals, non_snake_case)]

use core::ffi::{c_char, c_int, c_void};

/// An Objective-C object, a CoreFoundation object, or any other opaque pointer.
pub type Id = *mut c_void;

/// `CFRange`: a location and a length, in UTF-16 units.
#[repr(C)]
pub struct Range(pub isize, pub isize);

/// `CGRect` / `NSRect`: x, y, width, height. Passed and returned in d0-d3.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Rect(pub f64, pub f64, pub f64, pub f64);

/// `sockaddr_un`.
#[repr(C)]
pub struct SockAddrUn {
    pub len: u8,
    pub family: u8,
    pub path: [u8; 104],
}

pub const UTF8: u32 = 0x0800_0100; // kCFStringEncodingUTF8
pub const NUMBER_SINT32: isize = 3; // kCFNumberSInt32Type
pub const NUMBER_DOUBLE: isize = 13; // kCFNumberDoubleType
/// premultiplied alpha first, little-endian: BGRA in memory
pub const BITMAP_BGRA: u32 = 0x2002;

unsafe extern "C" {
    // libSystem
    pub fn write(fd: c_int, buf: *const c_void, n: usize) -> isize;
    pub fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize;
    pub fn close(fd: c_int) -> c_int;
    pub fn exit(code: c_int) -> !;
    pub fn abort() -> !;
    pub fn getenv(name: *const c_char) -> *const c_char;
    pub fn mkdir(path: *const c_char, mode: u16) -> c_int;
    pub fn unlink(path: *const c_char) -> c_int;
    pub fn getcwd(buf: *mut c_char, size: usize) -> *mut c_char;
    pub fn __error() -> *mut c_int;
    pub fn strerror(errnum: c_int) -> *const c_char;
    pub fn usleep(micros: u32) -> c_int;
    pub fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int;
    pub fn connect(fd: c_int, addr: *const SockAddrUn, len: u32) -> c_int;
    pub fn bind(fd: c_int, addr: *const SockAddrUn, len: u32) -> c_int;
    pub fn listen(fd: c_int, backlog: c_int) -> c_int;
    pub fn accept(fd: c_int, addr: *mut c_void, len: *mut u32) -> c_int;
    pub fn setsockopt(fd: c_int, level: c_int, name: c_int, value: *const c_void, len: u32) -> c_int;
    pub fn calloc(count: usize, size: usize) -> *mut c_void;
    pub fn malloc(size: usize) -> *mut c_void;
    pub fn free(p: *mut c_void);
    pub fn pthread_create(
        thread: *mut usize,
        attr: *const c_void,
        start: extern "C" fn(*mut c_void) -> *mut c_void,
        arg: *mut c_void,
    ) -> c_int;
    pub fn posix_spawn_file_actions_init(actions: *mut Id) -> c_int;
    pub fn posix_spawn_file_actions_addopen(
        actions: *mut Id,
        fd: c_int,
        path: *const c_char,
        flags: c_int,
        mode: u16,
    ) -> c_int;
    pub fn posix_spawnattr_init(attr: *mut Id) -> c_int;
    pub fn posix_spawnattr_setflags(attr: *mut Id, flags: i16) -> c_int;
    pub fn posix_spawnattr_setpgroup(attr: *mut Id, group: c_int) -> c_int;
    pub fn posix_spawn(
        pid: *mut c_int,
        path: *const c_char,
        actions: *const Id,
        attr: *const Id,
        argv: *const *const c_char,
        envp: *const *const c_char,
    ) -> c_int;
    pub fn _NSGetExecutablePath(buf: *mut c_char, size: *mut u32) -> c_int;
    pub fn _NSGetEnviron() -> *mut *const *const c_char;

    // libdispatch
    pub static _dispatch_main_q: c_void;
    pub fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
    pub fn dispatch_after_f(when: u64, queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
    pub fn dispatch_time(when: u64, delta_ns: i64) -> u64;
    pub fn dispatch_data_create(buf: *const c_void, size: usize, queue: Id, destructor: Id) -> Id;

    // Objective-C runtime. objc_msgSend has no single prototype: objc.rs calls it through asm!.
    pub fn objc_msgSend();
    pub fn sel_registerName(name: *const c_char) -> Id;
    pub fn objc_getClass(name: *const c_char) -> Id;
    pub fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    pub fn class_addMethod(class: Id, sel: Id, imp: *const c_void, types: *const c_char) -> bool;
    pub fn objc_registerClassPair(class: Id);
    pub fn objc_autoreleasePoolPush() -> Id;

    // CoreFoundation
    pub static kCFAllocatorNull: Id;
    pub static kCFTypeArrayCallBacks: c_void;
    pub static kCFTypeDictionaryKeyCallBacks: c_void;
    pub static kCFTypeDictionaryValueCallBacks: c_void;
    pub fn CFRelease(object: Id);
    pub fn CFStringCreateWithBytes(alloc: Id, bytes: *const u8, len: isize, encoding: u32, external: bool) -> Id;
    pub fn CFStringCreateWithCString(alloc: Id, s: *const c_char, encoding: u32) -> Id;
    pub fn CFNumberCreate(alloc: Id, kind: isize, value: *const c_void) -> Id;
    pub fn CFArrayCreate(alloc: Id, values: *const Id, count: isize, callbacks: *const c_void) -> Id;
    pub fn CFDictionaryCreate(
        alloc: Id,
        keys: *const Id,
        values: *const Id,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> Id;
    pub fn CFDataCreateWithBytesNoCopy(alloc: Id, bytes: *const u8, len: isize, deallocator: Id) -> Id;
    pub fn CFURLCreateFromFileSystemRepresentation(alloc: Id, path: *const u8, len: isize, is_dir: bool) -> Id;
    pub fn CFAttributedStringCreateMutable(alloc: Id, max_len: isize) -> Id;
    pub fn CFAttributedStringGetLength(s: Id) -> isize;
    pub fn CFAttributedStringReplaceString(s: Id, range: Range, with: Id);
    pub fn CFAttributedStringSetAttribute(s: Id, range: Range, name: Id, value: Id);

    // CoreText
    pub static kCTFontAttributeName: Id;
    pub static kCTForegroundColorAttributeName: Id;
    pub static kCTKernAttributeName: Id;
    pub static kCTUnderlineStyleAttributeName: Id;
    pub static kCTFontCascadeListAttribute: Id;
    pub fn CTFontManagerCreateFontDescriptorFromData(data: Id) -> Id;
    pub fn CTFontDescriptorCreateWithNameAndSize(name: Id, size: f64) -> Id;
    pub fn CTFontDescriptorCreateCopyWithAttributes(descriptor: Id, attributes: Id) -> Id;
    pub fn CTFontCreateWithFontDescriptor(descriptor: Id, size: f64, matrix: *const c_void) -> Id;
    pub fn CTLineCreateWithAttributedString(s: Id) -> Id;
    pub fn CTLineGetTypographicBounds(line: Id, ascent: *mut f64, descent: *mut f64, leading: *mut f64) -> f64;
    pub fn CTLineGetOffsetForStringIndex(line: Id, index: isize, secondary: *mut f64) -> f64;
    pub fn CTLineDraw(line: Id, context: Id);

    // CoreGraphics, ImageIO
    pub static kCGColorSpaceSRGB: Id;
    pub fn CGColorCreateSRGB(r: f64, g: f64, b: f64, a: f64) -> Id;
    pub fn CGColorSpaceCreateWithName(name: Id) -> Id;
    pub fn CGColorSpaceRelease(space: Id);
    pub fn CGBitmapContextCreate(
        data: *mut c_void,
        w: usize,
        h: usize,
        bits: usize,
        bytes_per_row: usize,
        space: Id,
        info: u32,
    ) -> Id;
    pub fn CGBitmapContextCreateImage(context: Id) -> Id;
    pub fn CGContextScaleCTM(context: Id, sx: f64, sy: f64);
    pub fn CGContextSetTextPosition(context: Id, x: f64, y: f64);
    pub fn CGContextRelease(context: Id);
    pub fn CGImageCreateWithImageInRect(image: Id, rect: Rect) -> Id;
    pub fn CGImageRelease(image: Id);
    pub fn CGImageDestinationCreateWithURL(url: Id, kind: Id, count: usize, options: Id) -> Id;
    pub fn CGImageDestinationAddImage(destination: Id, image: Id, properties: Id);
    pub fn CGImageDestinationFinalize(destination: Id) -> bool;

    // Metal
    pub fn MTLCreateSystemDefaultDevice() -> Id;
}
