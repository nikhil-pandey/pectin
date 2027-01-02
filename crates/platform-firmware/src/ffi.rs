//! Borrow the native firmware::Tree checked in native/tree.hpp.
#![allow(unsafe_code, reason = "borrow an immutable firmware copy from C++")]

use core::marker::PhantomData;
use core::mem::{align_of, offset_of, size_of};

/// Native callers must keep any non-null, in-range copy initialized
/// and immutable throughout the discovery call.
#[repr(C)]
pub struct Tree<'tree> {
    data: *const u8,
    size: u32,
    borrow: PhantomData<&'tree [u8]>,
}

const _: () = {
    assert!(size_of::<Tree>() == 16 && align_of::<Tree>() == 8);
    assert!(offset_of!(Tree, data) == 0 && offset_of!(Tree, size) == 8);
};

impl<'tree> Tree<'tree> {
    /// Borrow a Rust slice under the same size limits as a native firmware copy.
    pub fn from_bytes(bytes: &'tree [u8]) -> Option<Self> {
        if !crate::fdt::FDT_SIZE.contains(&bytes.len()) {
            return None;
        }
        Some(Self {
            data: bytes.as_ptr(),
            size: bytes.len() as u32,
            borrow: PhantomData,
        })
    }

    /// Check the copy bounds before borrowing the bytes. Readers validate
    /// the header and individual FDT blocks before interpreting them.
    #[inline(always)]
    pub fn bytes(&self) -> Option<&[u8]> {
        let size = self.size as usize;
        if self.data.is_null() || !crate::fdt::FDT_SIZE.contains(&size) {
            return None;
        }
        // SAFETY: The caller retains this single, immutable allocation.
        // Its checked length is at most 1 MiB and the borrow ends with self.
        Some(unsafe { core::slice::from_raw_parts(self.data, size) })
    }
}
