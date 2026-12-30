//! Synchronous native projections of retained buffers and their mappings.

use super::{Backing, Mirrors, Object, Retain};
use crate::recording::mirrors::{self, Stores, Upload};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::slice;

#[repr(C)]
struct Writeback {
    client: *mut u8,
    mirror: *const u8,
    length: usize,
}

const _: () = {
    assert!(size_of::<Upload>() == 1 && Upload::Compute as u8 == 0);
    assert!(Upload::Application as u8 == 1 && Upload::Window as u8 == 2);
    assert!(size_of::<Stores>() == 48 && align_of::<Stores>() == 8);
    assert!(offset_of!(Stores, colors) == 0 && offset_of!(Stores, resolves) == 8);
    assert!(offset_of!(Stores, aspects) == 16 && offset_of!(Stores, store) == 24);
    assert!(offset_of!(Stores, resolve) == 32 && offset_of!(Stores, depth) == 40);
    assert!(offset_of!(Stores, stencil) == 41);
    assert!(size_of::<Writeback>() == 24 && align_of::<Writeback>() == 8);
    assert!(offset_of!(Writeback, client) == 0 && offset_of!(Writeback, mirror) == 8);
    assert!(offset_of!(Writeback, length) == 16);
};

/// # Safety
/// Lend an exclusive destination and a disjoint array of successfully
/// mapped buffers. Each object must stay live through its synchronous
/// projection and non-reentrant retain. The destination owns each retain.
// SAFETY: The encoder passes a texture parent, used list or draw-local list.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_note_mirrors(
    mirrors: &mut Mirrors,
    objects: *const Object,
    count: usize,
    window_server: bool,
    backing: unsafe extern "C" fn(Object) -> Backing,
    retain: Retain,
) {
    if count == 0 {
        return;
    }
    // SAFETY: The retained source list is independent of destination growth.
    for &object in unsafe { slice::from_raw_parts(objects, count) } {
        // SAFETY: The callback only reads ivars of a mapped, live buffer.
        let backing = unsafe { backing(object) };
        // rv_buf_gpu succeeds only with a direct allocation or a mirror.
        if backing.track(window_server, true) {
            // SAFETY: The caller keeps the source alive through insertion.
            unsafe { mirrors.note(object, retain) };
        }
    }
}

/// # Safety
/// Complete the native waits first. Lend the exclusive set between splits.
/// The upload must finish synchronously without touching the set, entering
/// the render backend or unwinding.
// SAFETY: Only the native encoder owns the final upload cursor.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_upload_mirrors(
    mirrors: &mut Mirrors,
    kind: Upload,
    upload: unsafe extern "C" fn(Object),
) {
    kind.run(mirrors.buffers.items(), &mut mirrors.uploaded, |&object| {
        // SAFETY: Each object stays retained for the native copy and sync.
        unsafe { upload(object) };
    });
}

// SAFETY: The string.h comparison accepts unaligned object representations,
// including untouched client padding. Do not create initialized Rust slices.
unsafe extern "C" {
    fn memcmp(left: *const c_void, right: *const c_void, length: usize) -> i32;
}

impl Writeback {
    /// # Safety
    /// Both ranges must be disjoint and readable for length bytes under the
    /// native mirror lock. Changed client chunks must also be writable.
    unsafe fn apply(&self) {
        for (offset, length) in mirrors::chunks(self.length) {
            // SAFETY: Both ranges cover the same complete chunk. A raw copy
            // preserves any uninitialized padding in the GPU-written bytes.
            unsafe {
                let client = self.client.add(offset);
                let mirror = self.mirror.add(offset);
                if memcmp(client.cast(), mirror.cast(), length) != 0 {
                    mirror.copy_to_nonoverlapping(client, length);
                }
            }
        }
    }
}

/// # Safety
/// After GPU completion lend either the retained mirror list or the pass's
/// live texture arrays. A successful begin must hold the native lock and
/// supply the ranges required by Writeback::apply until end unlocks them.
/// Neither operation may reenter the renderer or unwind.
// SAFETY: The native owner releases resources only after this call returns.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_writeback(
    mirrors: &Mirrors,
    stores: Option<&Stores<'_>>,
    begin: unsafe extern "C" fn(Object, bool, *mut Writeback) -> bool,
    end: unsafe extern "C" fn(),
) {
    let write = |object: Object| {
        if object.is_null() {
            return;
        }
        let mut view = MaybeUninit::uninit();
        // SAFETY: The object is a texture for attachment-only writes and a
        // retained buffer otherwise. Failure neither borrows nor locks memory.
        if unsafe { begin(object, stores.is_some(), view.as_mut_ptr()) } {
            // SAFETY: The native lock pins both initialized range descriptors
            // until all comparisons and copies have completed.
            unsafe {
                view.assume_init().apply();
                end();
            }
        }
    };
    if let Some(stores) = stores {
        stores.visit(write);
    } else {
        mirrors.buffers.items().iter().copied().for_each(write);
    }
}
