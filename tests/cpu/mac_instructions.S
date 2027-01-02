// Each entry is one instruction and a return. The Rust workload reads the first word.

// FlagM and rounding on register 0.
.arch armv8.5-a
.text
.balign 4
.globl _arithmetic_entries, _arithmetic_execute
_arithmetic_entries:
.irp word, 0xd500401f, 0xd500403f, 0xd500405f, 0x3a00080d, 0x3a00480d, 0x1e7e0000
    .inst \word
    ret
.endr
.irp form, 0, 1, 2, 3
    .irp size, 0, 1
        .inst 0x1e284000 | \form << 15 | \size << 22
        ret
    .endr
    .irp size, 0, 0x40000000, 0x40400000
        .inst 0x0e21e800 | (\form & 1) << 29 | (\form >> 1) << 12 | \size
        ret
    .endr
.endr
.set field, 0
.rept 1024
    .inst 0xba000400 | (field >> 4) << 15 | (field & 15)
    ret
    .set field, field + 1
.endr
_arithmetic_entries_end:
.if (_arithmetic_entries_end - _arithmetic_entries) != 1050 * 8
    .error "unexpected arithmetic table size"
.endif

_arithmetic_execute:
    stp x29, x30, [sp, #-16]!
    mov x9, x0
    mov x10, x1
    mrs x11, fpcr
    ldr q0, [x10]
    ldp x0, x12, [x10, #16]
    ldp x13, x14, [x10, #32]
    msr fpcr, x14
    msr fpsr, x13
    msr nzcv, x12
    blr x9
    mrs x12, nzcv
    mrs x13, fpsr
    msr fpcr, x11
    str q0, [x10]
    stp x0, x12, [x10, #16]
    str x13, [x10, #32]
    ldp x29, x30, [sp], #16
    ret

// Rosetta scalar arithmetic. V0 = V1 op V0 or V0 = op V0.
.text
.balign 4
.globl _x86_entries, _x86_execute
_x86_entries:
.irp op, fmul, fdiv, fadd, fsub, fmax, fmin, fcmeq, fcmge, fcmgt
    \op s0, s1, s0
    ret
    \op d0, d1, d0
    ret
.endr
.irp op, fsqrt, frintn, frintp, frintm, frintz, frinta, frintx, frinti
    \op s0, s0
    ret
    \op d0, d0
    ret
.endr
    fcvt s0, d0
    ret
    fcvt d0, s0
    ret
_x86_entries_end:
.if (_x86_entries_end - _x86_entries) != 36 * 8
    .error "unexpected x86 table size"
.endif

_x86_execute:
    stp x29, x30, [sp, #-16]!
    mov x9, x0
    mov x10, x1
    mrs x11, fpcr
    ldp q0, q1, [x10]
    ldp x13, x14, [x10, #32]
    msr fpcr, x14
    msr fpsr, x13
    blr x9
    mrs x13, fpsr
    msr fpcr, x11
    stp q0, q1, [x10]
    str x13, [x10, #32]
    ldp x29, x30, [sp], #16
    ret

// Complex and widening operations on V0 (Vd), V1 (Vn) and V2 (Vm).
.text
.balign 4
.globl _complex_entries, _complex_execute
_complex_entries:
.macro one word
    .inst (\word) | 2 << 16 | 1 << 5
    ret
.endm
.irp q, 0, 1
    .irp size, 0, 1, 2, 3
        .irp turn, 0, 1, 2, 3
            one 0x2e00c400 | \q << 30 | \size << 22 | \turn << 11
            .irp index, 0, 1, 0x400, 0x401  // bits 11 and 21
                one 0x2f001000 | \q << 30 | \size << 22 | \turn << 13 | \index << 11
            .endr
        .endr
        one 0x2e00e400 | \q << 30 | \size << 22
        one 0x2e00f400 | \q << 30 | \size << 22
    .endr
    .irp subtract, 0, 1
        one 0x0e20ec00 | \q << 30 | \subtract << 23
        one 0x2e20cc00 | \q << 30 | \subtract << 23
        .irp index, 0, 1, 0x200, 0x201, 0x400, 0x401, 0x600, 0x601  // bits 11, 20 and 21
            one 0x0f800000 | \q << 30 | \subtract << 14 | \index << 11
            one 0x2f808000 | \q << 30 | \subtract << 14 | \index << 11
        .endr
    .endr
.endr
_complex_entries_end:
.if (_complex_entries_end - _complex_entries) != 248 * 8
    .error "unexpected complex table size"
.endif

_complex_execute:
    stp x29, x30, [sp, #-16]!
    mov x9, x0
    mov x10, x1
    mrs x11, fpcr
    ldp q0, q1, [x10]
    ldr q2, [x10, #32]
    ldp x13, x14, [x10, #48]
    msr fpcr, x14
    msr fpsr, x13
    blr x9
    mrs x13, fpsr
    msr fpcr, x11
    str q0, [x10]
    str x13, [x10, #48]
    ldp x29, x30, [sp], #16
    ret
