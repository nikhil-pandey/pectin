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

// IOAccelV3DUserClient returns the same seven-word prefix on query, success
// and failure. The requested outcome is independent of the last fault.
#[repr(C)]
pub struct Status {
    pub submitted: u64,
    pub completed: u64,
    pub last_failed: u64,
    pub failed_jobs: u64,
    pub queued: u32,
    pub paired: u64,
    pub outcome: Outcome,
    pub fault: u8,
}

impl Status {
    pub fn write(&self, output: &mut [core::mem::MaybeUninit<u64>]) {
        // An array copy can pull in the freestanding memcpy that uses x18.
        let mut slots = output.iter_mut();
        let mut write = |word| {
            if let Some(slot) = slots.next() {
                slot.write(word);
            }
        };
        write(self.completed);
        write(self.submitted);
        write(self.last_failed);
        write(self.failed_jobs);
        write(self.queued.into());
        write(self.paired);
        write(self.fault.into());
    }

    // Darwin IOReturn values from kernel/runtime/darwin_abi.hpp and
    // the timeout in the WAIT_SEQNO service.
    pub fn wait_result(&self, unfinished: Option<u64>) -> i32 {
        let code: u32 = match unfinished {
            Some(sequence) if sequence > self.submitted => 0xe000_02c2, // Bad argument
            Some(_) => 0xe000_02d6,                                     // Timeout
            None => match self.outcome {
                Outcome::Succeeded => 0,
                Outcome::Cancelled => 0xe000_02eb, // Aborted
                Outcome::Expired => 0xe000_02f0,   // Not found
                Outcome::Failed | Outcome::Pending => 0xe000_02ca, // I/O error
            },
        };
        code as i32
    }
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
