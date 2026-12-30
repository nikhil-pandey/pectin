//! WindowServer's command stream. The consumer retains the current record
//! across retries, so later published records remain available for lookahead.

use super::{Op, RUNNING, consume_loop, next, pectin_stream_once, start_worker};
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
struct Ops {
    encode: unsafe extern "C" fn(*const Op) -> bool,
    off: unsafe extern "C" fn(*const c_char) -> i32,
    seconds: extern "C" fn() -> f64,
    direct: unsafe extern "C" fn(u64, u32, u64, u64, u64, *mut u64) -> i32,
    commit: unsafe extern "C" fn(*mut c_void, bool, bool),
    refuse: *mut i32,
    failed: unsafe extern "C" fn(u32, i32),
    slow: Option<unsafe extern "C" fn(u32, f64)>,
}

const _: () = {
    assert!(size_of::<Encoder>() == 24 && align_of::<Encoder>() == 8);
    assert!(offset_of!(Encoder, command) == 0 && offset_of!(Encoder, real) == 8);
    assert!(offset_of!(Encoder, thread) == 16);
    assert!(size_of::<Picture>() == 16 && align_of::<Picture>() == 8);
    assert!(offset_of!(Picture, surface) == 0 && offset_of!(Picture, ticket) == 4);
    assert!(offset_of!(Picture, thread) == 8);
    assert!(size_of::<Ops>() == 64 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, encode) == 0 && offset_of!(Ops, off) == 8);
    assert!(offset_of!(Ops, seconds) == 16 && offset_of!(Ops, direct) == 24);
    assert!(offset_of!(Ops, commit) == 32 && offset_of!(Ops, refuse) == 40);
    assert!(offset_of!(Ops, failed) == 48 && offset_of!(Ops, slow) == 56);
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

impl Ops {
    /// # Safety
    /// Supply a live COMMIT from the sole consumer. Its retained command
    /// buffer belongs to this operation until commit releases it.
    unsafe fn submit(&self, replay: &mut Replay, op: *const Op) -> bool {
        // SAFETY: A commit always carries one aligned, initialized picture.
        let pic = unsafe { op.add(1).cast::<Picture>().read() };
        // SAFETY: The native configuration reader receives a static C string.
        let decide = pic.ticket != 0 && unsafe { (self.off)(c"firstcopy".as_ptr()) == 0 };
        let mut continues = false;
        if decide {
            // SAFETY: The consumer pins this record through any retries.
            let later = unsafe { follows(op, pic.thread) };
            let mut out = [0; 4];
            // SAFETY: Direct scanout query 6 accepts this ticket and writes
            // at most four words before returning.
            let status =
                unsafe { (self.direct)(6, pic.surface, pic.ticket.into(), 0, 0, out.as_mut_ptr()) };
            let swapped = status != 0 || out[0] != 0;
            let Some(shown) = replay.shown(op.addr(), later, swapped, || (self.seconds)()) else {
                return false;
            };
            continues = !shown;
        }
        // SAFETY: Consume the command reference exactly once. A retry has
        // returned above without changing its fields or releasing anything.
        unsafe { (self.commit)((*op).object, decide, continues) };
        if pic.ticket != 0 {
            // SAFETY: Held-swap completion 5 takes no output. The copied
            // ticket and surface survive release of the command buffer.
            let status =
                unsafe { (self.direct)(5, pic.surface, pic.ticket.into(), 0, 0, null_mut()) };
            if status != 0 {
                // SAFETY: All producers access this process-lifetime slot
                // with matching relaxed, aligned 32-bit atomic operations.
                unsafe {
                    AtomicI32::from_ptr(self.refuse).store(60, Relaxed);
                    (self.failed)(pic.surface, status);
                }
            }
        }
        true
    }
}

/// # Safety
/// Only start_worker may pass the process-lifetime replay table to this
/// detached consumer, after creating the ring and semaphore.
unsafe extern "C" fn consume(ctx: *mut c_void) -> *mut c_void {
    // SAFETY: The once callback forwards the immutable table unchanged.
    let ops = unsafe { &*ctx.cast::<Ops>() };
    let mut replay = Replay::default();
    // SAFETY: The sole consumer reads a complete published record under
    // the state lock. No callback retains the record or unwinds into Rust.
    unsafe {
        consume_loop(|op| {
            let start = ops.slow.map(|_| (ops.seconds)());
            let kind = (*op).kind;
            let done = if kind == COMMIT {
                ops.submit(&mut replay, op)
            } else {
                (ops.encode)(op)
            };
            if let (Some(slow), Some(start)) = (ops.slow, start)
                && replay.report_slow((ops.seconds)() - start)
            {
                slow(kind, start);
            }
            done
        })
    }
}

/// # Safety
/// Only dispatch_once_f may pass the immutable replay table here.
unsafe extern "C" fn start(ctx: *mut c_void) {
    // SAFETY: The process-lifetime table matches the Metal consumer.
    unsafe { start_worker(ctx, consume) }
}

/// # Safety
/// Supply a process-lifetime table, a live aligned atomic counter and
/// synchronous non-unwinding callbacks. Producers must publish only Metal
/// records with the payloads and retained objects defined in device.m.
// SAFETY: Unique replay entry matching graphics/compositor/stream.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_stream_start_replay(ops: &'static Ops) -> bool {
    // SAFETY: The once callback and detached worker share this static table.
    unsafe { pectin_stream_once(core::ptr::from_ref(ops).cast_mut().cast(), start) };
    RUNNING.load(Acquire)
}
