//! Submission slot rotation, queue waits and the existing GPU reset policy.
#![forbid(unsafe_code)]

const SLOTS: i32 = 24;

#[repr(C)]
pub struct Slots {
    current: i32,
    next: i32,
    last: i32,
    parked: i32,
}

impl Slots {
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
pub struct Recovery {
    last_failure: u64,
    next_pause: u64,
    delay: u64,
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
