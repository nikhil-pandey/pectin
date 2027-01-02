//! Client buffers for a locked render pass. The recording keeps each
//! chunk stationary until the pass and every job referencing it retire.
//! Ported from graphics/compiler/mfcs.c::rp_wrap_ex at 6396074.

use super::Buffer;
use crate::pass::Texture;
use crate::resources::{Binding, Client};
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_layout::transfer::Buffer as Bo;

#[repr(C)]
pub(crate) struct Chunk {
    pub(super) next: *mut Chunk,
    used: u32,
    capacity: u32,
    buffers: [Bo; 0],
}

pub(crate) struct Wrappers {
    pub(super) head: *mut *mut Chunk,
}

const _: () = {
    assert!(size_of::<Chunk>() == 16 && align_of::<Chunk>() == 8);
    assert!(offset_of!(Chunk, next) == 0 && offset_of!(Chunk, used) == 8);
    assert!(offset_of!(Chunk, capacity) == 12 && offset_of!(Chunk, buffers) == 16);
};

impl Chunk {
    /// # Safety
    /// Lend an initialized wrapper chunk under the compiler lock. End
    /// the borrow of its active prefix before any wait or mutation.
    pub(super) unsafe fn bindings<T>(chunk: *const Self, read: impl FnOnce(&[Binding]) -> T) -> T {
        // SAFETY: The flexible array follows this header. Every active
        // wrapper has a checked BO layout with initialized binding fields.
        let prefix = unsafe {
            let first = (&raw const (*chunk).buffers).cast::<Binding>();
            core::slice::from_raw_parts(first, (*chunk).used as usize)
        };
        read(prefix)
    }
}

impl Wrappers {
    /// # Safety
    /// The compiler mutex protects the live pass and its wrapper list.
    /// Keep the recording stationary until the last use of this head slot.
    pub(crate) unsafe fn of(pass: *mut super::Record) -> Self {
        // SAFETY: Only the recording thread can update this slot.
        let head = unsafe { &raw mut (*pass).wraps };
        Self { head }
    }

    /// # Safety
    /// Own the unshared list after the last GPU reference has retired.
    /// Each link is null or a distinct chunk allocated for this pass.
    pub(crate) unsafe fn release(mut head: *mut Chunk) {
        while !head.is_null() {
            // SAFETY: Save the live header's successor before releasing it.
            unsafe {
                let next = (*head).next;
                crate::compiler_ffi::free(head.cast());
                head = next;
            }
        }
    }

    /// # Safety
    /// Hold the compiler lock and lend exclusive access to the pass's list.
    /// Every chunk contains capacity BO slots with used initialized wrappers.
    pub(super) unsafe fn wrap(&self, client: Client) -> *mut Bo {
        // SAFETY: The owner supplies the live head slot. Allocate before
        // lookup, even if a full chunk already contains the binding.
        let mut head = unsafe { *self.head };
        // SAFETY: Each non-null chunk has an initialized header.
        if head.is_null() || unsafe { (*head).used == (*head).capacity } {
            // RP_CHUNK_CAPACITY also bounds the queue's binding snapshot.
            const CAPACITY: usize = 128;
            let bytes = size_of::<Chunk>() + CAPACITY * size_of::<Bo>();
            // SAFETY: calloc returns aligned storage for the header and its
            // flexible array. Zeroed slots have no live bindings yet.
            let fresh = unsafe { crate::compiler_ffi::calloc(1, bytes).cast::<Chunk>() };
            if fresh.is_null() {
                return ptr::null_mut();
            }
            // SAFETY: Only the locked pass can publish this fresh chunk.
            unsafe {
                (*fresh).capacity = CAPACITY as u32;
                (*fresh).next = head;
                *self.head = fresh;
            }
            head = fresh;
        }
        let mut current = head;
        while !current.is_null() {
            // SAFETY: The flexible array follows the header. Only the
            // initialized prefix is borrowed and no native call overlaps it.
            let (base, used) = unsafe {
                (
                    (&raw mut (*current).buffers).cast::<Bo>(),
                    (*current).used as usize,
                )
            };
            // SAFETY: Binding has the native BO size and alignment and
            // only exposes initialized fields of these client wrappers.
            let bindings = unsafe { core::slice::from_raw_parts_mut(base.cast::<Binding>(), used) };
            if let Some(index) =
                client
                    .access
                    .merge(bindings, client.size, client.no_sync, client.no_post_sync)
            {
                return base.wrapping_add(index as usize);
            }
            // SAFETY: Every link in the locked list remains valid.
            current = unsafe { (*current).next };
        }
        // SAFETY: The head has at least one free, aligned slot. Initialize
        // the wrapper before publishing the new length.
        unsafe {
            let base = (&raw mut (*head).buffers).cast::<Bo>();
            let bo = base.add((*head).used as usize);
            bo.write(client.buffer());
            (*head).used += 1;
            bo
        }
    }

    /// # Safety
    /// Uphold wrap's contract. The active buffer supplies a handle, GPU
    /// address and ownership flag, and a surface ID on successful binding.
    pub(super) unsafe fn buffer(&self, b: *const Buffer, read_only: bool) -> *mut Bo {
        // SAFETY: Upload and unused slots do not enter this path.
        let client = unsafe {
            Client::new(
                (*b).handle,
                (*b).va,
                u32::MAX,
                false,
                false,
                (*b).owned_bo != 0 && read_only,
            )
        };
        // SAFETY: Only this pass is updating its list and BO metadata.
        unsafe {
            let bo = self.wrap(client);
            if !bo.is_null() {
                (*bo).binning = true;
                if (*b).surface_id != 0 {
                    (*bo).surface_id = (*b).surface_id;
                }
            }
            bo
        }
    }

    /// # Safety
    /// Uphold wrap's contract. The bound texture is immutable throughout.
    pub(crate) unsafe fn texture(
        &self,
        t: &Texture,
        span: u32,
        clean: bool,
        shared: bool,
        binning: bool,
    ) -> *mut Bo {
        let client = Client::new(t.handle, t.va, span, clean, true, shared);
        // SAFETY: The pass retains each new or reused wrapper. Never clear
        // binning or an existing surface identity when a later view omits it.
        unsafe {
            let bo = self.wrap(client);
            if !bo.is_null() {
                if binning {
                    (*bo).binning = true;
                }
                if t.surface_id != 0 {
                    (*bo).surface_id = t.surface_id;
                }
            }
            bo
        }
    }
}
