//! Builder and blob reader for the standalone Mesa shader workloads.
//! Mesa 26.3.2 src/compiler/nir/{nir_builder.h,nir_serialize.h} and src/util/blob.h.
//! See third_party/licenses/mesa.txt.
#![allow(
    unsafe_code,
    reason = "Borrowed Mesa compiler options and owned NIR shader roots"
)]

pub use crate::shader::builder::Builder;
#[cfg(feature = "diagnostic")]
use crate::shader::builder::compiler_options;
use core::ffi::CStr;
#[cfg(any(feature = "diagnostic", native_command_list, native_prepared_test))]
use core::ffi::c_void;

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
    /// Hold a GLSL type reference until all shader operations finish.
    /// Consume the returned shader exactly once after using this builder.
    pub unsafe fn new(stage: Stage, name: &CStr) -> Self {
        // SAFETY: The fixture provides an active Mesa stage and type table.
        unsafe { Self::for_stage(stage as u32, name) }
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
    // Mesa. The native fixture checks the mode IDs.
    unsafe extern "C" {
        static glsl_type_builtin_float: u8;
        fn glsl_vec_type(components: u32) -> *const c_void;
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
                crate::shader::set_variable_location(var, slot as i32);
                if let Some(mode) = interpolation.filter(|&mode| mode != u32::MAX) {
                    crate::shader::set_variable_interpolation(var, mode);
                }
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

// Mesa 26.3.2 src/compiler/nir/nir_builder_opcodes_h.py, © 2015 Broadcom.
// SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
#[cfg(any(feature = "diagnostic", native_byte_dot))]
mod memory {
    use super::Builder;
    use crate::shader::ShaderPrefix;
    use core::ffi::c_void;
    type Raw = *mut c_void;

    // Each generated argument record starts with an unused int. Zero the
    // omitted fields as in Mesa's designated-initializer macros.
    macro_rules! indices {
        ($name:ident, $bytes:literal, $($field:ident => $offset:literal),+) => {
            #[derive(Default)]
            #[repr(C)]
            struct $name {
                _reserved: i32,
                $($field: u32,)+
            }

            const _: () = {
                assert!(size_of::<$name>() == $bytes && align_of::<$name>() == 4);
                $(assert!(core::mem::offset_of!($name, $field) == $offset);)+
            };
        }
    }

    indices!(Load, 20, access => 4, align_mul => 8, align_offset => 12, offset_shift => 16);
    indices!(Store, 24, write_mask => 4, access => 8, align_mul => 12, align_offset => 16, offset_shift => 20);
    #[cfg(feature = "diagnostic")]
    indices!(Uniform, 24, access => 4, align_mul => 8, align_offset => 12, range_base => 16, range => 20);
    #[cfg(feature = "diagnostic")]
    indices!(Barrier, 20, execution_scope => 4, memory_scope => 8, memory_semantics => 12, memory_modes => 16);

    // SAFETY: fixture_abi.c checks the indices and binds the generated
    // inline builders. Loads return definitions, stores and barriers
    // return their instruction, all owned by the current shader.
    unsafe extern "C" {
        safe static pectin_fixture_build_load_ssbo:
            unsafe extern "C" fn(&mut Builder, u32, u32, Raw, Raw, Load) -> Raw;
        safe static pectin_fixture_build_store_ssbo:
            unsafe extern "C" fn(&mut Builder, Raw, Raw, Raw, Store) -> Raw;
        #[cfg(feature = "diagnostic")]
        safe static pectin_fixture_build_load_ubo:
            unsafe extern "C" fn(&mut Builder, u32, u32, Raw, Raw, Uniform) -> Raw;
        #[cfg(feature = "diagnostic")]
        safe static pectin_fixture_build_barrier:
            unsafe extern "C" fn(&mut Builder, Barrier) -> Raw;
    }

    impl Builder {
        /// # Safety
        /// Own the live compute shader and supply its fixed dimensions.
        pub unsafe fn workgroup(&self, size: [u32; 3]) {
            // SAFETY: The shader adapter verifies all three u16 fields.
            unsafe { (*self.shader().cast::<ShaderPrefix>()).workgroup = size.map(|n| n as u16) };
        }

        /// # Safety
        /// Supply live slot and byte offset definitions in this shader and
        /// the width and alignment of its bound 32-bit SSBO elements.
        pub unsafe fn load_ssbo(&mut self, slot: Raw, offset: Raw, width: u32, align: u32) -> Raw {
            let indices = Load {
                align_mul: align,
                ..Load::default()
            };
            // SAFETY: Mesa copies the indices and borrows both operands.
            unsafe { pectin_fixture_build_load_ssbo(self, width, 32, slot, offset, indices) }
        }

        /// # Safety
        /// Supply definitions in this shader and an aligned destination
        /// with space for all masked components of the 32-bit value.
        pub unsafe fn store_ssbo(
            &mut self,
            value: Raw,
            slot: Raw,
            offset: Raw,
            mask: u32,
            align: u32,
        ) {
            let indices = Store {
                write_mask: mask,
                align_mul: align,
                ..Store::default()
            };
            // SAFETY: The shader owns each operand and the new instruction.
            unsafe { pectin_fixture_build_store_ssbo(self, value, slot, offset, indices) };
        }

        /// # Safety
        /// Supply two live definitions in this shader selecting an aligned
        /// 32-bit word in the first sixteen bytes of its uniform buffer.
        #[cfg(feature = "diagnostic")]
        pub unsafe fn uniform(&mut self, slot: Raw, offset: Raw) -> Raw {
            let indices = Uniform {
                align_mul: 4,
                range: 16,
                ..Uniform::default()
            };
            // SAFETY: The UBO remains bound through this scalar access.
            unsafe { pectin_fixture_build_load_ubo(self, 1, 32, slot, offset, indices) }
        }

        /// # Safety
        /// Own a live compute shader at a workgroup-uniform barrier site.
        #[cfg(feature = "diagnostic")]
        pub unsafe fn shared_barrier(&mut self) {
            const WORKGROUP: u32 = 4;
            const ACQUIRE_RELEASE: u32 = 3;
            const SHARED: u32 = 1 << 24;
            let indices = Barrier {
                execution_scope: WORKGROUP,
                memory_scope: WORKGROUP,
                memory_semantics: ACQUIRE_RELEASE,
                memory_modes: SHARED,
                ..Barrier::default()
            };
            // SAFETY: Only workgroup-local shared memory is synchronized.
            unsafe { pectin_fixture_build_barrier(self, indices) };
        }
    }
}

#[cfg(feature = "diagnostic")]
impl crate::diagnostic::Context {
    /// # Safety
    /// Supply trusted NIR bytes from this version of Mesa. Consume the
    /// returned ralloc root exactly once unless deserialization fails.
    pub unsafe fn deserialize(&self, bytes: &[u8]) -> *mut c_void {
        // SAFETY: The diagnostic supplies trusted bytes and retains
        // the type table. V3D's compiler options have static lifetime.
        unsafe { crate::shader::serialization::deserialize(compiler_options(), bytes) }
    }
}
