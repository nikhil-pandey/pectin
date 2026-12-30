//! Native instruction traversal, texture planning and unit bindings from mfcs_tmu.h.
#![allow(
    unsafe_code,
    reason = "Borrow native units and selected bindings and synchronously visit Mesa instructions"
)]

use crate::compiler::BUFFERS;
use crate::pass::Texture;
use crate::pass_ffi::Buffer;
use crate::texture::{
    INLINE, Key, SLOTS,
    tmu::{self, Binding, Instruction, Stage, Unit, Usage},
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
#[cfg(feature = "comparison")]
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

/// # Safety
/// Supply the live template and synchronous walker accepted by scan.
/// mfcs_tmu.h verifies that compute variants have sixteen texture units.
// SAFETY: Sole compute texture query declared in mfcs_tmu.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compute_unsampled(
    shader: *mut c_void,
    walk: Walk,
    read_mask: u32,
) -> u32 {
    // SAFETY: The template stays unchanged for both scans.
    let usage = unsafe { scan(shader, walk, Some(SLOTS as u32)) };
    tmu::unsampled(read_mask, usage.tmu_textures)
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

// SAFETY: Unique value-only implementation of pectin_record_fetch.
#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_raster_reads(
    view: tmu::View,
    groups: &[u32; 3],
    local: &[u32; 3],
    threads: Option<&[u32; 3]>,
) -> bool {
    view.raster(groups, local, threads)
}
