// uint32_t user_read(uint64_t address, uint64_t value[2], uint32_t pair)
// uint32_t user_swap(uint64_t address, uint64_t old[2], const uint64_t value[2], uint32_t pair)
// The caller in kernel-el1/src/user_access.rs clears PSTATE.PAN around them.
//
// Between user_access_start and user_access_end a fault is allowed (el1.py). XNU brings in the page and repeats
// the instruction, or returns EFAULT from here with the frame in x29.
.text
.balign 4
.global user_access_start, user_access_end, user_read, user_swap
user_access_start:
user_read:
    stp     x29, x30, [sp, #-16]!
    mov     x29, sp
    cbz     w2, 1f
    ldaxp   x9, x10, [x0]
    clrex
    b       2f
1:  ldar    x9, [x0]
    mov     x10, #0
2:  stp     x9, x10, [x1]
    b       5f

user_swap:
    stp     x29, x30, [sp, #-16]!
    mov     x29, sp
    ldp     x4, x5, [x1]
    ldp     x6, x7, [x2]
    cbz     w3, 3f
    caspal  x4, x5, x6, x7, [x0]
    b       4f
3:  casal   x4, x6, [x0]
4:  stp     x4, x5, [x1]
5:  mov     w0, #0
    ldp     x29, x30, [sp], #16
    ret
user_access_end:

// XNU panics on fault codes above 0x30 without looking at its table. user_swap can get 0x35, if the page
// becomes uncached memory right before the store. x27 is the table's entry for the instruction, or 0.
.global platform_kernel_fault
platform_kernel_fault:
    cmp     w3, #0x30
    b.hi    1f
    b       xnu_kernel_fault
1:  cbz     x27, 2f
    b       xnu_recover_fault
2:  b       xnu_unknown_fault
