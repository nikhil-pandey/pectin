//! Explicit visibility requests and draws share each pass's counter blocks.
//! Selection runs under the compiler lock, including device allocations.

use super::Record;
use crate::compiler_ffi::{calloc, startup};
use crate::pass::{self, COUNTER_BYTES, COUNTERS, MAX_COUNTERS};
use core::ffi::{c_int, c_void};
use pectin_graphics_layout::transfer::Buffer;
use pectin_graphics_v3d::compiler as v3d;

const _: () = assert!(MAX_COUNTERS == 32768 && COUNTERS == 1024 && COUNTER_BYTES == 65536);

/// # Safety
/// Lend an open pass under the compiler lock and a disjoint writable error
/// span. Keep each allocated buffer alive until pass completion.
unsafe fn select(
    pass: *mut Record,
    offset: u32,
    error: *mut u8,
    capacity: usize,
) -> Option<(*mut Buffer, u32)> {
    // SAFETY: The encoder owns the pass's result registration.
    let (results, size) = unsafe { ((*pass).vis_results, (*pass).vis_size) };
    let Some(counter) = pass::counter(offset, size).filter(|_| !results.is_null()) else {
        // SAFETY: The caller lends capacity writable bytes for errors.
        unsafe {
            super::report(
                error,
                capacity,
                format_args!(
                    "visibility result at offset {offset}: no 8 bytes for it in the pass's result buffer"
                ),
            )
        };
        return None;
    };
    // SAFETY: The locked pass owns one zeroed mode byte per result and
    // retains even unmapped allocations for cleanup. Only a freshly mapped
    // counter block needs clearing before the first GPU use.
    let (modes, bo) = unsafe {
        if (*pass).vis_mode.is_null() {
            (*pass).vis_mode = calloc(MAX_COUNTERS, 1).cast();
        }
        let modes = (*pass).vis_mode;
        let index = counter.buffer as usize;
        let mut bo = (*pass).vis_bo[index];
        if !modes.is_null() && bo.is_null() {
            bo = v3d::create_buffer(
                startup::state().device,
                COUNTER_BYTES as u32,
                c"mfrp_counters",
                true,
            )
            .cast();
            (*pass).vis_bo[index] = bo;
            if !bo.is_null() && !(*bo).map.is_null() {
                (*bo).map.cast::<u8>().write_bytes(0, COUNTER_BYTES);
            }
        }
        (modes, bo)
    };
    // SAFETY: Non-null entries remain live through pass release.
    if modes.is_null() || bo.is_null() || unsafe { (*bo).map.is_null() } {
        // SAFETY: Error storage is disjoint from the pass.
        unsafe {
            super::report(
                error,
                capacity,
                format_args!("out of GPU memory for visibility results"),
            )
        };
        return None;
    }
    Some((bo, counter.offset))
}

/// # Safety
/// Lend the active draw's counter fields exclusively and meet select's
/// locked pass and error storage requirements.
pub(super) unsafe fn bind(
    pass: *mut Record,
    draw: *mut c_void,
    offset: u32,
    error: *mut u8,
    capacity: usize,
) -> bool {
    // SAFETY: The draw starts unbound, including on allocation failure.
    // Its pass owns every selected buffer through GPU completion.
    unsafe {
        v3d::set_draw_counter(draw, None);
        let Some(counter) = select(pass, offset, error, capacity) else {
            return false;
        };
        v3d::set_draw_counter(draw, Some(counter));
    }
    true
}

/// # Safety
/// Enter unlocked with an open pass and a disjoint writable error span.
pub(crate) unsafe fn count_at(
    pass: *mut Record,
    offset: u32,
    boolean: bool,
    error: *mut u8,
    capacity: usize,
) -> bool {
    // SAFETY: Selection and mode publication are serialized. A successful
    // selection proves this result fits the initialized mode table.
    unsafe {
        startup::locked(|_| {
            if select(pass, offset, error, capacity).is_none() {
                return false;
            }
            *(*pass).vis_mode.add(offset as usize / 8) = pass::visibility_mode(boolean);
            true
        })
    }
}

/// # Safety
/// Lend the encoder's result registration exclusively and retain the
/// writable output span through pass completion, or supply a null result.
pub(crate) unsafe fn set_visibility(pass: *mut Record, results: *mut u8, size: usize, add: bool) {
    // SAFETY: Only this encoder can change the registration.
    unsafe {
        (*pass).vis_results = results;
        (*pass).vis_size = size;
        (*pass).vis_add = add;
    }
}

/// # Safety
/// Meet set_visibility's result lifetime and encoder ownership contract.
// SAFETY: Sole implementation of the Metal registration entry in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pass_set_visibility(
    pass: *mut Record,
    results: *mut u8,
    size: usize,
    add: c_int,
) {
    // SAFETY: The encoder retains the result storage.
    unsafe { set_visibility(pass, results, size, add != 0) };
}

/// # Safety
/// Enter unlocked with a live encoder and a disjoint writable error span.
// SAFETY: Sole implementation of the Metal visibility request in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pass_count_at(
    pass: *mut Record,
    offset: u32,
    boolean: c_int,
    error: *mut u8,
    capacity: usize,
) -> c_int {
    // SAFETY: The native encoder owns this open pass and diagnostic span.
    unsafe { count_at(pass, offset, boolean != 0, error, capacity) }.into()
}
