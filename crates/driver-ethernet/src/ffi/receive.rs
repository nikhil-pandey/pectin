//! Synchronous GEM receive operations under the native driver's RX lock.

use crate::ring::{self, Batch, Delivery, Receive};
use core::ffi::c_void;
use core::mem::offset_of;

type Context = *mut c_void;

#[repr(C)]
struct Receiver {
    context: Context,
    acquire: unsafe extern "C" fn(Context),
    low: unsafe extern "C" fn(Context, u32) -> u32,
    status: unsafe extern "C" fn(Context, u32) -> u32,
    replace: unsafe extern "C" fn(Context, u32, Delivery) -> u64,
    recycle: unsafe extern "C" fn(Context, u32, bool) -> u64,
    write: unsafe extern "C" fn(Context, u32, Receive),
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
    assert!(size_of::<Receiver>() == 64 && align_of::<Receiver>() == 8);
    assert!(offset_of!(Receiver, context) == 0 && offset_of!(Receiver, acquire) == 8);
    assert!(offset_of!(Receiver, low) == 16 && offset_of!(Receiver, status) == 24);
    assert!(offset_of!(Receiver, replace) == 32 && offset_of!(Receiver, recycle) == 40);
    assert!(offset_of!(Receiver, write) == 48 && offset_of!(Receiver, append) == 56);
};

impl ring::Receiver for Receiver {
    fn acquire(&self) {
        // SAFETY: The driver and its barrier callback stay live until return.
        unsafe { (self.acquire)(self.context) }
    }

    fn low(&self, slot: u32) -> u32 {
        // SAFETY: The native owner reads this masked slot with a volatile load.
        unsafe { (self.low)(self.context, slot) }
    }

    fn status(&self, slot: u32) -> u32 {
        // SAFETY: The driver acquired this slot after observing RX_USED.
        unsafe { (self.status)(self.context, slot) }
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
        // SAFETY: Native code still owns the consumed slot and both fences.
        unsafe { (self.write)(self.context, slot, words) }
    }

    fn append(&self) {
        // SAFETY: Exactly one mbuf was detached and the slot has been rearmed.
        unsafe { (self.append)(self.context) }
    }
}

/// # Safety
/// Lend an exclusive cursor into a live power-of-two ring under the receive
/// lock. Supply the ring size minus one and usable buffer capacity after the
/// receive offset. Keep all mbufs live until recycled or detached. Callbacks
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
