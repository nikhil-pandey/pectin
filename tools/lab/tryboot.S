// Linux arm64 reboot(RESTART2) accepts a firmware command. BusyBox reboot
// only issues RESTART. Run after the caller has unmounted the boot partition.
// See Linux include/uapi/{linux/reboot.h,asm-generic/unistd.h}.
.global _start
_start:
    ldr w0, =0xfee1dead
    ldr w1, =672274793
    ldr w2, =0xa1b2c3d4
    adr x3, command
    mov x8, #142
    svc #0
    // A successful reboot never returns.
    mov x0, #1
    mov x8, #93
    svc #0
command:
    .asciz "0 tryboot"
