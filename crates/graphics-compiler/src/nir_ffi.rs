//! The compiler selects the live stage and lowering context. Mesa's
//! instruction and intrinsic passes own iteration and validation.
//!
//! Adapted from Mesa 26.3.2 src/compiler/nir/nir.h and nir_builder.h.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! Mesa src/compiler/shader_info.h, Copyright © 2016 Intel Corporation.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
#![allow(
    unsafe_code,
    reason = "Borrow live shader and builder records from Mesa"
)]

use crate::sampling_nir::{Alu, lower};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;
use pectin_graphics_v3d::compiler::{Builder, NirPass};

type Ptr = *mut c_void;

#[repr(C, align(8))]
pub(crate) struct ShaderPrefix {
    _header: [MaybeUninit<u8>; 116],
    textures: u8,
    _resource_counts: [MaybeUninit<u8>; 3],
    images: u8,
    _usage: [MaybeUninit<u8>; 243],
    pub(crate) shared: u32,
    _flags: [MaybeUninit<u8>; 8],
    pub(crate) workgroup: [u16; 3],
    _subgroups: [MaybeUninit<u8>; 18],
    inline_and_clip: u8,
}

const _: () = {
    assert!(size_of::<ShaderPrefix>() == 408 && align_of::<ShaderPrefix>() == 8);
    assert!(offset_of!(ShaderPrefix, textures) == 116 && offset_of!(ShaderPrefix, images) == 120);
    assert!(offset_of!(ShaderPrefix, inline_and_clip) == 400);
    assert!(offset_of!(ShaderPrefix, shared) == 364);
    assert!(offset_of!(ShaderPrefix, workgroup) == 376);
};

/// # Safety
/// Retain the live, immutable Mesa compute template.
pub(crate) unsafe fn shared(shader: Ptr) -> u32 {
    // SAFETY: The adapter asserts the field offset and width.
    unsafe { (*shader.cast::<ShaderPrefix>()).shared }
}

// SAFETY: Mesa nir.h and ralloc.h. A clone with no parent is a new root
// and must be released once after all users of that graph have returned.
unsafe extern "C" {
    // compiler_abi.c applies the matching Mesa NIR_PASS macro synchronously.
    pub(crate) fn pectin_cs_cleanup_pass(
        shader: Ptr,
        pass: crate::compiler::variant::CleanupPass,
    ) -> bool;
    pub(crate) fn nir_shader_clone(parent: Ptr, shader: Ptr) -> Ptr;
    pub(crate) fn ralloc_free(shader: Ptr);
}

/// # Safety
/// Supply a live shader at a validation boundary, with no active cursor.
pub(crate) unsafe fn validate(shader: Ptr, label: &core::ffi::CStr) {
    // SAFETY: Mesa selects its debug validator or inline no-op in nir.h.
    unsafe extern "C" {
        safe static pectin_sample_inline_validate_shader:
            unsafe extern "C" fn(Ptr, *const core::ffi::c_char);
    }
    // SAFETY: The shader and label remain live for this synchronous call.
    unsafe { pectin_sample_inline_validate_shader(shader, label.as_ptr()) }
}

/// # Safety
/// Own a private render graph after resource lowering. Keep the selected
/// stage and label live for synchronous Mesa validation.
pub(crate) unsafe fn validate_render(shader: Ptr, label: &core::ffi::CStr) {
    let info = shader.cast::<ShaderPrefix>();
    // SAFETY: The native header checks both byte offsets. The lowerer
    // removed all uses of the source stage's texture and image bindings.
    unsafe {
        (*info).textures = 0;
        (*info).images = 0;
        validate(shader, label);
    }
}

/// # Safety
/// Borrow the live, prepared vertex graph before it transfers to V3D.
pub(crate) unsafe fn clip_distances(shader: Ptr) -> u8 {
    // SAFETY: Clang packs num_inlinable_uniforms in bits 0–3 and
    // clip_distance_array_size in bits 4–7 on both target architectures.
    unsafe { (*shader.cast::<ShaderPrefix>()).inline_and_clip >> 4 }
}

#[repr(C)]
struct Function {
    _header: [MaybeUninit<u64>; 6],
    implementation: Ptr,
    _flags: [MaybeUninit<u64>; 6],
}

const _: () = {
    assert!(size_of::<Function>() == 104 && align_of::<Function>() == 8);
    assert!(offset_of!(Function, implementation) == 48);
};

// SAFETY: compiler_abi.c verifies the function layout and provides the
// addresses of the pinned Mesa inline iterators.
unsafe extern "C" {
    safe static pectin_sample_inline_foreach_function_with_impl_first:
        unsafe extern "C" fn(Ptr) -> *mut Function;
    safe static pectin_sample_inline_foreach_function_with_impl_next:
        unsafe extern "C" fn(&mut *mut Function) -> Ptr;
    pub(crate) safe static pectin_sample_inline_start_block: unsafe extern "C" fn(Ptr) -> Ptr;
    pub(crate) safe static pectin_sample_inline_block_first_instr: unsafe extern "C" fn(Ptr) -> Ptr;
    pub(crate) safe static pectin_sample_inline_instr_next: unsafe extern "C" fn(Ptr) -> Ptr;
    fn nir_block_cf_tree_next(block: Ptr) -> Ptr;
    pub(crate) safe static pectin_sample_inline_shader_get_entrypoint:
        unsafe extern "C" fn(Ptr) -> Ptr;
    pub(crate) safe static pectin_sample_inline_builder_create:
        unsafe extern "C" fn(Ptr) -> Builder;
    pub(crate) safe static pectin_nir_control_flow: u32;
    pub(crate) fn nir_progress(progress: bool, implementation: Ptr, preserved: u32) -> bool;
}

/// # Safety
/// Retain the shader and all of its functions until the iterator is
/// dropped. Keep their links and implementations stable.
pub(crate) unsafe fn functions(shader: Ptr) -> impl Iterator<Item = Ptr> + Clone {
    let mut function: *mut Function = core::ptr::null_mut();
    let mut first = true;
    core::iter::from_fn(move || {
        // SAFETY: Mesa skips declarations and returns each implementation
        // in list order. Its next operation requires a live previous entry.
        unsafe {
            if first {
                first = false;
                function = pectin_sample_inline_foreach_function_with_impl_first(shader);
                return (!function.is_null()).then(|| (*function).implementation);
            }
            if function.is_null() {
                return None;
            }
            NonNull::new(pectin_sample_inline_foreach_function_with_impl_next(
                &mut function,
            ))
            .map(NonNull::as_ptr)
        }
    })
}

/// # Safety
/// Keep the implementation alive. A visitor may remove the current
/// instruction or split its block but must preserve the saved successors.
pub(crate) unsafe fn instructions(implementation: Ptr) -> impl Iterator<Item = Ptr> + Clone {
    // SAFETY: A materialized function always has a start block.
    let mut block = unsafe { pectin_sample_inline_start_block(implementation) };
    let mut instr: Ptr = core::ptr::null_mut();
    core::iter::from_fn(move || {
        // SAFETY: Save the next block before entering this one and the
        // next instruction before yielding. Empty blocks are skipped.
        unsafe {
            while instr.is_null() {
                if block.is_null() {
                    return None;
                }
                instr = pectin_sample_inline_block_first_instr(block);
                block = nir_block_cf_tree_next(block);
            }
            let current = instr;
            instr = pectin_sample_inline_instr_next(current);
            Some(current)
        }
    })
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Fragment = 1,
    Vertex = 2,
    Xr = 8,
    Point = 9,
    Base = 10,
}

pub(crate) type Open = unsafe extern "C" fn(Ptr, Kind, &mut MaybeUninit<Pass>);

#[repr(C)]
pub(crate) struct Pass {
    shader: Ptr,
    pub(crate) context: *const c_void,
}

const _: () = {
    assert!(size_of::<Pass>() == 16 && align_of::<Pass>() == 8);
    assert!(offset_of!(Pass, shader) == 0 && offset_of!(Pass, context) == 8);
};

impl Pass {
    /// # Safety
    /// Supply a private clone for a complete intrinsic traversal.
    pub(crate) unsafe fn intrinsics(shader: Ptr) -> Self {
        Self {
            shader,
            context: core::ptr::null(),
        }
    }

    /// # Safety
    /// Only operate on an intrinsic pass. Each visit may use the builder
    /// for the current function, edit the instruction, and return progress.
    /// No builder or instruction handle may escape its visit.
    pub(crate) unsafe fn run(self, mut visit: impl for<'a> FnMut(Alu<'a>, Ptr) -> bool) -> bool {
        // SAFETY: Mesa owns each function's builder and visits only linked
        // intrinsics. The builder borrow expires before the next instruction.
        unsafe {
            NirPass::Intrinsics.run(self.shader, |builder, instruction| {
                visit(Alu::borrow(builder), instruction)
            })
        }
    }
}

/// # Safety
/// The render job must own the selected shader and its stage tables
/// exclusively. Interpret context only as the selected kind's table.
pub(crate) unsafe fn begin(open: Open, job: Ptr, kind: Kind) -> Pass {
    let mut pass = MaybeUninit::uninit();
    // SAFETY: The matching adapter supplies the two original pointers.
    unsafe {
        open(job, kind, &mut pass);
        pass.assume_init()
    }
}

/// # Safety
/// The requested texture stage must own a private clone and an initialized
/// lowering context, retained exclusively through the entire traversal.
pub(crate) unsafe fn textures(open: Open, job: Ptr, kind: Kind) -> bool {
    // SAFETY: Texture stages supply the matching lowering context for
    // the same acquisition, consumed by this single traversal.
    unsafe {
        let pass = begin(open, job, kind);
        lower::run(pass.shader, &*pass.context.cast())
    }
}
