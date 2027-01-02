//! Native adapters in native/identity.hpp, native/engine.hpp and native/service.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage, synchronous bus callbacks, and kernel-owned buffers"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use pectin_hevc_layout::{Buffers, Sizes};
use pectin_hevc_registers::{PHASE1_WRITES, PHASE2_WRITES, Write};
use pectin_platform_firmware::Tree;

use crate::address::{self, Layout, Mapping, Streams};
use crate::engine::{self, Health};
use crate::identity;
use crate::interrupt::{self, Interrupt};
use crate::probe;
use crate::session::{Completion, Picture, Progress, Request};
use crate::submission::{self, Decode, Job};

const _: () = {
    assert!(size_of::<Health>() == 2 && align_of::<Health>() == 1);
    assert!(offset_of!(Health, suitable) == 0 && offset_of!(Health, healthy) == 1);
    assert!(size_of::<Layout>() == 48 && align_of::<Layout>() == 8);
    assert!(offset_of!(Layout, at) == 0 && offset_of!(Layout, padding) == 8);
    assert!(offset_of!(Layout, step) == 16 && offset_of!(Layout, streams) == 20);
    assert!(offset_of!(Layout, frames) == 24 && offset_of!(Layout, stream_bytes) == 28);
    assert!(offset_of!(Layout, tables) == 44);
    assert!(size_of::<Mapping>() == 32 && align_of::<Mapping>() == 8);
    assert!(offset_of!(Mapping, start) == 0 && offset_of!(Mapping, offset) == 8);
    assert!(offset_of!(Mapping, bytes) == 16 && offset_of!(Mapping, descriptor) == 24);
    assert!(offset_of!(Mapping, index) == 28);
    assert!(size_of::<Decode>() == 40 && align_of::<Decode>() == 8);
    assert!(offset_of!(Decode, width) == 0 && offset_of!(Decode, height) == 4);
    assert!(offset_of!(Decode, depth) == 8 && offset_of!(Decode, frames) == 12);
    assert!(offset_of!(Decode, source) == 16 && offset_of!(Decode, fifo) == 24);
    assert!(size_of::<Job>() == 124 && align_of::<Job>() == 4);
    assert!(offset_of!(Job, version) == 0 && offset_of!(Job, session) == 4);
    assert!(offset_of!(Job, bitstream) == 8 && offset_of!(Job, bitstream_bytes) == 12);
    assert!(offset_of!(Job, fifo_entries) == 16 && offset_of!(Job, poc) == 20);
    assert!(offset_of!(Job, config2) == 24 && offset_of!(Job, segments) == 28);
    assert!(offset_of!(Job, ref_long) == 32 && offset_of!(Job, frame) == 36);
    assert!(offset_of!(Job, write_motion) == 37 && offset_of!(Job, has_collocated) == 38);
    assert!(offset_of!(Job, collocated) == 39 && offset_of!(Job, ref_count) == 40);
    assert!(offset_of!(Job, log2_ctb) == 41 && offset_of!(Job, reserved) == 42);
    assert!(offset_of!(Job, ref_frame) == 44 && offset_of!(Job, ref_poc) == 60);
};

/// # Safety
/// Lend the immutable firmware copy until return.
// SAFETY: identity.hpp supplies the boot device's bounded copy.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_observe(tree: Tree<'_>) -> u32 {
    probe::observe(&tree)
}

/// # Safety
/// Lend the immutable firmware copy until return. A non-null sibling output
/// must be disjoint from the tree and exclusively writable for 40 bytes.
// SAFETY: The native caller supplies either null or its 40-byte stack buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_identity(
    tree: Tree<'_>,
    mut sibling: Option<&mut [MaybeUninit<u8>; 40]>,
) -> u32 {
    let result = identity::check(&tree, |name| {
        if let Some(out) = sibling.as_mut() {
            for (byte, value) in out.iter_mut().zip(name.iter().copied().take(39).chain([0])) {
                byte.write(value);
            }
        }
    });
    result.err().unwrap_or(0)
}

// SAFETY: The mailbox adapter passes sampled values and receives a checked layout.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_hevc_telemetry(revision: u32, temperature: u32, throttled: u32) -> Health {
    engine::telemetry(revision, temperature, throttled)
}

/// # Safety
/// The engine owns the IOMMU mapping for this call. The non-throwing reader
/// must accept the supplied register and the timer must return microseconds.
// SAFETY: engine.hpp passes a native Reg (u32) and the corresponding bus functions.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_flush(
    reg: u32,
    request: u32,
    busy: u32,
    expected: u32,
    read: unsafe extern "C" fn(u32) -> u32,
    usec: unsafe extern "C" fn() -> u64,
) -> bool {
    engine::flush(
        request,
        busy,
        expected,
        // SAFETY: Only the original register is read, synchronously under engine ownership.
        || unsafe { read(reg) },
        // SAFETY: The native monotonic timer stays callable until the poll completes.
        || unsafe { usec() },
    )
}

#[repr(C)]
pub struct InterruptBus {
    read: unsafe extern "C" fn() -> u32,
    write: unsafe extern "C" fn(u32),
    sample_entropy: unsafe extern "C" fn(),
}

const _: () = {
    assert!(size_of::<InterruptBus>() == 24 && align_of::<InterruptBus>() == 8);
    assert!(offset_of!(InterruptBus, read) == 0 && offset_of!(InterruptBus, write) == 8);
    assert!(offset_of!(InterruptBus, sample_entropy) == 16);
};

impl interrupt::Bus for InterruptBus {
    fn read(&self) -> u32 {
        // SAFETY: The native engine retains the live interrupt register.
        unsafe { (self.read)() }
    }

    fn write(&self, value: u32) {
        // SAFETY: The engine owns the line and serializes these writes.
        unsafe { (self.write)(value) }
    }

    fn sample_entropy(&self) {
        // SAFETY: The handler holds the lock. The native APB reads fill
        // separate result words without accessing the borrowed interrupt.
        unsafe { (self.sample_entropy)() }
    }
}

/// # Safety
/// Supply live, synchronous, non-throwing device callbacks and exclusive
/// access to the interrupt controller before registering the handler.
// SAFETY: hevc_engine.cpp binds the interrupt only after this check succeeds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_irq_initialize(bus: &InterruptBus) -> bool {
    interrupt::initialize(bus)
}

/// # Safety
/// Under the line lock, lend the exclusive, initially zeroed interrupt record
/// and live, non-throwing device callbacks that cannot reenter the line.
// SAFETY: The native guard spans both arming and issuing the phase trigger.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_irq_arm(
    line: &mut Interrupt,
    bus: &InterruptBus,
    wanted: u32,
) -> bool {
    line.arm(bus, wanted)
}

/// # Safety
/// Hold the line lock, lend the exclusive interrupt record and supply live,
/// non-throwing callbacks. The sample callback may touch only the three
/// entropy registers and their disjoint result words.
// SAFETY: The ISR borrows the record only until the native wake-up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_irq_acknowledge(
    line: &mut Interrupt,
    bus: &InterruptBus,
    own_source: bool,
) {
    line.acknowledge(bus, own_source);
}

/// # Safety
/// Lend the exclusive interrupt record and live, non-throwing callbacks
/// under the same lock as the handler, after the optional native wait.
// SAFETY: No Rust borrow spans a wait, wake-up or release of the line lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_irq_finish(
    line: &mut Interrupt,
    bus: &InterruptBus,
    wanted: u32,
) -> bool {
    line.finish(bus, wanted)
}

/// # Safety
/// Lend the initialized, disjoint session fields exclusively until return.
/// Supply the immutable successful hfe_sizes result and an admitted session's
/// fresh cursor or the cursor returned by the preceding call in this pass.
// SAFETY: The service zeroes the private session before either mapping pass
// and publishes it only after both passes succeed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_next(
    layout: &mut Layout,
    sizes: &Sizes,
    map: &mut Buffers,
    source: &mut Streams,
    fifo: &mut Streams,
) -> Mapping {
    layout.next(sizes, map, source, fifo)
}

// SAFETY: The physical address is a number, never a pointer into the mapping.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_hevc_segment(address: u64, length: u64, table: bool) -> u32 {
    address::segment(address, length, table)
}

/// # Safety
/// Supply aligned, exclusively writable storage for one hfe_sizes.
// SAFETY: open_session lends a local result and passes copied mh_open fields.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_open(
    version: u32,
    frames: u32,
    streams: u32,
    width: u32,
    height: u32,
    depth: u32,
    output: &mut MaybeUninit<Sizes>,
) -> bool {
    let Some(sizes) = submission::open(version, frames, streams, width, height, depth) else {
        return false;
    };
    output.write(sizes);
    true
}

/// # Safety
/// Supply an aligned, initialized and immutable kernel copy of mh_job until return.
// SAFETY: submit calls this after copying the entire header once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_submission(job: &Job, size: usize) -> bool {
    submission::submission(job, size)
}

/// # Safety
/// Lend aligned, initialized and immutable job, geometry and session map
/// records. Reserve disjoint, aligned storage for the initialized reference
/// slots, picture fields and both register lists. The FIFO must cover
/// job.fifo_entries initialized words in one allocation. Exclude other CPU
/// and DMA access to the stream until return. Publish only after admission.
// SAFETY: hevc_service.cpp reserves this slot and copies from the client before
// lending the kernel FIFO. The driver holds a session user until validation ends.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_accept(
    job: &Job,
    decode: &Decode,
    map: &Buffers,
    fifo: *mut u64,
    picture: &mut Picture,
    one: &mut [MaybeUninit<Write>; PHASE1_WRITES],
    two: &mut [MaybeUninit<Write>; PHASE2_WRITES],
) -> bool {
    if fifo.is_null()
        || !fifo.is_aligned()
        || !(1..=submission::MAX_FIFO).contains(&job.fifo_entries)
    {
        return false;
    }
    // SAFETY: The kernel owns the complete aligned prefix, at most 64 KiB,
    // with no overlapping client, device or other stream access during the call.
    let entries = unsafe { core::slice::from_raw_parts_mut(fifo, job.fifo_entries as usize) };
    let Some(frame) = decode.accept(job, map, entries, &mut picture.references, one, two) else {
        return false;
    };
    picture.frame = job.frame;
    picture.count = job.ref_count;
    picture.collocated = frame;
    picture.motion = job.write_motion;
    true
}

/// # Safety
/// Supply an initialized request copied from the external method arguments.
// SAFETY: The adapter only records counts and presence flags, never client addresses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_request(selector: u32, request: &Request) -> bool {
    request.valid(selector)
}

/// # Safety
/// Hold the session lock and lend exclusive initialized progress and the disjoint
/// reserved stream's validated picture until return.
// SAFETY: The driver publishes the queue entry under the same lock on success.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_enqueue(
    progress: &mut Progress,
    picture: &Picture,
    serial: u64,
) -> bool {
    progress.enqueue(picture, serial)
}

/// # Safety
/// Hold the session lock, lend exclusive initialized progress and keep the
/// disjoint queued picture immutable for this call.
// SAFETY: The worker performs this transition before lending the frame to DMA.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_begin(progress: &mut Progress, picture: &Picture) -> bool {
    progress.begin(picture)
}

/// # Safety
/// Hold the session lock, lend exclusive initialized progress and the disjoint
/// immutable picture for a completed or cancelled job.
// SAFETY: The driver releases the stream and wakes waiters only after return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_finish(
    progress: &mut Progress,
    picture: &Picture,
    result: Completion,
) {
    progress.finish(picture, result);
}

/// # Safety
/// Lend the live session's initialized progress under its lock until return.
// SAFETY: Only the completion value survives a sleep, never a session borrow.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_completion(progress: &Progress, serial: u64) -> Completion {
    progress.completion(serial)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap again if resumed. The driver
    // build rejects any reachable panic path in the optimized object.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
