//! NIR storage for the shader cache and standalone comparisons.
//! Mesa 26.3.2 src/util/blob.h, Copyright © 2014 Intel Corporation,
//! src/compiler/nir/nir_serialize.h, Copyright © 2017 Connor Abbott.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
#![allow(unsafe_code, reason = "Mesa blob ownership and trusted NIR input")]

pub use super::nir::shader_options;
use super::sys::Bytes;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::null_mut;

#[repr(C)]
#[derive(Default)]
pub struct Blob {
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
    fn blob_init(blob: *mut Blob);
    fn blob_write_bytes(blob: &mut Blob, data: *const c_void, size: usize) -> bool;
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

// A retained shader embeds the Mesa record directly. Its pipeline owns
// the allocation until explicit release, including on failed writes.
impl Blob {
    /// # Safety
    /// Supply an exclusive, writable blob slot with no live allocation.
    pub unsafe fn initialize(slot: *mut Self) {
        // SAFETY: Mesa initializes the complete record in place.
        unsafe { blob_init(slot) };
    }

    /// # Safety
    /// Keep the complete shader alive and idle during serialization.
    pub unsafe fn serialize(&mut self, shader: *const c_void) {
        // SAFETY: The initialized blob is exclusive throughout the write.
        unsafe { nir_serialize(self, shader, false) };
    }

    /// # Safety
    /// Lend size bytes from a separate allocation for the duration of
    /// this copy. Native records can include opaque padding.
    pub unsafe fn append(&mut self, data: *const u8, size: usize) {
        // SAFETY: Mesa handles allocation and latches any write failure.
        unsafe { blob_write_bytes(self, data.cast(), size) };
    }

    pub fn failed(&self) -> bool {
        self.out_of_memory
    }

    pub fn storage(&self) -> (*const u8, usize) {
        (self.data, self.size)
    }

    /// # Safety
    /// The blob must contain one complete, trusted shader serialized
    /// with these compiler options. The caller owns the returned graph.
    pub unsafe fn deserialize(&self, options: *const c_void) -> *mut c_void {
        // SAFETY: The blob stays immutable through the synchronous read.
        unsafe { read_shader(options, self.data, self.size) }
    }

    /// # Safety
    /// End all uses of this allocation. Reinitialize before reusing the slot.
    pub unsafe fn finish(&mut self) {
        if !self.fixed {
            // SAFETY: Mesa's inline blob_finish frees only resizable blobs.
            unsafe { free(self.data.cast()) };
        }
    }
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
        Blob::initialize(&mut blob);
        blob.serialize(shader);
        if blob.failed() {
            blob.finish();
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
pub unsafe fn deserialize(options: *const c_void, bytes: &[u8]) -> *mut c_void {
    // SAFETY: The trusted shader stays live throughout the read.
    unsafe { read_shader(options, bytes.as_ptr(), bytes.len()) }
}

/// # Safety
/// Lend one complete, trusted serialization matching the compiler options.
unsafe fn read_shader(options: *const c_void, data: *const u8, size: usize) -> *mut c_void {
    let mut reader = Reader([MaybeUninit::uninit(); 4]);
    // SAFETY: The reader borrows the complete input for this synchronous call.
    unsafe {
        blob_reader_init(&mut reader, data, size);
        nir_deserialize(null_mut(), options, &mut reader)
    }
}
