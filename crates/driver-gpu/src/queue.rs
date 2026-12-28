//! The queue lock serializes retirement. Store only exceptions, so successful
//! frames never evict a failure or cancellation.
pub const MAX_BUFFERS: u32 = 64;

pub fn room(queued: u32, clients: u32, desktop: bool) -> bool {
    if desktop {
        queued.wrapping_sub(clients) < 256
    } else {
        clients < 64
    }
}

pub fn disjoint(a: &[u32], b: &[u32]) -> bool {
    !a.iter().any(|handle| b.contains(handle))
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub enum Outcome {
    Pending,
    Succeeded,
    Failed,
    Cancelled,
    Expired,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Exception {
    pub sequence: u64,
    pub outcome: Outcome,
    pub fault: u8,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Result {
    pub outcome: Outcome,
    pub fault: u8,
}

#[repr(C)]
pub struct History {
    pub completed: u64,
    pub expired_through: u64,
    pub next: u32,
}

impl History {
    pub fn retire(
        &mut self,
        exceptions: &mut [Exception],
        sequence: u64,
        ok: bool,
        cancelled: bool,
        fault: u8,
    ) {
        self.completed = sequence;
        if ok && !cancelled {
            return;
        }
        let Some(slot) = exceptions.get_mut(self.next as usize) else {
            return;
        };
        self.expired_through = slot.sequence;
        *slot = Exception {
            sequence,
            outcome: if cancelled {
                Outcome::Cancelled
            } else {
                Outcome::Failed
            },
            fault: if cancelled { 0 } else { fault },
        };
        self.next += 1;
        if self.next as usize == exceptions.len() {
            self.next = 0;
        }
    }

    pub fn result(&self, exceptions: &[Exception], sequence: u64) -> Result {
        let outcome = if sequence > self.completed {
            Outcome::Pending
        } else if sequence == 0 {
            Outcome::Succeeded
        } else if sequence <= self.expired_through {
            Outcome::Expired
        } else {
            let (before, after) = exceptions.split_at((self.next as usize).min(exceptions.len()));
            for entry in before.iter().rev().chain(after.iter().rev()) {
                if entry.sequence < sequence {
                    break;
                }
                if entry.sequence == sequence {
                    return Result {
                        outcome: entry.outcome,
                        fault: entry.fault,
                    };
                }
            }
            Outcome::Succeeded
        };
        Result { outcome, fault: 0 }
    }
}
