//! NIR storage for the shader cache and standalone comparisons.
//! Mesa 26.3.2 src/util/blob.h, Copyright © 2014 Intel Corporation,
//! src/compiler/nir/nir_serialize.h, Copyright © 2017 Connor Abbott.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
#![allow(unsafe_code, reason = "Mesa blob ownership and trusted NIR input")]

use super::sys::Bytes;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::null_mut;

#[repr(C)]
#[derive(Default)]
struct Blob {
    data: *mut u8,
    allocated: usize,
    size: usize,
    fixed: bool,
    out_of_memory: bool,
}

#[repr(C)]
struct Reader([MaybeUninit<u64>; 4]);

const _: () = {
    assert!(size_of::<Blob>() == 32 && align_of::<Blob>() == 8);
    assert!(offset_of!(Blob, data) == 0 && offset_of!(Blob, allocated) == 8);
    assert!(offset_of!(Blob, size) == 16 && offset_of!(Blob, fixed) == 24);
    assert!(offset_of!(Blob, out_of_memory) == 25);
    assert!(size_of::<Reader>() == 32 && align_of::<Reader>() == 8);
};

// SAFETY: Mesa's blob.h and nir_serialize.h. mfv3d_shader_abi.c checks
// both records. Mesa does not retain the reader or the caller's buffer.
unsafe extern "C" {
    fn blob_init(blob: &mut Blob);
    fn nir_serialize(blob: &mut Blob, shader: *const c_void, strip: bool);
    fn blob_finish_get_buffer(blob: &mut Blob, buffer: &mut *mut c_void, size: &mut usize);
    fn free(value: *mut c_void);
    fn blob_reader_init(reader: &mut Reader, bytes: *const u8, size: usize);
    fn nir_deserialize(
        parent: *mut c_void,
        options: *const c_void,
        reader: &mut Reader,
    ) -> *mut c_void;
}

/// # Safety
/// Keep the complete shader alive and idle throughout serialization.
pub(super) unsafe fn serialize(shader: *const c_void) -> Option<Bytes> {
    let mut blob = Blob::default();
    let mut buffer = null_mut();
    let mut size = 0;
    // SAFETY: blob_init selects resizable malloc storage. On failure, match
    // Mesa's inline blob_finish. On success the detached allocation contains
    // exactly size initialized bytes and ownership passes to Bytes.
    unsafe {
        blob_init(&mut blob);
        nir_serialize(&mut blob, shader, false);
        if blob.out_of_memory {
            free(blob.data.cast());
            return None;
        }
        blob_finish_get_buffer(&mut blob, &mut buffer, &mut size);
        Bytes::take(buffer.cast(), size)
    }
}

/// # Safety
/// Lend a complete, idle Mesa shader. The returned bytes own their allocation.
#[cfg(any(feature = "compiler-test", feature = "diagnostic"))]
pub unsafe fn serialize_nir(shader: *const c_void) -> Option<impl core::ops::Deref<Target = [u8]>> {
    // SAFETY: The caller retains the unmodified shader until serialization ends.
    unsafe { serialize(shader) }
}

/// # Safety
/// The bytes must be trusted output from this build of Mesa. The options
/// must outlive the newly returned ralloc root, owned by the caller.
pub(crate) unsafe fn deserialize(options: *const c_void, bytes: &[u8]) -> *mut c_void {
    let mut reader = Reader([MaybeUninit::uninit(); 4]);
    // SAFETY: The reader borrows the complete input for this synchronous call.
    unsafe {
        blob_reader_init(&mut reader, bytes.as_ptr(), bytes.len());
        nir_deserialize(null_mut(), options, &mut reader)
    }
}
