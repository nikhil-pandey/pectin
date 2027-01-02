//! Synchronous Metal callbacks and value records from graphics/compiler/mfcs_dispatch.h.
#![allow(
    unsafe_code,
    reason = "C exports and the caller-owned compute submission callback"
)]

mod bindings;
#[cfg(native_pipeline_test)]
pub(crate) use bindings::Bindings;
mod cache;
#[cfg(feature = "comparison")]
mod comparison;
mod creation;
mod metadata;
#[cfg(all(native_pipeline_test, feature = "comparison"))]
pub(crate) use metadata::Argument;
mod tile;
#[cfg(native_variant_test)]
mod variant_test;

use crate::compiler::{self, RunResult, Slice, WorkgroupBox};
use crate::pass_ffi::pending::{self, Pending};
use crate::shadow_ffi::Output;
use core::cell::Cell;
use core::ffi::{CStr, c_char, c_int, c_void};

// SAFETY: stdlib.h and stdio.h. All variadic arguments follow C promotion.
unsafe extern "C" {
    fn getenv(name: *const c_char) -> *const c_char;
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
    pub(crate) fn free(ptr: *mut c_void);
    pub(crate) fn snprintf(out: *mut c_char, capacity: usize, format: *const c_char, ...) -> c_int;
}

#[repr(C)]
struct Size {
    axis: [u32; 3],
}

const _: () = {
    assert!(size_of::<Size>() == 12 && align_of::<Size>() == 4);
    assert!(core::mem::offset_of!(Size, axis) == 0);
};

type Submit = unsafe extern "C" fn(*mut c_void, Slice, *mut u64) -> bool;

#[repr(C)]
struct Launch {
    region: WorkgroupBox,
    physical: Size,
    us_per_wg: f32,
    peak_us: f32,
    uneven: bool,
    context: *mut c_void,
    submit: Option<Submit>,
    device: *mut c_void,
    last_us: Option<extern "C" fn() -> u64>,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Launch>() == 104 && align_of::<Launch>() == 8);
    assert!(offset_of!(Launch, region) == 0 && offset_of!(Launch, physical) == 44);
    assert!(offset_of!(Launch, us_per_wg) == 56 && offset_of!(Launch, peak_us) == 60);
    assert!(offset_of!(Launch, uneven) == 64 && offset_of!(Launch, context) == 72);
    assert!(offset_of!(Launch, submit) == 80 && offset_of!(Launch, device) == 88);
    assert!(offset_of!(Launch, last_us) == 96);
};

fn run_box(
    launch: Launch,
    submit: impl Fn(&Launch, Slice) -> Option<u64>,
    decay: impl FnOnce(f32, f32) -> f32,
) -> RunResult {
    compiler::run(
        launch.region,
        launch.physical.axis,
        launch.uneven,
        launch.us_per_wg,
        launch.peak_us,
        |slice| submit(&launch, slice),
        decay,
    )
}

/// # Safety
/// Retain the device, compiled pipeline, bindings and exclusive dispatch
/// descriptor through synchronous submission. The comparison submit hook
/// may replace these with its own context. Callbacks cannot unwind, retain
/// temporaries or reenter the compiler.
unsafe fn submit_slice(launch: &Launch, slice: Slice) -> Option<u64> {
    #[cfg(feature = "comparison")]
    if launch.submit.is_some() {
        // SAFETY: The dispatch comparison owns its synthetic trace
        // through this synchronous callback.
        return unsafe { comparison::submit_slice(launch, slice) };
    }
    let elapsed = launch.last_us?;
    // SAFETY: The compiler lock protects the complete descriptor
    // and per-device scratch slots through the final slice.
    let ok = unsafe {
        pectin_graphics_v3d::compiler::run_slice(
            launch.device,
            launch.context,
            slice.base,
            slice.groups,
            slice.not_first != 0,
            slice.not_last != 0,
            #[cfg(all(native_pipeline_test, feature = "comparison"))]
            crate::pipeline_test::partial_groups::observe,
            #[cfg(not(all(native_pipeline_test, feature = "comparison")))]
            |_| {},
        )
    };
    ok.then(|| elapsed())
}

/// # Safety
/// Hold the compiler lock and supply a live dispatch context, a compiled
/// variant for each box, and exactly the acquired prefix of the shadow array.
/// Both callbacks must run synchronously without unwinding. The box callback
/// retains all resources. The step callback releases only the indicated
/// shadow or buffer arrays and must leave the other context fields live.
// SAFETY: Unique implementation of pectin_cs_finish in mfcs_dispatch.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_finish(
    ready: bool,
    boxes: u32,
    shadows: u32,
    writes: u32,
    used: u32,
    logging: bool,
    context: *mut c_void,
    run_box: unsafe extern "C" fn(*mut c_void, u32) -> RunResult,
    apply: unsafe extern "C" fn(*mut c_void, compiler::SubmitStep, u32, RunResult),
) -> bool {
    compiler::Submission {
        ready,
        boxes,
        shadows,
        writes,
        log_textures: logging.then_some(used),
    }
    .finish(
        // SAFETY: Only compiled indices are selected, before releasing any bindings.
        |index| unsafe { run_box(context, index) },
        // SAFETY: Each acquired shadow is released once, then both allocations.
        // Later callbacks use only live textures and diagnostic fields.
        |step, index, total| unsafe { apply(context, step, index, total) },
    )
}

use crate::compiler::Usage;

use crate::compiler::pipeline::Properties;

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Properties>() == 24 && align_of::<Properties>() == 8);
    assert!(offset_of!(Properties, advertised) == 0 && offset_of!(Properties, capacity) == 4);
    assert!(offset_of!(Properties, reported) == 8 && offset_of!(Properties, execution_width) == 12);
    assert!(offset_of!(Properties, imageblock) == 16);
};

/// # Safety
/// Lend the immutable usage recorded before publishing this pipeline,
/// or pass null for a built-in kernel with no AIR template.
#[cfg(feature = "comparison")]
// SAFETY: The comparison fixture lends the scan result for this query.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_properties(
    usage: Option<&Usage>,
    pixel_bytes: u32,
    requested: usize,
    width: usize,
    height: usize,
) -> Properties {
    pipeline::properties(usage, pixel_bytes, requested, width, height)
}

use crate::pass::Texture;
use crate::texture::{INLINE, SLOTS, Sampler};
use crate::texture_ffi::{bound_sampler, bound_texture, inline_samplers};
use core::mem::MaybeUninit;

use crate::compiler::dispatch::{Dispatch, Driver, Outcome, bind_units};
use crate::shadow::JobView;
use crate::texture::tmu::Binding;
use crate::tmu_ffi::ComputeResources;

use crate::compiler::prepare::{self, VariantKey};
use crate::pass::Diagnostic;

// Mesa projects only the AIR declarations and template shared size.
// Binding fields remain untouched until the workgroup plan is valid.
#[repr(C)]
#[derive(Clone, Copy)]
struct Inputs {
    block: compiler::ImageBlock,
    shared: u32,
    mask: u32,
    required: *const u32,
    inline_count: *const u32,
    dimensions: *const [MaybeUninit<u8>; SLOTS],
    bits: *const [MaybeUninit<u64>; INLINE],
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Inputs>() == 72 && align_of::<Inputs>() == 8);
    assert!(offset_of!(Inputs, block) == 0 && offset_of!(Inputs, shared) == 28);
    assert!(offset_of!(Inputs, mask) == 32 && offset_of!(Inputs, required) == 40);
    assert!(offset_of!(Inputs, inline_count) == 48 && offset_of!(Inputs, dimensions) == 56);
    assert!(offset_of!(Inputs, bits) == 64);
};

/// # Safety
/// A null usage means unavailable. Otherwise supply readable group counts
/// through the first zero. For nonempty work supply an initialized usage,
/// three local dimensions and either null or three grid dimensions. Keep
/// them and all projected inputs aligned, live and immutable through binding.
/// A valid plan requires a live binding table. Pending work also supplies
/// the handle, VA and ownership flag of each slot inspected during waits.
/// For each active slot, lend initialized memory sizes, binding flags and
/// bound descriptors with their AIR dimensions. Initialize the declared
/// inline sampler prefix. Keep the native context live, the diagnostic
/// exclusive and all callbacks synchronous and non-unwinding. Supply a
/// writable first diagnostic byte even if the capacity is zero. Lock grants
/// exclusive resources until unlock. Each lookup borrows the current box key
/// only until resolution and supplies the cursor and output required by
/// cache::Request::resolve. Selected boxes lend writable timing fields
/// through submission and retain their program and descriptor until unlock.
/// After preparation, resources lends the first variant's complete unit
/// prefix, descriptor tables, initialized keys, 64 KiB mapped scratch, 47
/// exclusive wrappers, a writable dispatch and a disjoint error buffer.
/// Each declared buffer initializes the fields required by Bindings::buffer.
/// Nonempty uploads remain readable and disjoint from scratch. Address-reading
/// pipelines supply the list required by bind_used. The shadow job lends one exclusive
/// slot per acquired texture until release. Bind_unit consumes the borrowed
/// sampler binding immediately after the shadow is ready.
/// A ready pipeline retains a NUL-terminated name through submission.
// SAFETY: Sole implementation of pectin_cs_dispatch in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_dispatch(
    usage: *const Usage,
    source: *const bindings::Bindings,
    name: *const c_char,
    groups: *const u32,
    local: *const [u32; 3],
    grid: *const [u32; 3],
    context: *mut c_void,
    inputs: unsafe extern "C" fn(*mut c_void) -> Inputs,
    half_to_float: extern "C" fn(u16) -> f32,
    lock: unsafe extern "C" fn(*mut c_void) -> Locked,
    unlock: unsafe extern "C" fn(),
    ops: &LaunchOps,
    begin: unsafe extern "C" fn(*mut c_void, u32, &VariantKey) -> cache::Request,
    variants: &cache::Ops,
    queue: &pending::Ops,
    resources: unsafe extern "C" fn(*mut c_void) -> ComputeResources,
    output: &Output,
    shadow_ops: &crate::shadow_ffi::acquisition::Ops,
    bind_unit: unsafe extern "C" fn(*mut c_void, u32, u32, &Binding),
) -> bool {
    let copies = crate::shadow_ffi::acquisition::Job {
        // Only render jobs use the pass context to create wrappers.
        context: core::ptr::null_mut(),
        ops: shadow_ops,
    };
    let (error, capacity) = output.diagnostic();
    let mut diagnostic = Diagnostic { text: [0; 192] };
    let complete = prepare::dispatch(
        !usage.is_null(),
        // SAFETY: Read at most three counts, stopping at the first zero.
        |axis| unsafe { *groups.add(axis) },
        // SAFETY: Only a ready, nonempty request reaches these fields.
        || unsafe { (&*usage, *local, grid.as_ref().copied()) },
        |dispatch, key| {
            // SAFETY: A valid workgroup plan allows the native projection.
            let input = unsafe { inputs(context) };
            // SAFETY: The validated request supplies its tables. Inactive
            // fields remain MaybeUninit throughout the dispatch.
            let bindings = unsafe { &*source };
            // SAFETY: Only declared imageblock and dynamic lengths are read.
            let memory = unsafe { bindings.memory(input, *dispatch.local) };
            key.bind(
                memory,
                |stage| {
                    // SAFETY: Only after memory validation may we read the
                    // inline prefix.
                    let inline = unsafe {
                        inline_samplers(&*input.bits, *input.inline_count, |bits| {
                            half_to_float(bits)
                        })
                    };
                    stage.compute(
                        dispatch,
                        // SAFETY: Only selected slots are read. Bound slots
                        // include their AIR dimension and initialized texture.
                        |slot| unsafe {
                            bound_texture(&bindings.textures[slot], &(*input.dimensions)[slot])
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
            // SAFETY: The live submission acquires exclusive device access.
            let locked = unsafe { lock(context) };
            // SAFETY: The binding tables remain live until the lock is released.
            let bindings = unsafe { &*source };
            let allocations = Cell::new(bindings::Used::default());
            let upload = |used| {
                // SAFETY: Every box has compiled, so the first variant and
                // exclusive scratch are available under the lock.
                let mut inputs = unsafe { resources(context) };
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
                            if unsafe { copies.compute(&effective, format, slot, output) }.is_null()
                            {
                                return false;
                            }
                        }
                        // SAFETY: This slot owns a completed copy, new or shared.
                        unsafe { bind_unit(context, unit, slot, &binding) };
                        true
                    },
                )
            };
            // SAFETY: The compiler lock covers the pending queue until unlock.
            let pending = unsafe { Pending::locked(queue) };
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
                        let request = unsafe { begin(context, index, key) };
                        // SAFETY: No other callback uses this cursor or output.
                        return unsafe { request.resolve(key, variants) };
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
                                    name, (ops.last_status)(), result.slices, x, y, z,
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
                            (ops.log)(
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
                            (ops.log)(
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
                    LogError => unsafe { (ops.log)(c"mfcs: %s".as_ptr(), error) },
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
                    unsafe { (ops.select_box)(context, index).run(plan.boxes[index as usize]) }
                },
                finish: &finish,
            };
            let result = locked.run(plan.count, driver);
            // SAFETY: Every outcome releases the same lock exactly once.
            // The caller retains the diagnostic's first byte after unlock.
            let diagnosed = unsafe {
                unlock();
                *error != 0
            };
            if matches!(result, Outcome::NoVariant) && diagnosed {
                Outcome::Failed
            } else {
                result
            }
        },
        &mut diagnostic,
    );
    if diagnostic.text[0] != 0 {
        let prefix = if usage.is_null() {
            c"mfcs".as_ptr()
        } else {
            name
        };
        // SAFETY: The raw pipeline name and bounded diagnostic are terminated.
        // Caller-owned output remains writable after unlocking.
        unsafe {
            snprintf(
                error,
                capacity,
                c"%s: %s".as_ptr(),
                prefix,
                diagnostic.text.as_ptr().cast::<c_char>(),
            );
        }
    }
    complete
}

#[repr(C)]
struct Selected {
    physical: Size,
    uneven: bool,
    estimate: *mut f32,
    peak: *mut f32,
    context: *mut c_void,
    submit: Option<Submit>,
    device: *mut c_void,
    last_us: extern "C" fn() -> u64,
}

impl Selected {
    /// # Safety
    /// The locked variant lends exclusive timing slots. Its selected program
    /// and descriptor must meet submit_slice's contract for the entire box.
    unsafe fn run(self, region: WorkgroupBox) -> RunResult {
        // SAFETY: The selected variant owns both initialized fields.
        let (us_per_wg, peak_us) = unsafe { (*self.estimate, *self.peak) };
        let launch = Launch {
            region,
            physical: self.physical,
            us_per_wg,
            peak_us,
            uneven: self.uneven,
            context: self.context,
            submit: self.submit,
            device: self.device,
            last_us: Some(self.last_us),
        };
        let result = run_box(
            launch,
            // SAFETY: The descriptor and its bindings remain live through the last slice.
            |job, slice| unsafe { submit_slice(job, slice) },
            compiler::decay,
        );
        // SAFETY: Return timing to the same locked record even on failure.
        unsafe {
            *self.estimate = result.us_per_wg;
            *self.peak = result.peak_us;
        }
        result
    }
}

#[repr(C)]
struct Locked {
    usage: Usage,
    buffers: u32,
    reads_addresses: bool,
    pending: bool,
    queued: bool,
}

#[repr(C)]
struct LaunchOps {
    select_box: unsafe extern "C" fn(*mut c_void, u32) -> Selected,
    last_status: unsafe extern "C" fn() -> u32,
    log: unsafe extern "C" fn(*const c_char, ...),
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Locked>() == 40 && align_of::<Locked>() == 4);
    assert!(offset_of!(Locked, usage) == 0 && offset_of!(Locked, buffers) == 32);
    assert!(offset_of!(Locked, reads_addresses) == 36 && offset_of!(Locked, pending) == 37);
    assert!(offset_of!(Locked, queued) == 38);
    assert!(size_of::<Selected>() == 64 && align_of::<Selected>() == 8);
    assert!(offset_of!(Selected, physical) == 0 && offset_of!(Selected, uneven) == 12);
    assert!(offset_of!(Selected, estimate) == 16 && offset_of!(Selected, peak) == 24);
    assert!(offset_of!(Selected, context) == 32 && offset_of!(Selected, submit) == 40);
    assert!(offset_of!(Selected, device) == 48 && offset_of!(Selected, last_us) == 56);
    assert!(size_of::<LaunchOps>() == 24 && align_of::<LaunchOps>() == 8);
    assert!(offset_of!(LaunchOps, select_box) == 0 && offset_of!(LaunchOps, last_status) == 8);
    assert!(offset_of!(LaunchOps, log) == 16);
};

impl Locked {
    fn run<R>(self, boxes: u32, driver: Driver<'_, R>) -> Outcome {
        Dispatch {
            usage: self.usage,
            buffers: self.buffers,
            reads_addresses: self.reads_addresses,
            boxes,
        }
        .run(self.pending, self.queued, driver)
    }
}

use crate::compiler::pipeline;
use pectin_graphics_v3d::compiler::{now_ns, record_compute};

#[repr(C)]
struct Backend {
    ops: *const c_void,
    backend: *mut c_void,
    device: *mut c_void,
    scratch: *mut *mut pectin_graphics_layout::transfer::Buffer,
    connection: u32,
    supplied: bool,
    initialized: *mut bool,
    ready: *mut bool,
    stream: *mut *mut c_void,
    client: *mut *mut c_void,
    iokit: *const c_void,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Backend>() == 80 && align_of::<Backend>() == 8);
    assert!(offset_of!(Backend, ops) == 0 && offset_of!(Backend, backend) == 8);
    assert!(offset_of!(Backend, device) == 16 && offset_of!(Backend, scratch) == 24);
    assert!(offset_of!(Backend, connection) == 32 && offset_of!(Backend, supplied) == 36);
    assert!(offset_of!(Backend, initialized) == 40 && offset_of!(Backend, ready) == 48);
    assert!(offset_of!(Backend, stream) == 56 && offset_of!(Backend, client) == 64);
    assert!(offset_of!(Backend, iokit) == 72);
};

/// # Safety
/// Hold the compiler lock over the device, pending queue, status flags and
/// slots for the scratch BO, diagnostic stream and active IOKit client.
/// The IOKit operations table identifies a matching native client.
/// Supply either a matching backend and immutable operations table or exclusive
/// IOKit client storage with a borrowed connection. Keep the backend, connection
/// and any log live while the device uses them. Callbacks must return normally
/// without retaining the setup record or reentering the compiler.
// SAFETY: Sole implementation of pectin_cs_initialize in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_initialize(
    setup: &Backend,
    log: unsafe extern "C" fn(*const c_char, ...),
    queue: &pending::Ops,
) -> bool {
    use pectin_graphics_v3d::compiler as v3d;
    // SAFETY: Both flags have static storage and are protected by the lock.
    let (initialized, ready) = unsafe { (*setup.initialized, *setup.ready) };
    compiler::initialize(
        setup.supplied,
        initialized,
        ready,
        || {
            // SAFETY: The old device remains live through the drain and all
            // shadow releases. No new work can enter under the compiler lock.
            let pending = unsafe { Pending::locked(queue) };
            pending.drain();
            pending.cache().clear();
        },
        || {
            // SAFETY: The lock protects the slots throughout setup. Consume
            // getenv's C string immediately and keep a successful stream open.
            // The caller owns any explicitly supplied connection.
            let ok = unsafe {
                *setup.initialized = true;
                if (*setup.stream).is_null() {
                    let path = getenv(c"MFCS_LOG".as_ptr());
                    if !path.is_null() {
                        *setup.stream = fopen(path, c"a".as_ptr());
                    }
                }
                *setup.client = if setup.ops == setup.iokit {
                    setup.backend
                } else {
                    core::ptr::null_mut()
                };
                if setup.supplied {
                    v3d::initialize(setup.device, setup.ops, setup.backend)
                } else {
                    v3d::initialize_iokit(
                        setup.device,
                        setup.backend,
                        setup.connection,
                        *setup.stream,
                    )
                }
            };
            if !ok {
                return false;
            }
            // SAFETY: The new device owns this mapped BO. Preserve its slot
            // even if mapping failed, as in finish_init_locked.
            unsafe {
                let bo = v3d::create_buffer(
                    setup.device,
                    compiler::SCRATCH_BYTES,
                    c"mfcs_scratch",
                    true,
                )
                .cast::<pectin_graphics_layout::transfer::Buffer>();
                *setup.scratch = bo;
                if bo.is_null() || (*bo).map.is_null() {
                    log(c"mfcs: scratch BO allocation failed".as_ptr());
                    return false;
                }
            }
            true
        },
        |ok| {
            // SAFETY: The compiler lock still protects the status slot. The
            // logger consumes an unsigned connection and a terminated string.
            unsafe {
                *setup.ready = ok;
                if !setup.supplied {
                    let status = if ok { c"ready" } else { c"failed" };
                    log(
                        c"mfcs: init conn 0x%x -> %s".as_ptr(),
                        setup.connection,
                        status.as_ptr(),
                    );
                }
            }
        },
        || {
            // SAFETY: The borrowed device is ready and retains its own copy
            // of the directory. The logger consumes a static C string.
            unsafe {
                let status = if v3d::use_user_cache(setup.device) {
                    c"enabled"
                } else {
                    c"unavailable"
                };
                log(c"mfcs: disk cache %s".as_ptr(), status.as_ptr());
            }
        },
    )
}
