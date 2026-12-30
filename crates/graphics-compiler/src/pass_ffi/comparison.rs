//! Synthetic geometry and single-operation queries for the host comparisons.

use super::{Textures, compute_params, params, render_params};
use super::{binding_plan, finish};
use crate::pass::creation::{Descriptor, Surface};
use crate::pass::{Attachment, Diagnostic, Formats, Pass, Target, Texture, V3d};
use crate::render::{self, Color, DrawTarget, MetalStencil, raster};
use crate::resources::{self, Job, Step, retirement};
use crate::resources::{Access, Binding, Pools, Store};
use core::ffi::c_void;
use core::mem::offset_of;
use pectin_graphics_layout::binding::Texture as TextureBinding;

// SAFETY: Unique value-only implementations of the Metal pitch API in mfcs.h.
#[unsafe(no_mangle)]
extern "C" fn mfrp_zs_pitch(width: u32, height: u32) -> u32 {
    V3d.stencil_pitch(width, height, true)
}

// SAFETY: Width and height are passed by value as declared in mfcs.h.
#[unsafe(no_mangle)]
extern "C" fn mfrp_s8_pitch(width: u32, height: u32) -> u32 {
    V3d.stencil_pitch(width, height, false)
}

// SAFETY: Unique scalar query from mfcs.h for the retained Metal encoder.
#[unsafe(no_mangle)]
extern "C" fn mfrp_format_resolves(metal: u32) -> core::ffi::c_int {
    pectin_graphics_layout::image::metal_resolves(metal).into()
}

/// # Safety
/// The caller lends one aligned, initialized mfcs_texture exclusively for
/// the call. No reference to the descriptor or its backing memory is retained.
// SAFETY: Unique implementation of mfcs_bind_depth_plane in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_bind_depth_plane(texture: &mut TextureBinding) {
    texture.bind_depth();
}

/// # Safety
/// The caller lends one aligned, initialized mfcs_texture exclusively for
/// the call. No reference to the descriptor or its backing memory is retained.
// SAFETY: Unique implementation of mfcs_bind_stencil_plane in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_bind_stencil_plane(
    texture: &mut TextureBinding,
    combined: core::ffi::c_int,
) {
    texture.bind_stencil(combined != 0);
}

// SAFETY: Sole scalar implementation declared in mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_partial_clip(
    width: u32,
    height: u32,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
) -> bool {
    resources::partial_clip(width, height, x0, y0, x1, y1)
}

// SAFETY: Unique value-only implementation of pectin_render_target.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_target(color: Color, format: u32, software: bool) -> DrawTarget {
    color.target(format, software)
}

/// # Safety
/// Lend the six aligned, initialized, immutable viewport doubles for this call.
// SAFETY: Sole export matching pectin_render_viewport in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_viewport(
    viewport: &[f64; 6],
    enabled: bool,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> raster::Viewport {
    raster::viewport(*viewport, enabled, [x, y, width, height])
}

// SAFETY: Sole value-only implementation of pectin_render_depth_stencil.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_depth_stencil(
    has_depth: bool,
    has_stencil: bool,
    compare: u8,
    write: bool,
    bounds: bool,
    stencil: bool,
    bias: f32,
    slope: f32,
) -> raster::DepthStencil {
    raster::depth_stencil(
        has_depth,
        has_stencil,
        compare,
        write,
        bounds,
        stencil,
        [bias, slope],
    )
}

// SAFETY: Sole value-only implementation of pectin_render_stencil_faces.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_stencil_faces(
    front: MetalStencil,
    back: MetalStencil,
    front_ref: u32,
    back_ref: u32,
) -> raster::StencilFaces {
    raster::stencil_faces(front, back, front_ref, back_ref)
}

// SAFETY: Sole value-only implementation of pectin_render_raster.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_raster(
    cull: u8,
    winding: u8,
    last: bool,
    fill: u8,
    index_type: u8,
) -> raster::Raster {
    raster::raster(cull, winding, last, fill, index_type)
}

// SAFETY: Value-only byte-count query for the parameter fixture.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_param_bytes(mask: u32) -> u32 {
    super::render_param_bytes(mask)
}

/// # Safety
/// Supply the immutable descriptors required by bind_vertices and keep
/// the synchronous recording callback and its context live throughout.
// SAFETY: Comparison-only vertex binding entry in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bind_vertices(
    count: u32,
    indices: &[u8; 16],
    layouts: &[core::mem::MaybeUninit<super::VertexLayout>; super::BUFFERS],
    buffers: &[core::mem::MaybeUninit<super::Buffer>; super::BUFFERS],
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, u8, u8, u32, bool) -> bool,
) -> super::VertexSlots {
    // SAFETY: The descriptors stay immutable while the callback updates
    // its separate trace. The fixture observes only the presence of bytes.
    unsafe {
        super::bind_vertices(
            count,
            indices,
            layouts,
            buffers,
            |buffer, slot, stride, bytes| perform(context, buffer, slot, stride, bytes != 0),
        )
    }
}

/// # Safety
/// mfcs_render.h requires synchronous callbacks on the calling thread.
/// Keep the native draw context, pipeline, pass and active bindings live
/// throughout, including compiler waits and job splits. The budget callback
/// must return the current variant's valid unit count and initialized counts.
// SAFETY: Comparison-only entry for the scripted callback sequence.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_draw_batch(
    batch: render::draw::Batch,
    context: *mut c_void,
    stencil: unsafe extern "C" fn(*mut c_void, render::StencilStep),
    perform: unsafe extern "C" fn(*mut c_void, render::draw::Step, u32) -> u32,
    budget: unsafe extern "C" fn(*mut c_void) -> render::draw::Budget,
) -> bool {
    batch.run(
        // SAFETY: Called only for active stencil output, before a subdraw.
        |step| unsafe { stencil(context, step) },
        // SAFETY: Steps are serial. Rust never borrows any native resources.
        |step, arg| unsafe { perform(context, step, arg) },
        // SAFETY: Only called with a bound draw and the compiler lock held.
        || unsafe { budget(context) },
        |error| {
            use render::draw::Error::*;
            let code = match error {
                Stencil => 0,
                Format => 1,
                Samples { .. } => 2,
                Targets { .. } => 3,
                DrawSize => 4,
                Buffers(_) => 5,
                Encoding => 6,
                Parameters => 7,
                Upload => 8,
                Wrap => 9,
                Index => 10,
                VertexFull | VertexUnbound(_) | TextureChanged(_) => {
                    unreachable!("scripted draws supply their own binding steps")
                }
            };
            // SAFETY: Preserve the scripted report at the point of rejection.
            unsafe { perform(context, render::draw::Step::Report, code) };
        },
    )
}

#[repr(C)]
pub(super) struct FormatTable {
    cpp: extern "C" fn(u32) -> u32,
    resolvable: extern "C" fn(u32) -> bool,
    uif_size: extern "C" fn(u32, u32, u32) -> u32,
}

const _: () = {
    assert!(size_of::<FormatTable>() == 24 && align_of::<FormatTable>() == 8);
    assert!(offset_of!(FormatTable, cpp) == 0);
    assert!(offset_of!(FormatTable, resolvable) == 8);
    assert!(offset_of!(FormatTable, uif_size) == 16);
};

impl Formats for FormatTable {
    fn cpp(&self, format: u32) -> u32 {
        (self.cpp)(format)
    }

    fn resolvable(&self, format: u32) -> bool {
        (self.resolvable)(format)
    }

    fn uif_size(&self, width: u32, height: u32, format: u32) -> u32 {
        (self.uif_size)(width, height, format)
    }
}

// SAFETY: Unique implementation of pectin_pass_plan, with scalar inputs.
#[unsafe(no_mangle)]
extern "C" fn pectin_pass_plan(
    width: u32,
    height: u32,
    samples: u32,
    layers: u32,
    depth: u32,
    stencil: u32,
) -> Pass {
    Pass::new(width, height, samples, layers, depth, stencil)
}

/// # Safety
/// Lend the immutable, initialized attachment and its unmodified target
/// returned by one of the three attachment queries, aligned for the call.
// SAFETY: Unique implementation of pectin_pass_diagnostic in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_diagnostic(
    target: &Target,
    attachment: &Attachment,
    index: u32,
) -> Diagnostic {
    target.diagnostic(attachment, index)
}

/// # Safety
/// Lend aligned, initialized, immutable records for the call. The pass must
/// come from pectin_pass_plan. The three format queries must be live
/// non-null, non-unwinding mfv3d.h functions with the declared scalar ABI.
// SAFETY: Unique implementation of pectin_pass_color in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_color(
    formats: &FormatTable,
    pass: &Pass,
    attachment: &Attachment,
    index: u32,
) -> Target {
    attachment.color(pass, index, formats)
}

/// # Safety
/// The same borrow and callback requirements as pectin_pass_color apply.
/// Supply the native format returned for this attachment's color target.
// SAFETY: Unique implementation of pectin_pass_resolve in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_resolve(
    formats: &FormatTable,
    pass: &Pass,
    attachment: &Attachment,
    format: u8,
) -> Target {
    attachment.resolve(pass, format, formats)
}

/// # Safety
/// The same borrow and callback requirements as pectin_pass_color apply.
// SAFETY: Unique implementation of pectin_pass_depth_stencil in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_depth_stencil(
    formats: &FormatTable,
    pass: &Pass,
    attachment: &Attachment,
    stencil: bool,
) -> Target {
    attachment.depth_stencil(pass, stencil, formats)
}

/// # Safety
/// Supply a fully initialized, immutable descriptor and format table as for
/// pectin_pass_color. The synchronous, non-unwinding callbacks own a live
/// native context. They must not retain references to plans or targets.
/// Successful allocation takes the compiler lock for all remaining steps.
/// The caller frees a partial pass on failure and releases the lock on return.
// SAFETY: Sole implementation of pectin_test_begin_pass in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_begin_pass(
    formats: &FormatTable,
    descriptor: &Descriptor,
    context: *mut c_void,
    allocate: unsafe extern "C" fn(*mut c_void, &Pass) -> bool,
    bind: unsafe extern "C" fn(*mut c_void, Surface, u32, &Attachment, &Target) -> bool,
    pool: unsafe extern "C" fn(*mut c_void, u32) -> bool,
    retire: unsafe extern "C" fn(*mut c_void) -> bool,
    start: unsafe extern "C" fn(*mut c_void, bool) -> bool,
) -> Diagnostic {
    // SAFETY: The fixture supplies the matching format queries and pass callbacks.
    unsafe {
        descriptor.begin(
            formats,
            |plan| allocate(context, plan).then_some(context),
            |ctx, kind, index, attachment, target| bind(*ctx, kind, index, attachment, target),
            |ctx, count| pool(*ctx, count),
            || retire(context),
            |ctx, bounds| start(*ctx, bounds),
        )
    }
}

/// # Safety
/// Lend the immutable, initialized format callbacks described by pectin_pass_color.
// SAFETY: Unique implementation of pectin_test_pass_pitch in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_pass_pitch(
    formats: &FormatTable,
    width: u32,
    height: u32,
    combined: bool,
) -> u32 {
    formats.stencil_pitch(width, height, combined)
}

/// # Safety
/// Lend the immutable, initialized format callbacks described by pectin_pass_color.
/// Supply a native depth or stencil format supported by the UIF size query.
// SAFETY: Unique implementation of pectin_pass_scratch in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_scratch(
    formats: &FormatTable,
    width: u32,
    height: u32,
    samples: u32,
    layers: u32,
    format: u8,
) -> Target {
    formats.scratch(width, height, samples, layers, format)
}

/// # Safety
/// The texture descriptor must be live, initialized, aligned and immutable
/// for the call. None of the described GPU memory is accessed.
// SAFETY: Unique implementation of pectin_test_texture_span in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_texture_span(texture: &Texture, block_height: u32) -> u32 {
    texture.byte_span(block_height)
}

type Pitch = unsafe extern "C" fn(*const Texture) -> u32;

/// # Safety
/// Supply a zeroed, exclusive parameter block and an immutable grid and
/// binding table. Each selected slot must be initialized. The pitch query
/// is synchronous, read-only, non-unwinding and retains no pointers.
// SAFETY: Unique implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_compute_params(
    words: &mut [u32; params::COMPUTE_WORDS],
    grid: &[u32; 3],
    width: u32,
    height: u32,
    mask: u32,
    textures: &Textures,
    pitch: Pitch,
) {
    // SAFETY: The fixture lends the same slots with its own synchronous query.
    unsafe {
        compute_params(words, grid, width, height, mask, textures, |texture| {
            pitch(texture)
        })
    }
}

/// # Safety
/// Lend an exclusive, aligned block of pectin_render_param_bytes(mask)
/// zeroed bytes. All immutable slots must provide width, height, layers,
/// pixel format and either raster pitch or stencil layout inputs.
/// Masked slots also supply a handle and, if bound, a complete descriptor. The pitch query must be
/// synchronous, read-only and non-unwinding, retaining no pointers.
// SAFETY: Sole implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_render_params(
    words: *mut u32,
    base_vertex: i32,
    mask: u32,
    vs: &Textures,
    fs: &Textures,
    pitch: Pitch,
) {
    // SAFETY: The fixture lends the same slots with its own synchronous query.
    unsafe { render_params(words, base_vertex, mask, vs, fs, |texture| pitch(texture)) }
}

// SAFETY: Unique by-value implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_job_can_queue(
    job: Job,
    queued: bool,
    tracked: bool,
    sid: u32,
    handle: u32,
    target_sid: u32,
    target_handle: u32,
) -> bool {
    job.queues(queued, tracked, sid, handle, target_sid, target_handle)
}

/// # Safety
/// Hold the compiler lock. Supply a live native pass and, for direct submission,
/// its command list. The callback performs the requested step synchronously,
/// must not unwind, and must keep the context and pass alive until return.
// SAFETY: Sole implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_submit_pass(
    share: bool,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, Step) -> bool,
) -> bool {
    // SAFETY: No Rust references into the pass survive any native step.
    resources::submit(share, |step| unsafe { perform(context, step) })
}

// SAFETY: Unique implementation with a by-value job and flags.
#[unsafe(no_mangle)]
extern "C" fn pectin_keep_mip(job: Job, root: bool, failed: bool, resolve: bool) -> bool {
    job.keep_mip(root, failed, resolve)
}

// SAFETY: Unique scalar implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_invalidate_aspects(store: u8, scratch: u8, same: bool) -> u8 {
    resources::invalidate_aspects(store, scratch, same)
}

/// # Safety
/// Lend a live context satisfying the callback's requirements. Each step
/// must run synchronously without unwinding. The production callback
/// requires the compiler lock, a live pass and, when prepare is set,
/// a live mirror upload callback.
// SAFETY: Sole implementation of pectin_split_pass in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_split_pass(
    prepare: bool,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, resources::FinishStep) -> bool,
) -> bool {
    // SAFETY: Native code retains the context. Rust never borrows its contents.
    resources::split(prepare, |step| unsafe { perform(context, step) })
}

/// # Safety
/// Lend a live context satisfying the callback's requirements. Each step
/// must run synchronously without unwinding. The production callback
/// requires the compiler lock and a live pass for the entire call,
/// including its root texture when mip is set.
// SAFETY: Sole implementation of pectin_finish_pass in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_finish_pass(
    mip: bool,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, resources::FinishStep) -> bool,
) -> bool {
    // SAFETY: Native code retains the context. Rust never borrows its contents.
    resources::finish(mip, |step| unsafe { perform(context, step) })
}

/// # Safety
/// Lend the current wrapper prefix and output as for binding_plan. The pass
/// being recorded remains immutable across all waits on earlier passes.
// SAFETY: Sole implementation of pectin_input_waits in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_input_waits(
    wrappers: *const Binding,
    count: u32,
    output: *mut core::mem::MaybeUninit<retirement::InputWait>,
) -> u32 {
    // SAFETY: The recording pass owns this immutable chunk under the lock.
    unsafe { binding_plan(wrappers, count, output, Binding::input_wait) }
}

/// # Safety
/// The context and synchronous callbacks obey the same compiler lock and
/// mirror lifetime requirements as pectin_split_pass.
// SAFETY: Sole implementation of pectin_pass_barrier in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_barrier(
    failed: bool,
    draws: u32,
    prepare: bool,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, resources::FinishStep) -> bool,
) -> resources::Barrier {
    resources::barrier(failed, draws, prepare, |step| {
        // SAFETY: The locked pass remains live for every synchronous split step.
        unsafe { perform(context, step) }
    })
}

/// # Safety
/// The fixture provides the same synchronized storage as read_visibility.
// SAFETY: Single visibility block comparison in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_visibility(
    modes: &[u8; crate::pass::COUNTERS],
    gpu: &[u8; crate::pass::COUNTER_BYTES],
    results: *mut u8,
    add: bool,
) {
    // SAFETY: This fixture lends initialized, disjoint inputs and active results.
    unsafe { super::read_visibility(modes, gpu, results, add) }
}

/// # Safety
/// The offline fixture supplies the same locked job as pectin_complete_pass.
// SAFETY: Comparison-only isolated operation in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_copy_shadows(context: *mut c_void, ops: &finish::Ops) -> bool {
    // SAFETY: All borrowed pass storage remains live through the operation.
    unsafe { finish::Native::new(context, ops) }.copy()
}

/// # Safety
/// The offline fixture supplies the same locked job as pectin_complete_pass.
// SAFETY: Comparison-only isolated operation in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_submit_render(context: *mut c_void, ops: &finish::Ops) -> bool {
    // SAFETY: All borrowed pass storage remains live through the operation.
    unsafe { finish::Native::new(context, ops) }.submit(false)
}

/// # Safety
/// The offline fixture supplies the same locked job as pectin_complete_pass.
// SAFETY: Comparison-only isolated operation in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_split(
    prepare: bool,
    context: *mut c_void,
    ops: &finish::Ops,
) -> bool {
    // SAFETY: All borrowed pass storage remains live through the operation.
    unsafe { finish::Native::new(context, ops) }.split(prepare)
}

// SAFETY: Unique scalar implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_split_aspects(depth: bool, stencil: bool, packed: bool) -> u8 {
    resources::split_aspects(depth, stencil, packed)
}

// SAFETY: Unique value-only export in mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_in_flight_limit(window_server: bool) -> u32 {
    resources::in_flight_limit(window_server)
}

/// # Safety
/// The pass owner supplies a live chunk of count initialized client wrappers,
/// aligned and immutable for this call, including a valid pointer for count zero.
// SAFETY: Unique export in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_conflicts(
    access: Access,
    wrappers: *const Binding,
    count: u32,
) -> bool {
    // SAFETY: The locked chunk owns the initialized prefix for this call.
    access.conflicts(unsafe { core::slice::from_raw_parts(wrappers, count as usize) })
}

// SAFETY: Unique by-value implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_partial_store(store: Store) -> bool {
    store.partial()
}

type Retire = unsafe extern "C" fn(*mut c_void, retirement::Step, u64) -> u64;
type Conflicts = unsafe extern "C" fn(u32, Access) -> bool;

/// # Safety
/// Supply the oldest queued pass under the compiler lock and keep it alive
/// through return. The synchronous, non-unwinding callback must perform the
/// native operations in mfcs_pass.h, including dequeue without freeing.
// SAFETY: Sole implementation of pectin_retire_pass in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_retire_pass(pass: *mut c_void, perform: Retire) -> u64 {
    // SAFETY: The callback owns all access to the pass and queue.
    retirement::retire(|step, value| unsafe { perform(pass, step, value) })
}

/// # Safety
/// Lend the shadow's initialized 15-entry receipt array exclusively under
/// the compiler lock. The validated mip count selects its active prefix.
/// Both callbacks must be synchronous, must not unwind and must not touch
/// the receipt block. The handle belongs to the shadow being checked.
// SAFETY: Sole implementation of pectin_complete_copies in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_complete_copies(
    receipts: &mut [u64; 15],
    levels: u32,
    handle: u32,
    wait: unsafe extern "C" fn(u64) -> bool,
    invalidate: unsafe extern "C" fn(u32, u32),
) -> bool {
    retirement::copies(
        receipts,
        levels,
        // SAFETY: Only live queued copies reach the wait callback.
        |sequence| unsafe { wait(sequence) },
        // SAFETY: The cache is locked and disjoint from the receipt array.
        || unsafe { invalidate(handle, 0) },
    )
}

/// # Safety
/// Hold the compiler lock for all callbacks. Supply the live queue length
/// and read-only queries for each pass. Each retirement consumes its oldest
/// pass. All callbacks must be synchronous and non-unwinding.
// SAFETY: Sole implementation of pectin_wait_storage in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wait_storage(
    access: Access,
    pending: u32,
    output: unsafe extern "C" fn(u32) -> u32,
    conflicts: Conflicts,
    retire: unsafe extern "C" fn(),
) {
    access.wait(
        pending,
        // SAFETY: All lookups use live indices before the first removal.
        |index| unsafe { output(index) },
        // SAFETY: The read-only query borrows a single live pass.
        |index, access| unsafe { conflicts(index, access) },
        // SAFETY: No lookup survives retirement. At most pending passes are consumed.
        || unsafe { retire() },
    )
}

/// # Safety
/// Lend the locked queue length and a synchronous, non-unwinding read-only
/// query valid for each queued pass.
// SAFETY: Sole implementation of pectin_resource_idle in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_resource_idle(handle: u32, pending: u32, conflicts: Conflicts) -> bool {
    // SAFETY: All lookups use live indices and leave the queue intact.
    Access::idle(handle, pending, |index, access| unsafe {
        conflicts(index, access)
    })
}

// SAFETY: Unique value-only export in mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_pick_pool(pools: Pools, compact: bool, limit: u32) -> u32 {
    pools.pick(compact, limit).unwrap_or(u32::MAX)
}

/// # Safety
/// Supply a live, aligned chunk with count initialized client wrappers,
/// exclusively borrowed for this call, including a valid pointer for count zero.
// SAFETY: Unique export in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_merge_binding(
    access: Access,
    wrappers: *mut Binding,
    count: u32,
    size: u32,
    no_sync: bool,
    no_post_sync: bool,
) -> u32 {
    // SAFETY: The pass owner holds the compiler lock. No job is consuming
    // these wrappers while the pass records new bindings.
    let bindings = unsafe { core::slice::from_raw_parts_mut(wrappers, count as usize) };
    access
        .merge(bindings, size, no_sync, no_post_sync)
        .unwrap_or(u32::MAX)
}

// SAFETY: Unique implementation with a by-value job and flags.
#[unsafe(no_mangle)]
extern "C" fn pectin_compact_job(job: Job, window_server: bool, disabled: bool) -> bool {
    job.compact(window_server, disabled)
}

/// # Safety
/// Lend the locked wrapper list and allocator from the offline pass fixture.
// SAFETY: Sole implementation of pectin_test_wrap in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_wrap(
    wrappers: super::wrappers::Wrappers,
    access: Access,
    size: u32,
    no_sync: bool,
    no_post_sync: bool,
) -> *mut pectin_graphics_layout::transfer::Buffer {
    // SAFETY: The fixture retains the same list and lock as the pass starter.
    unsafe {
        wrappers.wrap(resources::Client {
            access,
            size,
            no_sync,
            no_post_sync,
        })
    }
}

/// # Safety
/// Supply a locked pass and one initialized client buffer descriptor.
// SAFETY: Sole implementation of pectin_test_wrap_buffer in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_wrap_buffer(
    wrappers: super::wrappers::Wrappers,
    buffer: *const super::Buffer,
    read_only: bool,
) -> *mut pectin_graphics_layout::transfer::Buffer {
    // SAFETY: The offline draw fixture satisfies the binding contract.
    unsafe { wrappers.buffer(buffer, read_only) }
}
