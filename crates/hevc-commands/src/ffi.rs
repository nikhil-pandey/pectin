//! Native entry points declared by hevcfe.h and check.h.
#![allow(
    unsafe_code,
    reason = "C linkage, caller-owned FIFO and the kernel trap"
)]

use crate::abi::{Buffers, PHASE1_WRITES, PHASE2_WRITES, Picture, Sizes, Status, Write};
use crate::{check, regs};
use core::mem::MaybeUninit;

/// # Safety
/// If non-null, `output` must point to aligned, exclusively writable storage for
/// one hfe_sizes for the duration of this call. No initialization is required.
// SAFETY: The nullable output and status match hfe_sizes in both hevcfe.h copies.
// The C references are built separately or renamed for host comparisons.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_sizes(
    width: u32,
    height: u32,
    depth: u32,
    output: Option<&mut MaybeUninit<Sizes>>,
) -> Status {
    let Some(output) = output else {
        return Status::Argument;
    };
    match pectin_hevc_layout::sizes(width, height, depth) {
        Ok(sizes) => {
            output.write(sizes);
            Status::Ok
        }
        Err(status) => status,
    }
}

/// # Safety
/// Non-null inputs must be aligned, initialized and immutable throughout the call.
/// Non-null outputs must be aligned, exclusively writable and disjoint from each
/// other and the inputs. Each array must have the length specified by hevcfe.h.
/// The arrays need no prior initialization.
// SAFETY: hfe_registers in hevcfe.h accepts two fixed-size output arrays. The
// driver owns the picture, map and both arrays while accepting a submission.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_registers(
    picture: Option<&Picture>,
    buffers: Option<&Buffers>,
    one: Option<&mut [MaybeUninit<Write>; PHASE1_WRITES]>,
    two: Option<&mut [MaybeUninit<Write>; PHASE2_WRITES]>,
) -> Status {
    let (Some(picture), Some(buffers), Some(one), Some(two)) = (picture, buffers, one, two) else {
        return Status::Argument;
    };
    match regs::registers(picture, buffers, one, two) {
        Ok(()) => Status::Ok,
        Err(status) => status,
    }
}

/// # Safety
/// Non-null picture and buffer pointers must be aligned, initialized and immutable
/// throughout this call. When the command count fits the declared buffer, a
/// non-null FIFO must cover that many aligned, initialized u64 entries in one
/// allocation. The caller must exclude writes from clients and hardware throughout
/// validation and keep the validated commands unchanged until submission.
// SAFETY: The named C entry point and nullable arguments match check.h. The
// kernel calls it on its own copies in hevc_service.cpp, before publishing to DMA.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_check_fifo(
    picture: Option<&Picture>,
    buffers: Option<&Buffers>,
    fifo: *const u64,
) -> bool {
    let (Some(picture), Some(buffers)) = (picture, buffers) else {
        return false;
    };
    if fifo.is_null()
        || !fifo.is_aligned()
        || picture.commands == 0
        || u64::from(picture.commands) > buffers.fifo.size / 8
    {
        return false;
    }
    // SAFETY: A u32 count of u64 entries fits isize on every supported 64-bit
    // target. The caller supplies one stable allocation as required above. The
    // shared borrow ends before the FIFO is published to the decoder.
    let entries = unsafe { core::slice::from_raw_parts(fifo, picture.commands as usize) };
    check::check_fifo(picture, &buffers.bitstream, entries)
}

// The freestanding staticlib needs a panic handler even when the linker drops it.
#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The AArch64 kernel cannot unwind through the driver. BRK traps
    // without memory access and the loop prevents returning if resumed.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
