//! Native adapters in native/identity.hpp, native/engine.hpp and native/service.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage, synchronous firmware and bus callbacks, and kernel-owned buffers"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use pectin_platform_firmware::Tree;

use crate::address::{self, Window};
use crate::engine::{self, Health};
use crate::identity;
use crate::probe;
use crate::submission::{self, Job, Preparation};

const _: () = {
    assert!(size_of::<Health>() == 2 && align_of::<Health>() == 1);
    assert!(offset_of!(Health, suitable) == 0 && offset_of!(Health, healthy) == 1);
    assert!(size_of::<Window>() == 16 && align_of::<Window>() == 8);
    assert!(offset_of!(Window, bytes) == 0 && offset_of!(Window, next) == 8);
    assert!(size_of::<Preparation>() == 8 && align_of::<Preparation>() == 4);
    assert!(offset_of!(Preparation, config2) == 0 && offset_of!(Preparation, ctb_rows) == 4);
    assert!(offset_of!(Preparation, repeat) == 6 && offset_of!(Preparation, collocated_frame) == 7);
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
/// Lend a live TreeView and its immutable firmware copy until return.
// SAFETY: identity.hpp supplies the boot device's copy and shared reader.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_observe(tree: Tree<'_>) -> u32 {
    probe::observe(&tree)
}

/// # Safety
/// Lend a TreeView over the same immutable, initialized allocation of size
/// bytes as data until return. A non-null sibling output must be disjoint
/// from the tree and exclusively writable for 40 bytes.
// SAFETY: The native caller supplies either null or its 40-byte stack buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_identity(
    tree: Tree<'_>,
    data: *const u8,
    size: u32,
    mut sibling: Option<&mut [MaybeUninit<u8>; 40]>,
) -> u32 {
    if data.is_null() || !(40..=0x100000).contains(&size) {
        return 25;
    }
    // SAFETY: The boot device retains the bounded firmware copy for this call.
    let bytes = unsafe { core::slice::from_raw_parts(data, size as usize) };
    let result = identity::check(&tree, bytes, |name| {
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

// SAFETY: Only scalar sizes and the checked by-value plan cross this boundary.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_hevc_window(start: u64, size: u64, pad: bool) -> Window {
    address::window(start, size, pad)
}

// SAFETY: The physical address is a number, never a pointer into the mapping.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_hevc_segment(address: u64, length: u64, table: bool) -> u32 {
    address::segment(address, length, table)
}

// SAFETY: Only copied mh_open fields are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_hevc_open(version: u32, frames: u32, streams: u32) -> bool {
    submission::open(version, frames, streams)
}

/// # Safety
/// Supply an aligned, initialized and immutable kernel copy of mh_job until return.
// SAFETY: submit calls this after copying the entire header once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_submission(job: &Job, size: usize) -> bool {
    submission::submission(job, size)
}

/// # Safety
/// Supply an immutable, aligned and initialized mh_job and disjoint, exclusive
/// output storage. The locked stream reservation must cover all fifo_entries
/// initialized words in one allocation. Exclude CPU and device access to the
/// copy until return. Publish the commands only after the remaining checks.
// SAFETY: hevc_service.cpp reserves this slot and copies from the client before
/// lending the kernel FIFO. The driver holds a session user until validation ends.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_hevc_prepare(
    job: &Job,
    frames: u32,
    depth: u32,
    height: u32,
    source: u64,
    fifo: *mut u64,
    output: &mut MaybeUninit<Preparation>,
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
    let Some(plan) = submission::prepare(job, frames, depth, height, source, entries) else {
        return false;
    };
    output.write(plan);
    true
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap again if resumed. The driver
    // build rejects any reachable panic path in the optimized object.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
