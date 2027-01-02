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
