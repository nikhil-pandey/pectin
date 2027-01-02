//! Immutable texture scans from mfcs_tmu.h and compiler_abi.c at 64b03c05.
//! Mesa 26.3.2 src/compiler/nir/nir.h. Copyright © 2014 Connor Abbott.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
#![allow(
    unsafe_code,
    reason = "Borrow native units and selected bindings and synchronously visit Mesa instructions"
)]

use crate::compiler::BUFFERS;
use crate::pass::Texture;
use crate::pass_ffi::Buffer;
use crate::sampling_nir::instruction;
use crate::texture::{
    INLINE, Key, SLOTS,
    access::selected_handles,
    tmu::{self, Binding, Stage, Unit, Usage},
};
use crate::texture_ffi::selected_texture;
use core::ffi::c_void;
use core::mem::MaybeUninit;

type Ptr = *mut c_void;

#[repr(C)]
struct Function {
    _header: [MaybeUninit<u64>; 6],
    implementation: Ptr,
    _flags: [MaybeUninit<u64>; 6],
}

const _: () = {
    assert!(size_of::<Function>() == 104 && align_of::<Function>() == 8);
    assert!(core::mem::offset_of!(Function, implementation) == 48);
};

// SAFETY: compiler_abi.c verifies the function layout and provides the
// addresses of the pinned Mesa inline iterators.
unsafe extern "C" {
    safe static pectin_sample_inline_foreach_function_with_impl_first:
        unsafe extern "C" fn(Ptr) -> *mut Function;
    safe static pectin_sample_inline_foreach_function_with_impl_next:
        unsafe extern "C" fn(&mut *mut Function) -> Ptr;
    safe static pectin_sample_inline_start_block: unsafe extern "C" fn(Ptr) -> Ptr;
    safe static pectin_sample_inline_block_first_instr: unsafe extern "C" fn(Ptr) -> Ptr;
    safe static pectin_sample_inline_instr_next: unsafe extern "C" fn(Ptr) -> Ptr;
    fn nir_block_cf_tree_next(block: Ptr) -> Ptr;
}

/// # Safety
/// Supply a live materialized shader. Keep all of its functions and
/// instruction lists unchanged until the synchronous scan returns.
pub(crate) unsafe fn scan(shader: Ptr, capacity: Option<u32>) -> Usage {
    let mut function: *mut Function = core::ptr::null_mut();
    let mut block: Ptr = core::ptr::null_mut();
    let mut instr: Ptr = core::ptr::null_mut();
    let instructions = core::iter::from_fn(move || {
        // SAFETY: These iterators skip declarations and preserve Mesa's
        // control-flow order. No node is mutated during the read-only scan.
        unsafe {
            loop {
                while !instr.is_null() {
                    let current = instr;
                    instr = pectin_sample_inline_instr_next(current);
                    if instruction::tag(current) == instruction::TEXTURE {
                        return Some(instruction::Texture::new(current).fields().decode());
                    }
                }
                if !block.is_null() {
                    block = nir_block_cf_tree_next(block);
                }
                if block.is_null() {
                    let implementation = if function.is_null() {
                        function = pectin_sample_inline_foreach_function_with_impl_first(shader);
                        if function.is_null() {
                            return None;
                        }
                        (*function).implementation
                    } else {
                        pectin_sample_inline_foreach_function_with_impl_next(&mut function)
                    };
                    if implementation.is_null() {
                        return None;
                    }
                    block = pectin_sample_inline_start_block(implementation);
                }
                instr = pectin_sample_inline_block_first_instr(block);
            }
        }
    });
    tmu::scan(capacity, instructions)
}

// The first compiled variant supplies one unit table for the whole dispatch.
// Keep all native pointers unborrowed between individual bindings and submissions.
pub(crate) struct ComputeResources {
    pub(crate) words: *mut [u32; crate::pass::params::COMPUTE_WORDS],
    pub(crate) textures: *const [MaybeUninit<Texture>; SLOTS],
    pub(crate) buffers: *const [MaybeUninit<Buffer>; BUFFERS],
    pub(crate) samplers: *const [Key; SLOTS + INLINE],
    pub(crate) swizzles: *const [u32; SLOTS],
    pub(crate) units: *const Unit,
    pub(crate) fetches: *const tmu::Fetches,
    pub(crate) count: u32,
    pub(crate) written: u32,
    pub(crate) width: u16,
    pub(crate) height: u16,
    pub(crate) writes_addresses: bool,
    pub(crate) logging: bool,
    pub(crate) dispatch: *mut pectin_graphics_v3d::compiler::ComputeDispatch,
    pub(crate) scratch: *mut pectin_graphics_layout::transfer::Buffer,
    pub(crate) wrappers: *mut pectin_graphics_layout::transfer::Buffer,
    pub(crate) error: *mut core::ffi::c_char,
    pub(crate) capacity: usize,
}

impl ComputeResources {
    /// # Safety
    /// Supply the exclusive mapped parameter block and dispatch descriptor,
    /// immutable grid and texture table. Every selected descriptor is initialized.
    pub(crate) unsafe fn upload(&mut self, used: u32, grid: &[u32; 3]) {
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
                grid,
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
    pub(crate) unsafe fn binding(
        &self,
        index: u32,
        active: u32,
    ) -> Result<(&Texture, Binding, u32), u8> {
        // SAFETY: The dispatcher visits only the first variant's active units.
        let unit = unsafe { *self.units.add(index as usize) };
        let slot = usize::from(unit.texture);
        // SAFETY: Inactive texture slots may be uninitialized.
        let textures = unsafe { &*self.textures };
        let texture = textures
            .get(slot)
            .and_then(|t| {
                // SAFETY: The selected handle and any bound descriptor are initialized.
                unsafe { selected_texture(t) }
            })
            .ok_or(unit.texture)?;
        let base_only = || {
            let textures = selected_handles(active, |i| {
                // SAFETY: Only active texture handles are initialized.
                unsafe { (*textures[i].as_ptr()).handle }
            });
            let buffers = selected_handles(self.written, |i| {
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
        let format = binding.format().ok_or(unit.texture)?;
        Ok((texture, binding, format))
    }
}
