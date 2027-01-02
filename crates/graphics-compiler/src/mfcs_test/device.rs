//! The test and compiler devices share one backend but allocate separately.
use super::{Ptr, Run};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::NonNull;
use pectin_graphics_layout::transfer::Buffer as Bo;
use pectin_graphics_v3d::compiler::{
    create_buffer, destroy_buffer, initialize, mfcs, offline_backend,
};

// SAFETY: The fixture lends its static device exactly once. The native
// compiler retains the backend and copies any supplied cache path.
unsafe extern "C" {
    fn pectin_mfcs_device(hardware: c_int) -> Ptr;
    fn mfcs_init_backend(ops: *const c_void, backend: Ptr) -> c_int;
    fn mfcs_set_shader_cache_dir(directory: *const c_char) -> c_int;
}

impl Run {
    pub(super) fn open(hardware: bool, cache: Option<&CStr>) -> Option<Self> {
        let (ops, backend) = if hardware {
            // SAFETY: The command opens the user client once, before
            // starting any workers or changing the process environment.
            let Some(client) = (unsafe { mfcs::hardware_backend() }) else {
                println!("FAIL: cannot open the V3D user client");
                return None;
            };
            client
        } else {
            offline_backend()
        };
        // SAFETY: Native storage is idle. Both users keep their matching
        // table and the same process-lifetime backend through termination.
        let device = unsafe { pectin_mfcs_device(hardware.into()) };
        // SAFETY: Initialize the test device before the compiler device.
        if !unsafe { initialize(device, ops, backend) && mfcs_init_backend(ops, backend) != 0 } {
            println!("FAIL: device init");
            return None;
        }
        if let Some(dir) = cache
            // SAFETY: The argument remains terminated and live for the call.
            && unsafe { mfcs_set_shader_cache_dir(dir.as_ptr()) } == 0
        {
            println!(
                "FAIL: cannot use shader cache directory {}",
                dir.to_string_lossy()
            );
            return None;
        }
        Some(Self {
            device,
            backend,
            hardware,
            passed: 0,
            failed: 0,
        })
    }

    pub(super) fn buffer(&self, size: u32, name: &CStr) -> Option<Buffer> {
        // SAFETY: The process owns this initialized device. Ask for a
        // CPU mapping and retain the allocation until its last command.
        let bo = unsafe { create_buffer(self.device, size, name, true) };
        Some(Buffer {
            device: self.device,
            bo: NonNull::new(bo.cast())?,
            size,
        })
    }
}

pub(super) struct Buffer {
    device: Ptr,
    bo: NonNull<Bo>,
    size: u32,
}

impl Buffer {
    pub(super) fn address(&self) -> (u32, u32) {
        // SAFETY: Allocation initialized both immutable identity fields.
        unsafe { ((*self.bo.as_ptr()).handle, (*self.bo.as_ptr()).offset) }
    }

    fn mapping(&self) -> *mut u8 {
        // SAFETY: All fixture BOs explicitly request a mapping.
        unsafe { (*self.bo.as_ptr()).map.cast() }
    }

    pub(super) fn fill(&mut self, byte: u8) {
        self.fill_prefix(self.size as usize, byte);
    }

    pub(super) fn fill_prefix(&mut self, size: usize, byte: u8) {
        assert!(size <= self.size as usize);
        // SAFETY: The exclusive mapped allocation covers the requested size.
        unsafe { self.mapping().write_bytes(byte, size) };
    }

    // Some workloads deliberately keep their mapped BOs until exit,
    // including all 2D mip textures. Preserve that residency across cases.
    pub(super) fn retain(self) {
        core::mem::forget(self);
    }

    pub(super) fn capacity(&self) -> u32 {
        // SAFETY: The backend publishes the actual page-rounded allocation
        // size in the immutable identity record at creation.
        unsafe { (*self.bo.as_ptr()).size }
    }

    pub(super) fn write_at(&mut self, offset: usize, bytes: &[u8]) {
        let capacity = self.capacity() as usize;
        assert!(offset <= capacity && bytes.len() <= capacity - offset);
        // SAFETY: The initialized source and this checked destination
        // range are disjoint. The GPU has no outstanding writes.
        unsafe {
            self.mapping()
                .add(offset)
                .copy_from_nonoverlapping(bytes.as_ptr(), bytes.len())
        };
    }

    pub(super) fn write(&mut self, bytes: &[u8]) {
        assert_eq!(bytes.len(), self.size as usize);
        self.write_at(0, bytes);
    }

    /// # Safety
    /// Initialize the complete requested range and finish all GPU writes.
    /// Do not submit another write until the byte borrow ends.
    pub(super) unsafe fn bytes(&self) -> &[u8] {
        // SAFETY: The caller initialized the entire idle mapping.
        unsafe { self.prefix(self.size as usize) }
    }

    /// # Safety
    /// Initialize the requested prefix before reading and exclude GPU
    /// writes until the byte borrow ends.
    pub(super) unsafe fn prefix(&self, size: usize) -> &[u8] {
        // SAFETY: The caller initialized this prefix and excluded writes.
        unsafe { self.range(0, size) }
    }

    /// # Safety
    /// Initialize this range before reading and exclude GPU writes until
    /// the byte borrow ends. Bytes before and after it may be padding.
    pub(super) unsafe fn range(&self, offset: usize, size: usize) -> &[u8] {
        let len = self.size as usize;
        assert!(offset <= len && size <= len - offset);
        // SAFETY: The checked range lies inside the idle mapping.
        unsafe { core::slice::from_raw_parts(self.mapping().add(offset), size) }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: The fixture completes each pass synchronously before its
        // last BO owner drops. The originating device has process lifetime.
        unsafe { destroy_buffer(self.device, self.bo.as_ptr().cast()) }
    }
}
