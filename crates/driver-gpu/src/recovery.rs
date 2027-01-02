//! System management stays accessible during reset. The core and hub do not.
#![forbid(unsafe_code)]

use core::sync::atomic::{AtomicBool, Ordering};

// Mapping writers publish under the buffer lock. Only the hardware queue
// consumes the notification, immediately before submission or at a tile stall.
#[repr(transparent)]
#[derive(Default)]
pub struct MappingChanges(AtomicBool);

impl MappingChanges {
    pub fn publish(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn idle(&self) -> bool {
        !self.0.load(Ordering::Acquire)
    }

    pub fn synchronize(&self, force: bool, flush: impl FnOnce() -> bool) -> bool {
        // Claim before flushing so a concurrent publication remains pending.
        if !self.0.swap(false, Ordering::AcqRel) && !force {
            return true;
        }
        if flush() {
            return true;
        }
        self.publish();
        false
    }
}

pub fn transition(
    offset: u32,
    mut write: impl FnMut(u32, u32),
    mut read: impl FnMut(u32) -> u32,
    mut delay: impl FnMut(u32),
) -> bool {
    let power = offset == 0x400;
    write(offset, if power { 1 << 29 } else { 4 });
    for _ in 0..100_000 {
        let phase = read(offset) & 15;
        let busy = if power {
            phase != 0
        } else {
            matches!(phase, 0xa | 0xb)
        };
        if !busy {
            return true;
        }
        delay(1);
    }
    false
}

pub fn finish_writes(mut command: impl FnMut(u32, u32) -> bool) -> bool {
    command(1 << 8, 1 << 8) && command(1 | (2 << 1), 1)
}

pub fn retry_due(now: u64, last_attempt: u64) -> bool {
    now.wrapping_sub(last_attempt) >= 1_000_000
}

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
pub enum State {
    Free,
    InUse,
    Quarantined,
}

#[repr(C)]
pub struct Reserve {
    pub state: State,
    pub address: u32,
    pub bytes: u32,
}

#[repr(C)]
pub struct Overflow {
    pub handles: [u32; 4],
    pub count: u32,
    pub borrowed: bool,
}

impl Overflow {
    pub fn borrow(&mut self, pool: &mut Reserve) -> bool {
        if pool.state != State::Free || pool.address == 0 || pool.bytes == 0 || self.borrowed {
            return false;
        }
        pool.state = State::InUse;
        self.borrowed = true;
        true
    }

    // Always consume the ticket. On unconfirmed reset the driver retains
    // the handles and the shared reserve must not be lent out again.
    pub fn retire(&mut self, pool: &mut Reserve, idle: bool) -> u32 {
        if self.borrowed {
            pool.state = if idle {
                State::Free
            } else {
                State::Quarantined
            };
            self.borrowed = false;
        }
        core::mem::take(&mut self.count)
    }
}
