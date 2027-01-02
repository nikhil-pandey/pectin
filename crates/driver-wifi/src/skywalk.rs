//! TX cursors and access category selection from drivers/wifi/wifi_native_skywalk.hpp.
#![forbid(unsafe_code)]

pub const SLOTS: u32 = 128;
pub const CATEGORIES: usize = 4;

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Cursor {
    pub head: u32,
    pub tail: u32,
}

impl Cursor {
    pub fn push(&mut self) -> Option<u32> {
        let slot = self.tail;
        let next = slot.wrapping_add(1) % SLOTS;
        // Keep one slot free so matching cursors always mean empty.
        if next == self.head || slot >= SLOTS {
            return None;
        }
        self.tail = next;
        Some(slot)
    }

    pub fn front(self) -> Option<u32> {
        (self.head != self.tail && self.head < SLOTS).then_some(self.head)
    }

    pub fn pop(&mut self) -> Option<u32> {
        let slot = self.front()?;
        self.head = (slot + 1) % SLOTS;
        Some(slot)
    }
}

/// Waiting scans in queue order. Transmit requests prefer voice, video,
/// best effort and background. Skip only fronts rejected on this pass.
pub fn select(cursors: &[Cursor; CATEGORIES], transmit: bool, skipped: u32) -> Option<usize> {
    let order = if transmit { [3, 2, 0, 1] } else { [0, 1, 2, 3] };
    order.into_iter().find(|&index| {
        skipped & (1 << index) == 0
            && cursors
                .get(index)
                .is_some_and(|ring| ring.front().is_some())
    })
}

// Native storage from drivers/wifi/wifi_native_skywalk.hpp at 284415f8.
// The packet handles are opaque here. The producer and consumer call
// these methods only with the station's endpoint lock held.
#[cfg(target_os = "none")]
pub(crate) mod queues {
    use super::{CATEGORIES, Cursor, SLOTS, select};
    use core::ffi::c_void;
    use core::mem::offset_of;
    use core::ptr::null_mut;

    type Packet = *mut c_void;

    #[repr(C)]
    pub(crate) struct Ring {
        packets: [Packet; SLOTS as usize],
        cursor: Cursor,
    }

    #[repr(C)]
    pub(crate) struct Rings {
        categories: [Ring; CATEGORIES],
    }

    const _: () = {
        assert!(size_of::<Cursor>() == 8 && align_of::<Cursor>() == 4);
        assert!(offset_of!(Cursor, head) == 0 && offset_of!(Cursor, tail) == 4);
        assert!(size_of::<Ring>() == 1032 && align_of::<Ring>() == 8);
        assert!(offset_of!(Ring, packets) == 0 && offset_of!(Ring, cursor) == 1024);
        assert!(size_of::<Rings>() == 4128 && align_of::<Rings>() == 8);
        assert!(offset_of!(Rings, categories) == 0);
    };

    impl Ring {
        pub(crate) fn submit(&mut self, packets: &[Packet]) -> u32 {
            let mut accepted = 0;
            for &packet in packets {
                let Some(index) = self.cursor.push() else {
                    break;
                };
                if let Some(slot) = self.packets.get_mut(index as usize) {
                    *slot = packet;
                    accepted += 1;
                }
            }
            accepted
        }
    }

    impl Rings {
        pub(crate) fn next(
            &self,
            transmit: bool,
            blocked: impl Fn(u8) -> bool,
        ) -> Option<(usize, Packet)> {
            // Fill the four slots in place. Moving an intermediate array
            // can call the freestanding memcpy that clobbers XNU's x18.
            let mut cursors = [Cursor::default(); CATEGORIES];
            for (cursor, ring) in cursors.iter_mut().zip(&self.categories) {
                *cursor = ring.cursor;
            }
            let mut skipped = 0;
            while let Some(index) = select(&cursors, transmit, skipped) {
                let ring = self.categories.get(index)?;
                let packet = *ring.packets.get(ring.cursor.head as usize)?;
                if !packet.is_null() && !blocked(index as u8) {
                    return Some((index, packet));
                }
                skipped |= 1 << index;
            }
            None
        }

        pub(crate) fn waiting(&self) -> bool {
            self.next(false, |_| false).is_some()
        }

        pub(crate) fn pop(&mut self, category: usize) {
            if let Some(ring) = self.categories.get_mut(category)
                && let Some(index) = ring.cursor.pop()
                && let Some(slot) = ring.packets.get_mut(index as usize)
            {
                *slot = null_mut();
            }
        }
    }
}
