//! Builder and blob reader for the standalone Mesa shader workloads.
//! Mesa 26.3.2 src/compiler/nir/{nir_builder.h,nir_serialize.h} and src/util/blob.h.
//! See third_party/licenses/mesa.txt.
#![allow(
    unsafe_code,
    reason = "Borrowed Mesa compiler options and owned NIR shader roots"
)]

pub use crate::shader::builder::Builder;
#[cfg(feature = "diagnostic")]
use crate::shader::builder::mf_nir_options;
use core::ffi::{CStr, c_void};

#[repr(u32)]
#[derive(Clone, Copy)]
pub enum Stage {
    #[cfg(any(native_command_list, feature = "diagnostic"))]
    Vertex = 0,
    #[cfg(any(native_command_list, native_prepared_test, feature = "diagnostic"))]
    Fragment = 4,
    Compute = 5,
}

const _: () = assert!(size_of::<Stage>() == 4);

impl Builder {
    /// # Safety
    /// Hold a GLSL type reference and supply the current device. The
    /// standalone byte-dot workload may pass null because mf_nir_options
    /// always returns the same V3D 7.1 options. Consume the shader exactly
    /// once after all uses of this builder and its definitions.
    pub unsafe fn new(device: *mut c_void, stage: Stage, name: &CStr) -> Self {
        // SAFETY: The fixture provides an active Mesa stage and type table.
        unsafe { Self::for_stage(device, stage as u32, name) }
    }
}

#[cfg(any(feature = "diagnostic", native_command_list, native_prepared_test))]
mod variables {
    use super::*;
    use crate::shader::builder::glsl_type_builtin_uint;
    #[cfg(feature = "diagnostic")]
    use crate::shader::builder::{glsl_array_type, nir_variable_create};

    // SAFETY: compiler/glsl_types.h and compiler/nir/nir.h. The two GLSL
    // singleton symbols are opaque here. Only their addresses are passed to
    // Mesa. The native fixture checks the mode IDs and projects bitfields.
    unsafe extern "C" {
        static glsl_type_builtin_float: u8;
        fn glsl_vec_type(components: u32) -> *const c_void;
        fn pectin_fixture_location(var: *mut c_void, slot: u32, interpolation: u32);
    }

    impl Builder {
        /// Create a scalar uint (width zero) or a float scalar or vector.
        ///
        /// # Safety
        /// Retain the shader and use a valid GLSL width, slot and interpolation
        /// for its stage. Finish using the variable before releasing its root.
        pub unsafe fn variable(
            &self,
            name: &CStr,
            input: bool,
            width: u32,
            slot: u32,
            interpolation: Option<u32>,
        ) -> *mut c_void {
            // SAFETY: The shader and type table are live. Mesa owns the
            // variable. UINT32_MAX leaves the stage's original default intact.
            unsafe {
                let ty = match width {
                    0 => (&raw const glsl_type_builtin_uint).cast(),
                    1 => (&raw const glsl_type_builtin_float).cast(),
                    _ => glsl_vec_type(width),
                };
                let var = self.varying(input, ty, name.as_ptr());
                pectin_fixture_location(var, slot, interpolation.unwrap_or(u32::MAX));
                var
            }
        }

        /// # Safety
        /// Retain the compute shader and its type table. Access the
        /// returned variable only as an array of this many uints.
        #[cfg(feature = "diagnostic")]
        pub unsafe fn shared(&self, count: u32) -> *mut c_void {
            // SAFETY: Mesa owns the array type and copies the static name.
            unsafe {
                let ty = glsl_array_type((&raw const glsl_type_builtin_uint).cast(), count, 4);
                nir_variable_create(self.shader(), 1 << 24, ty, c"tile".as_ptr())
            }
        }
    }
}

#[cfg(any(feature = "diagnostic", native_command_list))]
impl Builder {
    /// # Safety
    /// Retain this builder's shader and pass a live float2 definition
    /// from it. The resulting float4 belongs to the same shader.
    pub unsafe fn sample(&mut self, uv: *mut c_void) -> *mut c_void {
        // SAFETY: nir_tex_instr starts with nir_instr. The native projection
        // checks this offset and initializes the sole source and definition.
        unsafe extern "C" {
            fn nir_tex_instr_create(shader: *mut c_void, count: u32) -> *mut c_void;
            fn pectin_fixture_sample(tex: *mut c_void, uv: *mut c_void) -> *mut c_void;
            fn nir_builder_instr_insert(builder: &mut Builder, instr: *mut c_void);
        }
        // SAFETY: The newly created instruction is unlinked and owned by
        // this shader. Insert it exactly once after initialization.
        unsafe {
            let tex = nir_tex_instr_create(self.shader(), 1);
            let def = pectin_fixture_sample(tex, uv);
            nir_builder_instr_insert(self, tex);
            def
        }
    }
}

#[cfg(feature = "diagnostic")]
impl crate::diagnostic::Context {
    /// # Safety
    /// Supply trusted NIR bytes from this version of Mesa. Consume the
    /// returned ralloc root exactly once unless deserialization fails.
    pub unsafe fn deserialize(&self, bytes: &[u8]) -> *mut c_void {
        // SAFETY: The diagnostic supplies trusted bytes and the device
        // provides static compiler options for the returned shader.
        unsafe { crate::shader::serialization::deserialize(mf_nir_options(self.as_ptr()), bytes) }
    }
}
