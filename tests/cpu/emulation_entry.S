// Start, vectors and EL0 programs for qemu/emulation.rs, on virt with four Cortex-A76.
.equ CONTEXT, 0x350                     // XNU's arm_context_t: saved state, then the NEON state at 0x130
.equ SAVED_STATE64, 0x15
.equ NEON_SAVED_STATE64, 0x17

.macro registers op
    \op     x2, x3, [sp, #0x18]
    \op     x4, x5, [sp, #0x28]
    \op     x6, x7, [sp, #0x38]
    \op     x8, x9, [sp, #0x48]
    \op     x10, x11, [sp, #0x58]
    \op     x12, x13, [sp, #0x68]
    \op     x14, x15, [sp, #0x78]
    \op     x16, x17, [sp, #0x88]
    \op     x18, x19, [sp, #0x98]
    \op     x20, x21, [sp, #0xa8]
    \op     x22, x23, [sp, #0xb8]
    \op     x24, x25, [sp, #0xc8]
    \op     x26, x27, [sp, #0xd8]
    \op     x28, x29, [sp, #0xe8]
.endm
.macro vectors op
.irp n, 0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30
    vector_pair \op, \n, %(\n + 1)
.endr
.endm
.macro vector_pair op, n, m
    \op     q\n, q\m, [sp, #(0x140 + 16 * \n)]
.endm

.altmacro
.text
.global _start, other_start
_start:
    ldr     x0, =stacks + 0x4000
    mov     sp, x0
    ldr     x0, =vector_table
    msr     vbar_el1, x0
    mov     x0, #(3 << 20)
    msr     cpacr_el1, x0
    isb
    bl      build_tables
    bl      mmu_on
    bl      test
1:  wfe
    b       1b

other_start:                            // x0: the CPU's number
    mov     x19, x0
    ldr     x0, =stacks + 0x4000
    add     x0, x0, x19, lsl #14
    mov     sp, x0
    ldr     x0, =vector_table
    msr     vbar_el1, x0
    mov     x0, #(3 << 20)
    msr     cpacr_el1, x0
    isb
    bl      mmu_on
    mov     x0, x19
    b       other_cpu

.balign 2048
vector_table:
.rept 4
    .balign 128
    b       .
.endr
    .balign 128
    b       from_el1
.rept 3
    .balign 128
    b       .
.endr
    .balign 128
    b       from_el0
.rept 7
    .balign 128
    b       .
.endr

from_el0:
    sub     sp, sp, #CONTEXT
    stp     x0, x1, [sp, #8]
    registers stp
    str     x30, [sp, #0xf8]
    mov     x0, #SAVED_STATE64
    str     x0, [sp]
    mrs     x0, sp_el0
    mrs     x1, elr_el1
    stp     x0, x1, [sp, #0x100]
    mrs     x0, spsr_el1
    str     w0, [sp, #0x110]
    mov     x0, #NEON_SAVED_STATE64
    str     x0, [sp, #0x130]
    vectors stp
    mrs     x0, fpsr
    mrs     x1, fpcr
    str     w0, [sp, #0x340]
    str     w1, [sp, #0x344]
    mov     x0, sp
    bl      user_exception
    cbnz    x0, leave_user              // all Rust exception frames have returned
to_el0:
    ldr     w0, [sp, #0x340]
    ldr     w1, [sp, #0x344]
    msr     fpsr, x0
    msr     fpcr, x1
    vectors ldp
    ldp     x0, x1, [sp, #0x100]
    msr     sp_el0, x0
    msr     elr_el1, x1
    ldr     w0, [sp, #0x110]
    msr     spsr_el1, x0
    registers ldp
    ldr     x30, [sp, #0xf8]
    ldp     x0, x1, [sp, #8]
    add     sp, sp, #CONTEXT
    eret

.macro copy_context from, to
    mov     x3, #0
1:  ldr     x4, [\from, x3]
    str     x4, [\to, x3]
    add     x3, x3, #8
    cmp     x3, #CONTEXT
    b.ne    1b
.endm

// run_user continues at EL0 until user_exception returns the stack pointer
// saved at the start of the thread. The context comes back.
.global run_user
run_user:
    stp     x29, x30, [sp, #-0x70]!
    stp     x19, x20, [sp, #0x10]
    stp     x21, x22, [sp, #0x20]
    stp     x23, x24, [sp, #0x30]
    stp     x25, x26, [sp, #0x40]
    stp     x27, x28, [sp, #0x50]
    str     x0, [sp, #0x60]
    mrs     x1, tpidr_el1
    mov     x2, sp
    str     x2, [x1]
    sub     sp, sp, #CONTEXT
    mov     x1, sp
    copy_context x0, x1
    b       to_el0
leave_user:
    mov     sp, x0
    ldr     x0, [sp, #0x60]
    sub     x1, sp, #CONTEXT
    copy_context x1, x0
    ldp     x19, x20, [sp, #0x10]
    ldp     x21, x22, [sp, #0x20]
    ldp     x23, x24, [sp, #0x30]
    ldp     x25, x26, [sp, #0x40]
    ldp     x27, x28, [sp, #0x50]
    ldp     x29, x30, [sp], #0x70
    ret

from_el1:
    sub     sp, sp, #0x120
    stp     x0, x1, [sp, #8]
    registers stp
    str     x30, [sp, #0xf8]
    mrs     x0, elr_el1
    mrs     x1, spsr_el1
    stp     x0, x1, [sp, #0x100]
    add     x0, sp, #8
    bl      kernel_exception
    ldp     x0, x1, [sp, #0x100]
    msr     elr_el1, x0
    msr     spsr_el1, x1
    registers ldp
    ldr     x30, [sp, #0xf8]
    ldp     x0, x1, [sp, #8]
    add     sp, sp, #0x120
    eret

// What XNU's table names as the recovery of copyin and similar (el1.py).
.global recovery
recovery:
    mov     sp, x29
    ldp     x29, x30, [sp], #16
    ret

// The linker wraps user_swap to change the mapping immediately before the
// instruction. Keep PAN set for the callback, then tail-call the real routine
// with the original stack and arguments so recovery still finds its frame.
.global __wrap_user_swap
__wrap_user_swap:
    stp     x29, x30, [sp, #-64]!
    stp     x0, x1, [sp, #16]
    stp     x2, x3, [sp, #32]
    mrs     x4, pan
    str     x4, [sp, #48]
    msr     pan, #1
    bl      before_swap
    ldr     x4, [sp, #48]
    ldp     x2, x3, [sp, #32]
    ldp     x0, x1, [sp, #16]
    ldp     x29, x30, [sp], #64
    msr     pan, x4
    b       __real_user_swap

// Where platform_kernel_fault goes on.
.global xnu_kernel_fault, xnu_recover_fault, xnu_unknown_fault
xnu_kernel_fault:
    mov     x0, #1
    ret
xnu_recover_fault:
    mov     x0, #2
    ret
xnu_unknown_fault:
    mov     x0, #3
    ret

// Programs. x0 address, x2 how often. x7 counts torn values.
.global programs, byte_adder, store_loop, load_loop, programs_end
programs:
    mov     x1, #1
1:  ldaddal x1, x3, [x0]
    subs    x2, x2, #1
    b.ne    1b
    svc     #0
byte_adder:
    mov     x1, #1
1:  ldaddalb w1, w3, [x0]
    subs    x2, x2, #1
    b.ne    1b
    svc     #0
store_loop:
    mov     x6, #0x0101010101010101
1:  and     x5, x2, #0xff
    mul     x5, x5, x6
    stlr    x5, [x0]
    subs    x2, x2, #1
    b.ne    1b
    svc     #0
load_loop:
    mov     x6, #0x0101010101010101
1:  ldar    x3, [x0]
    and     x5, x3, #0xff
    mul     x5, x5, x6
    cmp     x3, x5
    cinc    x7, x7, ne
    subs    x2, x2, #1
    b.ne    1b
    svc     #0
programs_end:
.if (programs_end - programs) != 26 * 4
    .error "EL0 program array must match emulation/native.rs"
.endif

.bss
.balign 16
stacks: .skip 0x10000
