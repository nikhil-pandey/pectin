//! Builder and blob reader for the standalone Mesa shader workloads.
//! Mesa 26.3.2 src/compiler/nir/{nir_builder.h,nir_serialize.h} and src/util/blob.h.
//! See third_party/licenses/mesa.txt.
#![allow(
    unsafe_code,
    reason = "Borrowed Mesa compiler options and owned NIR shader roots"
)]

use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};

#[repr(u32)]
#[derive(Clone, Copy)]
pub enum Stage {
    #[cfg(any(native_command_list, feature = "diagnostic"))]
    Vertex = 0,
    #[cfg(any(native_command_list, native_prepared_test, feature = "diagnostic"))]
    Fragment = 4,
    Compute = 5,
}

// Mesa returns the LP64 builder by value. Only Mesa reads the cursor,
// flags and implementation. Keep its padding opaque through every move.
#[repr(C)]
pub struct Builder {
    state: [MaybeUninit<u64>; 3],
    shader: *mut c_void,
    implementation: *mut c_void,
}

const _: () = {
    assert!(size_of::<Builder>() == 40 && align_of::<Builder>() == 8);
    assert!(offset_of!(Builder, shader) == 24 && offset_of!(Builder, implementation) == 32);
    assert!(size_of::<Stage>() == 4);
};

// SAFETY: mfv3d_shader_abi.c returns process-lifetime compiler options.
// fixture_abi.c checks the Mesa shader stage IDs and builder layout.
unsafe extern "C" {
    fn mf_nir_options(device: *mut c_void) -> *const c_void;
    fn nir_builder_init_simple_shader(
        stage: Stage,
        options: *const c_void,
        format: *const c_char,
        ...
    ) -> Builder;
}

impl Builder {
    /// # Safety
    /// Hold a GLSL type reference and supply the current device. The
    /// standalone byte-dot workload may pass null because mf_nir_options
    /// always returns the same V3D 7.1 options. Consume the shader exactly
    /// once after all uses of this builder and its definitions.
    pub unsafe fn new(device: *mut c_void, stage: Stage, name: &CStr) -> Self {
        // SAFETY: Mesa formats the name synchronously and returns a complete
        // builder whose cursor and implementation point into its new shader.
        unsafe {
            nir_builder_init_simple_shader(
                stage,
                mf_nir_options(device),
                c"%s".as_ptr(),
                name.as_ptr(),
            )
        }
    }

    pub fn shader(&self) -> *mut c_void {
        self.shader
    }
}

#[cfg(any(feature = "diagnostic", native_command_list, native_prepared_test))]
mod variables {
    use super::*;

    // SAFETY: compiler/glsl_types.h and compiler/nir/nir.h. The two GLSL
    // singleton symbols are opaque here. Only their addresses are passed to
    // Mesa. The native fixture checks the mode IDs and projects bitfields.
    unsafe extern "C" {
        static glsl_type_builtin_uint: u8;
        static glsl_type_builtin_float: u8;
        fn glsl_vec_type(components: u32) -> *const c_void;
        #[cfg(feature = "diagnostic")]
        fn glsl_array_type(element: *const c_void, elements: u32, stride: u32) -> *const c_void;
        fn nir_variable_create(
            shader: *mut c_void,
            mode: u32,
            ty: *const c_void,
            name: *const c_char,
        ) -> *mut c_void;
        fn pectin_fixture_location(var: *mut c_void, slot: u32, interpolation: u32);
    }

    impl Builder {
        /// Create a scalar uint (width zero) or a float scalar or vector.
        ///
        /// # Safety
        /// Retain the shader, use a valid slot and interpolation for its
        /// stage, and finish using the variable before releasing its root.
        pub unsafe fn variable(
            &self,
            name: &CStr,
            input: bool,
            width: u32,
            slot: u32,
            interpolation: Option<u32>,
        ) -> *mut c_void {
            let mode = if input { 1 << 2 } else { 1 << 3 };
            // SAFETY: The shader and type table are live. Mesa owns the
            // variable. UINT32_MAX leaves the stage's original default intact.
            unsafe {
                let ty = match width {
                    0 => (&raw const glsl_type_builtin_uint).cast(),
                    1 => (&raw const glsl_type_builtin_float).cast(),
                    _ => glsl_vec_type(width),
                };
                let var = nir_variable_create(self.shader, mode, ty, name.as_ptr());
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
                nir_variable_create(self.shader, 1 << 24, ty, c"tile".as_ptr())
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
            let tex = nir_tex_instr_create(self.shader, 1);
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
        type Reader = [MaybeUninit<u64>; 4];
        // SAFETY: Mesa owns the reader layout and checks its size and
        // alignment in fixture_abi.c. The input stays live until return.
        unsafe extern "C" {
            fn blob_reader_init(reader: &mut Reader, bytes: *const u8, size: usize);
            fn nir_deserialize(
                parent: *mut c_void,
                options: *const c_void,
                reader: &mut Reader,
            ) -> *mut c_void;
        }
        let mut reader = [MaybeUninit::uninit(); 4];
        // SAFETY: Only the freshly initialized reader is passed to Mesa.
        // A null parent leaves ownership with the caller.
        unsafe {
            blob_reader_init(&mut reader, bytes.as_ptr(), bytes.len());
            nir_deserialize(
                core::ptr::null_mut(),
                mf_nir_options(self.as_ptr()),
                &mut reader,
            )
        }
    }
}
