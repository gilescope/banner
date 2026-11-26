// Selector and class slots. Each slot starts as a pointer to its name and is swapped for
// the registered SEL / Class by objc_init, so a send is one load and a branch.

.include "macros.inc"

.macro DEFSEL label, name
    .section __TEXT,__cstring,cstring_literals
9:  .asciz "\name"
    .section __DATA,__data
    .globl \label
\label: .quad 9b
.endm

.section __DATA,__data
.p2align 3
sel_begin:
DEFSEL S_alloc, "alloc"
DEFSEL S_init, "init"
DEFSEL S_retain, "retain"
DEFSEL S_release, "release"
DEFSEL S_sharedApplication, "sharedApplication"
DEFSEL S_setActivationPolicy, "setActivationPolicy:"
DEFSEL S_run, "run"
DEFSEL S_screens, "screens"
DEFSEL S_firstObject, "firstObject"
DEFSEL S_frame, "frame"
DEFSEL S_visibleFrame, "visibleFrame"
DEFSEL S_backingScaleFactor, "backingScaleFactor"
DEFSEL S_initPanel, "initWithContentRect:styleMask:backing:defer:"
DEFSEL S_setLevel, "setLevel:"
DEFSEL S_setCollectionBehavior, "setCollectionBehavior:"
DEFSEL S_setOpaque, "setOpaque:"
DEFSEL S_setBackgroundColor, "setBackgroundColor:"
DEFSEL S_clearColor, "clearColor"
DEFSEL S_setHasShadow, "setHasShadow:"
DEFSEL S_setHidesOnDeactivate, "setHidesOnDeactivate:"
DEFSEL S_setAnimationBehavior, "setAnimationBehavior:"
DEFSEL S_setIgnoresMouseEvents, "setIgnoresMouseEvents:"
DEFSEL S_setContentView, "setContentView:"
DEFSEL S_initWithFrame, "initWithFrame:"
DEFSEL S_layer, "layer"
DEFSEL S_setDevice, "setDevice:"
DEFSEL S_setPixelFormat, "setPixelFormat:"
DEFSEL S_setDrawableSize, "setDrawableSize:"
DEFSEL S_setContentsScale, "setContentsScale:"
DEFSEL S_setColorspace, "setColorspace:"
DEFSEL S_setLayer, "setLayer:"
DEFSEL S_setWantsLayer, "setWantsLayer:"
DEFSEL S_addSublayer, "addSublayer:"
DEFSEL S_setMask, "setMask:"
DEFSEL S_setMasksToBounds, "setMasksToBounds:"
DEFSEL S_setAnchorPoint, "setAnchorPoint:"
DEFSEL S_setFrame, "setFrame:"
DEFSEL S_setBounds, "setBounds:"
DEFSEL S_setPosition, "setPosition:"
DEFSEL S_position, "position"
DEFSEL S_presentationLayer, "presentationLayer"
DEFSEL S_setContents, "setContents:"
DEFSEL S_setColors, "setColors:"
DEFSEL S_setLocations, "setLocations:"
DEFSEL S_setStartPoint, "setStartPoint:"
DEFSEL S_setEndPoint, "setEndPoint:"
DEFSEL S_removeAllAnimations, "removeAllAnimations"
DEFSEL S_setOpacity, "setOpacity:"
DEFSEL S_animationWithKeyPath, "animationWithKeyPath:"
DEFSEL S_setFromValue, "setFromValue:"
DEFSEL S_setToValue, "setToValue:"
DEFSEL S_setDuration, "setDuration:"
DEFSEL S_addAnimation, "addAnimation:forKey:"
DEFSEL S_begin, "begin"
DEFSEL S_setDisableActions, "setDisableActions:"
DEFSEL S_orderFrontRegardless, "orderFrontRegardless"
DEFSEL S_orderOut, "orderOut:"
DEFSEL S_mouseDown, "mouseDown:"
DEFSEL S_acceptsFirstMouse, "acceptsFirstMouse:"
DEFSEL S_locationInWindow, "locationInWindow"
DEFSEL S_URLWithString, "URLWithString:"
DEFSEL S_sharedWorkspace, "sharedWorkspace"
DEFSEL S_openURL, "openURL:"
DEFSEL S_newCommandQueue, "newCommandQueue"
DEFSEL S_newLibraryWithData, "newLibraryWithData:error:"
DEFSEL S_newFunctionWithName, "newFunctionWithName:"
DEFSEL S_setVertexFunction, "setVertexFunction:"
DEFSEL S_setFragmentFunction, "setFragmentFunction:"
DEFSEL S_colorAttachments, "colorAttachments"
DEFSEL S_objectAtIndexedSubscript, "objectAtIndexedSubscript:"
DEFSEL S_newRenderPipelineState, "newRenderPipelineStateWithDescriptor:error:"
DEFSEL S_nextDrawable, "nextDrawable"
DEFSEL S_texture, "texture"
DEFSEL S_renderPassDescriptor, "renderPassDescriptor"
DEFSEL S_setTexture, "setTexture:"
DEFSEL S_setLoadAction, "setLoadAction:"
DEFSEL S_setStoreAction, "setStoreAction:"
DEFSEL S_commandBuffer, "commandBuffer"
DEFSEL S_renderCommandEncoder, "renderCommandEncoderWithDescriptor:"
DEFSEL S_setRenderPipelineState, "setRenderPipelineState:"
DEFSEL S_setFragmentBytes, "setFragmentBytes:length:atIndex:"
DEFSEL S_setFragmentTexture, "setFragmentTexture:atIndex:"
DEFSEL S_drawPrimitives, "drawPrimitives:vertexStart:vertexCount:"
DEFSEL S_endEncoding, "endEncoding"
DEFSEL S_presentDrawable, "presentDrawable:"
DEFSEL S_commit, "commit"
DEFSEL S_waitUntilCompleted, "waitUntilCompleted"
DEFSEL S_tex2DDesc, "texture2DDescriptorWithPixelFormat:width:height:mipmapped:"
DEFSEL S_setUsage, "setUsage:"
DEFSEL S_newTextureWithDescriptor, "newTextureWithDescriptor:"
DEFSEL S_replaceRegion, "replaceRegion:mipmapLevel:withBytes:bytesPerRow:"
DEFSEL S_getBytes, "getBytes:bytesPerRow:fromRegion:mipmapLevel:"
sel_end:
cls_begin:
DEFSEL C_NSApplication, "NSApplication"
DEFSEL C_NSScreen, "NSScreen"
DEFSEL C_NSPanel, "NSPanel"
DEFSEL C_NSView, "NSView"
DEFSEL C_NSColor, "NSColor"
DEFSEL C_NSURL, "NSURL"
DEFSEL C_NSWorkspace, "NSWorkspace"
DEFSEL C_CAMetalLayer, "CAMetalLayer"
DEFSEL C_CALayer, "CALayer"
DEFSEL C_CAGradientLayer, "CAGradientLayer"
DEFSEL C_CABasicAnimation, "CABasicAnimation"
DEFSEL C_CATransaction, "CATransaction"
DEFSEL C_MTLRenderPipelineDescriptor, "MTLRenderPipelineDescriptor"
DEFSEL C_MTLRenderPassDescriptor, "MTLRenderPassDescriptor"
DEFSEL C_MTLTextureDescriptor, "MTLTextureDescriptor"
cls_end:

.section __TEXT,__cstring,cstring_literals
L_nocls: .asciz "Objective-C class not found: "
L_empty: .asciz ""

.text
// Resolves every slot. Call once, before the first send.
.globl _objc_init
.p2align 2
_objc_init:
    ENTER
    LA x19, sel_begin
    LA x20, sel_end
1:  cmp x19, x20
    b.hs 2f
    ldr x0, [x19]
    bl _sel_registerName
    str x0, [x19], #8
    b 1b
2:  LA x19, cls_begin
    LA x20, cls_end
3:  cmp x19, x20
    b.hs 4f
    ldr x21, [x19]
    mov x0, x21
    bl _objc_getClass
    cbz x0, 5f
    str x0, [x19], #8
    b 3b
4:  LEAVE
5:  LA x0, L_nocls
    mov x1, x21
    LA x2, L_empty
    mov w3, #1
    bl _die3
