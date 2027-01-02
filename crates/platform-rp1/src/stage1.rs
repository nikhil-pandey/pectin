//! Stage 1 assembly calls these two helpers with the MMU disabled.
//! Ported from kernel/shim/{console,usb_bridge}.cpp at 1d1bf1e6.
//! USB bridge constants adapted from Cam396/ProjectMalum (MIT).
//! Copyright (c) 2026 cam396. See docs/apple-usb.md and third_party/licenses/cam396.txt.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use pectin_platform_pcie as pcie;

mod boot;
mod console;
#[allow(dead_code, reason = "Only the driver configures MSI-X")]
mod endpoint;

#[allow(
    unsafe_code,
    reason = "Stage 1 assembly, physical PCIe registers and the packed device tree"
)]
mod entry {
    use crate::{boot, endpoint, pcie::Registers};
    use core::arch::asm;

    // Stage 1 owns the PCIe2 root complex exclusively, before the MMU.
    struct Pcie2;

    impl Pcie2 {
        fn register(offset: u32) -> *mut u32 {
            core::ptr::without_provenance_mut(endpoint::PCIE2_BASE as usize + offset as usize)
        }
    }

    impl Registers for Pcie2 {
        fn read(&self, offset: u32) -> u32 {
            // SAFETY: Endpoint discovery supplies aligned PCIe2 offsets. Keep
            // the device read ordered before later register accesses.
            unsafe {
                let value = Self::register(offset).read_volatile();
                asm!("dmb ld", options(nostack, preserves_flags));
                value
            }
        }

        fn write(&self, offset: u32, value: u32) {
            // SAFETY: Only the two configuration selectors are written during
            // discovery. Complete each write before the next transaction.
            unsafe {
                asm!("dmb st", options(nostack, preserves_flags));
                Self::register(offset).write_volatile(value);
                asm!("dsb sy", options(nostack, preserves_flags));
            }
        }
    }

    /// # Safety
    /// Stage 1 must supply the firmware address and exclusive resident limit
    /// described by boot::inspect before any host mapping is active.
    // SAFETY: stage1.S.in passes the bootloader's x0 and the monitor base.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn boot_console(tree: *const u8, limit: usize) -> boot::Boot {
        // SAFETY: The assembly caller owns the unmodified firmware tree.
        unsafe { boot::inspect(tree, limit) }
    }

    /// # Safety
    /// The packed tree must lend four aligned parent cells exclusively. The
    /// root complex must be idle and accessible at its physical address.
    // SAFETY: stage1.S.in skips the three PCI child cells and passes arm-io's base.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn boot_usb_bridge(parent: &mut [u32; 4], arm_io: u64) {
        const OFFSET: u64 = 0x20_0000;
        const LENGTH: u64 = 2 * 0x10_0000;
        let base = endpoint::discover(&Pcie2).unwrap_or_default().base;
        // The first arm-io range has equal base and size. Leave the range
        // empty unless both adjacent xHCI BARs fit, as in the original shim.
        if base < arm_io || base - arm_io > arm_io.wrapping_sub(OFFSET + LENGTH) {
            return;
        }
        let offset = (base - arm_io).wrapping_add(OFFSET);
        *parent = [offset as u32, (offset >> 32) as u32, LENGTH as u32, 0];
    }

    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
        // SAFETY: Early boot has no unwinder or regular runtime.
        unsafe { asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
    }
}
