// Shared macros. AArch64, Apple ABI: x0-x7/d0-d7 arguments, x19-x28/d8-d15 callee-saved,
// variadic arguments on the stack (so nothing here calls a variadic function).

// Full frame: every callee-saved register, so a body may use x19-x28 and d8-d15 freely.
.macro ENTER
    stp x29, x30, [sp, #-176]!
    mov x29, sp
    stp x19, x20, [sp, #16]
    stp x21, x22, [sp, #32]
    stp x23, x24, [sp, #48]
    stp x25, x26, [sp, #64]
    stp x27, x28, [sp, #80]
    stp d8, d9, [sp, #96]
    stp d10, d11, [sp, #112]
    stp d12, d13, [sp, #128]
    stp d14, d15, [sp, #144]
.endm

// Undoes ENTER and returns; drops any locals carved below the frame.
.macro LEAVE
    mov sp, x29
    ldp x19, x20, [sp, #16]
    ldp x21, x22, [sp, #32]
    ldp x23, x24, [sp, #48]
    ldp x25, x26, [sp, #64]
    ldp x27, x28, [sp, #80]
    ldp d8, d9, [sp, #96]
    ldp d10, d11, [sp, #112]
    ldp d12, d13, [sp, #128]
    ldp d14, d15, [sp, #144]
    ldp x29, x30, [sp], #176
    ret
.endm

// Address of a symbol in this image.
.macro LA reg, sym
    adrp \reg, \sym@PAGE
    add \reg, \reg, \sym@PAGEOFF
.endm

// Load / store an integer global.
.macro LG reg, sym
    adrp \reg, \sym@PAGE
    ldr \reg, [\reg, \sym@PAGEOFF]
.endm
.macro SG reg, sym, tmp
    adrp \tmp, \sym@PAGE
    str \reg, [\tmp, \sym@PAGEOFF]
.endm

// Load / store a double global. Clobbers x16.
.macro LDD dreg, sym
    adrp x16, \sym@PAGE
    ldr \dreg, [x16, \sym@PAGEOFF]
.endm
.macro STD dreg, sym
    adrp x16, \sym@PAGE
    str \dreg, [x16, \sym@PAGEOFF]
.endm

// Address of a symbol in another image (a framework's data), through the GOT.
.macro GOT reg, sym
    adrp \reg, \sym@GOTPAGE
    ldr \reg, [\reg, \sym@GOTPAGEOFF]
.endm

// Objective-C send: receiver in x0, arguments from x2/d0. `sel` is a slot from objc.s.
.macro MSG sel
    adrp x1, \sel@PAGE
    ldr x1, [x1, \sel@PAGEOFF]
    bl _objc_msgSend
.endm

.macro BSS name, size
    .globl \name
    .zerofill __DATA,__bss,\name,\size,4
.endm

// kCFStringEncodingUTF8
.macro UTF8 wreg
    mov \wreg, #0x0100
    movk \wreg, #0x0800, lsl #16
.endm

// A queued message: one calloc'd node. source and text are sanitised, NUL-terminated UTF-8.
// The Rust-hosted build (../asm-rs) drops these lines and derives the same names from a
// #[repr(C)] struct, so there the compiler keeps the offsets, not a person.
.set N_NEXT, 0
.set N_LEVEL, 8
.set N_SOURCE_LEN, 12
.set N_TEXT_LEN, 16
.set N_SOURCE, 24
.set N_TEXT, 160
.set N_SIZE, 1768
