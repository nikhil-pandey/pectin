//! RP1 edge counts and collection under the bank lock.
#![forbid(unsafe_code)]

use crate::pins::{Pin, Registers};

// RP1Edge in drivers/gpio/RP1IO.h.
const FALLING: u32 = 1;
const RISING: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Events {
    pub rising: u32,
    pub falling: u32,
}

#[repr(C)]
pub struct Collection {
    pub edges: u32,
    pub ready: bool,
}

impl Events {
    /// Clear the sampled pin before updating counters. Only a nonempty
    /// sample wakes waiters, even when a counter has already saturated.
    pub fn capture(&mut self, io: &mut impl Registers, pin: Pin) -> bool {
        let edges = pin.edges(io);
        pin.clear(io);
        if edges & RISING != 0 {
            self.rising = self.rising.saturating_add(1);
        }
        if edges & FALLING != 0 {
            self.falling = self.falling.saturating_add(1);
        }
        edges != 0
    }

    /// Immediate reads and expired waits consume even an empty record.
    pub fn collect(self, wait: bool) -> Collection {
        let mut edges = 0;
        if self.rising != 0 {
            edges |= RISING;
        }
        if self.falling != 0 {
            edges |= FALLING;
        }
        Collection {
            edges,
            ready: !wait || edges != 0,
        }
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Events>() == 8 && align_of::<Events>() == 4);
    assert!(offset_of!(Events, rising) == 0 && offset_of!(Events, falling) == 4);
    assert!(size_of::<Collection>() == 8 && align_of::<Collection>() == 4);
    assert!(offset_of!(Collection, edges) == 0 && offset_of!(Collection, ready) == 4);
};
