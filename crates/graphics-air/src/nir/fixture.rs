//! Mesa storage shared by the standalone NIR comparisons.
//! Mesa 26.3.2 src/util/blob.h, Copyright © 2014 Intel Corporation,
//! src/compiler/nir/nir_serialize.h, Copyright © 2017 Connor Abbott.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
#[cfg(not(native_unordered_test))]
use super::builder::pectin_air_inline_validate_shader;
use super::{
    Builder,
    builder::{Options, State, ralloc_free},
};
#[cfg(native_unroll_test)]
use super::{builder::ShaderPrefix, interface::pectin_air_inline_shader_get_entrypoint};
use core::ffi::{CStr, c_void};
use core::mem::offset_of;
#[cfg(not(native_unordered_test))]
use core::{ptr::null_mut, slice};

#[repr(C)]
#[derive(Default)]
struct Blob {
    data: *mut u8,
    allocated: usize,
    size: usize,
    fixed: bool,
    out_of_memory: bool,
}

const _: () = {
    assert!(size_of::<Blob>() == 32 && align_of::<Blob>() == 8);
    assert!(offset_of!(Blob, data) == 0 && offset_of!(Blob, allocated) == 8);
    assert!(offset_of!(Blob, size) == 16 && offset_of!(Blob, fixed) == 24);
    assert!(offset_of!(Blob, out_of_memory) == 25);
};

// SAFETY: air_math_abi.c checks these layouts and provides the inline
// functions and V3D options from the same pinned Mesa build.
unsafe extern "C" {
    fn blob_init(bytes: &mut Blob);
    safe static pectin_air_inline_blob_finish: unsafe extern "C" fn(&mut Blob);
    #[cfg(any(native_unordered_test, native_unroll_test))]
    safe static pectin_air_test_options: *const Options;
    #[cfg(native_unroll_test)]
    fn nir_shader_clone(parent: *mut c_void, shader: *mut c_void) -> *mut c_void;
    #[cfg(native_unroll_test)]
    safe static pectin_air_inline_builder_create: unsafe extern "C" fn(*mut c_void) -> State;
    #[cfg(not(native_unordered_test))]
    fn nir_lower_goto_ifs(shader: *mut c_void) -> bool;
    #[cfg(not(native_unordered_test))]
    fn nir_lower_vars_to_ssa(shader: *mut c_void) -> bool;
    #[cfg(not(native_unordered_test))]
    fn nir_serialize(bytes: &mut Blob, shader: *mut c_void, strip: bool);
}

#[cfg(not(native_reflection_test))]
pub(super) use super::with_glsl;

#[cfg(any(native_lower_test, native_math_test))]
pub(super) fn flags(b: Builder<'_>) -> u32 {
    // SAFETY: This borrow keeps the builder and its control flags live.
    unsafe { (*b.state()).controls }
}

pub(super) struct Shader {
    state: State,
    bytes: Blob,
}

impl Shader {
    fn new(state: State) -> Self {
        assert!(!state.shader().is_null());
        let mut bytes = Blob::default();
        // SAFETY: This fresh blob has no live buffer.
        unsafe { blob_init(&mut bytes) };
        Self { state, bytes }
    }

    #[cfg(any(native_unordered_test, native_unroll_test))]
    pub(super) fn compute(name: &CStr, width: u16) -> Self {
        // SAFETY: The GLSL singleton is live and these static V3D options
        // outlive the shader. Mesa compute has stage number 5.
        Self::new(unsafe { State::with_options(pectin_air_test_options.cast(), name, 5, width) })
    }

    #[cfg(any(native_unordered_test, native_unroll_test))]
    pub(super) fn shader(&self) -> *mut c_void {
        self.state.shader()
    }

    #[cfg(native_unroll_test)]
    pub(super) fn clone_for_unroll(&self) -> Self {
        // SAFETY: The clone and its entry point are separately owned. Validate
        // the original only after the clone has taken its snapshot.
        unsafe {
            let shader = nir_shader_clone(null_mut(), self.shader());
            assert!(!shader.is_null());
            let copy = Self::new(pectin_air_inline_builder_create(
                pectin_air_inline_shader_get_entrypoint(shader),
            ));
            pectin_air_inline_validate_shader(
                self.shader(),
                c"before private array unrolling".as_ptr(),
            );
            copy
        }
    }

    #[cfg(native_unroll_test)]
    pub(super) fn has_v3d_options(&self) -> bool {
        // SAFETY: Only the options pointer of this owned shader is read.
        unsafe { (*self.shader().cast::<ShaderPrefix>()).options == pectin_air_test_options }
    }

    #[cfg(not(any(native_unordered_test, native_unroll_test, native_reflection_test)))]
    pub(super) fn fragment(name: &'static CStr, unstructured: bool) -> Self {
        Self::simple(name, true, unstructured)
    }

    #[cfg(not(any(native_unordered_test, native_unroll_test)))]
    pub(super) fn simple(name: &'static CStr, fragment: bool, unstructured: bool) -> Self {
        // SAFETY: The options record contains only opaque bytes and u32.
        // Preserve Mesa's zero-initialized standalone comparison defaults.
        static EMPTY: Options = unsafe { core::mem::zeroed() };
        let stage = if fragment { 4 } else { 5 };
        // SAFETY: The comparison holds the GLSL singleton and owns the new
        // shader. Set its structured flag before emitting any instructions.
        unsafe {
            let state = State::with_options((&raw const EMPTY).cast(), name, stage, 0);
            (*state.implementation).structured = !unstructured;
            Self::new(state)
        }
    }

    #[cfg(native_lower_test)]
    pub(super) fn set_flags(&mut self, preserve: bool) -> u32 {
        use super::builder::{PRESERVE_INF, PRESERVE_NAN};
        self.state.controls = if preserve {
            PRESERVE_NAN | PRESERVE_INF
        } else {
            0
        };
        self.state.controls
    }

    pub(super) fn builder(&mut self) -> Builder<'_> {
        self.state.borrow()
    }

    #[cfg(not(native_unordered_test))]
    pub(super) fn serialize(&mut self, label: Option<&'static CStr>) -> Option<&[u8]> {
        let shader = self.state.shader();
        // SAFETY: Emission has ended. Close an unstructured function with
        // its exit edge before lowering. Reflection snapshots precede all
        // lowering, and the unroll reference validates before its passes.
        unsafe {
            let b = self.builder();
            if !cfg!(native_reflection_test) && !b.structured() {
                b.jump(null_mut(), null_mut(), null_mut());
                nir_lower_goto_ifs(shader);
                nir_lower_vars_to_ssa(shader);
            }
            if let Some(label) = label {
                pectin_air_inline_validate_shader(shader, label.as_ptr());
            }
            nir_serialize(&mut self.bytes, shader, false);
        }
        let Blob {
            data,
            size,
            out_of_memory,
            ..
        } = self.bytes;
        if out_of_memory || data.is_null() || size == 0 || size > isize::MAX as usize {
            return None;
        }
        // SAFETY: Mesa filled this buffer. The exclusive borrow of self
        // prevents serialization or destruction while the slice is borrowed.
        Some(unsafe { slice::from_raw_parts(data, size) })
    }
}

impl Drop for Shader {
    fn drop(&mut self) {
        // SAFETY: No builder or blob borrow survives this owner.
        unsafe {
            ralloc_free(self.state.shader());
            pectin_air_inline_blob_finish(&mut self.bytes);
        }
    }
}
