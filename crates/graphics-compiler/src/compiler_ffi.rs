//! Synchronous Metal callbacks and value records from graphics/compiler/mfcs_dispatch.h.
#![allow(
    unsafe_code,
    reason = "C exports and the caller-owned compute submission callback"
)]

use crate::compiler::{self, Plan, RunResult, Slice, WorkgroupBox};
use core::ffi::c_void;

#[repr(C)]
struct Size {
    axis: [u32; 3],
}

const _: () = {
    assert!(size_of::<Size>() == 12 && align_of::<Size>() == 4);
    assert!(core::mem::offset_of!(Size, axis) == 0);
};

// SAFETY: Unique implementation of the value-only pectin_cs_plan ABI.
#[unsafe(no_mangle)]
extern "C" fn pectin_cs_plan(
    groups: Size,
    threads: Size,
    grid: Size,
    bounded: bool,
    retile_ok: bool,
    coarsen_ok: bool,
    has_barrier: bool,
) -> Plan {
    compiler::plan(
        groups.axis,
        threads.axis,
        bounded.then_some(grid.axis),
        retile_ok,
        coarsen_ok,
        has_barrier,
    )
}

type Submit = unsafe extern "C" fn(*mut c_void, Slice, *mut u64) -> bool;

/// # Safety
/// The caller must supply live, non-unwinding callbacks and a valid submission
/// context for this call. Submit writes the elapsed microseconds on success and
/// must not retain the time pointer. Decay must accept any two float values.
// SAFETY: Unique implementation of pectin_cs_run in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_run(
    region: WorkgroupBox,
    physical: Size,
    uneven: bool,
    us_per_wg: f32,
    peak_us: f32,
    submit: Submit,
    context: *mut c_void,
    decay: extern "C" fn(f32, f32) -> f32,
) -> RunResult {
    compiler::run(
        region,
        physical.axis,
        uneven,
        us_per_wg,
        peak_us,
        |slice| {
            let mut us = 0;
            // SAFETY: The caller guarantees a live callback and context. The time
            // slot is aligned, exclusive and valid until this callback returns.
            let ok = unsafe { submit(context, slice, &mut us) };
            ok.then_some(us)
        },
        |old, top| decay(old, top),
    )
}

// SAFETY: Unique scalar export declared in mfcs_dispatch.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_image_end(base: u32, width: u32, height: u32, bytes: u32) -> u32 {
    compiler::image_end(base, width, height, bytes)
}

/// # Safety
/// Both arrays must be readable for the duration of the call at each
/// active slot. Inactive slots need not have been initialized.
// SAFETY: Unique definition matching mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_memory(
    block: compiler::ImageBlock,
    threads: Size,
    shared: u32,
    mask: u32,
    bound: *const u32,
    required: *const u32,
) -> compiler::Memory {
    compiler::memory(block, threads.axis, shared, mask, |slot| {
        // SAFETY: Only active slots below MFCS_MAX_TG_BUFFERS are queried.
        unsafe { (*bound.add(slot), *required.add(slot)) }
    })
}

/// # Safety
/// Lend the aligned, initialized length array in the variant key for the call.
// SAFETY: Unique definition matching mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_place(
    shared: u32,
    lengths: &[u16; compiler::BUFFERS],
) -> compiler::Placement {
    compiler::place(shared, lengths)
}
