//! C exports for graphics/compiler/mfcs_render.h.
#![allow(unsafe_code, reason = "C exports for the native Metal render pipeline")]

mod lifetime;
mod translation;
pub(crate) mod variants;

use crate::render;

#[cfg(feature = "comparison")]
use crate::render::{
    Blend, BlendMode, Color, Primitive, ShaderIo, VertexBinding, VertexFormat, VertexLayout,
};

// SAFETY: Unique value-only implementation of pectin_render_vertex_format.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
extern "C" fn pectin_render_vertex_format(metal: u8) -> VertexFormat {
    render::vertex_format(metal)
}

// SAFETY: Unique value-only implementation of pectin_render_binding.
#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
extern "C" fn pectin_render_samples(count: u32, coverage: bool, mask: bool) -> render::Samples {
    render::samples(count, coverage, mask)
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
#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
extern "C" fn pectin_render_shader_blend(color: Color) -> Blend {
    color.shader()
}

// SAFETY: Unique value-only implementation of the existing native blend-factor helper.
#[unsafe(no_mangle)]
extern "C" fn rp_target_blend_factor(format: u32, factor: u8) -> u8 {
    render::target_factor(format, factor)
}

// SAFETY: Unique value-only implementation of pectin_render_predict.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
extern "C" fn pectin_render_predict(io: ShaderIo, topology: u8) -> Primitive {
    io.predict(topology)
}

// SAFETY: Unique value-only implementation of pectin_render_primitive.
#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
extern "C" fn pectin_render_stencil_draws(
    front: u8,
    back: u8,
    depth_write: bool,
) -> render::StencilDraws {
    render::stencil_draws(front, back, depth_write)
}

/// # Safety
/// The caller must keep the uploaded buffers and context live during the call.
/// The callback must accept indices below n and return initialized coordinates
/// (w = 0 on failure) without unwinding or retaining the context.
// SAFETY: Unique export matching mfcs_render.h.
#[cfg(feature = "comparison")]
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

use crate::specialization::{self, Fields, Key};
#[cfg(feature = "comparison")]
use crate::specialization::{MAX_FIELDS, Wanted};

#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
type FragmentOp = unsafe extern "C" fn(*mut c_void, specialization::Step) -> bool;

#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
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
        let source =
            unsafe { core::slice::from_raw_parts(values.add(index * width).cast(), width) };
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
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_inputs(
    inputs: render::ShaderInputs,
    d: *const Descriptor,
    pipeline: *mut c_void,
    indirect: unsafe extern "C" fn(*const c_void) -> bool,
    float_input: unsafe extern "C" fn(*const c_void, u8) -> bool,
    append: unsafe extern "C" fn(*mut c_void, *const Descriptor, u8, u8, u8),
) -> render::InputStatus {
    // SAFETY: The fixture supplies its own attribute sink and shader queries.
    unsafe { render_inputs(inputs, d, pipeline, indirect, float_input, append) }
}

/// # Safety
/// Retain the immutable descriptor and both live stages until return.
/// Initialize selected attributes, layouts and color formats and append
/// accepted attributes to the exclusive, empty 16-entry native arrays.
unsafe fn render_inputs(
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
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_share_key(d: &Descriptor, disk: bool) -> OwnedKey {
    // SAFETY: The native disk cache or comparison fixture retains the descriptor.
    unsafe { share_key(d, disk) }
}

/// # Safety
/// Lend live, immutable constants and terminated names for both stages.
unsafe fn share_key(d: &Descriptor, disk: bool) -> OwnedKey {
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
unsafe fn deferred_names(d: &Descriptor, names: &mut templates::Names) -> bool {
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
unsafe fn share_deferred(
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
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_release_key(key: OwnedKey) {
    // SAFETY: The native caller transfers its uniquely owned Rust allocation.
    unsafe { release_key(key) };
}

/// # Safety
/// Transfer one unchanged key after its final reader, or a zeroed record.
unsafe fn release_key(key: OwnedKey) {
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

use crate::render::templates;
#[cfg(feature = "comparison")]
use crate::render::templates::Header;

#[cfg(feature = "comparison")]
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
/// Keep the descriptor, optional terminated vertex name and vertex bitcode
/// live and immutable. Lend an exclusive, disjoint flag. The callback must
/// synchronously hash the vertex bitcode without retaining the digest buffer.
unsafe fn fixed_position(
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
#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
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
