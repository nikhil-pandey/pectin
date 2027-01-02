// One EL1 thread on virt, with address translation disabled.
.bss
.balign 16
test_stack: .skip 0x4000
.text
.global test_entry
test_entry:
    ldr     x0, =test_stack + 0x4000
    mov     sp, x0
    b       test_main
