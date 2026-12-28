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
