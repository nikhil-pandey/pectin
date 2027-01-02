//! Submission slot rotation, queue waits and the existing GPU reset policy.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

pub(crate) const SLOTS: i32 = 24;

#[repr(C)]
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Slots {
    pub(crate) current: i32,
    next: i32,
    pub(crate) last: i32,
    pub(crate) parked: i32,
}

impl Slots {
    // Preserve last and parked when the offline backend is installed again.
    pub(crate) fn initialize(&mut self) {
        self.current = 0;
        self.next = 1;
    }

    fn advance(&mut self) {
        self.current = self.next;
        self.next = (self.next + 1) % SLOTS;
        if self.next == self.parked {
            self.next = (self.next + 1) % SLOTS;
        }
    }

    pub fn park(mut self) -> Self {
        self.parked = self.current;
        self.advance();
        self
    }

    pub fn submitted(mut self) -> Self {
        self.last = self.current;
        self.advance();
        self
    }

    pub fn restore(mut self) -> Self {
        self.next = self.current;
        self.current = self.parked;
        self.parked = -1;
        self
    }
}

// Consult the pending bit at each visit. A wait can fail and change native
// state, so never take a snapshot of the whole queue or stop early.
pub fn visit(start: i32, mut slot: impl FnMut(i32)) {
    for i in 0..SLOTS {
        slot((start + i) % SLOTS);
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Default))]
pub struct Recovery {
    pub(crate) last_failure: u64,
    pub(crate) next_pause: u64,
    pub(crate) delay: u64,
    failures: u32,
}

impl Recovery {
    pub fn failed(mut self, now: u64) -> Self {
        const SECOND: u64 = 1_000_000_000;
        if now.wrapping_sub(self.last_failure) > 10 * SECOND {
            self.failures = 0;
            self.next_pause = SECOND;
        }
        self.last_failure = now;
        self.delay = 0;
        self.failures += 1;
        if self.failures >= 4 {
            // The first failed job after resuming starts another pause.
            self.failures = 3;
            self.delay = self.next_pause;
            self.next_pause = (self.next_pause * 2).min(60 * SECOND);
        }
        self
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Slots>() == 16 && align_of::<Slots>() == 4);
    assert!(offset_of!(Slots, current) == 0 && offset_of!(Slots, next) == 4);
    assert!(offset_of!(Slots, last) == 8 && offset_of!(Slots, parked) == 12);
    assert!(size_of::<Recovery>() == 32 && align_of::<Recovery>() == 8);
    assert!(offset_of!(Recovery, last_failure) == 0 && offset_of!(Recovery, next_pause) == 8);
    assert!(offset_of!(Recovery, delay) == 16 && offset_of!(Recovery, failures) == 24);
};

#[repr(C)]
pub struct Closing {
    pub(crate) draws: u32,
    pub(crate) clear: bool,
    pub(crate) held: bool,
    pub(crate) forcing: bool,
    pub(crate) target: bool,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Closing>() == 8 && align_of::<Closing>() == 4);
    assert!(offset_of!(Closing, draws) == 0 && offset_of!(Closing, clear) == 4);
    assert!(offset_of!(Closing, held) == 5 && offset_of!(Closing, forcing) == 6);
    assert!(offset_of!(Closing, target) == 7);
};

impl Closing {
    pub fn can_hold(self) -> bool {
        self.draws == 0 && self.clear && !self.held && !self.forcing && self.target
    }

    pub fn empty(self) -> bool {
        self.draws == 0 && !self.clear
    }
}

// Encoding consumes the native job even on overflow. Keep its command list
// on the caller's stack until submission and receipt publication finish.
pub fn dispatch<Encoded, Route: Copy>(
    encode: impl FnOnce() -> Option<Encoded>,
    destroy: impl FnOnce(),
    wait_dependencies: impl FnOnce(&Encoded) -> Option<Route>,
    submit: impl FnOnce(&Encoded, Route) -> (u64, bool),
    publish: impl FnOnce(&Encoded, Route, u64, bool),
    fail: impl FnOnce(Option<Route>),
) {
    let encoded = encode();
    destroy();
    let Some(encoded) = encoded else {
        fail(None);
        return;
    };
    // A failed wait can return the parts to their owners. Their buffers
    // are no longer available even if the GPU has already recovered.
    let Some(route) = wait_dependencies(&encoded) else {
        return;
    };
    let (receipt, post) = submit(&encoded, route);
    if receipt == 0 {
        fail(Some(route));
    } else {
        publish(&encoded, route, receipt, post);
    }
}
