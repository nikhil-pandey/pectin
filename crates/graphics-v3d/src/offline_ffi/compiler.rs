//! Lifetime of the compiler's offline test device. The caller provides native
//! mf_device storage. Keep the large command log on the heap.
use super::{Offline, initialize, mf_offline_ops};
use crate::abi::{Buffer, Device};
use crate::device_ffi;
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr::NonNull;
use std::boxed::Box;

pub struct OfflineDevice {
    device: NonNull<Device>,
    _backend: Box<MaybeUninit<Offline>>,
}

impl OfflineDevice {
    /// # Safety
    /// Supply exclusive, idle, aligned mf_device storage for the lifetime of
    /// this owner. Complete all passes and retain no native references to the
    /// device, its backend or its buffers after dropping the owner.
    pub unsafe fn open(storage: *mut c_void) -> Option<Self> {
        let device = NonNull::new(storage.cast::<Device>())?;
        let mut backend = Box::<Offline>::new_uninit();
        // SAFETY: The box is exclusive, initialized before dispatch and
        // remains stationary through device teardown.
        unsafe {
            initialize(backend.as_mut_ptr());
            if !device_ffi::initialize(
                device.as_ptr(),
                &mf_offline_ops,
                backend.as_mut_ptr().cast(),
            ) {
                return None;
            }
        }
        Some(Self {
            device,
            _backend: backend,
        })
    }

    pub fn color_buffer(&self) -> Option<OfflineColor<'_>> {
        // SAFETY: The single-threaded fixture owns this live device. Its
        // backend publishes the allocation only after initializing the map.
        let buffer = unsafe {
            device_ffi::allocate_buffer(self.device.as_ptr(), 64 * 1024, c"color".as_ptr(), true)
        };
        Some(OfflineColor {
            owner: self,
            buffer: NonNull::new(buffer)?,
        })
    }
}

impl Drop for OfflineDevice {
    fn drop(&mut self) {
        // SAFETY: The last color allocation has been dropped, every pass is
        // retired and the backend is still live until this method returns.
        unsafe { device_ffi::finish(self.device.as_ptr()) }
    }
}

pub struct OfflineColor<'a> {
    owner: &'a OfflineDevice,
    buffer: NonNull<Buffer>,
}

impl OfflineColor<'_> {
    pub fn binding(&self) -> (u32, u32) {
        // SAFETY: The offline backend does not mutate the handle or address
        // after publication, and the owner keeps this allocation live.
        unsafe {
            (
                (*self.buffer.as_ptr()).handle,
                (*self.buffer.as_ptr()).offset,
            )
        }
    }
}

impl Drop for OfflineColor<'_> {
    fn drop(&mut self) {
        // SAFETY: The fixture ends all passes using this private allocation
        // before dropping its owner. The backend still belongs to the device.
        unsafe { device_ffi::release_buffer(self.owner.device.as_ptr(), self.buffer.as_ptr()) }
    }
}
