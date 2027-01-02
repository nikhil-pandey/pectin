//! Template resource access and divergence scans from native/resource_pass.h
//! at 68d0c0e2. The template stays immutable. Divergence owns a private clone.

#[cfg(native_coarsen_test)]
pub(super) mod reference;

use super::{Ctx, Graph, Read};
use crate::coarsen;
use crate::compiler::variant::{Cleanup, CleanupPass};
use crate::compiler::{Access, Usage};
use crate::nir_ffi;
use crate::sampling_nir::instruction::{self, Texture};
use crate::sampling_nir::lower::Inputs;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

type Context = *mut c_void;
type Apply = unsafe extern "C" fn(Context, CleanupPass) -> bool;

#[repr(u32)]
pub(super) enum Mode {
    Full = 0,
    Barriers = 1,
    Divergence = 2,
}

// Scans use the implementation and mode. Transformations also lend the
// shader and zeroed native cursor storage for the duration of each edit.
#[repr(C)]
pub(super) struct Cursor {
    shader: Context,
    pub(super) implementation: Context,
    _body_top: [MaybeUninit<u8>; 80],
    pub(super) at: MaybeUninit<pectin_graphics_v3d::compiler::Builder>,
    _extraction: [MaybeUninit<u8>; 52],
    pub(super) mode: Mode,
}

const _: () = {
    assert!(size_of::<Cursor>() == 192 && align_of::<Cursor>() == 8);
    assert!(offset_of!(Cursor, shader) == 0 && offset_of!(Cursor, implementation) == 8);
    assert!(offset_of!(Cursor, at) == 96);
    assert!(offset_of!(Cursor, mode) == 188 && size_of::<Mode>() == 4);
};

// SAFETY: compiler_abi.c checks the cursor and publishes the immutable
// wg_operations table. Validation writes only the private variant.
unsafe extern "C" {
    static pectin_cs_workgroup_ops: *const c_void;
    fn pectin_cs_validate_variant(shader: Context, units: u32);
}

pub(super) fn workgroup<'a>() -> Read<'a> {
    // SAFETY: Only the immutable operations table is borrowed for 'a.
    Read(unsafe { &*pectin_cs_workgroup_ops.cast() })
}

impl Cursor {
    /// # Safety
    /// Supply a private compute shader, stationary through the last edit.
    /// Hoisting starts at the entry point. Coarsening locates it later.
    pub(super) unsafe fn edit(shader: Context, entry: bool) -> Self {
        let implementation = if entry {
            // SAFETY: The private shader owns this live implementation.
            unsafe { nir_ffi::pectin_sample_inline_shader_get_entrypoint(shader) }
        } else {
            core::ptr::null_mut()
        };
        Self {
            shader,
            ..Self::new(implementation, Mode::Full)
        }
    }

    pub(super) fn handle(&mut self) -> Ctx<'_> {
        Ctx(NonNull::from(self).cast(), PhantomData)
    }

    /// # Safety
    /// Complete an entry-point hoist before any cleanup invalidates the
    /// shader or cursor. The caller retains exclusive access to both.
    pub(super) unsafe fn finish_hoist(&self, shared: u32) {
        // SAFETY: The original shader and compute implementation remain live.
        unsafe {
            (*self.shader.cast::<nir_ffi::ShaderPrefix>()).shared = shared;
            nir_ffi::nir_progress(true, self.implementation, 0);
        }
    }

    fn new(implementation: Context, mode: Mode) -> Self {
        Self {
            shader: core::ptr::null_mut(),
            implementation,
            _body_top: [MaybeUninit::new(0); 80],
            at: MaybeUninit::zeroed(),
            _extraction: [MaybeUninit::new(0); 52],
            mode,
        }
    }

    /// # Safety
    /// Retain the immutable implementation and the metadata for the
    /// selected mode. Use only read-only workgroup traversal operations.
    unsafe fn graph(&mut self) -> Graph<'_> {
        Graph {
            read: workgroup(),
            ctx: Ctx(NonNull::from(self).cast(), PhantomData),
        }
    }
}

enum Operand<'a> {
    Texture(Texture<'a>),
    Intrinsic(Inputs<'a>),
}

/// # Safety
/// Retain the immutable implementation and all its sources for 'a.
unsafe fn operands<'a>(implementation: Context) -> impl Iterator<Item = Operand<'a>> {
    // SAFETY: Only these two instruction types are projected. The linked
    // shader owns each instruction and its sources through this scan.
    unsafe {
        nir_ffi::instructions(implementation).filter_map(|instr| match instruction::tag(instr) {
            instruction::TEXTURE => Some(Operand::Texture(Texture::new(instr))),
            instruction::INTRINSIC => Some(Operand::Intrinsic(Inputs::new(instr))),
            _ => None,
        })
    }
}

/// # Safety
/// Hold the unpublished compute template and all its functions immutable
/// throughout the scan. The template must have complete resource operands.
pub(crate) unsafe fn scan(shader: Context, buffers: u32) -> Usage {
    // SAFETY: Each graph and its operands stay live until the next function.
    unsafe {
        let mut usage = Usage::new(nir_ffi::shared(shader), buffers);
        for implementation in nir_ffi::functions(shader) {
            let mut cursor = Cursor::new(implementation, Mode::Barriers);
            let flow = coarsen::control(&cursor.graph(), None, false).0;
            usage.barriers(flow.barrier, flow.in_loop, flow.bad_jump);
            for operand in operands(implementation) {
                match operand {
                    Operand::Texture(texture) => {
                        let (op, index, sampler) = texture.binding();
                        let access = Access::texture(op);
                        // Only a sampling operation requires the field to be initialized.
                        let sampler = if matches!(access, Access::Sample) {
                            *sampler
                        } else {
                            0
                        };
                        usage.track(access, Some(index), sampler, &[]);
                    }
                    Operand::Intrinsic(inputs) => {
                        let name = inputs.name();
                        let (access, source) = Access::intrinsic(name);
                        let index = source.and_then(|source| inputs.constant(source));
                        usage.track(access, index, 0, name);
                    }
                }
            }
        }
        usage
    }
}

/// # Safety
/// Supply the exclusively owned shader after lowering, its final texture
/// count and the immutable template. Cleanup operates on a private clone.
pub(crate) unsafe fn uneven(
    shader: Context,
    units: u32,
    template: Context,
    cleanup: Apply,
) -> bool {
    // SAFETY: Validate the finished variant before cloning its template.
    unsafe {
        pectin_cs_validate_variant(shader, units);
        divergence(template, cleanup)
    }
}

/// # Safety
/// Retain the immutable template until cloning is complete. Each cleanup
/// must synchronously operate on the fresh, exclusive shader.
unsafe fn divergence(template: Context, cleanup: Apply) -> bool {
    // SAFETY: Only this scan owns the clone. LCSSA and divergence metadata
    // are complete before the walk and no graph handles survive teardown.
    unsafe {
        let shader = nir_ffi::nir_shader_clone(core::ptr::null_mut(), template);
        Cleanup::Divergence.run(|pass| cleanup(shader, pass));
        let uneven = nir_ffi::functions(shader).any(|implementation| {
            let mut cursor = Cursor::new(implementation, Mode::Divergence);
            coarsen::control(&cursor.graph(), None, false).0.uneven
        });
        nir_ffi::ralloc_free(shader);
        uneven
    }
}
