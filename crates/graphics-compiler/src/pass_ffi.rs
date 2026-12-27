//! Pass and texture exports in graphics/compiler/mfcs_pass.h and mfcs.h.
#![allow(
    unsafe_code,
    reason = "Native Metal pass descriptors and texture bindings"
)]

use crate::pass::{Attachment, Diagnostic, Formats, Pass, Target, Texture};
use core::ffi::c_int;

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
/// Pass the status and indices from the matching Rust stage key. The slot
/// must be addressable, but only bound textures require initialized fields.
// SAFETY: Unique implementation of pectin_binding_diagnostic in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_binding_diagnostic(
    status: crate::pass::BindingStatus,
    slot: u8,
    expected: u8,
    level: u8,
    render: bool,
    texture: &core::mem::MaybeUninit<Texture>,
) -> Diagnostic {
    status.diagnostic(slot, expected, level, render, || {
        // SAFETY: Only a bound texture can fail format, kind or layout validation.
        unsafe { texture.assume_init_ref() }
    })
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
    formats: &Formats,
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
    formats: &Formats,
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
    formats: &Formats,
    pass: &Pass,
    attachment: &Attachment,
    stencil: bool,
) -> Target {
    attachment.depth_stencil(pass, stencil, formats)
}

use crate::pass::creation::{Descriptor, Surface};

/// # Safety
/// Supply a fully initialized, immutable descriptor and format table as for
/// pectin_pass_color. The synchronous, non-unwinding callbacks own a live
/// native context. They must not retain references to plans or targets.
/// Successful allocation takes the compiler lock for all remaining steps.
/// The caller frees a partial pass on failure and releases the lock on return.
// SAFETY: Sole implementation of pectin_begin_pass in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_begin_pass(
    formats: &Formats,
    descriptor: &Descriptor,
    context: *mut c_void,
    allocate: unsafe extern "C" fn(*mut c_void, &Pass) -> bool,
    bind: unsafe extern "C" fn(*mut c_void, Surface, u32, &Attachment, &Target) -> bool,
    pool: unsafe extern "C" fn(*mut c_void, u32) -> bool,
    retire: unsafe extern "C" fn(*mut c_void) -> bool,
    start: unsafe extern "C" fn(*mut c_void, bool) -> bool,
) -> Diagnostic {
    descriptor.begin(
        formats,
        // SAFETY: The callback copies the plan fields before returning.
        |plan| unsafe { allocate(context, plan) },
        // SAFETY: The surface, index and initialized layout come from the
        // same validated attachment. Native writes go to the separate pass.
        |kind, index, attachment, target| unsafe { bind(context, kind, index, attachment, target) },
        // SAFETY: A live locked pass receives at most eight color slots.
        |count| unsafe { pool(context, count) },
        // SAFETY: The locked queue can retire only earlier passes.
        || unsafe { retire(context) },
        // SAFETY: The pass retains its pool and all successfully bound surfaces.
        |bounds| unsafe { start(context, bounds) },
    )
}

/// # Safety
/// Lend the immutable, initialized format callbacks described by pectin_pass_color.
// SAFETY: Unique implementation of pectin_pass_pitch in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_pitch(
    formats: &Formats,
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
    formats: &Formats,
    width: u32,
    height: u32,
    samples: u32,
    layers: u32,
    format: u8,
) -> Target {
    formats.scratch(width, height, samples, layers, format)
}

use crate::pass::targets;

/// # Safety
/// Lend the exclusive, initialized eight-slot copy of the pass's color
/// targets for this call. No referenced buffer is accessed.
// SAFETY: Sole implementation of pectin_job_load_colors in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_job_load_colors(
    colors: &mut [targets::Color; 8],
    count: u32,
    jobs: u32,
) {
    targets::load_colors(colors, count, jobs);
}

/// # Safety
/// Lend the active job's eight initialized targets exclusively for this
/// call. The pass owner retains all color and resolve buffers.
// SAFETY: Sole implementation of pectin_job_preserve_colors in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_job_preserve_colors(colors: &mut [targets::Color; 8], count: u32) {
    targets::preserve_colors(colors, count);
}

/// # Safety
/// Lend immutable format queries and a fully initialized plan matching the active pass.
/// Under the compiler lock supply disjoint, exclusive initialized pass
/// targets and a zeroed intermediate pair. The synchronous, non-unwinding
/// callback owns separate scratch slots and may only borrow the supplied
/// layout and surface for its call. The pass owns all allocated buffers.
// SAFETY: Sole implementation of pectin_job_preserve_aspects in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_job_preserve_aspects(
    formats: &Formats,
    pass: &Pass,
    next: &mut [targets::Aspect; 2],
    intermediate: &mut [targets::Aspect; 2],
    context: *mut c_void,
    allocate: unsafe extern "C" fn(*mut c_void, u32, &Target, &mut targets::Surface) -> bool,
) -> bool {
    pass.preserve_aspects(formats, next, intermediate, |index, layout, surface| {
        // SAFETY: The index selects one of two pass-owned scratch slots.
        // The output is exclusively reborrowed from that same aspect.
        unsafe { allocate(context, index, layout, surface) }
    })
}

/// # Safety
/// The texture descriptor must be live, initialized, aligned and immutable
/// for the call. None of the described GPU memory is accessed.
// SAFETY: Unique implementation of pectin_pass_texture_span in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_texture_span(texture: &Texture, block_height: u32) -> u32 {
    texture.byte_span(block_height)
}

/// # Safety
/// The caller lends one aligned, initialized mfcs_texture exclusively for
/// the call. No reference to the descriptor or its backing memory is retained.
// SAFETY: Unique implementation of mfcs_bind_depth_plane in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_bind_depth_plane(texture: &mut Texture) {
    texture.bind_depth();
}

/// # Safety
/// The caller lends one aligned, initialized mfcs_texture exclusively for
/// the call. No reference to the descriptor or its backing memory is retained.
// SAFETY: Unique implementation of mfcs_bind_stencil_plane in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_bind_stencil_plane(texture: &mut Texture, combined: c_int) {
    texture.bind_stencil(combined != 0);
}

// SAFETY: Unique value-only export matching mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_pass_counter(offset: u32, size: usize) -> crate::pass::Counter {
    crate::pass::counter(offset, size).unwrap_or(crate::pass::Counter {
        buffer: u32::MAX,
        offset: 0,
    })
}

/// # Safety
/// Supply one initialized mode block and its zero-filled, synchronized GPU
/// allocation. Each active slot in results must provide eight writable bytes
/// disjoint from both inputs and initialized when accumulating. No alignment
/// is required. The native pass owner excludes concurrent access.
// SAFETY: Unique definition matching mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_visibility(
    modes: &[u8; crate::pass::COUNTERS],
    gpu: &[u8; crate::pass::COUNTER_BYTES],
    results: *mut u8,
    add: bool,
) {
    crate::pass::visibility(modes, gpu, |slot, boolean, count| {
        // SAFETY: Only slots checked at counter allocation are marked active.
        // In overwrite mode the previous result may be uninitialized.
        unsafe {
            let dst = results.add(slot * 8).cast::<u64>();
            let previous = if add { dst.read_unaligned() } else { 0 };
            dst.write_unaligned(crate::pass::accumulate(previous, boolean, count));
        }
    });
}

use crate::resources::{Access, Binding, Pools};

// SAFETY: Unique scalar implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_pass_upload(
    count: u32,
    used: u32,
    capacity: u32,
    bytes: u32,
) -> resources::Upload {
    resources::upload(count, used, capacity, bytes)
}

// SAFETY: Unique value-only export in mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_pick_pool(pools: Pools, compact: bool, limit: u32) -> u32 {
    pools.pick(compact, limit).unwrap_or(u32::MAX)
}

// SAFETY: Unique value-only export in mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_pool_plan(
    pools: Pools,
    compact: bool,
    window_server: bool,
) -> resources::PoolPlan {
    pools.plan(compact, window_server)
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

/// # Safety
/// Supply an aligned, initialized bound texture immutable for this call.
// SAFETY: Unique implementation of the texture key query in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_texture_key(
    texture: &Texture,
    dimension: u8,
    render: bool,
    read: bool,
    write: bool,
) -> crate::pass::TextureKey {
    texture.key(dimension, render, read, write)
}

use crate::resources::{self, Job, Step, Store};
use core::ffi::c_void;

// SAFETY: Sole scalar implementation declared in mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_pass_queues(ticket: bool, queued_compute: bool) -> bool {
    resources::pass_queues(ticket, queued_compute)
}

// SAFETY: Sole scalar implementation declared in mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_job_can_share(
    surface: bool,
    callback: bool,
    writes_memory: bool,
    failed: bool,
) -> bool {
    resources::can_share(surface, callback, writes_memory, failed)
}

/// # Safety
/// Hold the compiler lock and lend the submitted pass's aligned, initialized
/// wrapper prefix, non-null even when empty and immutable through return.
/// Supply the job's nonzero receipt and a synchronous, non-unwinding callback.
// SAFETY: Sole implementation of pectin_note_writes in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_note_writes(
    wrappers: *const Binding,
    count: u32,
    receipt: u64,
    note: unsafe extern "C" fn(u32, u64),
) {
    // SAFETY: The locked pass owns this chunk through the last callback.
    let bindings = unsafe { core::slice::from_raw_parts(wrappers, count as usize) };
    // SAFETY: The callback records the submitted job without touching its wrappers.
    resources::note_writes(bindings, |handle| unsafe { note(handle, receipt) });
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

// SAFETY: Unique by-value implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_partial_store(store: Store) -> bool {
    store.partial()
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

// SAFETY: Unique by-value exports matching mfcs_pass.h. No borrowed storage.
#[unsafe(no_mangle)]
extern "C" fn pectin_pass_draw_room(
    capacity: resources::Capacity,
    layers: u32,
) -> resources::DrawRoom {
    capacity.room(layers)
}

// SAFETY: Unique by-value implementation declared in mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_can_bound(
    job: Job,
    draws: u32,
    width: u32,
    height: u32,
    bbox_only: bool,
) -> bool {
    job.can_bound(draws, width, height, bbox_only)
}

// SAFETY: Sole implementation taking an initialized by-value draw projection.
#[unsafe(no_mangle)]
extern "C" fn pectin_fixed_draw(draw: resources::BoundDraw) -> bool {
    draw.fixed()
}

// SAFETY: Sole scalar implementation declared in mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_position_offset(index: u32, index_bytes: u32, vertex_bytes: u32) -> u32 {
    resources::position_offset(index, index_bytes, vertex_bytes).unwrap_or(u32::MAX)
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

// SAFETY: Unique implementation with a by-value job and flags.
#[unsafe(no_mangle)]
extern "C" fn pectin_compact_job(job: Job, window_server: bool, disabled: bool) -> bool {
    job.compact(window_server, disabled)
}

// SAFETY: Unique implementation with a by-value job and flags.
#[unsafe(no_mangle)]
extern "C" fn pectin_keep_mip(job: Job, root: bool, failed: bool, resolve: bool) -> bool {
    job.keep_mip(root, failed, resolve)
}

// SAFETY: Unique scalar implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_split_aspects(depth: bool, stencil: bool, packed: bool) -> u8 {
    resources::split_aspects(depth, stencil, packed)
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

use crate::pass::params;
use crate::texture::SLOTS;
use core::mem::MaybeUninit;

type Textures = [MaybeUninit<Texture>; SLOTS];
type Pitch = unsafe extern "C" fn(*const Texture) -> u32;

/// # Safety
/// Supply an immutable slot with an initialized format and either a raster
/// pitch or the stencil layout inputs. The query must be synchronous,
/// read-only, non-unwinding and retain no pointer.
unsafe fn layout_pitch(texture: *const Texture, uif: Pitch) -> u32 {
    params::pitch(
        // SAFETY: All slots provide their pixel format.
        unsafe { (*texture).pixel_format },
        // SAFETY: Only raster layouts need an initialized pitch.
        || unsafe { (*texture).pitch },
        // SAFETY: Only stencil layouts reach the native surface query.
        || unsafe { uif(texture) },
    )
}

/// # Safety
/// Supply a zeroed, exclusive parameter block and an immutable grid and
/// binding table. Each selected slot must be initialized. The pitch query
/// is synchronous, read-only, non-unwinding and retains no pointers.
// SAFETY: Unique implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compute_params(
    words: &mut [u32; params::COMPUTE_WORDS],
    grid: &[u32; 3],
    width: u32,
    height: u32,
    mask: u32,
    textures: &Textures,
    pitch: Pitch,
) {
    params::compute(words, *grid, [width, height], |slot| {
        if mask & (1 << slot) == 0 {
            return None;
        }
        // SAFETY: The selected binding passed compute texture validation.
        let t = unsafe { textures[slot].assume_init_ref() };
        // SAFETY: The adapter reads only this live descriptor.
        Some((t, unsafe { layout_pitch(t, pitch) }))
    });
}

// SAFETY: Sole value-only implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_param_bytes(mask: u32) -> u32 {
    (params::render_words(mask) * size_of::<u32>()) as u32
}

/// # Safety
/// Lend an exclusive, aligned block of pectin_render_param_bytes(mask)
/// zeroed bytes. All immutable slots must provide width, height, layers,
/// pixel format and either raster pitch or stencil layout inputs.
/// Masked slots also supply a handle and, if bound, a complete descriptor. The pitch query must be
/// synchronous, read-only and non-unwinding, retaining no pointers.
// SAFETY: Sole implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_params(
    words: *mut u32,
    base_vertex: i32,
    mask: u32,
    vs: &Textures,
    fs: &Textures,
    pitch: Pitch,
) {
    // SAFETY: The native allocation uses this mask and is zeroed before entry.
    let block = unsafe { core::slice::from_raw_parts_mut(words, params::render_words(mask)) };
    let stage = |vertex| if vertex { vs } else { fs };
    params::render(
        block,
        base_vertex,
        mask,
        |vertex, slot| {
            let t = stage(vertex)[slot].as_ptr();
            // SAFETY: All stages initialize these header inputs. Other
            // fields of unbound slots may be uninitialized.
            unsafe { [(*t).width, (*t).height, layout_pitch(t, pitch), (*t).layers] }
        },
        |vertex, slot| {
            let t = &stage(vertex)[slot];
            // SAFETY: Only selected slots have initialized handles.
            if unsafe { (*t.as_ptr()).handle } == 0 {
                return None;
            }
            // SAFETY: This selected, bound texture is fully initialized.
            let t = unsafe { t.assume_init_ref() };
            // SAFETY: The adapter reads only this live descriptor.
            Some((t, unsafe { layout_pitch(t, pitch) }))
        },
    );
}

use crate::compiler::BUFFERS;
use crate::pass::bindings;
use core::mem::offset_of;

// SAFETY: Sole value-only implementation of pectin_fragment_ubo in mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_fragment_ubo(index: u32) -> u32 {
    bindings::fragment_ubo(index)
}

// The native adapter retains ownership of upload bytes and mapped storage.
#[repr(C)]
pub(crate) struct Buffer {
    pub(crate) handle: u32,
    address: [MaybeUninit<u8>; 8],
    size: u32,
    bytes: *const c_void,
    bytes_len: u32,
    attr_stride: u32,
    metadata: [MaybeUninit<u8>; 8],
    contents: *const c_void,
}

const _: () = {
    assert!(size_of::<Buffer>() == 48 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, handle) == 0 && offset_of!(Buffer, size) == 12);
    assert!(offset_of!(Buffer, bytes) == 16 && offset_of!(Buffer, bytes_len) == 24);
    assert!(offset_of!(Buffer, attr_stride) == 28 && offset_of!(Buffer, contents) == 40);
};

/// # Safety
/// Initialize the upload pointer and, if null, the contents pointer.
/// A present source must supply its length and keep the selected in-bounds
/// bytes initialized, readable and unchanged during the copy.
pub(crate) unsafe fn copy_fragment_value(
    buffer: &MaybeUninit<Buffer>,
    offset: usize,
    out: &mut [u8],
) -> bool {
    let b = buffer.as_ptr();
    // SAFETY: Read only the selected source and its associated length.
    let (data, size) = unsafe {
        if !(*b).bytes.is_null() {
            ((*b).bytes, (*b).bytes_len)
        } else if !(*b).contents.is_null() {
            ((*b).contents, (*b).size)
        } else {
            return false;
        }
    };
    if offset > size as usize || out.len() > size as usize - offset {
        return false;
    }
    // SAFETY: Only this in-bounds field is initialized. Other mapped bytes
    // may be untouched, so never borrow the whole buffer.
    out.copy_from_slice(unsafe {
        core::slice::from_raw_parts(data.cast::<u8>().add(offset), out.len())
    });
    true
}

/// # Safety
/// The buffer must have an initialized bytes pointer and a length when non-null.
unsafe fn upload_len(buffer: &MaybeUninit<Buffer>) -> Option<u32> {
    let b = buffer.as_ptr();
    // SAFETY: A null pointer needs no length. Rust never follows the pointer.
    unsafe {
        if (*b).bytes.is_null() {
            None
        } else {
            Some((*b).bytes_len)
        }
    }
}

/// # Safety
/// Lend the immutable, aligned vertex binding array. For a recognized draw
/// with a bound, nonzero matrix, slot 2 must supply its bytes pointer and
/// length if non-null. If that check succeeds, slot 1 must supply its bytes
/// pointer and the associated upload length or native buffer size.
// SAFETY: Sole implementation matching pectin_fixed_layout in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_fixed_layout(
    draw: resources::BoundDraw,
    indexed: bool,
    has_matrix: bool,
    zero_matrix: bool,
    buffers: &[MaybeUninit<Buffer>; BUFFERS],
) -> resources::FixedLayout {
    draw.layout(
        indexed,
        has_matrix,
        zero_matrix,
        // SAFETY: Only a bound matrix reaches this query. Its bytes stay native.
        || unsafe { upload_len(&buffers[2]) },
        // SAFETY: Only the selected length is required on the accepted draw.
        || unsafe { upload_len(&buffers[1]).unwrap_or_else(|| (*buffers[1].as_ptr()).size) },
    )
}

/// # Safety
/// Lend aligned, immutable descriptor arrays. Each selected buffer supplies
/// a bytes pointer, its length when non-null and a handle when no bytes are
/// uploaded. Selected textures supply a handle and, if bound,
/// the GPU cleanliness and ownership flags.
/// Keep the locked pass, upload sources and writable UBO tables live in the
/// context. The callback must run synchronously and must not unwind.
// SAFETY: Sole implementation matching pectin_bind_stage in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bind_stage(
    buffer_mask: u32,
    texture_mask: u32,
    vertex: bool,
    read_only: bool,
    has_zero: bool,
    buffers: &[MaybeUninit<Buffer>; BUFFERS],
    textures: &Textures,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, bindings::Binding) -> bool,
) -> bindings::Status {
    bindings::Stage {
        buffers: buffer_mask,
        textures: texture_mask,
        vertex,
        read_only,
        has_zero,
    }
    .bind(
        // SAFETY: Selected slots supply the pointer and any required length.
        |slot| unsafe { upload_len(&buffers[slot]) }.unwrap_or(0),
        // SAFETY: Only selected slots without an upload need a handle.
        |slot| unsafe { (*buffers[slot].as_ptr()).handle != 0 },
        |slot| {
            let t = &textures[slot];
            // SAFETY: The shader selects this handle. Unbound slots need no other fields.
            if unsafe { (*t.as_ptr()).handle } == 0 {
                return None;
            }
            // SAFETY: Only these flags are needed from the bound texture.
            Some(unsafe {
                bindings::TextureFlags {
                    clean: (*t.as_ptr()).gpu_clean != 0,
                    owned: (*t.as_ptr()).owned_bo != 0,
                }
            })
        },
        // SAFETY: Rust borrows only the descriptors. Native code owns all
        // allocations and writes to the separate UBO tables.
        |binding| unsafe { perform(context, binding) },
    )
}

use crate::render::{self, VertexLayout, VertexSlots};

/// # Safety
/// Lend aligned, immutable arrays of pipeline indices, layouts and buffers.
/// Selected slots supply a layout, attribute stride, bytes pointer, length
/// for non-null bytes and handle when no bytes are uploaded. The synchronous
/// callback owns the separate draw buffers and locked pass. Keep the context
/// and upload sources live for this call and do not unwind.
// SAFETY: Sole implementation matching pectin_bind_vertices in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bind_vertices(
    count: u32,
    indices: &[u8; 16],
    layouts: &[MaybeUninit<VertexLayout>; BUFFERS],
    buffers: &[MaybeUninit<Buffer>; BUFFERS],
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, u8, u8, u32, bool) -> bool,
) -> VertexSlots {
    render::bind_vertices(
        count,
        indices,
        // SAFETY: Only selected, in-range slots reach these reads. The layout
        // contains only integers and the buffer need not be fully initialized.
        |slot| unsafe {
            (
                layouts[slot].assume_init_read(),
                (*buffers[slot].as_ptr()).attr_stride,
            )
        },
        // SAFETY: Selected slots supply the pointer and any required length.
        |slot| unsafe { upload_len(&buffers[slot]) }.unwrap_or(0) != 0,
        // SAFETY: Only selected slots without an upload need a handle.
        |slot| unsafe { (*buffers[slot].as_ptr()).handle != 0 },
        // SAFETY: The caller retains the pass and writable draw buffers.
        |buffer, slot, stride, upload| unsafe { perform(context, buffer, slot, stride, upload) },
    )
}

use crate::resources::retirement;

/// # Safety
/// Provide one exclusively writable pointer slot for the static diagnostic.
// SAFETY: Unique implementation of mfrp_metal_error in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_metal_error(
    fault: u32,
    why: &mut core::mem::MaybeUninit<*const core::ffi::c_char>,
) -> core::ffi::c_long {
    let (code, message) = retirement::metal_error(fault);
    why.write(message.as_ptr());
    code
}

type Retire = unsafe extern "C" fn(*mut c_void, retirement::Step, u64) -> u64;
type Conflicts = unsafe extern "C" fn(u32, Access) -> bool;

/// # Safety
/// Lend a live queued pass under the compiler lock. The callback must
/// synchronously acquire its receipt or submit the compositor job without
/// unwinding or releasing the pass.
// SAFETY: Sole implementation of pectin_pass_receipt in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_receipt(pass: *mut c_void, perform: Retire) -> u64 {
    // SAFETY: Native code retains the pass and handles both atomic reads.
    retirement::receipt(|step, value| unsafe { perform(pass, step, value) })
}

/// # Safety
/// Supply the oldest queued pass under the compiler lock and keep it alive
/// through return. The synchronous, non-unwinding callback must perform the
/// native operations in mfcs_pass.h, including dequeue without freeing.
// SAFETY: Sole implementation of pectin_retire_pass in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_retire_pass(pass: *mut c_void, perform: Retire) {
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

/// # Safety
/// Lend the initialized wrapper prefix of the pass being recorded, aligned
/// and immutable for the call. The synchronous, non-unwinding waits may
/// retire older passes but must not mutate or free these wrappers.
// SAFETY: Sole implementation of pectin_wait_inputs in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wait_inputs(
    wrappers: *const Binding,
    count: u32,
    storage: unsafe extern "C" fn(Access),
    writer: unsafe extern "C" fn(u32) -> bool,
) -> bool {
    // SAFETY: The locked pass owns the initialized chunk through all waits.
    let bindings = unsafe { core::slice::from_raw_parts(wrappers, count as usize) };
    retirement::wait_inputs(
        bindings,
        // SAFETY: Only older passes can retire while this call holds the compiler lock.
        |access| unsafe { storage(access) },
        // SAFETY: The backend remains live through the synchronous writer waits.
        |handle| unsafe { writer(handle) },
    )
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

// SAFETY: Unique scalar implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_aspect_store(store: bool, bound: bool, scratch: bool) -> bool {
    crate::pass::aspect_store(store, bound, scratch)
}

// SAFETY: Unique by-value implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_color_store(
    index: u32,
    bound: bool,
    resolve: bool,
    destination: bool,
) -> Diagnostic {
    crate::pass::color_store(index, bound, resolve, destination)
}
