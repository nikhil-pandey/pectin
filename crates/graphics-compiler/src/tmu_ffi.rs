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
pub(crate) type Walk = unsafe extern "C" fn(*mut c_void, *mut c_void, Visit);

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
    // SAFETY: The supplied shader and walker remain live through every visit.
    unsafe { scan(shader, walk, tmu.then_some(capacity)) }
}

/// # Safety
/// Supply a live NIR shader and a synchronous non-unwinding walker that
/// passes the context unchanged to each visit and retains no pointers.
pub(crate) unsafe fn scan(shader: *mut c_void, walk: Walk, capacity: Option<u32>) -> Usage {
    tmu::scan(capacity, |mut callback| {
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

#[repr(C)]
struct Shape {
    components: u8,
    bits: u8,
}

#[repr(C)]
struct Load<'a> {
    op: Instruction,
    builder: Builder<'a>,
    key: Key,
    tex: *mut c_void,
    coord: Option<Def<'a>>,
    lod: Option<Def<'a>>,
    ms_index: Option<Def<'a>>,
    units: *const Unit,
    sample: unsafe extern "C" fn(
        Builder<'a>,
        *mut c_void,
        Key,
        Def<'a>,
    ) -> crate::sampling_nir::Sample<'a>,
    shape: unsafe extern "C" fn(Def<'a>) -> Shape,
    count: u32,
    capacity: u32,
    forbidden: u32,
    components: u8,
    unbound_zero: bool,
    compute: bool,
}

#[repr(C)]
struct Read<'a> {
    plan: Plan,
    value: Option<Def<'a>>,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Shape>() == 2 && align_of::<Shape>() == 1);
    assert!(offset_of!(Shape, components) == 0 && offset_of!(Shape, bits) == 1);
    assert!(size_of::<Load<'_>>() == 168 && align_of::<Load<'_>>() == 8);
    assert!(offset_of!(Load<'_>, op) == 0 && offset_of!(Load<'_>, builder) == 16);
    assert!(offset_of!(Load<'_>, key) == 80 && offset_of!(Load<'_>, tex) == 96);
    assert!(offset_of!(Load<'_>, coord) == 104 && offset_of!(Load<'_>, lod) == 112);
    assert!(offset_of!(Load<'_>, ms_index) == 120 && offset_of!(Load<'_>, units) == 128);
    assert!(offset_of!(Load<'_>, sample) == 136 && offset_of!(Load<'_>, shape) == 144);
    assert!(offset_of!(Load<'_>, count) == 152 && offset_of!(Load<'_>, capacity) == 156);
    assert!(offset_of!(Load<'_>, forbidden) == 160 && offset_of!(Load<'_>, components) == 164);
    assert!(offset_of!(Load<'_>, unbound_zero) == 165 && offset_of!(Load<'_>, compute) == 166);
    assert!(size_of::<Read<'_>>() == 16 && align_of::<Read<'_>>() == 8);
    assert!(offset_of!(Read<'_>, plan) == 0 && offset_of!(Read<'_>, value) == 8);
};

/// # Safety
/// Lend the original linked Mesa instruction, an exclusive builder at its
/// cursor, live source definitions and an immutable catalog descriptor or
/// null for a query or missing binding. The sample and shape callbacks must
/// read the same shader synchronously. Keep any active unit prefix readable
/// and unchanged until the instruction plan and optional result are returned.
// SAFETY: Sole implementation of pectin_lower_texture in mfcs_tmu.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_lower_texture<'a>(load: &Load<'a>) -> Read<'a> {
    let units = if load.units.is_null() {
        None
    } else {
        assert!(
            load.count as usize <= tmu::DRAW_UNITS && load.capacity as usize <= tmu::DRAW_UNITS
        );
        // SAFETY: Only the initialized unit prefix is borrowed. Mesa updates
        // the table after this call if the plan selects a new unit.
        Some(unsafe { core::slice::from_raw_parts(load.units, load.count as usize) })
    };
    let bindings = tmu::Bindings {
        format: load.builder.bound_format(),
        key: load.key,
        units,
        capacity: load.capacity,
        forbidden: load.forbidden,
        unbound_zero: load.unbound_zero,
        compute: load.compute,
    };
    let sources = tmu::Sources {
        builder: load.builder,
        coord: load.coord,
        lod: load.lod,
        ms_index: load.ms_index,
        components: load.components,
    };
    let (plan, value) = load.op.lower(
        bindings,
        sources,
        |coord| {
            // SAFETY: Only a selected sampling operation projects its
            // optional operands. The original instruction remains linked.
            let sample = unsafe { (load.sample)(load.builder, load.tex, load.key, coord) };
            sample.lower()
        },
        |value| {
            // SAFETY: The result was just emitted into this shader.
            let shape = unsafe { (load.shape)(value) };
            (shape.components, shape.bits)
        },
    );
    Read { plan, value }
}

// The first compiled variant supplies one unit table for the whole dispatch.
// Keep all native pointers unborrowed between individual bindings and submissions.
#[repr(C)]
pub(crate) struct ComputeResources {
    pub(crate) words: *mut [u32; crate::pass::params::COMPUTE_WORDS],
    grid: *const [u32; 3],
    textures: *const [MaybeUninit<Texture>; SLOTS],
    buffers: *const [MaybeUninit<Buffer>; BUFFERS],
    samplers: *const [Key; SLOTS + INLINE],
    swizzles: *const [u32; SLOTS],
    units: *const Unit,
    fetches: *const tmu::Fetches,
    pub(crate) count: u32,
    written: u32,
    width: u16,
    height: u16,
    pub(crate) writes_addresses: bool,
    pub(crate) logging: bool,
    pub(crate) dispatch: *mut pectin_graphics_v3d::compiler::ComputeDispatch,
    pub(crate) scratch: *mut pectin_graphics_layout::transfer::Buffer,
    pub(crate) wrappers: *mut pectin_graphics_layout::transfer::Buffer,
    pub(crate) error: *mut core::ffi::c_char,
    pub(crate) capacity: usize,
}

const _: () = {
    use core::mem::offset_of;
    type R = ComputeResources;
    assert!(size_of::<R>() == 120 && align_of::<R>() == 8);
    assert!(offset_of!(R, words) == 0 && offset_of!(R, grid) == 8);
    assert!(offset_of!(R, textures) == 16 && offset_of!(R, buffers) == 24);
    assert!(offset_of!(R, samplers) == 32 && offset_of!(R, swizzles) == 40);
    assert!(offset_of!(R, units) == 48 && offset_of!(R, fetches) == 56);
    assert!(offset_of!(R, count) == 64 && offset_of!(R, written) == 68);
    assert!(offset_of!(R, width) == 72 && offset_of!(R, height) == 74);
    assert!(offset_of!(R, writes_addresses) == 76 && offset_of!(R, logging) == 77);
    assert!(offset_of!(R, dispatch) == 80 && offset_of!(R, scratch) == 88);
    assert!(offset_of!(R, wrappers) == 96 && offset_of!(R, error) == 104);
    assert!(offset_of!(R, capacity) == 112);
};

impl ComputeResources {
    /// # Safety
    /// Supply the exclusive mapped parameter block and dispatch descriptor,
    /// immutable grid and texture table. Every selected descriptor is initialized.
    pub(crate) unsafe fn upload(&mut self, used: u32) {
        const BYTES: u32 = (crate::pass::params::COMPUTE_WORDS * size_of::<u32>()) as u32;
        // SAFETY: Clear the reserved prefix of the 64 KiB mapping and all
        // dispatch slots only after every required variant is ready.
        unsafe {
            self.words.write_bytes(0, 1);
            pectin_graphics_v3d::compiler::ComputeDispatch::initialize(
                self.dispatch,
                self.scratch,
                BYTES,
            );
        }
        // SAFETY: The caller lends only the reserved parameter words. The
        // mutable borrow ends before the driver writes any adjacent scratch.
        unsafe {
            crate::pass_ffi::write_compute_params(
                &mut *self.words,
                &*self.grid,
                self.width.into(),
                self.height.into(),
                used,
                &*self.textures,
            );
        }
    }

    /// # Safety
    /// Keep the compiled unit prefix, keys and descriptor arrays live and
    /// immutable. Select an initialized unit below count. For fetches each
    /// active texture and written buffer supplies a handle.
    pub(crate) unsafe fn binding(&self, index: u32, active: u32) -> Option<(&Texture, Binding)> {
        // SAFETY: The dispatcher visits only the first variant's active units.
        let unit = unsafe { *self.units.add(index as usize) };
        let slot = usize::from(unit.texture);
        // SAFETY: Inactive texture slots may be uninitialized.
        let textures = unsafe { &*self.textures };
        let texture = textures.get(slot).and_then(|t| {
            // SAFETY: The selected handle and any bound descriptor are initialized.
            unsafe { selected_texture(t) }
        })?;
        let base_only = || {
            let textures = core::array::from_fn(|i| {
                if active & (1 << i) == 0 {
                    return 0;
                }
                // SAFETY: Only active texture handles are initialized.
                unsafe { (*textures[i].as_ptr()).handle }
            });
            let buffers = core::array::from_fn(|i| {
                if self.written & (1 << i) == 0 {
                    return 0;
                }
                // SAFETY: Only the handle of a written buffer is needed.
                unsafe { (*(*self.buffers)[i].as_ptr()).handle }
            });
            // SAFETY: The compiled variant supplies the immutable fetch masks.
            let fetches = unsafe { &*self.fetches };
            fetches.base_copy(slot as u32, texture.into(), &textures, &buffers)
        };
        // SAFETY: The variant key is fully initialized. The texture lookup
        // above bounded the index into the parallel swizzle array.
        let (samplers, swizzle) = unsafe { (&*self.samplers, (*self.swizzles)[slot]) };
        let binding = unit.bind(
            texture,
            samplers,
            Stage::Compute {
                swizzle,
                base_only: &base_only,
            },
        );
        Some((texture, binding))
    }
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
