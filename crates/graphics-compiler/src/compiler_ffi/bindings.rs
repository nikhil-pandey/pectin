//! The caller lends Metal descriptors for the synchronous dispatch. Only
//! initialized fields of selected slots may be read, including for setBytes.

use super::{ComputeResources, Sampler, Texture, calloc, compiler, free, snprintf};
use crate::compiler::dispatch::Buffer;
use crate::compiler::{BUFFERS, BufferAction, BufferBinding, Preparation};
use crate::pass_ffi::Buffer as Descriptor;
use crate::resources::{Access, Client};
use crate::texture::SLOTS;
use core::cell::Cell;
use core::ffi::c_char;
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use pectin_graphics_layout::transfer::Buffer as Bo;

#[repr(C)]
pub(crate) struct Bindings {
    pub(super) buffers: [MaybeUninit<Descriptor>; BUFFERS],
    pub(super) textures: [MaybeUninit<Texture>; SLOTS],
    pub(super) samplers: [MaybeUninit<Sampler>; SLOTS],
    width: MaybeUninit<u32>,
    height: MaybeUninit<u32>,
    lengths: [MaybeUninit<u32>; BUFFERS],
    used: MaybeUninit<*const Descriptor>,
    used_count: MaybeUninit<u32>,
}

const _: () = {
    assert!(size_of::<Bindings>() == 4904 && align_of::<Bindings>() == 8);
    assert!(offset_of!(Bindings, buffers) == 0 && offset_of!(Bindings, textures) == 1488);
    assert!(offset_of!(Bindings, samplers) == 4432 && offset_of!(Bindings, width) == 4752);
    assert!(offset_of!(Bindings, height) == 4756 && offset_of!(Bindings, lengths) == 4760);
    assert!(offset_of!(Bindings, used) == 4888 && offset_of!(Bindings, used_count) == 4896);
};

#[cfg(native_mfcs_test)]
impl Bindings {
    pub(crate) fn empty() -> Self {
        // SAFETY: A zeroed mfcs_bindings selects no buffers, textures,
        // samplers, threadgroup memory or indirect argument resources.
        unsafe { core::mem::zeroed() }
    }

    pub(crate) fn set_buffer(&mut self, slot: usize, value: Descriptor) {
        self.buffers[slot].write(value);
    }

    pub(crate) fn set_texture(&mut self, slot: usize, value: Texture) {
        self.textures[slot].write(value);
    }

    pub(crate) fn set_sampler(&mut self, slot: usize, value: Sampler) {
        self.samplers[slot].write(value);
    }

    pub(crate) fn threadgroup(&mut self, slot: usize, length: u32) {
        self.lengths[slot].write(length);
    }

    pub(crate) fn imageblock(&mut self, width: u32, height: u32) {
        self.width.write(width);
        self.height.write(height);
    }
}

impl Bindings {
    #[cfg(all(native_pipeline_test, feature = "comparison"))]
    pub(crate) fn set_used(&mut self, buffers: &[Descriptor]) {
        self.used.write(buffers.as_ptr());
        self.used_count.write(buffers.len() as u32);
    }

    #[cfg(native_pipeline_test)]
    pub(crate) fn output(handle: u32, va: u32, size: u32) -> Self {
        // SAFETY: The C descriptor contains only raw pointers, numbers and
        // optional slots. Zero initializes all slots to unbound values.
        let mut bindings: Self = unsafe { core::mem::zeroed() };
        bindings.bind(0, handle, va, size);
        bindings
    }

    #[cfg(native_pipeline_test)]
    pub(crate) fn bind(&mut self, slot: usize, handle: u32, va: u32, size: u32) {
        self.buffers[slot].write(Descriptor::binding((handle, va, size)));
    }

    /// # Safety
    /// The pipeline declares exactly the initialized imageblock and
    /// threadgroup inputs. Each active slot has an AIR minimum length.
    pub(super) unsafe fn memory(
        &self,
        info: &pectin_graphics_air::compiler::Info,
        shared: u32,
        local: [u32; 3],
    ) -> compiler::Memory {
        let (min_width, min_height) = info.imageblock_minimum();
        let mut block = compiler::ImageBlock {
            width: 0,
            height: 0,
            min_width,
            min_height,
            pixel_bytes: info.imageblock_pixel_bytes(),
            base: info.imageblock_shared_base(),
            tile: info.tile_rt_mask(),
        };
        if block.pixel_bytes != 0 || block.tile != 0 {
            // SAFETY: A declared imageblock supplies both request dimensions.
            unsafe {
                block.width = self.width.assume_init();
                block.height = self.height.assume_init();
            }
        }
        compiler::memory(block, local, shared, info.threadgroup_mask(), |slot| {
            // SAFETY: The memory planner reads only declared dynamic slots.
            unsafe {
                (
                    self.lengths[slot].assume_init(),
                    info.threadgroup_size(slot as u32),
                )
            }
        })
    }

    /// # Safety
    /// Pending render work requires the handle, address and ownership flag
    /// of every slot visited by the original wait walk.
    pub(super) unsafe fn access(&self, step: Preparation, index: u32, read_only: bool) -> Access {
        let index = index as usize;
        // SAFETY: The selected table has an initialized access prefix in
        // each slot. No other descriptor fields are accessed during waits.
        let (handle, va, owned) = unsafe {
            if matches!(step, Preparation::Buffer) {
                let b = self.buffers[index].as_ptr();
                ((*b).handle, (*b).va, (*b).owned_bo)
            } else {
                let t = self.textures[index].as_ptr();
                ((*t).handle, (*t).va, (*t).owned_bo)
            }
        };
        Client::new(handle, va, 0, false, false, owned != 0 && read_only).access
    }

    /// # Safety
    /// The submitted writable slot has an initialized handle and a surface
    /// identity if bound. It stays live until all invalidations complete.
    pub(super) unsafe fn written(&self, index: u32) -> Option<(u32, u32)> {
        let texture = self.textures[index as usize].as_ptr();
        // SAFETY: Only a bound texture supplies an identity.
        unsafe {
            let handle = (*texture).handle;
            (handle != 0).then(|| (handle, (*texture).surface_id))
        }
    }

    /// # Safety
    /// The declared slot has an upload pointer, length if present, a
    /// handle when the upload is empty and a range only for client buffers.
    pub(super) unsafe fn buffer(&self, index: u32) -> Buffer {
        let b = self.buffers[index as usize].as_ptr();
        // SAFETY: Preserve the short circuits. A nonempty upload does
        // not imply an initialized client handle or byte range.
        unsafe {
            let bytes = if (*b).bytes.is_null() {
                0
            } else {
                (*b).bytes_len
            };
            let client = bytes == 0 && (*b).handle != 0;
            Buffer {
                bytes,
                client,
                offset: if client { (*b).offset } else { 0 },
                size: if client { (*b).size } else { 0 },
            }
        }
    }

    /// # Safety
    /// Bind only the slot just projected by buffer. The scratch allocator
    /// has reserved every written range inside the exclusive 64 KiB upload.
    /// Source bytes are readable and disjoint from that range. The compiler
    /// lock protects the dispatch, 47 wrappers and the native error buffer.
    pub(super) unsafe fn bind_buffer(
        &self,
        job: &ComputeResources,
        name: *const c_char,
        index: u32,
        binding: BufferBinding,
    ) {
        let slot = index as usize;
        let b = self.buffers[slot].as_ptr();
        let size = binding.size;
        let dst = job.words.cast::<u8>().wrapping_add(binding.offset as usize);
        let bo = match binding.action {
            BufferAction::TooLarge | BufferAction::Unbound => {
                let (format, value) = if matches!(binding.action, BufferAction::TooLarge) {
                    (c"%s: setBytes data too large (%u bytes)", size)
                } else {
                    (c"%s: buffer %u is not bound", index)
                };
                // SAFETY: The pipeline name is terminated, the value is a
                // C unsigned int, and the output spans capacity bytes.
                unsafe { snprintf(job.error, job.capacity, format.as_ptr(), name, value) };
                return;
            }
            BufferAction::Client => {
                let bo = job.wrappers.wrapping_add(slot);
                // SAFETY: A client supplies an initialized handle and VA.
                // Each declared slot has one stable wrapper under the lock.
                unsafe {
                    bo.write(Client::new((*b).handle, (*b).va, size, false, false, false).buffer())
                };
                bo
            }
            BufferAction::Copy => {
                // SAFETY: This upload is nonempty and the scratch reservation
                // is disjoint from the caller's bytes. Preserve any padding.
                unsafe { ptr::copy_nonoverlapping((*b).bytes.cast::<u8>(), dst, size as usize) };
                job.scratch
            }
            BufferAction::Clear => {
                // SAFETY: The first missing read reserves the full zero range.
                unsafe { dst.write_bytes(0, size as usize) };
                job.scratch
            }
            BufferAction::Reuse => job.scratch,
        };
        // SAFETY: The descriptor is initialized and no submission overlaps binding.
        unsafe { (*job.dispatch).bind_buffer(slot, bo, binding.offset, size) };
    }

    /// # Safety
    /// Bind an active, validated texture into its dedicated wrapper after
    /// the 31 client slots. The compiler lock keeps these pointers stable.
    pub(super) unsafe fn bind_storage(&self, job: &ComputeResources, index: u32) {
        let slot = index as usize;
        // SAFETY: Only bound storage textures are selected by the usage masks.
        let t = unsafe { self.textures[slot].assume_init_ref() };
        let span = t.source_span();
        let client = Client::new(
            t.handle,
            t.va,
            span,
            t.gpu_clean != 0,
            t.no_post_sync != 0,
            false,
        );
        let bo = job.wrappers.wrapping_add(BUFFERS + slot);
        // SAFETY: The 16 texture slots have exclusive wrappers and SSBO slots.
        unsafe {
            bo.write(client.buffer());
            (*job.dispatch).bind_storage(32 + slot, bo, t.offset, span);
        }
    }

    /// # Safety
    /// Only address-reading kernels supply the useResource count. Each
    /// nonempty list retains its handle and VA fields through the final copy.
    /// Both allocations belong to this dispatch until FreeBuffers.
    pub(super) unsafe fn bind_used(&self, job: &ComputeResources, owner: &Cell<Used>) -> bool {
        // SAFETY: The dispatcher has checked reads_addresses.
        let count = unsafe { self.used_count.assume_init() };
        if count == 0 {
            return true;
        }
        // SAFETY: Both sizes fit usize on the 64-bit ABI. Preserve both
        // attempts even if the first allocation fails.
        let wrappers = unsafe { calloc(count as usize, size_of::<Bo>()) }.cast::<Bo>();
        // SAFETY: The second array contains count aligned wrapper pointers.
        let list = unsafe { calloc(count as usize, size_of::<*mut Bo>()) }.cast::<*mut Bo>();
        owner.set(Used { wrappers, list });
        // SAFETY: Publish the pointer and write policy even on partial failure.
        unsafe { (*job.dispatch).bind_used(list, job.writes_addresses, 0) };
        if wrappers.is_null() || list.is_null() {
            // SAFETY: This fixed message has no arguments and the output is live.
            unsafe { snprintf(job.error, job.capacity, c"out of memory".as_ptr()) };
            return false;
        }
        // SAFETY: A nonempty, successfully allocated request has a live source list.
        let descriptors = unsafe { self.used.assume_init() };
        for i in 0..count as usize {
            // SAFETY: The source and both disjoint outputs span count elements.
            unsafe {
                let b = descriptors.add(i);
                let bo = wrappers.add(i);
                bo.write(Client::new((*b).handle, (*b).va, u32::MAX, false, false, false).buffer());
                list.add(i).write(bo);
            }
        }
        // SAFETY: The list is complete before its count becomes visible.
        unsafe { (*job.dispatch).bind_used(list, job.writes_addresses, count) };
        true
    }
}

#[derive(Default)]
pub(super) struct Used {
    wrappers: *mut Bo,
    list: *mut *mut Bo,
}

impl Used {
    /// # Safety
    /// The final submission and all shadow releases have returned. No
    /// native consumer may follow the descriptor's temporary pointers again.
    pub(super) unsafe fn release(self) {
        // SAFETY: Each pointer is null or an independent calloc allocation
        // transferred once to this dispatch, even on allocation failure.
        unsafe {
            free(self.wrappers.cast());
            free(self.list.cast());
        }
    }
}
