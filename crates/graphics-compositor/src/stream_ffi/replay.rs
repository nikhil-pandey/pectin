//! WindowServer's command stream. The consumer retains the current record
//! across retries, so later published records remain available for lookahead.

use super::{Consumer, Op, Record, Thread, next, startup};
use crate::stream::Replay;
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicI32, Ordering::*};

const BEGIN: u32 = 1;
const COMMIT: u32 = 3;

#[repr(C)]
struct Encoder {
    command: *mut c_void,
    real: *mut c_void,
    thread: *mut c_void,
}

#[repr(C)]
struct Picture {
    surface: u32,
    ticket: u32,
    thread: *mut c_void,
}

#[repr(C)]
pub(super) struct Ops {
    off: unsafe extern "C" fn(*const c_char) -> i32,
    seconds: extern "C" fn() -> f64,
    direct: unsafe extern "C" fn(u64, u32, u64, u64, u64, *mut u64) -> i32,
    refuse: *mut i32,
    failed: unsafe extern "C" fn(u32, i32),
    slow: Option<unsafe extern "C" fn(u32, f64)>,
}

// Native code owns the worker's stack storage and uses only Action. Keep
// the copied surface and ticket across release of the command buffer.
struct Worker {
    ops: &'static Ops,
    consumer: Consumer,
    replay: Replay,
    pending: Option<Pending>,
}

struct Pending {
    size: u32,
    kind: u32,
    surface: u32,
    ticket: u32,
    started: f64,
}

#[repr(C)]
struct Action {
    op: *const Op,
    set: bool,
    continues: bool,
}

const _: () = {
    assert!(size_of::<Encoder>() == 24 && align_of::<Encoder>() == 8);
    assert!(offset_of!(Encoder, command) == 0 && offset_of!(Encoder, real) == 8);
    assert!(offset_of!(Encoder, thread) == 16);
    assert!(size_of::<Picture>() == 16 && align_of::<Picture>() == 8);
    assert!(offset_of!(Picture, surface) == 0 && offset_of!(Picture, ticket) == 4);
    assert!(offset_of!(Picture, thread) == 8);
    assert!(size_of::<Ops>() == 48 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, off) == 0 && offset_of!(Ops, seconds) == 8);
    assert!(offset_of!(Ops, direct) == 16 && offset_of!(Ops, refuse) == 24);
    assert!(offset_of!(Ops, failed) == 32 && offset_of!(Ops, slow) == 40);
    assert!(size_of::<Action>() == 16 && align_of::<Action>() == 8);
    assert!(offset_of!(Action, op) == 0 && offset_of!(Action, set) == 8);
    assert!(offset_of!(Action, continues) == 9);
    assert!(size_of::<Worker>() <= 80 && align_of::<Worker>() <= 8);
    assert!(!core::mem::needs_drop::<Worker>());
    assert!(size_of::<AtomicI32>() == 4 && align_of::<AtomicI32>() == 4);
};

/// # Safety
/// Hold the state lock at this published commit. BEGIN's retained encoder
/// and COMMIT's picture each contain the immutable producer thread identity.
unsafe fn follows(mut op: *const Op, thread: *mut c_void) -> bool {
    loop {
        // SAFETY: The current record pins the entire published window.
        op = unsafe { next(op) };
        if op.is_null() {
            return false;
        }
        // SAFETY: HEAD published the retained encoder or aligned payload
        // before next observed it. Only this consumer can release either.
        let producer = unsafe {
            match (*op).kind {
                BEGIN => (*(*op).object.cast::<Encoder>()).thread,
                COMMIT => (*op.add(1).cast::<Picture>()).thread,
                _ => continue,
            }
        };
        if producer == thread {
            return true;
        }
    }
}

impl Worker {
    /// # Safety
    /// Supply the current published COMMIT under the worker's state lock.
    /// The producer retains its command buffer and writes an aligned picture.
    unsafe fn prepare(&mut self, action: &mut Action, pending: &mut Pending) -> bool {
        let op = action.op;
        // SAFETY: A commit always carries one aligned, initialized picture.
        let pic = unsafe { op.add(1).cast::<Picture>().read() };
        pending.surface = pic.surface;
        pending.ticket = pic.ticket;
        // SAFETY: The native configuration reader receives a static C string.
        if pic.ticket == 0 || unsafe { (self.ops.off)(c"firstcopy".as_ptr()) != 0 } {
            return true;
        }
        // SAFETY: The sole consumer pins this record through any retries.
        let later = unsafe { follows(op, pic.thread) };
        let mut out = [0; 4];
        // SAFETY: Direct scanout query 6 accepts this ticket and writes
        // at most four words before returning.
        let status =
            unsafe { (self.ops.direct)(6, pic.surface, pic.ticket.into(), 0, 0, out.as_mut_ptr()) };
        let swapped = status != 0 || out[0] != 0;
        let Some(shown) = self
            .replay
            .shown(op.addr(), later, swapped, || (self.ops.seconds)())
        else {
            return false;
        };
        action.set = true;
        action.continues = !shown;
        true
    }

    /// # Safety
    /// Finish the current record on this thread. A completed commit has
    /// sent its selector and released the command buffer before returning.
    unsafe fn finish(&mut self, pending: Pending, done: bool) {
        let ops = self.ops;
        if done && pending.ticket != 0 {
            // SAFETY: Held-swap completion 5 takes no output. The copied
            // ticket and surface survive release of the command buffer.
            let status = unsafe {
                (ops.direct)(5, pending.surface, pending.ticket.into(), 0, 0, null_mut())
            };
            if status != 0 {
                // SAFETY: All producers access this process-lifetime slot
                // with matching relaxed, aligned 32-bit atomic operations.
                unsafe {
                    AtomicI32::from_ptr(ops.refuse).store(60, Relaxed);
                    (ops.failed)(pending.surface, status);
                }
            }
        }
        if let Some(slow) = ops.slow
            && self.replay.report_slow((ops.seconds)() - pending.started)
        {
            // SAFETY: The diagnostics hook takes only the copied values.
            unsafe { slow(pending.kind, pending.started) };
        }
        // SAFETY: The worker still owns this record and the state lock.
        unsafe { self.consumer.finish(pending.size, done) };
    }
}

/// # Safety
/// Supply the native pthread entry, process-lifetime table, aligned atomic
/// counter and synchronous non-unwinding hooks. Producers must publish only
/// Metal records with the payloads and retained objects defined in device.m.
// SAFETY: Unique replay entry matching graphics/compositor/stream.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_stream_start_replay(entry: Thread, ops: &'static Ops) -> bool {
    // SAFETY: The once callback and detached worker share this static table.
    unsafe { startup::start(startup::Job::Replay(entry, ops)) }
}

/// # Safety
/// Only the new pthread may take its launch argument. Supply its private
/// aligned stack storage from stream.h once, before its first action.
// SAFETY: Unique pthread initialization entry called by rv_ahead_worker.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_stream_replay_init(arg: *mut c_void, worker: *mut Worker) {
    // SAFETY: start_once transfers precisely this start record and native
    // code leaves the initialized worker in place on the same thread.
    unsafe {
        worker.write(Worker {
            ops: startup::take::<&'static Ops>(arg),
            consumer: Consumer::default(),
            replay: Replay::default(),
            pending: None,
        });
    }
}

/// # Safety
/// Only the original pthread may use this initialized worker. Complete
/// each returned action synchronously while the state lock is held. The
/// returned record is valid only until the next call begins. Never record
/// recursively. For a commit, release its command buffer before passing true.
// SAFETY: Unique pull entry for the native loop declared in stream.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_stream_replay_next(worker: &mut Worker, done: bool) -> Action {
    if let Some(pending) = worker.pending.take() {
        // SAFETY: Native replay returned on this same thread and lock.
        unsafe { worker.finish(pending, done) };
    }
    loop {
        // SAFETY: The sole consumer has finished any previous record.
        let Record { op, size, kind } = unsafe { worker.consumer.acquire() };
        let mut pending = Pending {
            size,
            kind,
            surface: 0,
            ticket: 0,
            started: worker.ops.slow.map_or(0.0, |_| (worker.ops.seconds)()),
        };
        let mut action = Action {
            op,
            set: false,
            continues: false,
        };
        // SAFETY: Only a published commit carries a picture. The retry
        // path unlocks without advancing or consuming its reference.
        if kind == COMMIT && !unsafe { worker.prepare(&mut action, &mut pending) } {
            // SAFETY: No command or payload escaped to the native worker.
            unsafe { worker.finish(pending, false) };
            continue;
        }
        worker.pending = Some(pending);
        return action;
    }
}
