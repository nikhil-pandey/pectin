//! Native entry points declared by hevcfe.h and check.h.
#![allow(unsafe_code, reason = "C linkage and the caller-owned FIFO")]

use core::mem::MaybeUninit;
use pectin_hevc_layout::{Buffers, Sizes, Status};
use pectin_hevc_registers::{PHASE1_WRITES, PHASE2_WRITES, Picture, Write, check_fifo, registers};

#[cfg(test)]
mod tests;

/// # Safety
/// If non-null, `output` must point to aligned, exclusively writable storage for
/// one hfe_sizes for the duration of this call. No initialization is required.
// SAFETY: The nullable output and status match hfe_sizes in both hevcfe.h copies.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_sizes(
    width: u32,
    height: u32,
    depth: u32,
    output: Option<&mut MaybeUninit<Sizes>>,
) -> Status {
    write_sizes(width, height, depth, output)
}

fn write_sizes(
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
// comparison fixture owns the picture, map and both arrays during this call.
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
    match registers(
        picture,
        buffers,
        &buffers.fifo,
        &buffers.bitstream,
        one,
        two,
    ) {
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
// comparison fixture holds each record and the command stream until return.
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
    // shared borrow ends before the fixture modifies the next command.
    let entries = unsafe { core::slice::from_raw_parts(fifo, picture.commands as usize) };
    check_fifo(picture, &buffers.bitstream, entries)
}
