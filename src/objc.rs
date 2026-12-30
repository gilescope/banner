//! Objective-C sends, as inline assembly the compiler can see around.
//!
//! `objc_msgSend` has no one C prototype: it takes whatever the method takes, in the
//! registers the method would. Each `msg!` is a `bl _objc_msgSend` whose operands say
//! exactly which registers carry what, so the compiler puts the arguments straight there,
//! keeps its own values out of everything the call may clobber, and takes the result from
//! x0 (or d0-d3). That is the hand-written `MSG` macro of the original assembly, with the register
//! bookkeeping done by rustc instead of by eye.
//!
//! What stays unchecked: that the selector exists on the receiver and that the operands
//! match the method's real signature.

use crate::state::Global;
use crate::sys::{self, Id};
use core::ffi::CStr;
use core::sync::atomic::{AtomicBool, Ordering};

/// Declares the slots: an index per name, and the name table they are resolved from.
macro_rules! slots {
    ($kind:ident, $names:ident: $($variant:ident = $name:literal,)*) => {
        #[derive(Clone, Copy)]
        #[allow(clippy::enum_variant_names, clippy::upper_case_acronyms)]
        pub enum $kind { $($variant,)* }
        const $names: &[&CStr] = &[$($name,)*];
        // Compile-time check: one name per variant, so `sel()`/`class()` can index safely.
        const _: () = {
            let variants = [$($kind::$variant,)*];
            assert!(variants.len() == $names.len(), "slot count mismatch");
        };
    };
}

slots! { S, SEL_NAMES:
    Alloc = c"alloc", Init = c"init", Retain = c"retain", Release = c"release",
    SharedApplication = c"sharedApplication", SetActivationPolicy = c"setActivationPolicy:", Run = c"run",
    Screens = c"screens", FirstObject = c"firstObject", Frame = c"frame", VisibleFrame = c"visibleFrame",
    BackingScaleFactor = c"backingScaleFactor",
    InitPanel = c"initWithContentRect:styleMask:backing:defer:", SetLevel = c"setLevel:",
    SetCollectionBehavior = c"setCollectionBehavior:", SetOpaque = c"setOpaque:",
    SetBackgroundColor = c"setBackgroundColor:", ClearColor = c"clearColor", SetHasShadow = c"setHasShadow:",
    SetHidesOnDeactivate = c"setHidesOnDeactivate:", SetAnimationBehavior = c"setAnimationBehavior:",
    SetIgnoresMouseEvents = c"setIgnoresMouseEvents:", SetContentView = c"setContentView:",
    InitWithFrame = c"initWithFrame:", Layer = c"layer", SetDevice = c"setDevice:",
    SetPixelFormat = c"setPixelFormat:", SetDrawableSize = c"setDrawableSize:",
    SetContentsScale = c"setContentsScale:", SetColorspace = c"setColorspace:", SetLayer = c"setLayer:",
    SetWantsLayer = c"setWantsLayer:", AddSublayer = c"addSublayer:", SetMask = c"setMask:",
    SetMasksToBounds = c"setMasksToBounds:", SetAnchorPoint = c"setAnchorPoint:", SetFrame = c"setFrame:",
    SetBounds = c"setBounds:", SetPosition = c"setPosition:", Position = c"position",
    PresentationLayer = c"presentationLayer", SetContents = c"setContents:", SetColors = c"setColors:",
    SetLocations = c"setLocations:", SetStartPoint = c"setStartPoint:", SetEndPoint = c"setEndPoint:",
    RemoveAllAnimations = c"removeAllAnimations", SetOpacity = c"setOpacity:",
    AnimationWithKeyPath = c"animationWithKeyPath:", SetFromValue = c"setFromValue:",
    SetToValue = c"setToValue:", SetDuration = c"setDuration:", AddAnimation = c"addAnimation:forKey:",
    Begin = c"begin", SetDisableActions = c"setDisableActions:",
    OrderFrontRegardless = c"orderFrontRegardless", OrderOut = c"orderOut:", MouseDown = c"mouseDown:",
    AcceptsFirstMouse = c"acceptsFirstMouse:", LocationInWindow = c"locationInWindow",
    UrlWithString = c"URLWithString:", SharedWorkspace = c"sharedWorkspace", OpenUrl = c"openURL:",
    NewCommandQueue = c"newCommandQueue", NewLibraryWithData = c"newLibraryWithData:error:",
    NewFunctionWithName = c"newFunctionWithName:", SetVertexFunction = c"setVertexFunction:",
    SetFragmentFunction = c"setFragmentFunction:", ColorAttachments = c"colorAttachments",
    ObjectAtIndexedSubscript = c"objectAtIndexedSubscript:",
    NewRenderPipelineState = c"newRenderPipelineStateWithDescriptor:error:", NextDrawable = c"nextDrawable",
    Texture = c"texture", RenderPassDescriptor = c"renderPassDescriptor", SetTexture = c"setTexture:",
    SetLoadAction = c"setLoadAction:", SetStoreAction = c"setStoreAction:", CommandBuffer = c"commandBuffer",
    RenderCommandEncoder = c"renderCommandEncoderWithDescriptor:",
    SetRenderPipelineState = c"setRenderPipelineState:", SetFragmentBytes = c"setFragmentBytes:length:atIndex:",
    SetFragmentTexture = c"setFragmentTexture:atIndex:", DrawPrimitives = c"drawPrimitives:vertexStart:vertexCount:",
    EndEncoding = c"endEncoding", PresentDrawable = c"presentDrawable:", Commit = c"commit",
    WaitUntilCompleted = c"waitUntilCompleted",
    Tex2DDesc = c"texture2DDescriptorWithPixelFormat:width:height:mipmapped:", SetUsage = c"setUsage:",
    NewTextureWithDescriptor = c"newTextureWithDescriptor:",
    ReplaceRegion = c"replaceRegion:mipmapLevel:withBytes:bytesPerRow:",
    GetBytes = c"getBytes:bytesPerRow:fromRegion:mipmapLevel:",
}

slots! { C, CLASS_NAMES:
    NSApplication = c"NSApplication", NSScreen = c"NSScreen", NSPanel = c"NSPanel", NSView = c"NSView",
    NSColor = c"NSColor", NSUrl = c"NSURL", NSWorkspace = c"NSWorkspace", CAMetalLayer = c"CAMetalLayer",
    CALayer = c"CALayer", CAGradientLayer = c"CAGradientLayer", CABasicAnimation = c"CABasicAnimation",
    CATransaction = c"CATransaction", MTLRenderPipelineDescriptor = c"MTLRenderPipelineDescriptor",
    MTLRenderPassDescriptor = c"MTLRenderPassDescriptor", MTLTextureDescriptor = c"MTLTextureDescriptor",
}

static SELS: Global<[Id; SEL_NAMES.len()]> = Global::zeroed();
static CLASSES: Global<[Id; CLASS_NAMES.len()]> = Global::zeroed();
static INITIALIZED: AtomicBool = AtomicBool::new(false);

/// Resolves every slot. Call once, before the first send.
pub unsafe fn init() {
    for (slot, name) in (*SELS.get()).iter_mut().zip(SEL_NAMES) {
        *slot = sys::sel_registerName(name.as_ptr());
    }
    for (slot, name) in (*CLASSES.get()).iter_mut().zip(CLASS_NAMES) {
        *slot = sys::objc_getClass(name.as_ptr());
        if slot.is_null() {
            crate::cli::die3(b"Objective-C class not found: ", name.to_bytes(), b"", 1);
        }
    }
    INITIALIZED.store(true, Ordering::Relaxed);
}

/// The registered selector: one load.
#[inline(always)]
pub fn sel(s: S) -> Id {
    debug_assert!(INITIALIZED.load(Ordering::Relaxed), "objc::init() not called");
    // SAFETY: `s as usize` is a discriminant of S, and SELS has one slot per variant.
    // The cast is the fieldless enum's own index, not a numeric conversion.
    unsafe { *(*SELS.get()).get_unchecked(s as usize) }
}

/// The class object: one load.
#[inline(always)]
pub fn class(c: C) -> Id {
    debug_assert!(INITIALIZED.load(Ordering::Relaxed), "objc::init() not called");
    // SAFETY: as `sel`.
    unsafe { *(*CLASSES.get()).get_unchecked(c as usize) }
}

/// Builds the operand list one argument at a time, handing out v0.. then x2..
macro_rules! send {
    (@go [$($ops:tt)*] $xs:tt $vs:tt ; ; ) => {
        core::arch::asm!("bl {f}", f = sym $crate::sys::objc_msgSend, $($ops)* clobber_abi("C"))
    };
    (@go [$($ops:tt)*] $xs:tt [$v:tt $($vs:tt)*] ; $f:expr $(, $fs:expr)* ; $($is:expr),*) => {
        $crate::objc::send!(@go [$($ops)* in($v) $f,] $xs [$($vs)*] ; $($fs),* ; $($is),*)
    };
    (@go [$($ops:tt)*] [$x:tt $($xs:tt)*] $vs:tt ; ; $i:expr $(, $is:expr)*) => {
        $crate::objc::send!(@go [$($ops)* in($x) $i,] [$($xs)*] $vs ; ; $($is),*)
    };
}

/// `msg!(receiver, Selector, integer or pointer arguments...)` -> the object returned.
macro_rules! msg {
    ($r:expr, $s:ident $(, $a:expr)*) => { $crate::objc::msgf!($r, $s, [] $(, $a)*) };
}

/// `msgf!(receiver, Selector, [float arguments...], integer or pointer arguments...)`.
/// Floats travel in v0.., the rest in x2.., independently, as the calling convention has it.
macro_rules! msgf {
    ($r:expr, $s:ident, [$($f:expr),*] $(, $a:expr)*) => {{
        let out: $crate::sys::Id;
        $crate::objc::send!(@go
            [inlateout("x0") $r => out, in("x1") $crate::objc::sel($crate::objc::S::$s),]
            ["x2" "x3" "x4" "x5"] ["v0" "v1" "v2" "v3"] ; $($f),* ; $($a),*);
        out
    }};
}

/// `msgr!(receiver, Selector)` -> the up-to-four doubles a method returns in d0-d3:
/// a CGFloat, an NSPoint, an NSRect.
macro_rules! msgr {
    ($r:expr, $s:ident) => {{
        let (a, b, c, d): (f64, f64, f64, f64);
        core::arch::asm!("bl {f}", f = sym $crate::sys::objc_msgSend,
            in("x0") $r, in("x1") $crate::objc::sel($crate::objc::S::$s),
            lateout("v0") a, lateout("v1") b, lateout("v2") c, lateout("v3") d, clobber_abi("C"));
        $crate::sys::Rect(a, b, c, d)
    }};
}

pub(crate) use {msg, msgf, msgr, send};
