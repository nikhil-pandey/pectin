//! RP1 edge counts and collection under the native bank lock.
#![forbid(unsafe_code)]

// RP1Edge in drivers/gpio/RP1IO.h.
const FALLING: u32 = 1;
const RISING: u32 = 2;

#[repr(C)]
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
    pub fn record(mut self, edges: u32) -> Self {
        if edges & RISING != 0 {
            self.rising = self.rising.saturating_add(1);
        }
        if edges & FALLING != 0 {
            self.falling = self.falling.saturating_add(1);
        }
        self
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
