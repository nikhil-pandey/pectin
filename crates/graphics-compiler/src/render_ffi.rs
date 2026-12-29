//! C exports for graphics/compiler/mfcs_render.h.
#![allow(unsafe_code, reason = "C exports for the native Metal render pipeline")]

use crate::render::{
    self, Blend, BlendMode, Color, DrawTarget, MetalStencil, Primitive, ShaderIo, VertexBinding,
    VertexFormat, VertexLayout,
};

// SAFETY: Unique value-only implementation of pectin_render_vertex_format.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_vertex_format(metal: u8) -> VertexFormat {
    render::vertex_format(metal)
}

// SAFETY: Unique value-only implementation of pectin_render_binding.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_binding(
    previous: VertexBinding,
    buffer: u8,
    layout: VertexLayout,
    dynamic_stride: u32,
) -> VertexBinding {
    previous.bind(buffer, layout, dynamic_stride)
}

// SAFETY: Unique value-only implementation of pectin_render_samples.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_samples(count: u32, coverage: bool, mask: bool) -> render::Samples {
    render::samples(count, coverage, mask)
}

/// # Safety
/// The eight initialized pipeline colors stay readable and immutable during
/// this call.
// SAFETY: Unique implementation of the private mfcs_render.h export.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_colors(
    colors: *const [Color; 8],
    fragment: bool,
    msaa: bool,
    alpha_to_one: bool,
) -> render::ColorPlan {
    // SAFETY: mfrp_pipeline_create borrows the descriptor for the whole call.
    let colors = unsafe { &*colors };
    render::color_plan(
        colors,
        fragment,
        msaa,
        alpha_to_one,
        pectin_graphics_layout::image::blends,
    )
}

/// # Safety
/// The eight initialized pipeline colors stay readable and immutable during
/// this call. The native format query accepts every mapped render format.
// SAFETY: Unique implementation of the private mfcs_render.h export.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_render_colors(
    colors: *const [Color; 8],
    fragment: bool,
    msaa: bool,
    alpha_to_one: bool,
    blends: extern "C" fn(u32) -> bool,
) -> render::ColorPlan {
    // SAFETY: mfrp_pipeline_create borrows the descriptor for the whole call.
    let colors = unsafe { &*colors };
    render::color_plan(colors, fragment, msaa, alpha_to_one, |f| blends(f))
}

// SAFETY: Unique value-only implementation of pectin_render_blend_mode.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_blend_mode(
    color: Color,
    format: u32,
    index: u8,
    msaa: bool,
    alpha_to_one: bool,
    blendable: bool,
) -> BlendMode {
    color.mode(format, index, msaa, alpha_to_one, blendable)
}

// SAFETY: Unique value-only implementation of pectin_render_shader_blend.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_shader_blend(color: Color) -> Blend {
    color.shader()
}

// SAFETY: Unique value-only implementation of pectin_render_target.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_target(color: Color, format: u32, software: bool) -> DrawTarget {
    color.target(format, software)
}

// SAFETY: Unique value-only implementation of the existing native blend-factor helper.
#[unsafe(no_mangle)]
extern "C" fn rp_target_blend_factor(format: u32, factor: u8) -> u8 {
    render::target_factor(format, factor)
}

// SAFETY: Unique value-only implementation of pectin_render_predict.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_predict(io: ShaderIo, topology: u8) -> Primitive {
    io.predict(topology)
}

// SAFETY: Unique value-only implementation of pectin_render_primitive.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_primitive(
    io: ShaderIo,
    metal: u8,
    vertex_only: bool,
    fill: u8,
    flip: bool,
    restart: u8,
) -> Primitive {
    io.primitive(metal, vertex_only, fill, flip, restart)
}

// SAFETY: Sole value-only implementation of pectin_render_stencil_draws.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_stencil_draws(
    front: u8,
    back: u8,
    depth_write: bool,
) -> render::StencilDraws {
    render::stencil_draws(front, back, depth_write)
}

use render::raster;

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

/// # Safety
/// The caller must keep the uploaded buffers and context live during the call.
/// The callback must accept indices below n and return initialized coordinates
/// (w = 0 on failure) without unwinding or retaining the context.
// SAFETY: Unique export matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_coverage(
    matrix: render::Transform,
    width: u32,
    height: u32,
    n: u32,
    strip: bool,
    context: *const core::ffi::c_void,
    read: unsafe extern "C" fn(*const core::ffi::c_void, u32) -> render::Position,
) -> render::Coverage {
    render::coverage(matrix, width, height, n, strip, |i| {
        // SAFETY: For i < n the stack context and retained uploads are live until read returns.
        unsafe { read(context, i) }
    })
    .unwrap_or(render::Coverage {
        rects: [[0; 4]; 64],
        count: 0,
    })
}

use crate::specialization::{self, Fields, Key, MAX_FIELDS, Wanted};

/// # Safety
/// Pass an initialized 128-field array and a separate initialized count.
/// The translator must have exclusive access to both until return.
// SAFETY: The sole translator owns the zero-initialized pipeline arrays and count until publication.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_record(
    fields: &mut Fields,
    count: &mut u32,
    buffer: u64,
    base: u64,
    bytes: u32,
    components: u8,
) {
    specialization::record(fields, count, buffer, base, bytes, components)
}

/// # Safety
/// Keep all 128 fields and the 32-byte key initialized, live and immutable until return.
// SAFETY: Published fields and the compile key remain immutable during the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_known(
    fields: &Fields,
    count: u32,
    key: &Key,
    buffer: u64,
    offset: u64,
    bytes: u32,
) -> u8 {
    specialization::known(fields, count, key, buffer, offset, bytes)
}

/// # Safety
/// Lend all 64 initialized configuration bytes and exclusive, disjoint
/// storage for 16 eight-byte Mesa constants. Only read the output on success.
// SAFETY: Sole implementation of pectin_fragment_config in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_fragment_config(
    load: specialization::Load,
    config: &specialization::Config,
    size: u8,
    out: &mut MaybeUninit<specialization::Constants>,
) -> bool {
    let Some(constants) = load.config(config, size) else {
        return false;
    };
    out.write(constants);
    true
}

/// # Safety
/// Keep the initialized fields and key immutable and lend exclusive,
/// disjoint storage for 16 lane tags. Only read the output on success.
// SAFETY: Sole implementation of pectin_fragment_values in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_fragment_values(
    load: specialization::Load,
    fields: &Fields,
    count: u32,
    key: &Key,
    out: &mut MaybeUninit<specialization::Values>,
) -> bool {
    let Some(values) = load.values(fields, count, key) else {
        return false;
    };
    out.write(values);
    true
}

type FragmentOp = unsafe extern "C" fn(*mut c_void, specialization::Step) -> bool;

/// # Safety
/// The callback must synchronously perform clone and folding steps on the
/// caller's private shader, without retaining the context or unwinding.
// SAFETY: Sole implementation of pectin_fragment_fields in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_fragment_fields(
    instructions: u32,
    threshold: u32,
    context: *mut c_void,
    apply: FragmentOp,
) -> bool {
    // SAFETY: rp_find_fields keeps its translation context live until return.
    specialization::find_fields(instructions, threshold, |step| unsafe {
        apply(context, step)
    })
}

/// # Safety
/// Lend the initialized immutable key. The callback must perform each step
/// synchronously on the caller's private shader without retaining the context
/// or unwinding. It may only read the key.
// SAFETY: Sole implementation of pectin_fragment_shader in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_fragment_shader(
    cacheable: bool,
    size: u8,
    key: &Key,
    context: *mut c_void,
    apply: FragmentOp,
) {
    // SAFETY: rp_fragment_shader retains its private context and immutable key.
    specialization::fragment(cacheable, size, key, |step| unsafe { apply(context, step) })
}

/// # Safety
/// Keep the 128 fields and 128 words initialized and immutable. Provide exclusive
/// access to a separate initialized 32-byte key until return.
// SAFETY: The draw owns the key separately from the initialized scratch words and published fields.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_pack(
    fields: &Fields,
    count: u32,
    words: &[u32; MAX_FIELDS],
    key: &mut Key,
) -> bool {
    specialization::pack(fields, count, key, |i, _| Some(words[i]))
}

/// # Safety
/// Hold the pipeline lock for exclusive access to the eight initialized entries
/// and separate version count. Keep the disjoint 32-byte key initialized and immutable.
// SAFETY: The pipeline lock protects the version count and history. The draw owns the key.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_want(
    wanted: &mut [Wanted; 8],
    versions: &mut u32,
    key: &Key,
) -> bool {
    specialization::want(wanted, versions, key)
}

use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use render::{Constants, KeyStage, PipelineState};

/// # Safety
/// Lend an initialized mask and disjoint output table. For each selected
/// bit, values must contain the corresponding initialized 16-byte raw row
/// or four-byte word. Neither input is retained after the call.
// SAFETY: Unique implementation of pectin_pack_constants in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pack_constants(
    set: &[u64; 2],
    values: *const u8,
    raw: bool,
    out: &mut MaybeUninit<Constants>,
) -> bool {
    let width = if raw { 16 } else { 4 };
    let Some(table) = Constants::pack(*set, |index, row| {
        // SAFETY: pack visits only selected rows in 0..128. The caller
        // supplied the row bytes and the temporary output is disjoint.
        let source = unsafe { core::slice::from_raw_parts(values.add(index * width), width) };
        row[..width].copy_from_slice(source);
    }) else {
        return false;
    };
    out.write(table);
    true
}

#[repr(C)]
struct Descriptor {
    vs_bitcode: *const c_void,
    vs_size: usize,
    vs_name: *const c_char,
    fs_bitcode: *const c_void,
    fs_size: usize,
    fs_name: *const c_char,
    linked: MaybeUninit<[*const c_void; 2]>,
    vs_linked_count: u32,
    fs_linked_count: u32,
    state: PipelineState,
    vs_constants: *const Constants,
    fs_constants: *const Constants,
    fs_config: u8,
    topology_class: u8,
    defer_translation: u8,
}

/// # Safety
/// Only the translator may update stage and attribute fields until publication.
/// Other threads may hold the pipeline or wait on its condition. Lend a live, aligned, immutable
/// descriptor with fetched color formats and, when there are vertex inputs, the
/// descriptor flag. Initialize each selected format, its buffer when supported,
/// the step of each valid buffer and the offset of each accepted attribute.
/// Callbacks must run synchronously without unwinding or retaining pointers.
/// The queries inspect the live stage records and shader. The writer must
/// append to the pipeline's initially empty 16-entry attribute arrays.
// SAFETY: Sole implementation of pectin_render_inputs in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_inputs(
    inputs: render::ShaderInputs,
    d: *const Descriptor,
    pipeline: *mut c_void,
    indirect: unsafe extern "C" fn(*const c_void) -> bool,
    float_input: unsafe extern "C" fn(*const c_void, u8) -> bool,
    append: unsafe extern "C" fn(*mut c_void, *const Descriptor, u8, u8, u8),
) -> render::InputStatus {
    if let Err(status) = inputs.validate(
        // SAFETY: Only called for deferred pipelines with both stages live.
        || unsafe { indirect(pipeline) },
        // SAFETY: Only fetched colors below eight are read.
        |i| unsafe { (*d).state.color[i].pixel_format != 0 },
        // SAFETY: A nonzero input mask requires this flag.
        || unsafe { (*d).state.has_vertex_desc != 0 },
    ) {
        return status;
    }
    inputs.attributes(
        // SAFETY: Only selected locations below 16 are visited.
        |i| unsafe { (*d).state.attr[i].format },
        // SAFETY: Only supported formats need a buffer.
        |i| unsafe { (*d).state.attr[i].buffer },
        // SAFETY: The selected buffer has been checked against the 31-slot limit.
        |slot| unsafe { (*d).state.layout[slot].step_function },
        // SAFETY: The shader is live and the selected location is below 16.
        |i| unsafe { float_input(pipeline, i) },
        // SAFETY: Each validated location appends once, at most 16 entries.
        |i, kind, components| unsafe { append(pipeline, d, i, kind, components) },
    )
}

#[repr(C)]
struct OwnedKey {
    bytes: *mut MaybeUninit<u8>,
    len: usize,
    capacity: usize,
}

const _: () = {
    assert!(size_of::<OwnedKey>() == 24 && align_of::<OwnedKey>() == 8);
    assert!(offset_of!(OwnedKey, len) == 8 && offset_of!(OwnedKey, capacity) == 16);
};

/// # Safety
/// Keep the descriptor and any non-null constant tables and NUL-terminated
/// names live and immutable until return. Transfer the result back to
/// pectin_release_key exactly once when all readers have finished.
// SAFETY: The only implementation of pectin_render_share_key in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_share_key(d: &Descriptor, disk: bool) -> OwnedKey {
    let stages = [
        (d.vs_bitcode, d.vs_size, d.vs_name, d.vs_constants),
        (d.fs_bitcode, d.fs_size, d.fs_name, d.fs_constants),
    ]
    .map(|(module, size, name, table)| KeyStage {
        address: if disk { 0 } else { module.addr() },
        size,
        name: if name.is_null() {
            &[0]
        } else {
            // SAFETY: The caller supplies a live, terminated function name.
            unsafe { CStr::from_ptr(name) }.to_bytes_with_nul()
        },
        // SAFETY: The optional table is live and immutable for this serialization.
        constants: unsafe { table.as_ref() },
    });
    let Some(data) = d.state.key_bytes(stages, d.topology_class, d.fs_config) else {
        return OwnedKey {
            bytes: core::ptr::null_mut(),
            len: 0,
            capacity: 0,
        };
    };
    let (bytes, len, capacity) = data.into_raw_parts();
    OwnedKey {
        bytes,
        len,
        capacity,
    }
}

/// # Safety
/// Lend the two terminated names of an unlinked deferred descriptor and
/// its new pipeline's disjoint, zeroed name buffers until return.
// SAFETY: Sole implementation of pectin_deferred_names in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_deferred_names(d: &Descriptor, names: &mut templates::Names) -> bool {
    let source = [d.vs_name, d.fs_name].map(|name| {
        // SAFETY: Both stages have a live, terminated name for this call.
        unsafe { CStr::from_ptr(name) }.to_bytes_with_nul()
    });
    templates::save_names(source, names)
}

impl OwnedKey {
    /// # Safety
    /// Lend a live successful serialization from pectin_render_share_key
    /// with initialized mask-selected rows, immutable for this borrow.
    unsafe fn as_bytes(&self) -> &[u8] {
        // SAFETY: Serialization omits padding and every unselected row.
        unsafe { core::slice::from_raw_parts(self.bytes.cast(), self.len) }
    }
}

/// # Safety
/// Hold the registry lock until retaining the returned pipeline or publishing
/// the new one. The synchronous cursor must advance over live, immutable local
/// keys without unwinding or retaining its argument. All keys must satisfy
/// OwnedKey::as_bytes. Lend the descriptor and optional constant tables, plus
/// disjoint fresh descriptor storage and the new pipeline's zeroed tables and
/// saved names. Keep that storage and the bitcode stable until destruction.
// SAFETY: Sole implementation of pectin_share_deferred in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_share_deferred(
    mut head: *mut c_void,
    key: &OwnedKey,
    next: unsafe extern "C" fn(*mut *mut c_void) -> *const OwnedKey,
    d: &Descriptor,
    out: *mut Descriptor,
    names: &templates::Names,
    tables: &mut [Constants; 2],
) -> *mut c_void {
    let candidates = core::iter::from_fn(|| {
        if head.is_null() {
            return None;
        }
        let pipeline = head;
        // SAFETY: The registry lock pins this record and its immutable key.
        let bytes = unsafe { (*next(&mut head)).as_bytes() };
        Some((pipeline, bytes))
    });
    // SAFETY: The caller retains the newly serialized key across the lookup.
    if let Some(pipeline) = templates::shared_pipeline(unsafe { key.as_bytes() }, candidates) {
        return pipeline;
    }

    // SAFETY: malloc supplied disjoint, aligned storage for one descriptor.
    // Copy the record including padding before rebasing its borrowed fields.
    let copy = unsafe {
        out.copy_from_nonoverlapping(d, 1);
        &mut *out
    };
    copy.vs_name = names[0].as_ptr().cast();
    copy.fs_name = names[1].as_ptr().cast();
    copy.linked.write([core::ptr::null(); 2]);
    copy.vs_linked_count = 0;
    copy.fs_linked_count = 0;
    for (slot, table) in [&mut copy.vs_constants, &mut copy.fs_constants]
        .into_iter()
        .zip(tables)
    {
        // SAFETY: Each non-null pointer is a live table. MaybeUninit copies
        // inactive rows without interpreting them as initialized bytes.
        if let Some(source) = unsafe { slot.as_ref() } {
            *table = *source;
            *slot = table;
        }
    }
    core::ptr::null_mut()
}

/// # Safety
/// Supply a zeroed record or the original, uniquely owned allocation from
/// pectin_render_share_key. Its bytes, length and capacity must be unchanged.
// SAFETY: Unique destructor for the private key record in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_release_key(key: OwnedKey) {
    if !key.bytes.is_null() {
        // SAFETY: Reconstruct the same allocation after its final native use.
        drop(unsafe { Vec::from_raw_parts(key.bytes, key.len, key.capacity) });
    }
}

const _: () = {
    assert!(size_of::<Descriptor>() == 720 && align_of::<Descriptor>() == 8);
    assert!(offset_of!(Descriptor, vs_bitcode) == 0);
    assert!(offset_of!(Descriptor, vs_size) == 8);
    assert!(offset_of!(Descriptor, vs_name) == 16);
    assert!(offset_of!(Descriptor, fs_bitcode) == 24);
    assert!(offset_of!(Descriptor, fs_size) == 32);
    assert!(offset_of!(Descriptor, fs_name) == 40);
    assert!(offset_of!(Descriptor, vs_constants) == 696);
    assert!(offset_of!(Descriptor, fs_constants) == 704);
    assert!(offset_of!(Descriptor, fs_config) == 712);
    assert!(offset_of!(Descriptor, topology_class) == 713);
    assert!(offset_of!(Descriptor, defer_translation) == 714);
    assert!(offset_of!(Descriptor, linked) == 48);
    assert!(offset_of!(Descriptor, vs_linked_count) == 64);
    assert!(offset_of!(Descriptor, fs_linked_count) == 68);
    assert!(offset_of!(Descriptor, state) == 72);
};

use crate::render::attributes::{self, Output, PointSize};
use crate::sampling_nir::{Alu, Def, Pred};

/// # Safety
/// mfcs.c must provide a live, exclusive NIR cursor and the
/// immutable sample_ops table. Each callback must synchronously emit into
/// that shader, return a live definition and never unwind.
// SAFETY: Sole implementation of pectin_render_base_vertex.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_base_vertex(b: Alu<'_>) -> Def<'_> {
    b.base_vertex()
}

/// # Safety
/// Supply the cursor described by pectin_render_base_vertex and a live
/// scalar widened to 32 bits in that shader.
// SAFETY: Sole implementation of pectin_render_point_size.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_point_size<'a>(b: Alu<'a>, size: Def<'a>) -> PointSize<'a> {
    b.point_size(size)
}

/// # Safety
/// Supply the same exclusive cursor and predicate from pectin_render_point_size
/// and a live four-component 32-bit position in that shader.
// SAFETY: Sole implementation of pectin_render_point_position.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_point_position<'a>(
    b: Alu<'a>,
    position: Def<'a>,
    hidden: Pred<'a>,
) -> Def<'a> {
    b.point_position(position, hidden)
}

/// # Safety
/// Supply the cursor described by pectin_render_base_vertex and a live
/// two-component floating-point input in that shader.
// SAFETY: Sole implementation of pectin_render_point_coord.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_point_coord<'a>(b: Alu<'a>, coord: Def<'a>) -> Def<'a> {
    b.point_coord(coord)
}

/// # Safety
/// Supply the cursor described by pectin_render_base_vertex and a live
/// integer stencil value from that shader. mfrp_draw uses steps 1 through 8.
// SAFETY: Sole implementation of pectin_render_stencil_discard.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_stencil_discard<'a>(
    b: Alu<'a>,
    value: Def<'a>,
    step: u32,
) -> Pred<'a> {
    b.stencil_discard(value, step)
}

// SAFETY: Unique value-only implementation of pectin_render_stencil_output.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_stencil_output(step: u32, stencil: bool, sample_mask: bool) -> Output {
    attributes::stencil_output(step, stencil, sample_mask)
}

/// # Safety
/// Supply the exclusive fragment shader cursor and callbacks described by
/// pectin_render_base_vertex. Tile reads must return a scalar 32-bit word.
// SAFETY: Sole implementation of pectin_render_xr_load in mfcs.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_xr_load(b: Alu<'_>, component: u32) -> Def<'_> {
    b.xr_load(component)
}

// SAFETY: Sole value-only implementation of pectin_render_xr_valid_store in mfcs.c.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_xr_valid_store(
    is_float: bool,
    components: u8,
    bits: u8,
    write_mask: u32,
) -> bool {
    render::xr::valid_store(is_float, components, bits, write_mask)
}

/// # Safety
/// Supply the cursor described by pectin_render_xr_load and a live 32-bit
/// floating-point value with at least three components from that shader.
// SAFETY: Sole implementation of pectin_render_xr_store in mfcs.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_xr_store<'a>(b: Alu<'a>, rgba: Def<'a>, mask: u32) -> Def<'a> {
    b.xr_store(rgba, mask)
}

use crate::pass::Texture;
use crate::pass_ffi::{Buffer, copy_fragment_value};
use crate::render::stage::{self, KeyState, Samplers, StageStatus, VariantKey};
use crate::schedule::{Action, Variant};
use crate::texture::{INLINE, Key as SamplerKey, SLOTS, Sampler};
use crate::texture_ffi::{bound_sampler, bound_texture, inline_samplers};

/// # Safety
/// The pipeline lock must pin the list and all initialized, immutable keys.
/// The synchronous callback advances the native cursor, returning its current
/// key or null at the end. It may not unwind.
// SAFETY: Sole implementation of pectin_render_find in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_find(
    key: &VariantKey,
    cursor: *mut c_void,
    next: unsafe extern "C" fn(*mut c_void) -> *const VariantKey,
) -> bool {
    key.find(core::iter::from_fn(|| {
        // SAFETY: Each non-null key is live and immutable under the lock.
        unsafe { next(cursor).as_ref() }
    }))
}

/// # Safety
/// Lend the initialized fields, immutable buffer descriptors and a disjoint
/// initialized draw key. Each selected binding initializes bytes, contents
/// when bytes is null, and the length for a present source. Its in-bounds
/// field bytes stay initialized, readable and unchanged for this call.
// SAFETY: Sole implementation of pectin_render_values_key in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_values_key(
    key: &mut VariantKey,
    fields: &Fields,
    count: u32,
    buffers: &[MaybeUninit<Buffer>; crate::compiler::BUFFERS],
) -> bool {
    key.specialize(fields, count, |slot, offset, out| {
        let Some(buffer) = buffers.get(slot) else {
            return false;
        };
        // SAFETY: Only a selected binding and its in-bounds source bytes are read.
        unsafe { copy_fragment_value(buffer, offset, out) }
    })
}

/// # Safety
/// Keep the initialized draw key immutable. Hold the pipeline lock for
/// exclusive access to the separate initialized demand table and version count.
// SAFETY: Sole implementation of pectin_render_values_action in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_values_action(
    key: &VariantKey,
    state: Variant,
    ok: bool,
    wanted: &mut [Wanted; 8],
    versions: &mut u32,
) -> Action {
    key.values_action(state, ok, wanted, versions)
}

// SAFETY: Unique value-only implementation of pectin_render_predictable.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_predictable(
    vertex_textures: u32,
    vertex_samplers: u32,
    fragment_textures: u32,
    fragment_samplers: u32,
    tmu_textures: u32,
    tmu_samplers: u32,
) -> bool {
    stage::predictable(
        vertex_textures,
        vertex_samplers,
        fragment_textures,
        fragment_samplers,
        tmu_textures,
        tmu_samplers,
    )
}

/// # Safety
/// Lend exclusive access to the 16 zeroed fragment bindings allocated by rp_predict_key.
// SAFETY: Sole implementation of pectin_render_predict_bindings.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_predict_bindings(mask: u32, textures: &mut [Texture; SLOTS]) {
    stage::predict_bindings(mask, textures)
}

#[repr(C)]
struct StageInputs<'a> {
    texture_mask: u32,
    sampler_mask: u32,
    inline_count: u32,
    dimensions: &'a [MaybeUninit<u8>; SLOTS],
    inline_bits: &'a [MaybeUninit<u64>; INLINE],
    textures: &'a [MaybeUninit<Texture>; SLOTS],
    samplers: &'a [MaybeUninit<Sampler>; SLOTS],
}

const _: () = {
    assert!(size_of::<StageInputs>() == 48 && align_of::<StageInputs>() == 8);
    assert!(
        offset_of!(StageInputs, texture_mask) == 0 && offset_of!(StageInputs, sampler_mask) == 4
    );
    assert!(
        offset_of!(StageInputs, inline_count) == 8 && offset_of!(StageInputs, dimensions) == 16
    );
    assert!(offset_of!(StageInputs, inline_bits) == 24 && offset_of!(StageInputs, textures) == 32);
    assert!(offset_of!(StageInputs, samplers) == 40);
};

/// # Safety
/// Both stages and all their arrays remain immutable and live until return.
/// Initialize selected handles and valid flags, bound descriptors and their
/// dimensions, the first min(inline_count, 8) words, and all TMU masks.
/// The synchronous decoder fills each temporary key without retaining it.
/// Lend exclusive disjoint output storage for the key and any sampler snapshot.
// SAFETY: Sole implementation of pectin_render_key in mfcs_texture.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_key(
    output: &mut MaybeUninit<VariantKey>,
    state: KeyState,
    stages: &[StageInputs<'_>; 2],
    texture_samplers: &[u32; SLOTS],
    samplers: Option<&mut MaybeUninit<Samplers>>,
    decode: unsafe extern "C" fn(u64, &mut SamplerKey),
) -> StageStatus {
    let key = output.write(VariantKey::new(state.raster_mask, stages[1].texture_mask));
    key.prepare(
        state,
        texture_samplers,
        |index, stage| {
            let input = &stages[index];
            // SAFETY: Only declared inline words are decoded during this call.
            let inline = unsafe { inline_samplers(input.inline_bits, input.inline_count, decode) };
            stage.prepare(
                input.texture_mask,
                input.sampler_mask,
                // SAFETY: Only selected slots reach the readers. Bound slots are initialized.
                |slot| unsafe { bound_texture(&input.textures[slot], &input.dimensions[slot]) },
                // SAFETY: The selected flag and any valid sampler are initialized.
                |slot| unsafe { bound_sampler(&input.samplers[slot]) }.unwrap_or_default(),
                inline,
            )
        },
        |original| {
            if let Some(samplers) = samplers {
                samplers.write(*original);
            }
        },
    )
}

/// # Safety
/// Lend the initialized key exclusively. Keep the disjoint 64-byte input
/// live and immutable, with its first min(size, 64) bytes initialized.
// SAFETY: Sole implementation of pectin_render_config_key in mfcs_texture.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_config_key(
    key: &mut VariantKey,
    size: u8,
    config: &[MaybeUninit<u8>; 64],
    stencil: u8,
) {
    // SAFETY: configure visits only the declared, capacity-limited prefix.
    key.configure(size, stencil, |i| unsafe { config[i].assume_init() });
}

// SAFETY: Value-only export matching mfcs_render.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_writes_memory(
    vertex_read_only: bool,
    fragment_read_only: bool,
) -> bool {
    render::draw::writes_memory(vertex_read_only, fragment_read_only)
}

// SAFETY: Value-only export matching mfcs_render.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_can_join(
    fixed: bool,
    writes: bool,
    vertex: u32,
    fragment: u32,
) -> bool {
    render::draw::can_join(fixed, writes, vertex, fragment)
}

// SAFETY: Value-only export matching mfcs_render.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_unsampled(
    fragment: bool,
    vertex: u32,
    textures: u32,
    sampled: u32,
) -> u32 {
    render::draw::unsampled(fragment, vertex, textures, sampled)
}

// SAFETY: Sole value-only implementation of pectin_render_trace_size.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_trace_size(width: u32, height: u32) -> bool {
    render::draw::trace_size(width, height)
}

/// # Safety
/// Lend the immutable texture slots and exclusive, disjoint mode storage.
/// Initialize each selected handle and the dimensions of bound textures.
// SAFETY: Sole implementation of pectin_render_trace_bindings in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_trace_bindings(
    mask: u32,
    raster: u32,
    textures: &[MaybeUninit<Texture>; SLOTS],
    modes: &mut MaybeUninit<[u8; SLOTS]>,
) {
    modes.write(render::draw::trace_bindings(mask, raster, |slot| {
        let t = textures[slot].as_ptr();
        // SAFETY: Only selected slots are queried. Unbound slots need only a handle.
        if unsafe { (*t).handle } == 0 {
            return None;
        }
        // SAFETY: This selected, bound texture has both dimensions initialized.
        Some(unsafe { ((*t).width, (*t).height) })
    }));
}

/// # Safety
/// Lend the immutable texture slots and exclusive, disjoint output storage.
/// Initialize format and dimensions for every selected slot, even if unbound.
// SAFETY: Sole implementation of pectin_render_texture_log in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_texture_log(
    mask: u32,
    textures: &[MaybeUninit<Texture>; SLOTS],
    text: &mut MaybeUninit<[u8; 256]>,
) {
    text.write(render::draw::texture_log(mask, |slot| {
        let t = textures[slot].as_ptr();
        // SAFETY: The log reads just the three initialized fields of selected slots.
        unsafe { ((*t).pixel_format, (*t).width, (*t).height) }
    }));
}

/// # Safety
/// mfcs_render.h requires synchronous callbacks on the calling thread.
/// Keep the native draw context, pipeline, pass and active bindings live
/// throughout, including compiler waits and job splits. The budget callback
/// must return the current variant's valid unit count and initialized counts.
// SAFETY: Unique implementation of the private pectin_render_draw_batch ABI.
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
    )
}

use crate::render::templates::{self, Header};

type TemplateOp = unsafe extern "C" fn(*mut c_void, templates::Step) -> bool;

impl Descriptor {
    fn stages(&self) -> templates::Stages {
        templates::Stages {
            vertex: !self.vs_bitcode.is_null(),
            fragment: !self.fs_bitcode.is_null(),
            vertex_linked: self.vs_linked_count != 0,
            fragment_linked: self.fs_linked_count != 0,
        }
    }
}

/// # Safety
/// Lend the initialized immutable descriptor and private creation context.
/// Each callback must execute synchronously without retaining the sample
/// state or unwinding. Defer consumes the allocated pipeline even on failure.
// SAFETY: Sole implementation of pectin_render_create in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_create(
    d: &Descriptor,
    context: *mut c_void,
    apply: unsafe extern "C" fn(*mut c_void, templates::Create, &render::Samples) -> bool,
) -> bool {
    d.stages()
        .create(&d.state, d.defer_translation != 0, |step, samples| {
            // SAFETY: mfrp_pipeline_create owns the context and lends the sample state only for this call.
            unsafe { apply(context, step, samples) }
        })
}

/// # Safety
/// Lend the initialized immutable descriptor and a private translation
/// context. The callback must run synchronously, keep the shader pair live
/// through inspection and release the frontend lock on the unlock step.
// SAFETY: Sole implementation of pectin_render_translate in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_translate(
    d: &Descriptor,
    context: *mut c_void,
    apply: TemplateOp,
) -> bool {
    // SAFETY: rp_translate keeps the context and its two stage records live until return.
    d.stages()
        .translate(&d.state, |step| unsafe { apply(context, step) })
}

/// # Safety
/// Keep the descriptor, optional terminated vertex name and vertex bitcode
/// live and immutable. Lend an exclusive, disjoint flag. The callback must
/// synchronously hash the vertex bitcode without retaining the digest buffer.
// SAFETY: Sole implementation of pectin_fixed_position in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_fixed_position(
    d: &Descriptor,
    first: u8,
    buffers: u32,
    fixed: &mut bool,
    hash: unsafe extern "C" fn(*const Descriptor, *mut u8),
) {
    let result = d.stages().fixed_position(
        &d.state,
        first,
        buffers,
        d.vs_size,
        || {
            // SAFETY: The supplied name, if present, is a live C string.
            (!d.vs_name.is_null()).then(|| unsafe { CStr::from_ptr(d.vs_name) }.to_bytes())
        },
        || {
            let mut digest = [0; 32];
            // SAFETY: The descriptor stays live and the callback writes 32 bytes.
            unsafe { hash(d, digest.as_mut_ptr()) };
            digest
        },
    );
    if let Some(matches) = result {
        *fixed = matches;
    }
}

/// # Safety
/// Keep the validated header, payload and empty pipeline live through each
/// synchronous Mesa operation. Reset can run after either partial operation.
// SAFETY: Sole implementation of pectin_restore_templates in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_restore_templates(
    header: Header,
    payload: usize,
    vertex: i32,
    fragment: i32,
    context: *mut c_void,
    apply: TemplateOp,
) -> bool {
    // SAFETY: Native code owns both shaders and all backing storage.
    header.restore(payload, vertex, fragment, |step| unsafe {
        apply(context, step)
    })
}

/// # Safety
/// Supply the live pair of translated shaders exclusively through the
/// synchronous callback. It must not unwind or retain the stack context.
// SAFETY: Sole implementation of pectin_finish_templates in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_finish_templates(
    hit: bool,
    cacheable: bool,
    context: *mut c_void,
    apply: TemplateOp,
) -> bool {
    // SAFETY: Each shader is consumed at most once during the call.
    templates::finish(hit, cacheable, |step| unsafe { apply(context, step) })
}

/// # Safety
/// Lend aligned, writable storage for one cache header.
// SAFETY: Sole implementation of pectin_template_header in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_template_header(
    vertex: usize,
    fragment: usize,
    varyings: u32,
    out: &mut MaybeUninit<Header>,
) -> bool {
    let Some(header) = Header::store(vertex, fragment, varyings) else {
        return false;
    };
    out.write(header);
    true
}
