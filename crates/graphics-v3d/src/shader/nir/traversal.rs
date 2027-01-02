//! Instruction and intrinsic traversal shared by V3D and the Metal compiler.
//! Adapted from Mesa 26.3.2 src/compiler/nir/nir_builder.h and nir.h.
//! Rust saves successors before edits and preserves the NIR_PASS debug hooks.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

/*
 * Copyright © 2014 Connor Abbott
 * Copyright © 2014-2015 Broadcom
 *
 * Permission is hereby granted, free of charge, to any person obtaining a
 * copy of this software and associated documentation files (the "Software"),
 * to deal in the Software without restriction, including without limitation
 * the rights to use, copy, modify, merge, publish, distribute, sublicense,
 * and/or sell copies of the Software, and to permit persons to whom the
 * Software is furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice (including the next
 * paragraph) shall be included in all copies or substantial portions of the
 * Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL
 * THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
 * FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
 * IN THE SOFTWARE.
 *
 * Authors:
 *    Connor Abbott (cwabbott0@gmail.com)
 *
 */

use super::{
    Builder, NirMetadata, NirPass, Raw, nir_shader_clone, nir_shader_replace, serialization::Blob,
};
use core::ffi::{CStr, c_char};
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

const CLONE: u32 = 1;
const SERIALIZE: u32 = 2;
const EXTENDED_VALIDATION: u32 = 8;
const INVALIDATE_METADATA: u32 = 1 << 23;

#[repr(C)]
struct PrintState {
    _shader: [MaybeUninit<u32>; 143],
    depth: u32,
    recursed: bool,
}

const _: () = {
    assert!(offset_of!(PrintState, depth) == 572 && offset_of!(PrintState, recursed) == 576);
};

#[repr(C)]
pub(super) struct Instruction {
    _links: [MaybeUninit<u64>; 3],
    pub(super) tag: u8,
    _flags: [MaybeUninit<u8>; 7],
}

const _: () = {
    assert!(size_of::<Instruction>() == 32 && align_of::<Instruction>() == 8);
    assert!(offset_of!(Instruction, tag) == 24);
};

#[repr(C)]
struct Function {
    _header: [MaybeUninit<u64>; 6],
    implementation: Raw,
    _flags: [MaybeUninit<u64>; 6],
}

const _: () = {
    assert!(size_of::<Function>() == 104 && align_of::<Function>() == 8);
    assert!(offset_of!(Function, implementation) == 48);
};

// SAFETY: mfv3d_shader_abi.c verifies the function layout and provides the
// addresses of the pinned Mesa inline iterators.
unsafe extern "C" {
    safe static pectin_pass_nir_foreach_function_with_impl_first:
        unsafe extern "C" fn(Raw) -> *mut Function;
    safe static pectin_pass_nir_foreach_function_with_impl_next:
        unsafe extern "C" fn(&mut *mut Function) -> Raw;
    safe static pectin_pass_nir_start_block: unsafe extern "C" fn(Raw) -> Raw;
    safe static pectin_pass_nir_block_first_instr: unsafe extern "C" fn(Raw) -> Raw;
    safe static pectin_pass_nir_instr_next: unsafe extern "C" fn(Raw) -> Raw;
    fn nir_block_cf_tree_next(block: Raw) -> Raw;
}

/// # Safety
/// Retain the shader and all of its functions until the iterator is
/// dropped. Keep their links and implementations stable.
pub unsafe fn functions(shader: Raw) -> impl Iterator<Item = Raw> + Clone {
    let mut function: *mut Function = core::ptr::null_mut();
    let mut first = true;
    core::iter::from_fn(move || {
        // SAFETY: Mesa skips declarations and returns each implementation
        // in list order. Its next operation requires a live previous entry.
        unsafe {
            if first {
                first = false;
                function = pectin_pass_nir_foreach_function_with_impl_first(shader);
                return (!function.is_null()).then(|| (*function).implementation);
            }
            if function.is_null() {
                return None;
            }
            NonNull::new(pectin_pass_nir_foreach_function_with_impl_next(
                &mut function,
            ))
            .map(NonNull::as_ptr)
        }
    })
}

/// # Safety
/// Keep the implementation alive. A visitor may remove the current
/// instruction or split its block but must preserve the saved successors.
pub unsafe fn instructions(implementation: Raw) -> impl Iterator<Item = Raw> + Clone {
    // SAFETY: A materialized function always has a start block.
    let mut block = unsafe { start_block(implementation) };
    let mut instr: Raw = core::ptr::null_mut();
    core::iter::from_fn(move || {
        // SAFETY: Save the next block before entering this one and the
        // next instruction before yielding. Empty blocks are skipped.
        unsafe {
            while instr.is_null() {
                if block.is_null() {
                    return None;
                }
                instr = first_instruction(block);
                block = nir_block_cf_tree_next(block);
            }
            let current = instr;
            instr = next_instruction(current);
            Some(current)
        }
    })
}

// SAFETY: mfv3d_shader_abi.c exports the addresses of Mesa's inline functions,
// checks the metadata and debug masks and selects the release or debug
// validators. A null debug pointer denotes Mesa built with NDEBUG.
unsafe extern "C" {
    safe static pectin_pass_nir_builder_create: unsafe extern "C" fn(Raw) -> Builder;
    static pectin_pass_debug: *const u32;
    static pectin_pass_mutex: Raw;
    safe static pectin_pass_should_skip_nir: unsafe extern "C" fn(*const c_char) -> bool;
    safe static pectin_pass_should_print_nir: unsafe extern "C" fn(Raw) -> bool;
    safe static pectin_pass_simple_mtx_lock: unsafe extern "C" fn(Raw);
    safe static pectin_pass_simple_mtx_unlock: unsafe extern "C" fn(Raw);
    safe static pectin_pass_nir_metadata_set_validation_flag: unsafe extern "C" fn(Raw);
    safe static pectin_pass_nir_metadata_check_validation_flag: unsafe extern "C" fn(Raw);
    safe static pectin_pass_nir_metadata_require_most: unsafe extern "C" fn(Raw);
    safe static pectin_pass_nir_validate_shader: unsafe extern "C" fn(Raw, *const c_char);
    safe static pectin_pass_nir_validate_progress_setup: unsafe extern "C" fn(Raw) -> Blob;
    safe static pectin_pass_nir_validate_progress_finish:
        unsafe extern "C" fn(Raw, &mut Blob, bool, *const c_char);
    fn nir_progress(progress: bool, implementation: Raw, preserved: u32) -> bool;
    fn nir_metadata_invalidate(shader: Raw);
    fn nir_print_shader_dbg(shader: Raw, stream: Raw);
    fn nir_shader_serialize_deserialize(shader: Raw);
    fn ralloc_parent(value: *const core::ffi::c_void) -> Raw;
    #[cfg_attr(target_vendor = "apple", link_name = "__stdoutp")]
    static stdout: Raw;
    fn printf(format: *const c_char, ...) -> i32;
}

/// # Safety
/// Retain the function implementation and its shader through the last
/// use of this builder. Set a cursor before emitting instructions.
pub unsafe fn create_builder(implementation: Raw) -> Builder {
    // SAFETY: The current implementation owns all builder storage.
    unsafe { pectin_pass_nir_builder_create(implementation) }
}

/// # Safety
/// Retain the implementation and keep its start block linked.
pub unsafe fn start_block(implementation: Raw) -> Raw {
    // SAFETY: A materialized function always has a start block.
    unsafe { pectin_pass_nir_start_block(implementation) }
}

/// # Safety
/// Retain this block and its current list head.
pub unsafe fn first_instruction(block: Raw) -> Raw {
    // SAFETY: Mesa checks for the tail sentinel on empty blocks.
    unsafe { pectin_pass_nir_block_first_instr(block) }
}

/// # Safety
/// Retain the linked instruction through this successor lookup.
pub unsafe fn next_instruction(instruction: Raw) -> Raw {
    // SAFETY: Mesa returns null for the tail sentinel.
    unsafe { pectin_pass_nir_instr_next(instruction) }
}

impl NirPass {
    /// # Safety
    /// Retain the private shader, its function list and each saved successor.
    /// The visitor may remove the current instruction or split the block.
    pub(crate) unsafe fn walk(
        self,
        shader: Raw,
        mut visit: impl FnMut(&mut Builder, Raw) -> bool,
    ) -> bool {
        let preserved = match self {
            Self::Intrinsics => NirMetadata::ControlFlow,
            Self::Instructions(metadata) => metadata,
        };
        let mut progress = false;
        // SAFETY: All edits are confined to the current implementation
        // and the builder is reset at each function boundary.
        unsafe {
            for implementation in functions(shader) {
                let mut builder = create_builder(implementation);
                let mut changed = false;
                for instruction in instructions(implementation) {
                    if matches!(self, Self::Intrinsics)
                        && (*instruction.cast::<Instruction>()).tag != 4
                    {
                        continue;
                    }
                    changed |= visit(&mut builder, instruction);
                }
                progress |= nir_progress(changed, implementation, preserved as u32);
            }
        }
        progress
    }

    fn labels(self) -> (&'static CStr, *const c_char) {
        match self {
            Self::Intrinsics => (
                c"nir_shader_intrinsics_pass",
                concat!(
                    "after nir_shader_intrinsics_pass in ",
                    file!(),
                    ":",
                    line!(),
                    "\0"
                )
                .as_ptr()
                .cast(),
            ),
            Self::Instructions(_) => (
                c"nir_shader_instructions_pass",
                concat!(
                    "after nir_shader_instructions_pass in ",
                    file!(),
                    ":",
                    line!(),
                    "\0"
                )
                .as_ptr()
                .cast(),
            ),
        }
    }

    /// # Safety
    /// Hold one private shader for this entire pass. The visitor must
    /// preserve each saved successor and the declared metadata. It must
    /// neither unwind nor retain the builder or any pointer past this pass.
    pub unsafe fn run(self, shader: Raw, visit: impl FnMut(&mut Builder, Raw) -> bool) -> bool {
        let (name, when) = self.labels();
        // SAFETY: The graph stays exclusive for the walk and all debug hooks.
        unsafe { with_validation(shader, name, when, || self.walk(shader, visit)) }
    }
}

/// # Safety
/// Hold an exclusive shader across this synchronous pass and its debug
/// hooks. The diagnostic label must be static and NUL terminated.
pub(super) unsafe fn with_validation(
    shader: Raw,
    name: &'static CStr,
    when: *const c_char,
    apply: impl FnOnce() -> bool,
) -> bool {
    // SAFETY: Mesa initializes debug flags before compiling shaders.
    // In release builds all NIR_PASS hooks are disabled or inline no-ops.
    let Some(&flags) = (unsafe { pectin_pass_debug.as_ref() }) else {
        return apply();
    };
    let state = shader.cast::<PrintState>();
    // SAFETY: This exclusive shader and its checked print fields stay
    // live until the final clone or serialization. Mesa owns the global
    // print mutex and releases the validation blob at finish.
    unsafe {
        if pectin_pass_should_skip_nir(name.as_ptr()) {
            printf(c"skipping %s\n".as_ptr(), name.as_ptr());
            return false;
        }
        if flags & INVALIDATE_METADATA != 0 {
            nir_metadata_invalidate(shader);
        } else if flags & EXTENDED_VALIDATION != 0 {
            pectin_pass_nir_metadata_require_most(shader);
        }
        pectin_pass_nir_metadata_set_validation_flag(shader);
        if pectin_pass_should_print_nir(shader) {
            let depth = (*state).depth;
            (*state).depth = depth.wrapping_add(1);
            if depth == 0 {
                pectin_pass_simple_mtx_lock(pectin_pass_mutex);
            } else {
                (*state).recursed = true;
            }
            printf(c"%s\n".as_ptr(), name.as_ptr());
        }
        let mut before = pectin_pass_nir_validate_progress_setup(shader);
        let progress = apply();
        if progress || flags & EXTENDED_VALIDATION != 0 {
            pectin_pass_nir_validate_shader(shader, when);
        }
        if progress {
            if pectin_pass_should_print_nir(shader) {
                if (*state).recursed {
                    printf(c"%s (finished)\n".as_ptr(), name.as_ptr());
                }
                nir_print_shader_dbg(shader, stdout);
            }
            pectin_pass_nir_metadata_check_validation_flag(shader);
        }
        pectin_pass_nir_validate_progress_finish(shader, &mut before, progress, when);
        if pectin_pass_should_print_nir(shader) {
            (*state).depth = (*state).depth.wrapping_sub(1);
            if (*state).depth == 0 {
                pectin_pass_simple_mtx_unlock(pectin_pass_mutex);
                (*state).recursed = false;
            }
        }
        if flags & CLONE != 0 {
            let clone = nir_shader_clone(ralloc_parent(shader), shader);
            nir_shader_replace(shader, clone);
        }
        if flags & SERIALIZE != 0 {
            nir_shader_serialize_deserialize(shader);
        }
        progress
    }
}
