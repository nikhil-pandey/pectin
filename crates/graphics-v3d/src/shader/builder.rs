//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
//! The geometry pass and standalone workloads share the LP64 builder layout.
#![allow(unsafe_code, reason = "Mesa-owned NIR shader and compiler options")]

use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};

// Mesa returns the builder by value. Only Mesa reads the cursor
// and flags. Keep padding opaque through every move.
#[repr(C)]
struct Cursor([MaybeUninit<u64>; 2]);

#[repr(C)]
pub struct Builder {
    cursor: Cursor,
    _flags: MaybeUninit<u64>,
    shader: *mut c_void,
    implementation: *mut c_void,
}

const _: () = {
    assert!(size_of::<Cursor>() == 16 && align_of::<Cursor>() == 8);
    assert!(offset_of!(Builder, cursor) == 0);
    assert!(size_of::<Builder>() == 40 && align_of::<Builder>() == 8);
    assert!(offset_of!(Builder, shader) == 24 && offset_of!(Builder, implementation) == 32);
};

// SAFETY: mfv3d_shader_abi.c checks the builder, stage IDs and variable modes.
// Mesa's GLSL type singleton is opaque. Only its address crosses the boundary.
unsafe extern "C" {
    safe static pectin_v3d_nir_options: *const c_void;
    fn nir_builder_init_simple_shader(
        stage: u32,
        options: *const c_void,
        format: *const c_char,
        ...
    ) -> Builder;
    safe static pectin_pass_nir_before_instr: unsafe extern "C" fn(*mut c_void) -> Cursor;
    safe static pectin_pass_nir_after_instr: unsafe extern "C" fn(*mut c_void) -> Cursor;
    pub(crate) static glsl_type_builtin_uint: u8;
    pub(crate) fn glsl_array_type(
        element: *const c_void,
        elements: u32,
        stride: u32,
    ) -> *const c_void;
    pub(crate) fn nir_variable_create(
        shader: *mut c_void,
        mode: u32,
        ty: *const c_void,
        name: *const c_char,
    ) -> *mut c_void;
}

/// V3D 7.1 options shared by the renderer and restored shader templates.
pub fn compiler_options() -> *const c_void {
    pectin_v3d_nir_options
}

impl Builder {
    /// # Safety
    /// Hold a GLSL type reference and select a valid Mesa stage. Consume the
    /// returned shader once after all uses of this builder and its definitions.
    pub unsafe fn for_stage(stage: u32, name: &CStr) -> Self {
        // SAFETY: Mesa formats the name synchronously and returns a complete
        // builder whose cursor and implementation point into its new shader.
        unsafe {
            nir_builder_init_simple_shader(stage, compiler_options(), c"%s".as_ptr(), name.as_ptr())
        }
    }

    /// # Safety
    /// Supply a live instruction in this builder's implementation.
    pub(super) unsafe fn before(&mut self, instruction: *mut c_void) {
        // SAFETY: Mesa returns a cursor for the same linked instruction.
        self.cursor = unsafe { pectin_pass_nir_before_instr(instruction) };
    }

    /// # Safety
    /// Supply a live instruction that permits insertion after it.
    pub(super) unsafe fn after(&mut self, instruction: *mut c_void) {
        // SAFETY: The instruction belongs to the active implementation.
        self.cursor = unsafe { pectin_pass_nir_after_instr(instruction) };
    }

    /// # Safety
    /// Retain the private vertex shader and its single entry point.
    #[cfg(native_command_list)]
    pub(crate) unsafe fn append(&mut self) {
        // SAFETY: fixture_abi.c supplies the two Mesa inline functions. The
        // cursor and builder layouts are checked by the shader adapter.
        unsafe extern "C" {
            safe static pectin_fixture_after_impl: unsafe extern "C" fn(*mut c_void) -> Cursor;
            safe static pectin_fixture_builder_at: unsafe extern "C" fn(Cursor) -> Builder;
        }
        // SAFETY: The entry point remains linked while the new builder is
        // placed just after its final block, with fresh builder flags.
        unsafe {
            let entry = super::nir::pectin_pass_nir_shader_get_entrypoint(self.shader());
            *self = pectin_fixture_builder_at(pectin_fixture_after_impl(entry));
        }
    }

    pub fn shader(&self) -> *mut c_void {
        self.shader
    }

    pub fn implementation(&self) -> *mut c_void {
        self.implementation
    }

    /// # Safety
    /// Keep the shader and type table alive. Supply a valid GLSL type
    /// and a null or terminated name. The new variable belongs to this shader.
    pub unsafe fn varying(
        &self,
        input: bool,
        ty: *const c_void,
        name: *const c_char,
    ) -> *mut c_void {
        let mode = if input { 1 << 2 } else { 1 << 3 };
        // SAFETY: Mesa copies the optional name and retains the singleton type.
        unsafe { nir_variable_create(self.shader, mode, ty, name) }
    }
}
