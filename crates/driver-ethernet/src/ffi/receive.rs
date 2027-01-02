//! Synchronous GEM receive operations under the native driver's RX lock.

use super::descriptor::DmaRing;
use crate::ring::{self, Batch, Delivery, Receive};
use core::ffi::c_void;
use core::mem::offset_of;

type Context = *mut c_void;

#[repr(C)]
struct Receiver {
    context: Context,
    acquire: unsafe extern "C" fn(Context),
    ring: DmaRing,
    replace: unsafe extern "C" fn(Context, u32, Delivery) -> u64,
    recycle: unsafe extern "C" fn(Context, u32, bool) -> u64,
    append: unsafe extern "C" fn(Context),
}

const _: () = {
    assert!(size_of::<Delivery>() == 16 && align_of::<Delivery>() == 4);
    assert!(offset_of!(Delivery, bytes) == 0 && offset_of!(Delivery, payload) == 4);
    assert!(offset_of!(Delivery, checked) == 8);
    assert!(size_of::<Batch>() == 20 && align_of::<Batch>() == 4);
    assert!(offset_of!(Batch, taken) == 0 && offset_of!(Batch, packets) == 4);
    assert!(offset_of!(Batch, bytes) == 8 && offset_of!(Batch, errors) == 12);
    assert!(offset_of!(Batch, dropped) == 16);
    assert!(size_of::<Receiver>() == 56 && align_of::<Receiver>() == 8);
    assert!(offset_of!(Receiver, context) == 0 && offset_of!(Receiver, acquire) == 8);
    assert!(offset_of!(Receiver, ring) == 16);
    assert!(offset_of!(Receiver, replace) == 32 && offset_of!(Receiver, recycle) == 40);
    assert!(offset_of!(Receiver, append) == 48);
};

impl ring::Receiver for Receiver {
    fn acquire(&self) {
        // SAFETY: The driver and its barrier callback stay live until return.
        unsafe { (self.acquire)(self.context) }
    }

    fn low(&self, slot: u32) -> u32 {
        // SAFETY: The RX lock protects the masked cursor into the live ring.
        unsafe { self.ring.slot(slot) }.low()
    }

    fn status(&self, slot: u32) -> u32 {
        // SAFETY: The driver acquired this slot after observing RX_USED.
        unsafe { self.ring.slot(slot) }.status()
    }

    fn replace(&self, slot: u32, delivery: Delivery) -> u64 {
        // SAFETY: The frame fits the buffer. The callback detaches its mbuf
        // only after it has acquired a replacement with a nonzero address.
        unsafe { (self.replace)(self.context, slot, delivery) }
    }

    fn recycle(&self, slot: u32, dropped: bool) -> u64 {
        // SAFETY: This slot still retains its original mbuf.
        unsafe { (self.recycle)(self.context, slot, dropped) }
    }

    fn write(&self, slot: u32, words: Receive) {
        // SAFETY: The returned, masked RX slot still belongs to the CPU.
        let entry = unsafe { self.ring.slot(slot) };
        entry.receive(words, || (self.ring.store)());
    }

    fn append(&self) {
        // SAFETY: Exactly one mbuf was detached and the slot has been rearmed.
        unsafe { (self.append)(self.context) }
    }
}

/// # Safety
/// Lend an exclusive cursor into a live power-of-two ring under the receive
/// lock. Supply the ring size minus one and usable buffer capacity after the
/// receive offset. The mapped descriptors are initialized and 16-byte
/// aligned. Fence each ownership transition with the native load and store
/// barriers. Keep all mbufs live until recycled or detached. Callbacks
/// run synchronously and cannot reenter or access the borrowed cursor.
// SAFETY: The adapter owns the DMA mapping and XNU objects for the whole call.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_drain(
    receiver: &Receiver,
    cursor: &mut u32,
    mask: u32,
    budget: u32,
    capacity: u32,
) -> Batch {
    ring::drain(receiver, cursor, mask, budget, capacity)
}
