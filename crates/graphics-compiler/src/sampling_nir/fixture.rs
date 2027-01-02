//! Offline shader ownership shared by the Mesa comparison workloads.
#[cfg(any(native_coarsen_test, native_variant_test))]
pub(crate) mod workgroup;

use super::{Alu, Def, Ptr};
use core::ffi::{CStr, c_char, c_void};

// Receive the two pointers of pectin_nir_alu without manufacturing an
// unbounded shader lifetime. Borrow the table only through Fixture::alu.
#[repr(C)]
pub(crate) struct Fixture {
    pub(crate) nir: Ptr,
    ops: *const c_void,
}

// SAFETY: compiler_abi.c supplies the private builder with the exact layout
// checked in mfcs_sample.h. The serializer in mfv3d_shader_abi.c returns a
// malloc buffer or null on failure.
unsafe extern "C" {
    pub(crate) fn pectin_fixture_device() -> Ptr;
    fn pectin_texture_fixture_create(name: *const c_char, fragment: bool) -> Fixture;
    pub(crate) fn pectin_texture_fixture_shader(nir: Ptr, label: *const c_char) -> Ptr;
    fn pectin_texture_fixture_destroy(nir: Ptr);
    pub(crate) fn pectin_fixture_local_index<'a>(b: Ptr) -> Def<'a>;
    #[cfg(any(native_coarsen_test, native_texture_test))]
    pub(crate) fn pectin_fixture_clone(source: Ptr) -> Fixture;
    pub(crate) fn pectin_fixture_slices(formats: &mut [u32; 16]) -> &'static [u32; 17];
    pub(crate) fn pectin_fixture_imageblock_store(
        builder: Ptr,
        slot: Def<'_>,
        dst: Def<'_>,
        member: Def<'_>,
        origin: Def<'_>,
        lod: Def<'_>,
        format: u32,
        coherent: bool,
    );
    #[cfg(any(native_texture_test, native_variant_test))]
    pub(crate) fn pectin_texture_fixture_tex(
        nir: Ptr,
        opcode: u32,
        dimension: u32,
        array: bool,
        shadow: bool,
        slot: u32,
        sampler: u32,
        ty: u32,
        coords: u32,
        component: u32,
        capacity: u32,
    ) -> Ptr;
    #[cfg(any(native_texture_test, native_variant_test))]
    pub(crate) fn pectin_texture_fixture_source(tex: Ptr, source: u32, value: Def<'_>);
    fn pectin_nir_serialize(shader: Ptr, size: &mut usize) -> Ptr;
    fn free(allocation: Ptr);
}

impl Fixture {
    pub(crate) fn new(name: &CStr, fragment: bool) -> Self {
        // SAFETY: The process owns the active offline device. Mesa copies
        // the shader name and allocates the stationary builder and cursor.
        unsafe { pectin_texture_fixture_create(name.as_ptr(), fragment) }
    }

    pub(crate) fn alu(&self) -> Alu<'_> {
        Alu {
            nir: self.nir,
            // SAFETY: The native ALU table is immutable for the shader's lifetime.
            ops: unsafe { &*self.ops.cast() },
        }
    }

    pub(crate) fn shader(&self, label: Option<&CStr>) -> Ptr {
        // SAFETY: The shader is live until drop. The optional label remains
        // valid through synchronous validation.
        unsafe {
            pectin_texture_fixture_shader(self.nir, label.map_or(core::ptr::null(), CStr::as_ptr))
        }
    }

    #[cfg(any(native_coarsen_test, native_texture_test))]
    pub(crate) fn serialize(self, label: Option<&CStr>) -> Vec<u8> {
        // SAFETY: No pass is active. The fixture owns the complete shader.
        unsafe { serialize(self.shader(label)) }
    }
}

/// # Safety
/// Keep the complete, idle shader live for the duration of serialization.
pub(crate) unsafe fn serialize(shader: Ptr) -> Vec<u8> {
    let mut len = 0;
    // SAFETY: The caller pins the shader. Mesa writes the length of the
    // initialized malloc buffer on success and returns null on failure.
    let bytes = unsafe { pectin_nir_serialize(shader, &mut len) };
    assert!(!bytes.is_null() && len != 0 && len <= isize::MAX as usize);
    // SAFETY: Copy the initialized blob before releasing its allocation.
    unsafe {
        let data = core::slice::from_raw_parts(bytes.cast(), len).to_vec();
        free(bytes);
        data
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: The fixture owns this builder and its shader exclusively.
        unsafe { pectin_texture_fixture_destroy(self.nir) }
    }
}

// SAFETY: The Mesa inline builders in compiler_abi.c take a live fixture
// cursor and operands from its shader. The fixture retains every definition.
unsafe extern "C" {
    pub(crate) fn pectin_fixture_local_id<'a>(b: Ptr) -> Def<'a>;
    pub(crate) fn pectin_fixture_group_id<'a>(b: Ptr) -> Def<'a>;
    pub(crate) fn pectin_fixture_push_else(b: Ptr, guard: Ptr);
    pub(crate) fn pectin_fixture_pop_if(b: Ptr, guard: Ptr);
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_push_loop(b: Ptr);
    pub(crate) fn pectin_fixture_break(b: Ptr);
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_pop_loop(b: Ptr);
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_return(b: Ptr);
    pub(crate) fn pectin_fixture_barrier(b: Ptr);
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_shared(b: Ptr, shared: u32);
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_shared_size(b: Ptr) -> u32;
    pub(crate) fn pectin_fixture_phi<'a>(b: Ptr, x: Def<'a>, y: Def<'a>) -> Def<'a>;
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_eq<'a>(b: Ptr, x: Def<'a>, y: Def<'a>) -> super::Pred<'a>;
    pub(crate) fn pectin_fixture_ne_zero<'a>(b: Ptr, x: Def<'a>) -> super::Pred<'a>;
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_u8_to_u32<'a>(b: Ptr, x: Def<'a>) -> Def<'a>;
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_i16_to_i32<'a>(b: Ptr, x: Def<'a>) -> Def<'a>;
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_store_shared(b: Ptr, value: Def<'_>, address: Def<'_>);
}
