//! Native instruction traversal and texture planner exports from mfcs_tmu.h.
#![allow(
    unsafe_code,
    reason = "Borrow the native unit list and synchronously visit Mesa instructions"
)]

use crate::sampling_nir::{Builder, Def};
use crate::texture::{
    Key,
    format::Format,
    tmu::{self, Instruction, Plan, Unit, Usage},
};
use core::ffi::c_void;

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
