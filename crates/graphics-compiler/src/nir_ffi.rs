//! Drive mutable Mesa passes on a stationary per-job shader cursor.
//! Mesa validation, debug hooks and metadata handling use V3D’s native/nir_cursor.h.
//!
//! Adapted from Mesa 26.3.2 src/compiler/nir/nir.h and nir_builder.h.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! Mesa src/compiler/shader_info.h, Copyright © 2016 Intel Corporation.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
#![allow(
    unsafe_code,
    reason = "Synchronous Mesa cursor with private job storage"
)]

use crate::sampling_nir::{Alu, lower};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;
use pectin_graphics_v3d::compiler::Builder;

type Ptr = *mut c_void;

#[repr(C, align(8))]
pub(crate) struct ShaderPrefix {
    _header: [MaybeUninit<u8>; 364],
    pub(crate) shared: u32,
    _flags: [MaybeUninit<u8>; 8],
    pub(crate) workgroup: [u16; 3],
}

const _: () = {
    assert!(size_of::<ShaderPrefix>() == 384 && align_of::<ShaderPrefix>() == 8);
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
    pub(crate) fn nir_shader_clone(parent: Ptr, shader: Ptr) -> Ptr;
    pub(crate) fn ralloc_free(shader: Ptr);
}

/// # Safety
/// Supply a live shader at a validation boundary, with no active cursor.
#[cfg(any(
    native_texture_test,
    native_coarsen_test,
    native_variant_test,
    native_config_test
))]
pub(crate) unsafe fn validate(shader: Ptr, label: &core::ffi::CStr) {
    // SAFETY: Mesa selects its debug validator or inline no-op in nir.h.
    unsafe extern "C" {
        safe static pectin_sample_inline_validate_shader:
            unsafe extern "C" fn(Ptr, *const core::ffi::c_char);
    }
    // SAFETY: The shader and label remain live for this synchronous call.
    unsafe { pectin_sample_inline_validate_shader(shader, label.as_ptr()) }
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
    Compute,
    Fragment,
    Vertex,
    Partial,
    Place,
    Pack,
    Config,
    Values,
    Xr,
    Point,
    Base,
}

pub(crate) type Open = for<'a> unsafe extern "C" fn(Ptr, Kind, &mut MaybeUninit<Pass<'a>>);

#[repr(C)]
struct Ops {
    next: unsafe extern "C" fn(Ptr, bool) -> Option<NonNull<c_void>>,
    finish: unsafe extern "C" fn(Ptr) -> bool,
}

#[repr(C)]
pub(crate) struct Pass<'a> {
    cursor: Ptr,
    ops: &'a Ops,
    pub(crate) alu: Alu<'a>,
    pub(crate) context: *const c_void,
}

const _: () = {
    assert!(size_of::<Ops>() == 16 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, next) == 0 && offset_of!(Ops, finish) == 8);
    assert!(size_of::<Pass>() == 32 && align_of::<Pass>() == 8);
    assert!(offset_of!(Pass, cursor) == 0 && offset_of!(Pass, ops) == 8);
    assert!(offset_of!(Pass, alu) == 16 && offset_of!(Pass, context) == 24);
};

impl Pass<'_> {
    /// # Safety
    /// Visit only the current instruction with this job's builder. Each
    /// visit must finish before requesting the next item, including when
    /// it fails. No callbacks or definitions may escape the traversal.
    /// The visitor must not reenter this cursor or unwind through Mesa.
    pub(crate) unsafe fn run(self, mut visit: impl FnMut(Ptr) -> bool) -> bool {
        let mut changed = false;
        // SAFETY: The native job and cursor stay live through finish.
        // next accounts for the previous edit before entering another
        // function. Neither errors nor a successful edit end the pass early.
        while let Some(instr) = unsafe { (self.ops.next)(self.cursor, changed) } {
            changed = visit(instr.as_ptr());
        }
        // SAFETY: Every function has now reported its progress. Complete
        // the original Mesa debug envelope even for an empty or skipped pass.
        unsafe { (self.ops.finish)(self.cursor) }
    }
}

/// # Safety
/// Choose a kind supported by this job. Hold its private shader and
/// cursor exclusively for 'a. Run the returned pass once before any other
/// use of the job. Interpret context only as the selected kind's table.
pub(crate) unsafe fn begin<'a>(open: Open, job: Ptr, kind: Kind) -> Pass<'a> {
    let mut pass = MaybeUninit::uninit();
    // SAFETY: The matching native entry initializes a stationary cursor,
    // stage tables and all synchronous operations before returning.
    unsafe {
        open(job, kind, &mut pass);
        pass.assume_init()
    }
}

/// # Safety
/// The requested texture stage must own a private clone and an initialized
/// lowering context, retained exclusively through the entire traversal.
pub(crate) unsafe fn textures(open: Open, job: Ptr, kind: Kind) -> bool {
    // SAFETY: Texture stages supply the matching lowering context and builder
    // for the same acquisition, consumed by this single traversal.
    unsafe {
        let pass = begin(open, job, kind);
        lower::run(pass.context, pass)
    }
}
