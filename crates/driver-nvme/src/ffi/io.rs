//! Synchronous I/O callbacks from native/nvme.hpp.
use super::Startup;
use crate::controller::{self, HostMemory};
use crate::io::{self, Completions, Entry, Port, Submission};
use crate::queue::{self, Clock, Command, Consumed, Outcome};
use core::ffi::c_void;
use core::mem::offset_of;

#[repr(C)]
struct Drain {
    peek: unsafe extern "C" fn(*mut c_void) -> Entry,
    finish: unsafe extern "C" fn(*mut c_void, u32, u16, Consumed),
    acknowledge: unsafe extern "C" fn(*mut c_void, u32),
}

const _: () = {
    assert!(size_of::<Drain>() == 24 && align_of::<Drain>() == 8);
    assert!(offset_of!(Drain, peek) == 0);
    assert!(offset_of!(Drain, finish) == 8 && offset_of!(Drain, acknowledge) == 16);
    assert!(size_of::<Entry>() == 8 && align_of::<Entry>() == 2);
    assert!(offset_of!(Entry, head) == 0 && offset_of!(Entry, id) == 2);
    assert!(offset_of!(Entry, status) == 4 && offset_of!(Entry, present) == 6);
};

struct Ring<'a> {
    context: *mut c_void,
    drain: &'a Drain,
}

impl Completions for Ring<'_> {
    fn peek(&self) -> Entry {
        // SAFETY: Native code checks the phase under the IRQ lock and reads
        // the volatile entry behind both barriers. Only copied fields escape.
        unsafe { (self.drain.peek)(self.context) }
    }

    fn finish(&self, slot: u32, id: u16, consumed: Consumed) {
        // SAFETY: The low five bits index one of 32 slots. The owner checks
        // the full tag and slot state before publishing the result and waking.
        unsafe { (self.drain.finish)(self.context, slot, id, consumed) }
    }

    fn acknowledge(&self, offset: u32) {
        // SAFETY: All entries have been consumed before the doorbell releases
        // the slots. The supplied geometry selects this queue's mapped register.
        unsafe { (self.drain.acknowledge)(self.context, offset) }
    }
}

/// # Safety
/// Hold the IRQ lock on the online queue, with both rings and the BAR live.
/// Supply its geometry and an immutable table of synchronous, non-throwing
/// operations paired with its native context until return.
// SAFETY: reap_io_cq_locked serializes interrupt and waiter access.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_reap(
    context: *mut c_void,
    drain: &Drain,
    depth: u32,
    id: u16,
    stride: u32,
) {
    io::reap(&Ring { context, drain }, depth, id, stride);
}

#[repr(C)]
struct Claim {
    slot: i32,
    recovery: *const Recovery,
}

#[repr(C)]
struct Recovery {
    restart: unsafe extern "C" fn(*mut c_void) -> Startup,
    online: unsafe extern "C" fn(*mut c_void) -> HostMemory,
    finish: unsafe extern "C" fn(*mut c_void, bool, bool) -> Claim,
}

#[repr(C)]
struct Wait {
    outcome: Outcome,
    depth: u32,
    stride: u32,
    id: u16,
    interrupts: bool,
    pending: bool,
    drain: *const Drain,
}

#[repr(u8)]
enum WaitPhase {
    Initial,
    Retry,
    Resume,
}

const _: () = {
    assert!(size_of::<Claim>() == 16 && align_of::<Claim>() == 8);
    assert!(offset_of!(Claim, slot) == 0 && offset_of!(Claim, recovery) == 8);
    assert!(size_of::<HostMemory>() == 16 && align_of::<HostMemory>() == 8);
    assert!(offset_of!(HostMemory, physical) == 0 && offset_of!(HostMemory, pages) == 8);
    assert!(offset_of!(HostMemory, entries) == 12);
    assert!(size_of::<Recovery>() == 24 && align_of::<Recovery>() == 8);
    assert!(offset_of!(Recovery, restart) == 0 && offset_of!(Recovery, online) == 8);
    assert!(offset_of!(Recovery, finish) == 16);
    assert!(size_of::<Wait>() == 24 && align_of::<Wait>() == 8);
    assert!(offset_of!(Wait, outcome) == 0 && offset_of!(Wait, depth) == 4);
    assert!(offset_of!(Wait, stride) == 8 && offset_of!(Wait, id) == 12);
    assert!(offset_of!(Wait, interrupts) == 14 && offset_of!(Wait, pending) == 15);
    assert!(offset_of!(Wait, drain) == 16);
};

impl Recovery {
    #[inline(never)]
    fn restart(&self, queue: &Queue<'_>) -> Claim {
        let context = queue.context;
        // SAFETY: The claim has taken the I/O lock, blocked new submissions
        // and drained all slots. This table borrows the offline controller,
        // its BAR, DMA rings and exclusive admin cursor until finish.
        let startup = unsafe { (self.restart)(context) };
        let result = controller::recover(&startup, || {
            // SAFETY: The owner publishes the new queues under the IRQ lock.
            // The host memory descriptors stay allocated across the reset.
            unsafe { (self.online)(context) }
        });
        let (returned, success) = match result {
            controller::Recovery::Failed => (false, false),
            controller::Recovery::Online => (false, true),
            controller::Recovery::Returned(ok) => (true, ok),
        };
        // SAFETY: This resumes the same locked claim, including on failure.
        // The owner publishes the result before waking blocked submitters.
        unsafe { (self.finish)(context, returned, success) }
    }
}

#[repr(C)]
pub(super) struct Operations {
    claim: unsafe extern "C" fn(*mut c_void, bool) -> Claim,
    begin: unsafe extern "C" fn(*mut c_void) -> Submission,
    store: unsafe extern "C" fn(*mut c_void, u32, u16, u16, &Command),
    ring: unsafe extern "C" fn(*mut c_void, u32, bool),
    clock: super::Clock,
    wait: unsafe extern "C" fn(*mut c_void, u32, u64, WaitPhase, bool) -> Wait,
    lock_error: unsafe extern "C" fn(*mut c_void, bool) -> u32,
    release: unsafe extern "C" fn(*mut c_void, u32, bool, bool),
    record: unsafe extern "C" fn(*mut c_void, bool),
}

#[repr(C)]
pub(super) struct Queue<'a> {
    pub(super) context: *mut c_void,
    pub(super) operations: &'a Operations,
}

const _: () = {
    assert!(size_of::<Submission>() == 16 && align_of::<Submission>() == 4);
    assert!(offset_of!(Submission, depth) == 0 && offset_of!(Submission, stride) == 4);
    assert!(offset_of!(Submission, id) == 8 && offset_of!(Submission, generation) == 10);
    assert!(offset_of!(Submission, tail) == 12 && offset_of!(Submission, interrupts) == 14);
    assert!(offset_of!(Submission, online) == 15);
    assert!(size_of::<Operations>() == 80 && align_of::<Operations>() == 8);
    assert!(offset_of!(Operations, claim) == 0 && offset_of!(Operations, begin) == 8);
    assert!(offset_of!(Operations, store) == 16 && offset_of!(Operations, ring) == 24);
    assert!(offset_of!(Operations, clock) == 32 && offset_of!(Operations, wait) == 48);
    assert!(offset_of!(Operations, lock_error) == 56 && offset_of!(Operations, release) == 64);
    assert!(offset_of!(Operations, record) == 72);
    assert!(size_of::<Queue>() == 16 && align_of::<Queue>() == 8);
    assert!(offset_of!(Queue, context) == 0 && offset_of!(Queue, operations) == 8);
};

impl Port for Queue<'_> {
    fn claim(&self, wait: bool) -> Option<u32> {
        // SAFETY: Native ownership starts on a successful atomic claim. A
        // negative result reserves nothing, even after failed recovery.
        let mut claim = unsafe { (self.operations.claim)(self.context, wait) };
        // SAFETY: Only the blocking path can return the immutable recovery
        // table, keeping the controller and I/O lock until finish resumes it.
        while let Some(recovery) = unsafe { claim.recovery.as_ref() } {
            claim = recovery.restart(self);
        }
        u32::try_from(claim.slot).ok().filter(|slot| *slot < 32)
    }

    fn begin(&self) -> Submission {
        // SAFETY: Native code snapshots the live submission cursor under the
        // IRQ lock. An offline result already restored the interrupt state.
        unsafe { (self.operations.begin)(self.context) }
    }

    fn store(&self, slot: u32, generation: u16, next: u16, command: &Command) {
        // SAFETY: The lock covers the claimed slot and the unsubmitted ring
        // entry. The callback copies the private command before returning.
        unsafe { (self.operations.store)(self.context, slot, generation, next, command) }
    }

    fn ring(&self, offset: u32, interrupts: bool) {
        // SAFETY: The owner barriers all stores before the doorbell, then
        // releases the IRQ lock and restores the state obtained by begin.
        unsafe { (self.operations.ring)(self.context, offset, interrupts) }
    }

    fn deadline(&self) -> u64 {
        self.operations.clock.deadline(io::TIMEOUT_US)
    }

    fn wait(&self, slot: u32, deadline: u64) -> Outcome {
        let wait = self.operations.wait;
        self.operations
            .clock
            .wait_until(deadline, |first| {
                let phase = if first {
                    WaitPhase::Initial
                } else {
                    WaitPhase::Retry
                };
                // SAFETY: The slot remains reserved. Only the first attempt
                // needs an acquire load before locking the IRQ queue.
                let mut state = unsafe { wait(self.context, slot, deadline, phase, false) };
                // SAFETY: The non-null table belongs to this locked, online
                // queue. No ring borrow crosses the subsequent sleep.
                if let Some(drain) = unsafe { state.drain.as_ref() } {
                    let ring = Ring {
                        context: self.context,
                        drain,
                    };
                    io::reap(&ring, state.depth, state.id, state.stride);
                    // SAFETY: Resume under the same IRQ lock. Native code checks
                    // the slot and arms any sleep before restoring interrupts.
                    state = unsafe {
                        wait(
                            self.context,
                            slot,
                            deadline,
                            WaitPhase::Resume,
                            state.interrupts,
                        )
                    };
                }
                (!state.pending).then_some(state.outcome)
            })
            .unwrap_or(Outcome::Timeout)
    }

    fn release(&self, slot: u32, outcome: Outcome) {
        let failed = outcome != Outcome::Success;
        let mut reset = false;
        if failed {
            let lost = queue::lost_queue(outcome);
            // SAFETY: The paired release below drops the native I/O lock.
            // Native code skips the volatile CSTS read on a lost queue.
            let status = unsafe { (self.operations.lock_error)(self.context, lost) };
            reset = lost || controller::fatal(status);
        }
        // SAFETY: The native owner publishes the reset flag under the lock
        // before returning the claimed slot to the pool and waking waiters.
        unsafe { (self.operations.release)(self.context, slot, failed, reset) };
    }

    fn record(&self, write: bool) {
        // SAFETY: The live controller owns both atomic operation counters.
        unsafe { (self.operations.record)(self.context, write) }
    }
}

/// # Safety
/// Pair the immutable operations table with its live driver, mapped BAR,
/// rings and locks. All callbacks must be synchronous and non-throwing.
/// A successful claim reserves one of 32 slots until release. An online
/// begin holds the IRQ lock until ring. lock_error holds the I/O lock until
/// release. Copy commands immediately and retain no reference to them.
/// A pending claim lends its immutable recovery table and the locked,
/// drained controller until finish. Its startup callbacks must satisfy
/// pectin_nvme_start. A pending wait lends its immutable completion table,
/// queue geometry and IRQ lock until wait resumes, as in pectin_nvme_reap.
// SAFETY: raw_sync_cache holds the controller through completion.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_synchronize(queue: Queue<'_>) -> bool {
    synchronize(&queue)
}

pub(super) fn synchronize(queue: &Queue<'_>) -> bool {
    io::command(queue, &mut Command::flush())
}
