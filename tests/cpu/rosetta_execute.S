// Preserve the C ABI while loading and recording all 32 vector registers.
.text
.balign 4
.macro all op, base
.irp n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
    \op q\n, [\base, #16*\n]
.endr
.endm
#ifdef __APPLE__
.globl _rosetta_execute
_rosetta_execute:
#else
.globl rosetta_execute
rosetta_execute:
#endif
    stp x29, x30, [sp, #-112]!
    stp d8, d9, [sp, #16]
    stp d10, d11, [sp, #32]
    stp d12, d13, [sp, #48]
    stp d14, d15, [sp, #64]
    stp x21, x22, [sp, #80]
    str x23, [sp, #96]
    mov x22, x1
    mrs x23, fpcr
    ldr x9, [x1, #512]
    ldr x10, [x1, #520]
    ldr x11, [x1, #528]
    all ldr, x1
    msr fpcr, x11
    msr fpsr, x10
    msr nzcv, x9
    adr x21, 1f
    br x0
    1: mrs x9, nzcv
    mrs x10, fpsr
    msr fpcr, x23
    str x9, [x22, #512]
    str x10, [x22, #520]
    all str, x22
    ldp d8, d9, [sp, #16]
    ldp d10, d11, [sp, #32]
    ldp d12, d13, [sp, #48]
    ldp d14, d15, [sp, #64]
    ldp x21, x22, [sp, #80]
    ldr x23, [sp, #96]
    ldp x29, x30, [sp], #112
    ret
