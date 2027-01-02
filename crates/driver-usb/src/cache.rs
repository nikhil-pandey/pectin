//! ARM64 cache maintenance from drivers/usb/apple_usb_dma.cpp at 96b915a6.
//! Adapted from Cam396/ProjectMalum (MIT), copyright (c) 2026 cam396.
//! See docs/apple-usb.md and third_party/licenses/cam396.txt.
#![allow(
    unsafe_code,
    reason = "Kernel USB descriptor callbacks and ARM cache instructions"
)]

use crate::dma;
use core::arch::asm;
use core::ffi::c_void;

const INCOHERENT_IO_FLUSH: u32 = 1;
/// # Safety
/// The kernel must own a live mapping of every cache line touched. The caller
/// coordinates ownership with RP1 for the entire clean or clean-and-invalidate.
unsafe fn maintain(address: usize, length: u64, invalidate: bool) {
    let ctr: u64;
    // SAFETY: The driver runs at EL1. Sample DminLine before ordering prior accesses.
    unsafe {
        asm!("mrs {}, ctr_el0", out(reg) ctr, options(nostack, preserves_flags));
        asm!("dsb sy", options(nostack, preserves_flags));
    }
    dma::lines(address, length, ctr, |line| {
        // SAFETY: Each aligned line intersects the caller's mapped range.
        unsafe {
            if invalidate {
                asm!("dc civac, {}", in(reg) line, options(nostack, preserves_flags));
            } else {
                asm!("dc cvac, {}", in(reg) line, options(nostack, preserves_flags));
            }
        }
    });
    // SAFETY: Complete the entire range before translation or ownership changes.
    unsafe { asm!("dsb sy", options(nostack, preserves_flags)) };
}

type Object = *mut c_void;

// SAFETY: The signatures follow kernel/runtime/darwin_abi.hpp and the
// resolved XNU and AppleUSBHostFamily method entries for 26B131.
unsafe extern "C" {
    static kpi_kernel_task: Object;
    fn kpi_ml_static_ptovirt(address: u64) -> usize;
    fn kpi_IODMACommand_OutputHost64(
        target: Object,
        address: u64,
        length: u64,
        segments: Object,
        index: u32,
    ) -> bool;
    fn kpi_IOMemoryDescriptor_getPhysicalAddress(descriptor: Object) -> u64;
    fn kpi_IOBufferMemoryDescriptor_getBytesNoCopy(descriptor: Object) -> Object;
    fn kpi_IOSetProcessorCacheMode(task: Object, address: usize, length: u64, mode: u32) -> u32;
    fn kpi_AppleUSBHostDMABufferMemoryDescriptor_inTaskWithOptions(
        task: Object,
        options: u32,
        capacity: usize,
        alignment: usize,
        address_bits: u32,
        mapper: Object,
    ) -> Object;
    fn kpi_OSObject_release(object: Object);
}

// SAFETY: The caller retains the CPU-owned segment and output array.
// Clean and invalidate each CPU page before exposing its RP1 bus address.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_apple_usb_output_host64(
    target: Object,
    address: u64,
    length: u64,
    segments: Object,
    index: u32,
) -> bool {
    dma::pages(
        address & !pectin_platform_pcie::dma(0),
        length,
        |page, bytes| {
            // SAFETY: This fragment lies within one live kernel page.
            unsafe { maintain(kpi_ml_static_ptovirt(page), bytes, true) }
        },
    );
    // SAFETY: The original XNU method writes to the supplied segment array.
    unsafe {
        kpi_IODMACommand_OutputHost64(
            target,
            pectin_platform_pcie::dma(address),
            length,
            segments,
            index,
        )
    }
}

// SAFETY: The entry assembly dispatches only store and flush operations.
// The live descriptor retains its CPU mappings throughout this operation.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_apple_usb_incoherent_io(
    descriptor: Object,
    operation: u32,
    offset: u64,
    length: u64,
) -> u32 {
    type GetLength = unsafe extern "C" fn(Object) -> u64;
    // SAFETY: The build checks the two virtual slots against the release.
    // Use this descriptor's implementation, including for subdescriptors.
    let total = unsafe {
        let table = descriptor.cast::<*const GetLength>().read();
        table.add(62).read()(descriptor)
    };
    let ok = dma::synchronize(
        total,
        offset,
        length,
        |offset| {
            // SAFETY: The range walk clips the offset to the prepared descriptor.
            unsafe { pectin_kernel_iokit::physical_segment(descriptor, offset) }
        },
        |page, bytes| {
            // SAFETY: XNU retains each physical segment across this transfer.
            unsafe {
                maintain(
                    kpi_ml_static_ptovirt(page),
                    bytes,
                    operation == INCOHERENT_IO_FLUSH,
                )
            }
        },
    );
    if ok { 0 } else { 0xe00002ca }
}

// SAFETY: Apple USB passes a live memory descriptor. Preserve a zero
// physical address as the original failure indication.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_apple_usb_get_physical_address(descriptor: Object) -> u64 {
    // SAFETY: The descriptor is retained through the synchronous call.
    match unsafe { kpi_IOMemoryDescriptor_getPhysicalAddress(descriptor) } {
        0 => 0,
        physical => pectin_platform_pcie::dma(physical),
    }
}

// SAFETY: The task and optional mapper are borrowed through allocation.
// A successful return transfers the original retained descriptor to XNU.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_apple_usb_dma_buffer(
    task: Object,
    options: u32,
    capacity: usize,
    alignment: usize,
    address_bits: u32,
    mapper: Object,
) -> Object {
    // SAFETY: Pass the original method arguments unchanged. Only a new
    // kernel-task buffer has the private, dedicated pages required by ring.
    unsafe {
        let md = kpi_AppleUSBHostDMABufferMemoryDescriptor_inTaskWithOptions(
            task,
            options,
            capacity,
            alignment,
            address_bits,
            mapper,
        );
        if md.is_null() || task != kpi_kernel_task {
            return md;
        }
        let address = kpi_IOBufferMemoryDescriptor_getBytesNoCopy(md) as usize;
        if dma::ring(
            address,
            capacity,
            |bytes| maintain(address, bytes, true),
            |bytes, mode| kpi_IOSetProcessorCacheMode(kpi_kernel_task, address, bytes, mode) == 0,
        ) {
            return md;
        }
        pectin_kernel_iokit::log_words(
            c"[pectin:apple-usb] cannot share DMA buffer with RP1\n",
            &[],
        );
        kpi_OSObject_release(md);
        core::ptr::null_mut()
    }
}
