//! GEM 64-bit address mode, without timestamp words. The CPU and GEM share
//! the native mapping, so never borrow the descriptor array as a Rust slice.
//! Word order follows native/ethernet_policy.hpp at 181c0545.

use crate::ring::{Receive, Transmit};
use core::cell::Cell;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{offset_of, take};
use core::ptr::NonNull;

#[cfg(test)]
mod tests;

#[repr(C, align(16))]
#[cfg_attr(test, derive(Clone, Copy, Default))]
struct Descriptor {
    low: u32,
    status: u32,
    high: u32,
    reserved: u32,
}

#[repr(C)]
pub(super) struct DmaRing {
    entries: *mut Descriptor,
    pub store: extern "C" fn(),
}

// The packet record is ordinary driver memory protected by the TX lock.
#[repr(C)]
#[derive(Default)]
pub(super) struct TxMeta {
    packet: Option<NonNull<c_void>>,
    descriptors: u16,
    bytes: u16,
    linear: bool,
}

impl TxMeta {
    pub fn detach(&mut self) -> (Option<NonNull<c_void>>, u32, bool) {
        let record = take(self);
        (record.packet, u32::from(record.descriptors), record.linear)
    }
}

const _: () = {
    assert!(size_of::<Descriptor>() == 16 && align_of::<Descriptor>() == 16);
    assert!(offset_of!(Descriptor, low) == 0 && offset_of!(Descriptor, status) == 4);
    assert!(offset_of!(Descriptor, high) == 8 && offset_of!(Descriptor, reserved) == 12);
    assert!(size_of::<DmaRing>() == 16 && align_of::<DmaRing>() == 8);
    assert!(offset_of!(DmaRing, entries) == 0 && offset_of!(DmaRing, store) == 8);
    assert!(size_of::<TxMeta>() == 16 && align_of::<TxMeta>() == 8);
    assert!(offset_of!(TxMeta, packet) == 0 && offset_of!(TxMeta, descriptors) == 8);
    assert!(offset_of!(TxMeta, bytes) == 10 && offset_of!(TxMeta, linear) == 12);
};

pub(super) struct Slot<'a> {
    entry: *mut Descriptor,
    lifetime: PhantomData<&'a Cell<Descriptor>>,
}

impl DmaRing {
    /// # Safety
    /// The driver must retain a mapped, initialized and 16-byte aligned
    /// descriptor at this index for the loan. Serialize CPU access and
    /// acquire ownership from GEM before writing the slot.
    pub unsafe fn slot(&self, index: u32) -> Slot<'_> {
        Slot {
            // SAFETY: The caller supplies a slot in the live native array.
            entry: unsafe { self.entries.add(index as usize) },
            lifetime: PhantomData,
        }
    }
}

impl<'a> Slot<'a> {
    #[cfg(test)]
    fn from_cell(entry: &'a Cell<Descriptor>) -> Self {
        Self {
            entry: entry.as_ptr(),
            lifetime: PhantomData,
        }
    }

    pub fn low(&self) -> u32 {
        // SAFETY: The live slot has a 32-bit aligned RX ownership word.
        unsafe { (&raw const (*self.entry).low).read_volatile() }
    }

    pub fn status(&self) -> u32 {
        // SAFETY: The caller holds the ring lock across this volatile load.
        unsafe { (&raw const (*self.entry).status).read_volatile() }
    }

    pub fn reset(&self, status: u32) {
        // SAFETY: Completion returned this slot to the CPU before the reset.
        unsafe { (&raw mut (*self.entry).status).write_volatile(status) }
    }

    pub fn receive(&self, words: Receive, mut store: impl FnMut()) {
        // SAFETY: The slot is inactive during setup or has returned RX_USED.
        // Keep each aligned word a separate volatile store.
        unsafe {
            (&raw mut (*self.entry).status).write_volatile(0);
            (&raw mut (*self.entry).high).write_volatile(words.high);
            (&raw mut (*self.entry).reserved).write_volatile(0);
        }
        store();
        // SAFETY: The first barrier publishes the three words above. The
        // low word gives the slot to GEM. Do not touch it again afterwards.
        unsafe { (&raw mut (*self.entry).low).write_volatile(words.low) }
        store();
    }

    pub fn transmit(&self, words: Transmit, first: bool, store: impl FnOnce()) {
        // SAFETY: Admission reserved this slot. The head remains CPU-owned
        // while publishing all fragments in reverse order.
        unsafe {
            (&raw mut (*self.entry).low).write_volatile(words.low);
            (&raw mut (*self.entry).high).write_volatile(words.high);
            (&raw mut (*self.entry).reserved).write_volatile(0);
        }
        if first {
            store();
        }
        // SAFETY: The head status hands the complete fenced packet to GEM.
        unsafe { (&raw mut (*self.entry).status).write_volatile(words.status) }
    }
}
