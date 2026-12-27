//! Native instruction traversal, texture planning and unit bindings from mfcs_tmu.h.
#![allow(
    unsafe_code,
    reason = "Borrow native units and selected bindings and synchronously visit Mesa instructions"
)]

use crate::compiler::BUFFERS;
use crate::pass::Texture;
use crate::pass_ffi::Buffer;
use crate::sampling_nir::{Builder, Def};
use crate::texture::{
    INLINE, Key, SLOTS,
    format::Format,
    tmu::{self, Binding, Instruction, Plan, Stage, Unit, Usage},
};
use crate::texture_ffi::selected_texture;
use core::ffi::c_void;
use core::mem::MaybeUninit;

type Visit = unsafe extern "C" fn(*mut c_void, Instruction);
type Walk = unsafe extern "C" fn(*mut c_void, *mut c_void, Visit);

/// # Safety
/// The context must be the exclusive callback slot passed to walk_textures,
/// and instruction must be a valid description from texture_op.
unsafe extern "C" fn visit(context: *mut c_void, instruction: Instruction) {
    // SAFETY: The walker calls this function synchronously with the same
    // aligned pointer to the live callback slot and no overlapping visits.
    let callback = unsafe { &mut *context.cast::<&mut dyn FnMut(Instruction)>() };
    callback(instruction);
}

/// # Safety
/// Supply a live shader and the synchronous walker from mfcs_tmu.h. It
/// must pass the context unchanged to sequential visits on this thread,
/// retain neither argument, and never unwind.
// SAFETY: Sole implementation of pectin_texture_scan in mfcs_tmu.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texture_scan(
    shader: *mut c_void,
    walk: Walk,
    tmu: bool,
    capacity: u32,
) -> Usage {
    tmu::scan(tmu.then_some(capacity), |mut callback| {
        let context = core::ptr::from_mut(&mut callback).cast();
        // SAFETY: This stack slot outlives every visit during the call.
        unsafe { walk(shader, context, visit) };
    })
}

// SAFETY: Sole value-only implementation of pectin_texture_unsampled in mfcs_tmu.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_texture_unsampled(read_mask: u32, tmu_textures: u32) -> u32 {
    tmu::unsampled(read_mask, tmu_textures)
}

/// # Safety
/// Supply an instruction from texture_op and a format from the immutable
/// catalog or null. A non-null unit list must have at least count initialized,
/// readable entries with no mutations for this call.
// SAFETY: Sole implementation of pectin_texture_plan in mfcs_tmu.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texture_plan(
    op: Instruction,
    format: Option<&Format>,
    key: Key,
    units: *const Unit,
    count: u32,
    capacity: u32,
    forbidden: u32,
    unbound_zero: bool,
    compute: bool,
) -> Plan {
    let units = if units.is_null() {
        None
    } else {
        assert!(count as usize <= tmu::DRAW_UNITS && capacity as usize <= tmu::DRAW_UNITS);
        // SAFETY: The caller owns this initialized prefix. The count is
        // bounded by the largest unit table and the borrow ends on return.
        Some(unsafe { core::slice::from_raw_parts(units, count as usize) })
    };
    op.plan(tmu::Bindings {
        format,
        key,
        units,
        capacity,
        forbidden,
        unbound_zero,
        compute,
    })
}

/// # Safety
/// Lend the immutable compute descriptors and initialized variant keys and swizzles.
/// The unit selects an initialized handle and a complete descriptor if bound.
/// For a fetch, each active texture and written buffer also supplies a handle.
// SAFETY: Sole implementation of pectin_cs_texture in mfcs_tmu.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_texture(
    unit: Unit,
    textures: &[MaybeUninit<Texture>; SLOTS],
    samplers: &[Key; SLOTS + INLINE],
    swizzles: &[u32; SLOTS],
    fetches: tmu::Fetches,
    active: u32,
    buffers: &[MaybeUninit<Buffer>; BUFFERS],
    written: u32,
) -> Binding {
    let slot = usize::from(unit.texture);
    let Some(texture) = textures.get(slot).and_then(|t| {
        // SAFETY: Only the texture selected by this unit is borrowed.
        unsafe { selected_texture(t) }
    }) else {
        return Binding::invalid();
    };
    let base_only = || {
        let textures = core::array::from_fn(|i| {
            if active & (1 << i) == 0 {
                return 0;
            }
            // SAFETY: Only active texture handles are initialized.
            unsafe { (*textures[i].as_ptr()).handle }
        });
        let buffers = core::array::from_fn(|i| {
            if written & (1 << i) == 0 {
                return 0;
            }
            // SAFETY: Only the handle of a written buffer is needed.
            unsafe { (*buffers[i].as_ptr()).handle }
        });
        fetches.base_copy(slot as u32, texture.into(), &textures, &buffers)
    };
    unit.bind(
        texture,
        samplers,
        Stage::Compute {
            swizzle: swizzles[slot],
            base_only: &base_only,
        },
    )
}

/// # Safety
/// Lend the selected texture and the draw's original, initialized sampler
/// keys without mutation. Only bound textures require a complete descriptor.
// SAFETY: Sole implementation of pectin_draw_texture in mfcs_tmu.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_draw_texture(
    unit: Unit,
    texture: &MaybeUninit<Texture>,
    samplers: &[Key; SLOTS + INLINE],
    read_only: bool,
) -> Binding {
    // SAFETY: This slot's handle is initialized, as is any bound descriptor.
    let Some(texture) = (unsafe { selected_texture(texture) }) else {
        return Binding::invalid();
    };
    unit.bind(texture, samplers, Stage::Fragment { read_only })
}

/// # Safety
/// Supply sample_builder's exclusive shader and matching callbacks as for
/// pectin_sample_lower. The LOD must be a live scalar in that shader.
// SAFETY: Sole implementation of pectin_tmu_lod in mfcs_tmu.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_tmu_lod<'a>(b: Builder<'a>, key: Key, lod: Def<'a>) -> Def<'a> {
    b.tmu_lod(key, lod)
}

/// # Safety
/// Supply the builder and optional LOD described by pectin_tmu_lod, a live
/// 32-bit coordinate of the given width, and the two-component base size
/// for normalized textures. All definitions must belong to the same shader.
// SAFETY: Sole implementation of pectin_tmu_coord in mfcs_tmu.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_tmu_coord<'a>(
    b: Builder<'a>,
    key: Key,
    coord: Def<'a>,
    count: u8,
    size: Option<Def<'a>>,
    lod: Option<Def<'a>>,
) -> Def<'a> {
    b.tmu_coord(key, coord, count, size, lod)
}

// SAFETY: Unique value-only implementation of pectin_record_fetch.
#[unsafe(no_mangle)]
extern "C" fn pectin_record_fetch(
    uses: tmu::Fetches,
    slot: u32,
    constant_zero: bool,
) -> tmu::Fetches {
    uses.record(slot, constant_zero)
}

/// # Safety
/// Supply valid, aligned and initialized arrays of 16 texture and 31 buffer
/// handles with no mutations through the duration of the call.
// SAFETY: Sole implementation of pectin_base_copy in texture_access.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_base_copy(
    uses: tmu::Fetches,
    slot: u32,
    view: tmu::View,
    textures: &[u32; 16],
    buffers: &[u32; 31],
) -> bool {
    uses.base_copy(slot, view, textures, buffers)
}

/// # Safety
/// Each array must hold three live, aligned, initialized and immutable
/// dimensions. A null threads pointer selects groups times local dimensions.
// SAFETY: Sole implementation of pectin_raster_reads in texture_access.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_raster_reads(
    view: tmu::View,
    groups: &[u32; 3],
    local: &[u32; 3],
    threads: Option<&[u32; 3]>,
) -> bool {
    view.raster(groups, local, threads)
}

/// # Safety
/// Supply a live builder for a memory texture instruction, its immutable
/// format and a value with the given shape in the same Mesa shader.
// SAFETY: Sole implementation of pectin_texture_result in mfcs_tmu.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texture_result<'a>(
    op: Instruction,
    builder: Builder<'a>,
    value: Def<'a>,
    components: u8,
    bits: u8,
) -> Def<'a> {
    op.memory_result(builder, value, components, bits)
}

/// # Safety
/// Supply either null or an immutable entry from the format catalog.
// SAFETY: Sole implementation of pectin_image_store in mfcs_tmu.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_image_store(
    render: bool,
    subpass: bool,
    format: Option<&Format>,
    integer: bool,
    bits: u8,
) -> tmu::Store {
    tmu::store(render, subpass, format, integer, bits)
}
