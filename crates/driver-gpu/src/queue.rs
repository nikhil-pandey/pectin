//! The queue lock serializes retirement. Store only exceptions, so successful
//! frames never evict a failure or cancellation.
use crate::submission::Commands;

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

#[repr(C)]
pub struct Work<'a> {
    pub commands: Option<&'a Commands>,
    pub handles: &'a [u32; MAX_BUFFERS as usize],
    pub owner: usize,
    pub count: u32,
    pub private_memory: bool,
    pub compute: bool,
    pub cancelled: bool,
    pub cache_sync: bool,
}

#[repr(u8)]
pub enum Overlap {
    None,
    Bin,
    Compute,
}

impl Work<'_> {
    fn private_handles(&self) -> Option<&[u32]> {
        if self.private_memory && self.count != 0 {
            self.handles.get(..self.count as usize)
        } else {
            None
        }
    }

    // Called while rendering the current command list. Only the queue
    // head is eligible. The driver still checks the MMU before dispatch.
    pub fn overlap(&self, next: &Work<'_>) -> Overlap {
        let Some(current) = self.commands else {
            return Overlap::None;
        };
        if next.cancelled || next.cache_sync || self.owner != next.owner {
            return Overlap::None;
        }
        if let Some(candidate) = next.commands {
            let separate_tiles = !current.has_binning()
                || (candidate.tiles != current.tiles && candidate.state != current.state);
            if candidate.has_binning()
                && candidate.tiles != 0
                && candidate.state != 0
                && separate_tiles
            {
                return Overlap::Bin;
            }
        } else if next.compute
            && let Some(a) = self.private_handles()
            && let Some(b) = next.private_handles()
            && disjoint(a, b)
        {
            // Imported surfaces can share storage across different handles.
            return Overlap::Compute;
        }
        Overlap::None
    }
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

#[repr(C)]
pub struct Batch {
    pub sequence: u64,
    pub partner: u64,
    pub paired: bool,
    pub ok: bool,
    pub cancelled: bool,
    pub fault: u8,
}

#[repr(C)]
pub struct Counters {
    pub last_failed: u64,
    pub failed_jobs: u64,
    pub paired: u64,
}

impl History {
    // A render/compute pair completes together in sequence order. A
    // prefetched binning job still has its own render pass to finish.
    pub fn finish(&mut self, exceptions: &mut [Exception], batch: &Batch, counters: &mut Counters) {
        self.retire(
            exceptions,
            batch.sequence,
            batch.ok,
            batch.cancelled,
            batch.fault,
        );
        if batch.paired {
            self.retire(exceptions, batch.partner, batch.ok, false, batch.fault);
            if batch.ok {
                counters.paired = counters.paired.wrapping_add(1);
            }
        }
        if !batch.ok && !batch.cancelled {
            counters.last_failed = self.completed;
            counters.failed_jobs =
                counters
                    .failed_jobs
                    .wrapping_add(if batch.paired { 2 } else { 1 });
        }
    }

    // The requested job's outcome and most recent failure's fault code
    // refer to independent sequence numbers in a queue snapshot.
    pub fn snapshot(&self, exceptions: &[Exception], sequence: u64, last_failed: u64) -> Result {
        let mut result = self.result(exceptions, sequence);
        if sequence != last_failed {
            result.fault = self.result(exceptions, last_failed).fault;
        }
        result
    }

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
