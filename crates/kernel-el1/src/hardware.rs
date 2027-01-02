//! Privileged EL1 access and 26B131 thread, interrupt and GICv2 bindings.
#![allow(unsafe_code, reason = "AArch64 system registers, MMIO, and XNU ABI")]

use crate::gic;
use core::arch::asm;
use core::mem::{MaybeUninit, offset_of};
use core::ptr;

const GICC_IAR: usize = 0x0c / 4;
const GICC_EOIR: usize = 0x10 / 4;
const GICC_HPPIR: usize = 0x18 / 4;

// Word indices checked by the original EL1 bindings.
const _: () = {
    assert!(gic::PRIORITY_MASK == 1 && GICC_IAR == 3 && GICC_EOIR == 4 && GICC_HPPIR == 6);
    assert!(gic::ENABLE == 0x100 / 4);
};

// Only native entry points can establish this calling context.
pub struct El1(());
pub struct Masked(());

#[repr(C)]
pub struct Controller {
    reserved: [MaybeUninit<u8>; 168],
    lines: u32,
    gap: [MaybeUninit<u8>; 36],
    distributor: *mut u32,
    cpu: *mut u32,
}

const _: () = {
    assert!(offset_of!(Controller, lines) == 168);
    assert!(offset_of!(Controller, distributor) == 208);
    assert!(offset_of!(Controller, cpu) == 216);
    assert!(align_of::<Controller>() == 8 && size_of::<Controller>() == 224);
};

#[derive(Clone, Copy)]
pub struct Distributor(*mut u32);
#[derive(Clone, Copy)]
pub struct Cpu(*mut u32);

// SAFETY: el1.py supplies the fixed XNU entry points and globals for 26B131.
unsafe extern "C" {
    static mut gic_distributor: *mut u32;
    static mut gic_interface: *mut u32;
    static mut gic_controller: u64;
    fn rtclock_intr();
    fn thread_bind(processor: u64) -> u64;
    fn cpu_to_processor(cpu: i32) -> u64;
}

impl Controller {
    /// # Safety
    /// Supply an aligned, published AppleARMGICv2 receiver with initialized
    /// line count and distributor fields. Null indicates an absent bank.
    /// Keep any mapping live for the duration of initSharedInterface.
    pub unsafe fn shared(this: *const Self) -> (Option<Distributor>, u32) {
        // SAFETY: Both fields are initialized before publication. Volatile
        // reads avoid borrowing the rest of the kernel-owned receiver.
        let (lines, bank) = unsafe {
            (
                ptr::read_volatile(&raw const (*this).lines),
                ptr::read_volatile(&raw const (*this).distributor),
            )
        };
        ((!bank.is_null()).then_some(Distributor(bank)), lines)
    }

    /// # Safety
    /// Supply an aligned, published receiver with both bank pointers
    /// initialized. Each bank is either null or mapped through initBankedInterface.
    pub unsafe fn banked(this: *const Self) -> (Option<Distributor>, Option<Cpu>) {
        // SAFETY: Only the two aligned bank fields are read during this call.
        let (bank, cpu) = unsafe {
            (
                ptr::read_volatile(&raw const (*this).distributor),
                ptr::read_volatile(&raw const (*this).cpu),
            )
        };
        (
            (!bank.is_null()).then_some(Distributor(bank)),
            (!cpu.is_null()).then_some(Cpu(cpu)),
        )
    }
}

impl Distributor {
    pub fn configure(self, lines: u32) {
        gic::shared(lines, |word, value| {
            // SAFETY: The line count is capped at 1024. These are aligned
            // control, group, priority and target words of the live GICD.
            unsafe { ptr::write_volatile(self.0.wrapping_add(word), value) }
        });
    }

    pub fn configure_local(distributor: Option<Self>, cpu: Option<Cpu>) {
        if let Some(bank) = distributor {
            gic::local(|word, value| {
                // SAFETY: Only the mapped bank's local group, priority and
                // enable words are addressed.
                unsafe { ptr::write_volatile(bank.0.wrapping_add(word), value) }
            });
        }
        if let Some(cpu) = cpu {
            gic::interface(
                || cpu.control(),
                |word, value| {
                    // SAFETY: The live GICC bank covers words zero through two.
                    unsafe { ptr::write_volatile(cpu.0.wrapping_add(word), value) }
                },
            );
        }
    }

    pub fn enable(self) {
        // SAFETY: Word zero of the mapped distributor is GICD_CTLR.
        unsafe { ptr::write_volatile(self.0, gic::ENABLE_GROUPS) }
    }

    pub fn distributor_status(self) -> u64 {
        // SAFETY: CTLR and ISENABLER0 are aligned GICD words.
        let control = unsafe { ptr::read_volatile(self.0) };
        // SAFETY: The enable register starts at byte 0x100 in this mapping.
        let enable = unsafe { ptr::read_volatile(self.0.wrapping_add(gic::ENABLE)) };
        u64::from(control) << 32 | u64::from(enable)
    }

    pub fn redeliver(self, token: u32) {
        gic::redeliver(
            token,
            |word, mask| {
                // SAFETY: The 10-bit ID selects one of 32 GICD_ISPENDR words.
                unsafe { ptr::write_volatile(self.0.wrapping_add(word), mask) }
            },
            |byte, mask| {
                // SAFETY: GICD_SPENDSGIR covers one byte per SGI at 0xf20.
                unsafe { ptr::write_volatile(self.0.cast::<u8>().wrapping_add(byte), mask) }
            },
        );
    }
}

impl Cpu {
    pub fn control(self) -> u32 {
        // SAFETY: The live CPU interface starts with GICC_CTLR.
        unsafe { ptr::read_volatile(self.0) }
    }

    pub fn interface_status(self) -> u64 {
        let control = self.control();
        // SAFETY: The mapped GICC priority mask is at word one.
        let mask = unsafe { ptr::read_volatile(self.0.wrapping_add(gic::PRIORITY_MASK)) };
        u64::from(control) << 32 | u64::from(mask)
    }

    pub fn peek(self) -> u32 {
        // SAFETY: GICC_HPPIR is at word six of this mapped CPU bank.
        unsafe { ptr::read_volatile(self.0.wrapping_add(GICC_HPPIR)) }
    }

    pub fn acknowledge(self) -> u32 {
        // SAFETY: GICC_IAR is at word three. This read claims the interrupt.
        unsafe { ptr::read_volatile(self.0.wrapping_add(GICC_IAR)) }
    }

    pub fn complete(self, token: u32) {
        // SAFETY: GICC_EOIR is word four. Return the full acknowledged token.
        unsafe { ptr::write_volatile(self.0.wrapping_add(GICC_EOIR), token) };
        El1::commit();
    }
}

impl El1 {
    /// # Safety
    /// Called on the 26B131 EL1 entry path. XNU keeps the current thread,
    /// per-CPU data and published MMIO mappings live throughout the call.
    pub unsafe fn enter() -> Self {
        Self(())
    }

    pub fn distributor(&self) -> Option<Distributor> {
        // SAFETY: The XNU global holds a mapped GICD base or null at startup.
        let bank = unsafe { ptr::read_volatile(&raw const gic_distributor) };
        (!bank.is_null()).then_some(Distributor(bank))
    }

    pub fn interface(&self) -> Option<Cpu> {
        // SAFETY: The XNU global holds a mapped GICC base or null at startup.
        let cpu = unsafe { ptr::read_volatile(&raw const gic_interface) };
        (!cpu.is_null()).then_some(Cpu(cpu))
    }

    pub fn controller(&self) -> u64 {
        // SAFETY: gic_controller is XNU's aligned global dispatch pointer.
        unsafe { ptr::read_volatile(&raw const gic_controller) }
    }

    pub fn has_gicv3(&self) -> bool {
        let pfr: u64;
        // SAFETY: ID_AA64PFR0_EL1 is readable from this exception level.
        unsafe { asm!("mrs {}, id_aa64pfr0_el1", out(reg) pfr, options(nostack)) };
        (pfr >> 24) & 15 != 0
    }

    pub fn read_iar(&self) -> u64 {
        let token: u64;
        // SAFETY: The system register path is selected by the PFR0 GIC field.
        unsafe { asm!("mrs {}, S3_0_C12_C8_0", out(reg) token, options(nostack)) };
        token
    }

    pub fn write_eoir(&self, token: u64) {
        // SAFETY: ICC_EOIR0_EL1 receives the full IAR0 token on the GICv3 path.
        unsafe { asm!("msr S3_0_C12_C8_1, {}", "isb", in(reg) token, options(nostack)) }
    }

    pub fn commit() {
        // SAFETY: EL1 barriers complete and order the preceding GIC writes.
        unsafe { asm!("dsb sy", "isb", options(nostack)) }
    }

    pub fn crumb(&self, id: u64, a: u64, b: u64) {
        self.report(0x77770003, id, a, b);
    }

    pub fn report(&self, event: u64, a: u64, b: u64, c: u64) {
        // SAFETY: The EL2 sampler accepts these four registers and preserves
        // everything except x0 across the synchronous HVC.
        unsafe {
            asm!("hvc #0", inout("x0") event => _, in("x1") a, in("x2") b, in("x3") c, options(nostack))
        }
    }

    fn thread(&self) -> usize {
        let thread: usize;
        // SAFETY: XNU installs the live thread pointer in TPIDR_EL1.
        unsafe { asm!("mrs {}, tpidr_el1", out(reg) thread, options(nostack)) };
        thread
    }

    pub fn translated(&self) -> bool {
        // SAFETY: 26B131 and fast_path.S use bit zero at thread + 0x120.
        let flags = unsafe { ptr::read_volatile((self.thread() + 0x120) as *const u64) };
        flags & 1 != 0
    }

    pub fn signal_clock(&self, token: u32) {
        // SAFETY: During an IRQ the thread's CPU data pointer cannot migrate.
        let data = unsafe { ptr::read_volatile((self.thread() + 0x198) as *const usize) };
        if data != 0 {
            // SAFETY: The current CPU owns this 26B131 timer field in the IRQ.
            unsafe { ptr::write_volatile((data + 112) as *mut u32, u32::MAX) };
            // SAFETY: The aligned timing field lives in the same cpu_data.
            if unsafe { ptr::read_volatile((data + 560) as *const u64) } == 0 {
                let mp: u64;
                // SAFETY: MPIDR_EL1 is readable at EL1.
                unsafe { asm!("mrs {}, mpidr_el1", out(reg) mp, options(nostack)) };
                self.crumb(0x6300, mp, token.into());
            }
        }
        // SAFETY: Only the acknowledged virtual timer invokes XNU's IRQ callback.
        unsafe { rtclock_intr() };
    }

    // Cortex-A76 lacks Apple's TSO mode. Keep translated threads on CPU 3,
    // requesting a reschedule before returning to user mode on any other CPU.
    pub fn bind_translated(&self) {
        let thread = self.thread();
        // SAFETY: The current thread's bound processor is at +0x270 in 26B131.
        if unsafe { ptr::read_volatile((thread + 0x270) as *const u64) } != 0 {
            return;
        }
        // SAFETY: CPU 3 is the existing translated-thread target. XNU returns
        // null until it starts, in which case the next trap retries.
        let processor = unsafe { cpu_to_processor(3) };
        if processor == 0 {
            return;
        }
        // SAFETY: XNU just returned this processor for the current system.
        unsafe { thread_bind(processor) };

        let saved: u64;
        // SAFETY: Preserve DAIF and mask IRQs across CPU number and AST update.
        unsafe { asm!("mrs {}, daif", "msr daifset, #2", out(reg) saved, options(nostack)) };
        // SAFETY: The thread stays on this CPU while IRQs are masked.
        if unsafe { ptr::read_volatile((thread + 0x190) as *const u16) } != 3 {
            // SAFETY: A scheduled thread has live cpu_data throughout this region.
            let data = unsafe { ptr::read_volatile((thread + 0x198) as *const usize) };
            let pending = (data + 0x4c) as *mut u32;
            // SAFETY: The local CPU owns pending ASTs. Set PREEMPT | URGENT.
            unsafe { ptr::write_volatile(pending, ptr::read_volatile(pending) | 5) };
        }
        // SAFETY: Restore exactly the mask observed before the update.
        unsafe { asm!("msr daif, {}", in(reg) saved, options(nostack)) };
    }

    pub fn masked<T>(&self, callback: impl FnOnce(&Masked) -> T) -> T {
        let saved: u64;
        // SAFETY: Save DAIF and exclude IRQ/FIQ while using live FP state.
        unsafe { asm!("mrs {}, daif", "msr daifset, #3", out(reg) saved, options(nostack)) };
        let result = callback(&Masked(()));
        // SAFETY: EL1 has no unwinding. Restore the calling mask before return.
        unsafe { asm!("msr daif, {}", in(reg) saved, options(nostack)) };
        result
    }
}

impl Masked {
    /// # Safety
    /// The caller holds IRQ and FIQ masked for the lifetime of this value.
    pub unsafe fn fast_path() -> Self {
        Self(())
    }
}
