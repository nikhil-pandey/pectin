//! Synchronous Metal compute dispatch and the shared compiler state.
#![allow(
    unsafe_code,
    reason = "Borrow caller-owned Metal descriptors and submit through the locked device"
)]

mod bindings;
#[cfg(any(native_pipeline_test, native_mfcs_test))]
pub(crate) use bindings::Bindings;
mod cache;
#[cfg(any(native_pipeline_test, native_mfcs_test))]
pub(crate) use cache::destroy_pipeline;
#[cfg(any(native_texture_test, native_coarsen_test))]
pub(crate) use cache::operations as fixture_operations;
#[cfg(test)]
pub(crate) use creation::parity;
mod creation;
#[cfg(any(native_pipeline_test, native_mfcs_test))]
pub(crate) use creation::{Options as KernelOptions, create_pipeline};
mod metadata;
#[cfg(all(native_pipeline_test, feature = "comparison"))]
pub(crate) use metadata::versions;

/// # Safety
/// Retain the published compute pipeline during every use of its template.
#[cfg(native_pipeline_test)]
pub(crate) unsafe fn template(pipeline: core::ptr::NonNull<c_void>) -> *mut c_void {
    // SAFETY: A published pipeline begins with its complete metadata.
    unsafe { (*pipeline.cast::<metadata::Pipeline>().as_ptr()).template }
}

/// # Safety
/// Retain exclusive access to the scratch mapping from the current dispatch.
#[cfg(native_pipeline_test)]
pub(crate) unsafe fn mapped_grid() -> *const [u32; 3] {
    // SAFETY: PARAM_GRID starts at byte zero of the mapped parameter block.
    unsafe { (**startup::state().scratch).map.cast() }
}

pub(crate) use metadata::Pipeline;
#[cfg(native_mfcs_test)]
pub(crate) use metadata::set_exact_sampling;
pub(crate) use metadata::{Argument, argument};
pub(crate) mod startup;
mod submission;
mod tile;
#[cfg(native_variant_test)]
mod variant_test;

use crate::compiler::{self, RunResult};
use crate::pass_ffi::pending::Pending;
use crate::shadow_ffi::{Compute, Output, acquisition};
use core::cell::Cell;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;
use pectin_graphics_v3d::compiler::{ComputeDispatch, now_ns, record_compute};

// SAFETY: stdlib.h and stdio.h. All variadic arguments follow C promotion.
unsafe extern "C" {
    fn getenv(name: *const c_char) -> *const c_char;
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
    pub(crate) fn calloc(count: usize, size: usize) -> *mut c_void;
    pub(crate) fn free(ptr: *mut c_void);
    pub(crate) fn snprintf(out: *mut c_char, capacity: usize, format: *const c_char, ...) -> c_int;
}

use crate::compiler::Usage;

use crate::compiler::pipeline::{self, Properties};

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Properties>() == 24 && align_of::<Properties>() == 8);
    assert!(offset_of!(Properties, advertised) == 0 && offset_of!(Properties, capacity) == 4);
    assert!(offset_of!(Properties, reported) == 8 && offset_of!(Properties, execution_width) == 12);
    assert!(offset_of!(Properties, imageblock) == 16);
};

use crate::pass::Texture;
use crate::texture::{SLOTS, Sampler};
use crate::texture_ffi::{bound_sampler, bound_texture, inline_samplers};
use core::mem::MaybeUninit;

use crate::compiler::dispatch::{Dispatch, Driver, Outcome, bind_units};
use crate::shadow::JobView;
use crate::tmu_ffi::ComputeResources;

use crate::compiler::prepare::{self, VariantKey};
use crate::pass::Diagnostic;

// SAFETY: compiler_abi.c calls Mesa's architecture-specific half-float conversion.
unsafe extern "C" {
    pub(crate) fn pectin_cs_half_to_float(value: u16) -> f32;
}

/// # Safety
/// Enter unlocked with a stable device. A null pipeline means unavailable.
/// Otherwise supply readable group counts through the first zero. For
/// nonempty work supply a published kernel with initialized usage,
/// three local dimensions and either null or three grid dimensions. Keep
/// them and all projected inputs aligned, live and immutable through binding.
/// A valid plan requires a live binding table. Pending work also supplies
/// the handle, VA and ownership flag of each slot inspected during waits.
/// For each active slot, lend initialized memory sizes, binding flags and
/// bound descriptors with their AIR dimensions. Initialize the declared
/// inline sampler prefix. Keep the diagnostic exclusive and prevent any
/// reentry or unwinding through submission. Supply a writable first
/// diagnostic byte even if the capacity is zero. While the
/// device lock is held, retain all buffers and allow exclusive access to
/// mapped scratch and the variants selected for submission.
/// Each declared buffer initializes the fields required by Bindings::buffer.
/// Nonempty uploads remain readable and disjoint from scratch. Address-reading
/// pipelines supply the list required by bind_used.
/// A ready pipeline retains a NUL-terminated name through submission.
pub(crate) unsafe fn dispatch_compute(
    pipeline: *mut c_void,
    source: *const bindings::Bindings,
    groups: *const [u32; 3],
    local: *const [u32; 3],
    grid: *const [u32; 3],
    message: *mut u8,
    capacity: usize,
) -> c_int {
    // SAFETY: Clear the first writable byte before any readiness checks.
    unsafe { message.write(0) };
    let state = startup::state();
    let pipeline = pipeline.cast::<metadata::Storage>();
    // SAFETY: A non-null pipeline retains the published prefix. Backend
    // replacement does not race this call. No binding is read at this point.
    let available = !pipeline.is_null() && unsafe { *state.ready };
    let name = if available {
        // SAFETY: The published kernel name is terminated and stationary.
        unsafe { (&raw const (*pipeline).metadata.name).cast() }
    } else {
        c"mfcs".as_ptr()
    };
    let error = message.cast::<c_char>();
    let mut diagnostic = Diagnostic { text: [0; 192] };
    let complete = prepare::dispatch(
        available,
        // SAFETY: Read at most three counts, stopping at the first zero.
        |axis| unsafe { *groups.cast::<u32>().add(axis) },
        // SAFETY: Only a ready, nonempty request reaches these fields.
        || unsafe { (&(*pipeline).metadata.usage, *local, grid.as_ref().copied()) },
        |dispatch, key| {
            // SAFETY: Only a valid plan reaches the complete AIR record
            // and binding table. Inactive binding slots stay uninitialized.
            let (info, bindings) = unsafe { (&(*pipeline).metadata.info, &*source) };
            let shared = if info.threadgroup_mask() != 0 {
                // SAFETY: The pipeline retains its live Mesa template.
                unsafe { (*pipeline).metadata.static_shared() }
            } else {
                0
            };
            // SAFETY: Only declared imageblock and dynamic lengths are read.
            let memory = unsafe { bindings.memory(info, shared, *dispatch.local) };
            key.bind(
                memory,
                |stage| {
                    // Memory validation precedes all inline sampler reads.
                    let words = info.inline_sampler_bits().map(MaybeUninit::new);
                    // SAFETY: AIR initializes the entire table. Mesa converts
                    // only the selected sampler prefix.
                    let inline = unsafe {
                        inline_samplers(&words, info.inline_sampler_count(), |bits| {
                            pectin_cs_half_to_float(bits)
                        })
                    };
                    stage.compute(
                        dispatch,
                        // SAFETY: Only selected slots are read. Bound slots
                        // include their AIR dimension and initialized texture.
                        |slot| unsafe {
                            bound_texture(
                                &bindings.textures[slot],
                                &MaybeUninit::new(info.texture_dimensions()[slot]),
                            )
                        },
                        // SAFETY: Selected samplers have an initialized flag
                        // and valid ones provide the complete descriptor.
                        |slot| unsafe { bound_sampler(&bindings.samplers[slot]) },
                        inline,
                    )
                },
                // SAFETY: Only the validated bound slot whose format or
                // layout failed is inspected. Missing bindings need no fields.
                |slot| unsafe { bindings.textures[slot].assume_init_ref() },
            )
        },
        |plan, key| {
            let submit = |state: &startup::State| {
                // SAFETY: The locked device, pipeline prefix and binding tables
                // remain live until all synchronous submissions have finished.
                let (metadata, bindings) = unsafe { (&(*pipeline).metadata, &*source) };
                let queue = state.pending.queue;
                // SAFETY: The compiler lock pins the currently selected IOKit client.
                let (overlap, queued) = unsafe { queue.compute_overlap() };
                let launch = Dispatch {
                    usage: metadata.usage,
                    buffers: metadata.info.buffer_mask(),
                    reads_addresses: metadata.info.reads_addresses(),
                    boxes: plan.count,
                };
                let copies = acquisition::Job::dispatch(queue);
                let mut dispatch = MaybeUninit::<ComputeDispatch>::uninit();
                let mut slots: [Compute; SLOTS] = core::array::from_fn(|_| Compute::default());
                let shadows = slots.as_mut_ptr();
                let job = submission::Submission {
                    pipeline,
                    dispatch: dispatch.as_mut_ptr(),
                    shadows,
                    output: Output::compute(shadows, message, capacity),
                    variants: core::array::from_fn(|_| Cell::new(ptr::null_mut())),
                };
                let output = &job.output;
                let allocations = Cell::new(bindings::Used::default());
                let upload = |used| {
                    // SAFETY: Every box has compiled, so the first variant and
                    // exclusive scratch are available under the lock.
                    let mut inputs = unsafe { job.resources(state, bindings) };
                    // SAFETY: Only the validated texture slots contribute parameters.
                    unsafe { inputs.upload(used, &plan.grid) };
                    (inputs.count, inputs)
                };
                let textures = |inputs: &ComputeResources, count, used, shadows: &mut u32| {
                    bind_units(
                        count,
                        shadows,
                        |unit| {
                            // SAFETY: The compiled prefix, sampler keys and selected
                            // textures stay live through the entire locked dispatch.
                            let selected = unsafe { inputs.binding(unit, used) };
                            let (texture, binding, format) = match selected {
                                Ok(binding) => binding,
                                Err(slot) => {
                                    // SAFETY: The request retains its terminated pipeline
                                    // name and a disjoint writable error through unlock.
                                    unsafe {
                                        snprintf(
                                            inputs.error,
                                            inputs.capacity,
                                            c"%s: texture %u format unsupported for TMU".as_ptr(),
                                            name,
                                            u32::from(slot),
                                        );
                                    }
                                    return None;
                                }
                            };
                            let view = JobView::new(texture, format);
                            Some((view, binding.needs_mips, (texture, binding, format)))
                        },
                        |unit, slot, acquire, levels, (texture, binding, format)| {
                            if acquire {
                                let mut effective = *texture;
                                effective.levels = levels;
                                // SAFETY: A new slot belongs exclusively to this unit.
                                // The immediate copy completes before publication.
                                if unsafe { copies.compute(&effective, format, slot, output) }
                                    .is_null()
                                {
                                    return false;
                                }
                            }
                            // SAFETY: This slot owns a completed copy, new or shared.
                            unsafe { job.bind(unit, slot, &binding) };
                            true
                        },
                    )
                };
                // SAFETY: The compiler lock covers the pending queue until unlock.
                let pending = unsafe { Pending::locked(state.pending) };
                let mut prepare = |step, index, read| {
                    use compiler::Preparation::*;
                    match step {
                        Drain => pending.drain(),
                        Buffer | Texture => {
                            // SAFETY: The pending walk supplies the three access
                            // fields for every inspected buffer and texture.
                            pending.wait(unsafe { bindings.access(step, index, read) });
                        }
                        Compile => {
                            key.select(plan, index);
                            // SAFETY: Resolve one planned box under the compiler lock.
                            // The cursor drops its key borrow before the next box.
                            return unsafe { job.resolve(index, key) };
                        }
                    }
                    true
                };
                let start = Cell::new(0);
                let finish = |step, index, result: RunResult| {
                    use compiler::SubmitStep::*;
                    match step {
                        Begin => start.set(now_ns()),
                        Record => {
                            if result.ok == 0 {
                                let [x, y, z] = plan.groups;
                                let [lx, ly, lz] = plan.whole;
                                // SAFETY: The ready dispatch retains its writable error
                                // span and name under the lock. Read the device status
                                // before stopping the timer. Promote the estimate to
                                // double for the native rounding and formatting rules.
                                unsafe {
                                    snprintf(
                                    error, capacity,
                                    c"%s: CSD submit failed (kr 0x%x) in slice %u, %ux%ux%u x local %ux%ux%u, %.0f us per group".as_ptr(),
                                    name, queue.last_status(), result.slices, x, y, z,
                                    lx, ly, lz, f64::from(result.us_per_wg),
                                );
                                }
                            }
                            let ns = now_ns().wrapping_sub(start.get());
                            // SAFETY: Only a ready, bound dispatch can reach Record.
                            let name = unsafe { CStr::from_ptr(name) };
                            record_compute(ns, Some(name));
                        }
                        // SAFETY: Each acquired slot transfers its pin or buffer once.
                        ReleaseShadow => unsafe {
                            pending.cache().release(output.compute_hold(index), true)
                        },
                        // SAFETY: Each array transfers once after final submission,
                        // including when either allocation failed.
                        FreeBuffers => unsafe { allocations.take().release() },
                        Invalidate => {
                            // SAFETY: Successful dispatch retains the writable textures.
                            if let Some((handle, sid)) = unsafe { bindings.written(index) } {
                                pending.cache().invalidate(handle, sid);
                            }
                        }
                        LogDispatch => {
                            let [x, y, z] = plan.groups;
                            let [lx, ly, lz] = plan.whole;
                            let suffix = if result.slices > plan.count {
                                c" sliced"
                            } else {
                                c""
                            };
                            // SAFETY: The retained name and suffix are terminated.
                            // Use the dimensions published to the descriptor and
                            // the original unsigned long long timing argument.
                            unsafe {
                                (state.log)(
                                    c"mfcs: %s dispatched %ux%ux%u x local %ux%ux%u (%llu us)%s"
                                        .as_ptr(),
                                    name,
                                    x,
                                    y,
                                    z,
                                    lx,
                                    ly,
                                    lz,
                                    result.us,
                                    suffix.as_ptr(),
                                );
                            }
                        }
                        LogTexture => {
                            let t = bindings.textures[index as usize].as_ptr();
                            // SAFETY: Successful submission retains the active
                            // texture prefix. No unused mip fields are read.
                            unsafe {
                                (state.log)(
                                c"mfcs:   texture %u: BO %u va 0x%x+%u %ux%u pitch %u format %u"
                                    .as_ptr(),
                                index,
                                (*t).handle,
                                (*t).va,
                                (*t).offset,
                                (*t).width,
                                (*t).height,
                                (*t).pitch,
                                (*t).pixel_format,
                            );
                            }
                        }
                        // SAFETY: The diagnostic remains terminated through unlock.
                        LogError => unsafe { (state.log)(c"mfcs: %s".as_ptr(), error) },
                    }
                };
                let driver = Driver {
                    prepare: &mut prepare,
                    params: &upload,
                    // SAFETY: Only declared slots supply buffer input fields.
                    buffer: &|_, i| unsafe { bindings.buffer(i) },
                    // SAFETY: Scratch reserves every copy and clear, and the
                    // compiler lock keeps the dispatch and wrappers exclusive.
                    bind_buffer: &|job, i, binding| unsafe {
                        bindings.bind_buffer(job, name, i, binding)
                    },
                    // SAFETY: Each active, validated storage slot has a dedicated wrapper.
                    bind_storage: &|job, i| unsafe { bindings.bind_storage(job, i) },
                    // SAFETY: Only address-reading pipelines reach this call.
                    bind_used: &|job| unsafe { bindings.bind_used(job, &allocations) },
                    bind_units: &textures,
                    publish: &|job, mask, units| {
                        // SAFETY: The native descriptor stays exclusive through
                        // publication, including partial masks on binding failure.
                        unsafe { (*job.dispatch).publish(mask, units, plan.groups) };
                        job.logging
                    },
                    run_box: &|index| {
                        // SAFETY: The selected variant retains its launch and all
                        // bindings until timing is recorded, including on failure.
                        unsafe { job.run(state.device, queue, index, plan.boxes[index as usize]) }
                    },
                    finish: &finish,
                };
                launch.run(overlap, queued, driver)
            };
            // SAFETY: Enter unlocked. The synchronous closure keeps all
            // references inside the lock and cannot unwind or reenter it.
            let result = unsafe { startup::locked(submit) };
            // SAFETY: The caller retains the diagnostic's first byte after unlock.
            let diagnosed = unsafe { *error != 0 };
            if matches!(result, Outcome::NoVariant) && diagnosed {
                Outcome::Failed
            } else {
                result
            }
        },
        &mut diagnostic,
    );
    if diagnostic.text[0] != 0 {
        // SAFETY: The raw pipeline name and bounded diagnostic are terminated.
        // Caller-owned output remains writable after unlocking.
        unsafe {
            snprintf(
                error,
                capacity,
                c"%s: %s".as_ptr(),
                name,
                diagnostic.text.as_ptr().cast::<c_char>(),
            );
        }
    }
    complete.into()
}

/// # Safety
/// Supply the published kernel and conditional inputs required by dispatch_compute.
// SAFETY: Sole Metal compute dispatch entry declared in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_dispatch(
    pipeline: *mut c_void,
    source: *const bindings::Bindings,
    groups: *const [u32; 3],
    local: *const [u32; 3],
    grid: *const [u32; 3],
    error: *mut u8,
    capacity: usize,
) -> c_int {
    // SAFETY: Metal retains the descriptors and the exclusive diagnostic.
    unsafe { dispatch_compute(pipeline, source, groups, local, grid, error, capacity) }
}
