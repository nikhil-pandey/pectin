//! Device mappings and register widths from kernel/runtime/vma2_kpi.hpp
//! at 5a21a21e. Failed replacement leaves the old mapping installed.
#![allow(
    unsafe_code,
    reason = "Borrowed device register access and ARM barriers"
)]

#[repr(C)]
#[derive(Default)]
pub struct Mapping {
    base: *mut u8,
    bytes: usize,
}

const _: () = {
    assert!(size_of::<Mapping>() == 16 && align_of::<Mapping>() == 8);
    assert!(
        core::mem::offset_of!(Mapping, base) == 0 && core::mem::offset_of!(Mapping, bytes) == 8
    );
};

impl Mapping {
    /// Unmapped storage for boot-lifetime device banks.
    pub const EMPTY: Self = Self {
        base: core::ptr::null_mut(),
        bytes: 0,
    };

    /// Map the complete 16 KiB pages covering a register window. Never
    /// replace a previous mapping if the page request or callback fails.
    pub fn map(
        &mut self,
        address: u64,
        bytes: usize,
        map_pages: impl FnOnce(u64, u64) -> usize,
    ) -> bool {
        let pages = pectin_kernel_io_pages::IoPages::covering(address, bytes, 16383);
        if pages.length == 0 {
            return false;
        }
        let mapped = map_pages(pages.start, pages.length);
        self.install(mapped, pages.displacement, bytes)
    }

    /// Install the result of ml_io_map for an already checked page plan.
    /// A failed map leaves the previous window intact. Register accesses
    /// still require the caller to validate the region and width.
    pub fn install(&mut self, mapped: usize, displacement: u64, bytes: usize) -> bool {
        if mapped == 0 {
            return false;
        }
        self.base = mapped.wrapping_add(displacement as usize) as *mut u8;
        self.bytes = bytes;
        true
    }

    /// Preserve MmioRegion::valid(), including a previously installed
    /// mapping when a replacement failed.
    pub fn valid(&self) -> bool {
        self.bytes != 0
    }

    /// Base of a retained device window, like MmioRegion::raw(). A DMA
    /// frame uses volatile word copies and one barrier for the whole frame.
    /// The caller must verify the live window and extent before any access.
    pub fn raw(&self) -> *mut u8 {
        self.base
    }

    unsafe fn load<T: Copy>(&self, offset: usize) -> T {
        // SAFETY: The caller selects a naturally aligned, readable register
        // within the live device mapping with the specified integer width.
        let value = unsafe { self.base.wrapping_add(offset).cast::<T>().read_volatile() };
        #[cfg(target_arch = "aarch64")]
        // SAFETY: Match the native post-load device barrier. Keep memory
        // effects visible to the compiler on both sides of the instruction.
        unsafe {
            core::arch::asm!("dmb ld", options(nostack, preserves_flags))
        };
        value
    }

    unsafe fn store<T>(&self, offset: usize, value: T) {
        // SAFETY: The caller establishes the register's access contract and
        // width. Order prior stores and complete this store before
        // continuing, exactly as in the native device interface.
        unsafe {
            #[cfg(target_arch = "aarch64")]
            core::arch::asm!("dmb st", options(nostack, preserves_flags));
            self.base
                .wrapping_add(offset)
                .cast::<T>()
                .write_volatile(value);
            #[cfg(target_arch = "aarch64")]
            core::arch::asm!("dsb sy", options(nostack, preserves_flags));
        }
    }

    /// # Safety
    /// Keep the mapping live and supply a readable aligned 16-bit register.
    pub unsafe fn read16(&self, offset: usize) -> u16 {
        // SAFETY: The caller establishes the load contract for u16.
        unsafe { self.load(offset) }
    }

    /// # Safety
    /// Keep the mapping live and supply a readable aligned 32-bit register.
    pub unsafe fn read32(&self, offset: usize) -> u32 {
        // SAFETY: The caller establishes the load contract for u32.
        unsafe { self.load(offset) }
    }

    /// # Safety
    /// Hold exclusive access to this aligned, writable 16-bit register.
    pub unsafe fn write16(&self, offset: usize, value: u16) {
        // SAFETY: The caller establishes the store contract for u16.
        unsafe { self.store(offset, value) }
    }

    /// # Safety
    /// Hold exclusive access to this aligned, writable 32-bit register.
    pub unsafe fn write32(&self, offset: usize, value: u32) {
        // SAFETY: The caller establishes the store contract for u32.
        unsafe { self.store(offset, value) }
    }

    /// Write a hardware register also used by an IRQ or by a separate
    /// display client. The barriers order this access without serializing
    /// a read-modify-write or a multi-register transaction.
    ///
    /// # Safety
    /// Keep the mapping live. Supply a writable, naturally aligned 32-bit
    /// device register outside all Rust allocations. Its accesses must not
    /// trap or change Rust memory. The driver owns the register protocol.
    pub unsafe fn write_shared_device32(&self, offset: usize, value: u32) {
        // SAFETY: The caller establishes the MMIO-only contract above.
        unsafe { self.store(offset, value) }
    }
}

/// Poll first, including the read at the deadline. The clock is the
/// wrapping XNU absolute time converted to microseconds by now_usec.
#[cfg(feature = "native")]
pub(super) fn wait_until(
    budget: u64,
    interval: u32,
    now: impl Fn() -> u64,
    mut ready: impl FnMut() -> bool,
    mut delay: impl FnMut(u32),
) -> bool {
    let began = now();
    while !ready() {
        if now().wrapping_sub(began) >= budget {
            return false;
        }
        delay(interval);
    }
    true
}

#[cfg(test)]
mod tests;
