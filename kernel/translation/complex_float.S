// uint32_t vector_run(operation, size, uint64_t d[2], const uint64_t n[2], const uint64_t m[2], fpcr), see
// crates/kernel-el1/src/complex.rs.
.arch armv8.2-a+fp16

.macro table_entry instruction
    \instruction
    b       1f
.endm

.text
.balign 16
.global vector_run, _vector_run
vector_run:
_vector_run:
    stp     q0, q1, [sp, #-48]!
    str     q2, [sp, #32]
    mrs     x6, fpsr
    mrs     x7, fpcr
    msr     fpcr, x5
    msr     fpsr, xzr
    ldr     q0, [x2]
    ldr     q1, [x3]
    ldr     q2, [x4]
    adr     x8, 2f - 8                  // size starts at 1
    add     w0, w1, w0, lsl #2
    add     x8, x8, w0, uxtw #3
    br      x8
2:  table_entry "fmla v0.8h, v1.8h, v2.8h"
    table_entry "fmla v0.4s, v1.4s, v2.4s"
    table_entry "fmla v0.2d, v1.2d, v2.2d"
    table_entry "nop"
    table_entry "fadd v0.8h, v1.8h, v2.8h"
    table_entry "fadd v0.4s, v1.4s, v2.4s"
    table_entry "fadd v0.2d, v1.2d, v2.2d"
1:  str     q0, [x2]
    mrs     x0, fpsr
    msr     fpcr, x7
    msr     fpsr, x6
    ldr     q2, [sp, #32]
    ldp     q0, q1, [sp], #48
    mov     w1, #0x9f                   // the cumulative exception bits
    and     w0, w0, w1
    ret
