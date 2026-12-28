//! Read-only firmware properties from the native TreeView in native/tree.hpp.
#![allow(
    unsafe_code,
    reason = "synchronous native FDT lookup and borrowed property bytes"
)]

use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::mem::{align_of, offset_of, size_of};

/// A single bounded property from either a lookup or the platform's FDT walk.
/// The native caller guarantees the bytes remain readable and immutable.
#[repr(C)]
pub struct Property<'tree> {
    bytes: *const u8,
    size: u32,
    borrow: PhantomData<&'tree [u8]>,
}

impl<'tree> Property<'tree> {
    /// Preserve the distinction between a missing property and an empty flag.
    #[inline(always)]
    pub fn value(&self) -> Option<&'tree [u8]> {
        if self.bytes.is_null() {
            return None;
        }
        // SAFETY: find_fdt_property and walk_fdt both validate this range in
        // the 1 MiB copy, which remains immutable for the tree lifetime.
        Some(unsafe { core::slice::from_raw_parts(self.bytes, self.size as usize) })
    }
}

/// A view borrowed only for the duration of a native discovery call.
///
/// Only the native caller can construct this record. Its tree and bounded firmware
/// copy must remain live and immutable. The paired, non-throwing lookup must
/// return a null pointer for absence or a readable range within that copy.
#[repr(C)]
pub struct Tree<'tree> {
    tree: *const c_void,
    lookup: unsafe extern "C" fn(*const c_void, *const c_char, *const c_char) -> Property<'tree>,
}

const _: () = {
    assert!(size_of::<Property>() == 16 && align_of::<Property>() == 8);
    assert!(offset_of!(Property, bytes) == 0 && offset_of!(Property, size) == 8);
    assert!(size_of::<Tree>() == 16 && align_of::<Tree>() == 8);
    assert!(offset_of!(Tree, tree) == 0 && offset_of!(Tree, lookup) == 8);
};

impl crate::Properties for Tree<'_> {
    #[inline(always)]
    fn get(&self, node: &CStr, key: &CStr) -> Option<&[u8]> {
        // SAFETY: The native view pairs the live context with its reader. Both
        // NUL-terminated arguments are valid until the synchronous call returns.
        let property = unsafe { (self.lookup)(self.tree, node.as_ptr(), key.as_ptr()) };
        property.value()
    }
}
