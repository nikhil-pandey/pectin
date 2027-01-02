//! The native port lends the entire allocation but only the occupied slots
//! contain initialized bytes. The port lock protects all three cursors.

use core::mem::{MaybeUninit, offset_of};

pub const RX: usize = 16_384;
pub const TX: usize = 8_192;

// Production views come from the native entry points. Keep the fields
// private so no caller can move a cursor over uninitialized storage.
#[repr(C)]
pub struct Ring<'a, const N: usize> {
    bytes: &'a mut [MaybeUninit<u8>; N],
    head: &'a mut u32,
    tail: &'a mut u32,
    count: &'a mut u32,
}

const _: () = {
    type Queue = Ring<'static, RX>;
    assert!(size_of::<Queue>() == 32 && align_of::<Queue>() == 8);
    assert!(size_of::<Ring<TX>>() == 32 && align_of::<Ring<TX>>() == 8);
    assert!(offset_of!(Queue, bytes) == 0 && offset_of!(Queue, head) == 8);
    assert!(offset_of!(Queue, tail) == 16 && offset_of!(Queue, count) == 24);
};

impl<'a, const N: usize> Ring<'a, N> {
    /// # Safety
    /// The owner holds the port lock and supplies valid circular cursors.
    /// Every occupied slot must be initialized before the loan starts.
    #[allow(
        unsafe_code,
        reason = "borrow the occupied slots of the live UART ring"
    )]
    pub(super) unsafe fn locked(
        bytes: &'a mut [MaybeUninit<u8>; N],
        head: &'a mut u32,
        tail: &'a mut u32,
        count: &'a mut u32,
    ) -> Self {
        Self {
            bytes,
            head,
            tail,
            count,
        }
    }
}

impl<const N: usize> Ring<'_, N> {
    pub fn count(&self) -> u32 {
        *self.count
    }

    pub fn room(&self) -> u32 {
        (N as u32).wrapping_sub(self.count())
    }

    pub fn push(&mut self, byte: u8) -> bool {
        if self.count() >= N as u32 {
            return false;
        }
        self.bytes[*self.tail as usize % N].write(byte);
        *self.tail = self.tail.wrapping_add(1) % N as u32;
        *self.count += 1;
        true
    }

    #[allow(
        unsafe_code,
        reason = "Only the occupied range of IOMallocData is initialized"
    )]
    pub fn peek(&self, index: u32) -> Option<u8> {
        if index >= self.count() {
            return None;
        }
        let slot = self.head.wrapping_add(index) as usize % N;
        // SAFETY: At entry the driver lends a valid occupied range. Push
        // writes before extending that range. Pop, discard and truncation
        // can only shrink it, and the native owner cannot run concurrently.
        Some(unsafe { self.bytes[slot].assume_init() })
    }

    pub fn pop(&mut self) -> Option<u8> {
        let byte = self.peek(0)?;
        *self.head = self.head.wrapping_add(1) % N as u32;
        *self.count -= 1;
        Some(byte)
    }

    pub fn clear(&mut self) {
        *self.head = 0;
        *self.tail = 0;
        *self.count = 0;
    }

    pub fn truncate(&mut self, count: u32) {
        *self.count = self.count().min(count);
        *self.tail = self.head.wrapping_add(*self.count) % N as u32;
    }
}

#[cfg(test)]
impl<'a, const N: usize> Ring<'a, N> {
    // Start empty so no initialized byte is required from the test's backing array.
    pub fn empty(bytes: &'a mut [MaybeUninit<u8>; N], cursors: &'a mut [u32; 3]) -> Self {
        *cursors = [0; 3];
        let [head, tail, count] = cursors;
        Self {
            bytes,
            head,
            tail,
            count,
        }
    }
}
