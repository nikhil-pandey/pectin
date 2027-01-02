//! Synchronous IOKit mapping, volatile descriptor stores and GEM startup writes.

use super::descriptor::DmaRing;
use crate::ring::{Receive, queues};
use core::ffi::c_void;
use core::mem::offset_of;

type Context = *mut c_void;

#[repr(C)]
struct Pages {
    context: Context,
    allocate: unsafe extern "C" fn(Context, u32, bool) -> bool,
    prepare: unsafe extern "C" fn(Context, u32, bool) -> bool,
}

#[repr(C)]
struct Rings {
    context: Context,
    park: unsafe extern "C" fn(Context, u32, u32),
    reset_tx: unsafe extern "C" fn(Context, u32, u32),
    finish_tx: unsafe extern "C" fn(Context),
    allocate_rx: unsafe extern "C" fn(Context, u32) -> u64,
    rx: DmaRing,
}

#[repr(C)]
struct Registers {
    context: Context,
    configure: unsafe extern "C" fn(Context, u32, u32),
    write: unsafe extern "C" fn(Context, u32, u32),
}

const _: () = {
    assert!(size_of::<Pages>() == 24 && align_of::<Pages>() == 8);
    assert!(offset_of!(Pages, context) == 0 && offset_of!(Pages, allocate) == 8);
    assert!(offset_of!(Pages, prepare) == 16);
    assert!(size_of::<Rings>() == 56 && align_of::<Rings>() == 8);
    assert!(offset_of!(Rings, context) == 0 && offset_of!(Rings, park) == 8);
    assert!(offset_of!(Rings, reset_tx) == 16 && offset_of!(Rings, finish_tx) == 24);
    assert!(offset_of!(Rings, allocate_rx) == 32 && offset_of!(Rings, rx) == 40);
    assert!(size_of::<Registers>() == 24 && align_of::<Registers>() == 8);
    assert!(offset_of!(Registers, context) == 0 && offset_of!(Registers, configure) == 8);
    assert!(offset_of!(Registers, write) == 16);
};

impl queues::Pages for Pages {
    fn allocate(&self, index: u32, uncached: bool) -> bool {
        // SAFETY: The checked page count covers all four native owner slots.
        unsafe { (self.allocate)(self.context, index, uncached) }
    }

    fn prepare(&self, index: u32, uncached: bool) -> bool {
        // SAFETY: All four pages are live before any preparation starts.
        unsafe { (self.prepare)(self.context, index, uncached) }
    }
}

impl queues::Rings for Rings {
    fn park(&self, rx_low: u32, tx_status: u32) {
        // SAFETY: The native owner has mapped both parked descriptors.
        unsafe { (self.park)(self.context, rx_low, tx_status) }
    }

    fn reset_tx(&self, slot: u32, status: u32) {
        // SAFETY: The slot belongs to the idle TX ring and its metadata.
        unsafe { (self.reset_tx)(self.context, slot, status) }
    }

    fn finish_tx(&self) {
        // SAFETY: The native owner fences its completed stores before RX setup.
        unsafe { (self.finish_tx)(self.context) }
    }

    fn allocate_rx(&self, slot: u32) -> u64 {
        // SAFETY: This slot is in range and has no receive mbuf yet.
        unsafe { (self.allocate_rx)(self.context, slot) }
    }

    fn arm_rx(&self, slot: u32, words: Receive) {
        // SAFETY: This initialized slot is in the inactive RX ring.
        // Its mbuf was mapped immediately before publication.
        let entry = unsafe { self.rx.slot(slot) };
        entry.receive(words, || (self.rx.store)());
    }
}

impl queues::Registers for Registers {
    fn configure(&self, pipeline: u32, dma: u32) {
        // SAFETY: The native owner keeps both configuration registers mapped.
        unsafe { (self.configure)(self.context, pipeline, dma) }
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: Only fixed queue bases and offsets in the seven-port bank
        // are used. No hardware value is interpreted as a CPU address.
        unsafe { (self.write)(self.context, offset, value) }
    }
}

/// # Safety
/// Lend storage for all four owner, mapping and physical address entries.
/// Retain every allocation, including those made before an error.
// SAFETY: The native caller supplies a synchronous table and owns all pointers.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_allocate(pages: &Pages) -> bool {
    queues::allocate_pages(pages)
}

/// # Safety
/// Supply the sizes minus one of the live, inactive RX and TX rings and
/// matching metadata arrays. The RX page holds 16-byte aligned, zeroed
/// descriptors. Retain the parked slots and all allocated mbufs. The store
/// callback must fence each publication before the next operation.
// SAFETY: Initialization runs before enabling DMA or publishing the interface.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_initialize(rings: &Rings, rx_mask: u32, tx_mask: u32) -> bool {
    queues::initialize(rings, rx_mask, tx_mask)
}

/// # Safety
/// Supply a live GEM register window and initialized DMA rings. Keep the
/// mappings and their native owners alive until the hardware is stopped.
// SAFETY: The adapter retains the mapped device and all native DMA addresses.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_program(
    registers: &Registers,
    rx: u64,
    tx: u64,
    parked: u64,
    dcfg6: u32,
    buffer_bytes: u32,
) -> u32 {
    queues::program(registers, rx, tx, parked, dcfg6, buffer_bytes)
}
