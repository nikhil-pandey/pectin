//! ARM64 entry sequences from drivers/usb/{apple_usb_dma,apple_usb}.cpp at a5fffc73.
//! Adapted from Cam396/ProjectMalum (MIT), copyright (c) 2026 cam396.
//! See docs/apple-usb.md and third_party/licenses/cam396.txt.
#![allow(unsafe_code, reason = "Release-checked ARM64 entry ABI")]

// SAFETY: kernel/interfaces/apple_usb.py verifies each original instruction
// before installation. These entries preserve the original register and
// stack contracts. The complete path replays the load at offset 104.
core::arch::global_asm!(
    r#"
.pushsection .text.apple_usb_hooks,"ax"
.p2align 2
.globl pectin_apple_usb_setspec_hook
pectin_apple_usb_setspec_hook:
  adrp x16, pectin_apple_usb_output_host64
  add  x16, x16, :lo12:pectin_apple_usb_output_host64
  cmp  x1, x16
  b.ne 1f
  and  w3, w3, #0xfffffff0
  orr  w3, w3, #2
1:
  b    kpi_IODMACommand_setSpecification + 4

.globl pectin_apple_usb_prepare_hook
pectin_apple_usb_prepare_hook:
  ldr  x16, [x0, #80]
  adrp x17, pectin_apple_usb_output_host64
  add  x17, x17, :lo12:pectin_apple_usb_output_host64
  cmp  x16, x17
  b.ne 1f
  mov  w3, #1
1:
  b    kpi_IODMACommand_prepare + 4

.globl pectin_apple_usb_complete_hook
pectin_apple_usb_complete_hook:
  ldr  x16, [x0, #80]
  adrp x17, pectin_apple_usb_output_host64
  add  x17, x17, :lo12:pectin_apple_usb_output_host64
  cmp  x16, x17
  b.ne 1f
  mov  w1, #1
1:
  ldr  w8, [x0, #104]
  b    kpi_IODMACommand_complete + 4

.globl pectin_apple_usb_perfop_hook
pectin_apple_usb_perfop_hook:
  sub  w16, w1, #1
  cmp  w16, #1
  b.ls pectin_apple_usb_incoherent_io
  b    kpi_IOMemoryDescriptor_performOperation + 4

.globl pectin_apple_usb_dmabuf_segment_hook
pectin_apple_usb_dmabuf_segment_hook:
  stp  x29, x30, [sp, #-32]!
  mov  x29, sp
  str  w3, [sp, #16]
  bl   kpi_AppleUSBHostDMABufferMemoryDescriptor_getPhysicalSegment + 4
  ldr  w3, [sp, #16]
  tbnz w3, #11, 1f
  tbnz w3, #13, 1f
  cbz  x0, 1f
  lsr  x9, x0, #36
  cbnz x9, 1f
  orr  x0, x0, #0x1000000000
1:
  ldp  x29, x30, [sp], #32
  ret
.popsection

.pushsection .text.apple_usb_hooks,"ax"
.p2align 2
.globl pectin_apple_usb_xhcipci_start_hook
pectin_apple_usb_xhcipci_start_hook:
  stp  x29, x30, [sp, #-32]!
  mov  x29, sp
  stp  x0, x1, [sp, #16]
  bl   pectin_apple_usb_prestart
  cbz  w0, 1f
  ldp  x0, x1, [sp, #16]
  ldp  x29, x30, [sp], #32
  b    kpi_AppleUSBXHCIPCI_start + 4
1:
  ldp  x29, x30, [sp], #32
  ret

.globl pectin_apple_usb_interrupt_hook
pectin_apple_usb_interrupt_hook:
  stp  x29, x30, [sp, #-32]!
  mov  x29, sp
  str  x0, [sp, #16]
  bl   kpi_AppleUSBXHCI_interruptOccurred + 4
  ldr  x0, [sp, #16]
  bl   pectin_apple_usb_ack_irq
  ldp  x29, x30, [sp], #32
  ret

.popsection

"#
);
