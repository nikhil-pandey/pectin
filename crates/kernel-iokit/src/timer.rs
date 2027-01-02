//! ARM generic timer delay from kernel/runtime/vma2_kpi.hpp at 6f63e730.
#![allow(unsafe_code, reason = "Read the ARM counter and its frequency at EL1")]

/// Busy-wait before a device is ready to handle interrupts. Use the same
/// rounding, counter wrap and zero-frequency handling as the native drivers.
pub fn delay_us(us: u32) {
    if us == 0 {
        return;
    }
    #[cfg(target_arch = "aarch64")]
    {
        let (mut hz, start): (u64, u64);
        // SAFETY: Same EL1 generic timer registers and synchronization as
        // udelay in vma2_kpi.hpp. These reads have no memory operands.
        unsafe {
            core::arch::asm!("mrs {}, cntfrq_el0", out(reg) hz, options(nostack, preserves_flags));
            if hz == 0 {
                hz = 54_000_000;
            }
            core::arch::asm!("isb", "mrs {}, cntvct_el0", out(reg) start, options(nostack, preserves_flags));
        }
        let ticks = u64::from(us).wrapping_mul(hz).wrapping_add(999_999) / 1_000_000;
        loop {
            let now: u64;
            // SAFETY: EL1 retains access to the same virtual counter.
            unsafe {
                core::arch::asm!("mrs {}, cntvct_el0", out(reg) now, options(nostack, preserves_flags));
            }
            if now.wrapping_sub(start) >= ticks {
                break;
            }
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    unreachable!("Hardware delay requires the ARM generic timer");
}
