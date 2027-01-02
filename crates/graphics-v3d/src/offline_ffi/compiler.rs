//! Lifetime of the compiler's offline test device. The caller provides native
//! mf_device storage. Keep the large command log on the heap.
use super::{Offline, initialize, mf_offline_ops};
use crate::abi::{Buffer, Device, SubmitCl};
use crate::device_ffi;
use crate::job::render::Job;
use core::ffi::{CStr, c_void};
use core::mem::MaybeUninit;
use core::ptr::NonNull;
use std::boxed::Box;
use std::vec::Vec;

fn backend() -> Box<MaybeUninit<Offline>> {
    let mut state = Box::<Offline>::new_uninit();
    // SAFETY: The command log is exclusively owned and initialized in place.
    unsafe { initialize(state.as_mut_ptr()) };
    state
}

/// The compiler keeps the supplied backend in its process-global device.
/// Each standalone workload initializes that device once, for the lifetime
/// of the process, as with the original static mf_offline.
pub fn offline_backend() -> (*const c_void, *mut c_void) {
    let state = Box::leak(backend());
    (
        (&raw const mf_offline_ops).cast(),
        state.as_mut_ptr().cast(),
    )
}

/// # Safety
/// Supply the process-wide offline backend between synchronous dispatches,
/// with no observer still using the previous compute submission log.
pub unsafe fn clear_compute_submissions(backend: *mut c_void) {
    // SAFETY: Only the count changes, just before the next workload.
    unsafe { (*backend.cast::<Offline>()).csd_count = 0 };
}

/// Read the initialized handle prefix and compute post-sync mask from the
/// last matching submission. Leave unused slots and CL padding untouched.
///
/// # Safety
/// Supply the backend from offline_backend after all writers have returned.
/// Each recorded submission must initialize its count and selected handles.
pub unsafe fn submitted_buffers(backend: *const c_void, compute: bool) -> Option<(Vec<u32>, u64)> {
    // SAFETY: The offline log has process lifetime and no concurrent writer.
    let log = unsafe { &*backend.cast::<Offline>() };
    // SAFETY: Only entries below the published counts are readable. Do not
    // create references to whole, potentially partly initialized records.
    let (handles, count, mask) = unsafe {
        if compute {
            let job = log.csd[log.csd_count.checked_sub(1)? as usize].as_ptr();
            (
                &raw const (*job).bo_handles,
                (*job).bo_handle_count,
                (*job).bo_post_nosync_mask,
            )
        } else {
            let job = log.cl[log.cl_count.checked_sub(1)? as usize].as_ptr();
            (&raw const (*job).bo_handles, (*job).bo_handle_count, 0)
        }
    };
    assert!(count as usize <= crate::abi::MAX_JOB_BOS);
    // SAFETY: The live job supplies exactly this many initialized handles.
    let used = unsafe { core::slice::from_raw_parts(handles.cast(), count as usize) };
    Some((used.to_vec(), mask))
}

/// # Safety
/// Lend a live offline job whose BCL mapping is initialized and idle.
pub unsafe fn draw_packets(job: *const c_void) -> Vec<u8> {
    // SAFETY: The caller holds this recording stationary through the copy.
    let job = unsafe { &*job.cast::<Job>() };
    let end = job.bcl.offset();
    assert!(job.draws_at <= end && end <= job.bcl.size);
    // SAFETY: The offline allocator zeroes the entire BCL on creation.
    let bytes = unsafe { core::slice::from_raw_parts(job.bcl.base, end as usize) };
    bytes[job.draws_at as usize..].to_vec()
}

/// Finish the command lists without submitting them, then copy the indirect
/// list containing the tile sublists.
///
/// # Safety
/// Supply a live offline job with all attachments and command mappings
/// exclusively owned as required by the V3D job finisher.
pub unsafe fn finish_tile_lists(job: *mut c_void) -> Option<Vec<u8>> {
    let mut submission = MaybeUninit::<SubmitCl>::uninit();
    let job = job.cast::<Job>();
    // SAFETY: The output is independent and this is the only job finish.
    if !unsafe { crate::job_ffi::finish::end(job, submission.as_mut_ptr()) } {
        return None;
    }
    // SAFETY: The pass still owns its completed command lists.
    let indirect = unsafe { &(*job).indirect };
    let end = indirect.offset();
    assert!(end <= indirect.size);
    // SAFETY: The offline mapping is initialized, including any packet gaps.
    let bytes = unsafe { core::slice::from_raw_parts(indirect.base, end as usize) };
    Some(bytes.to_vec())
}

pub struct OfflineDevice {
    device: NonNull<Device>,
    backend: Box<MaybeUninit<Offline>>,
}

impl OfflineDevice {
    /// # Safety
    /// Supply exclusive, idle, aligned mf_device storage for the lifetime of
    /// this owner. Complete all passes and retain no native references to the
    /// device, its backend or its buffers after dropping the owner.
    pub unsafe fn open(storage: *mut c_void) -> Option<Self> {
        let device = NonNull::new(storage.cast::<Device>())?;
        let mut backend = backend();
        // SAFETY: The box is exclusive, initialized before dispatch and
        // remains stationary through device teardown.
        unsafe {
            if !device_ffi::initialize(
                device.as_ptr(),
                &mf_offline_ops,
                backend.as_mut_ptr().cast(),
            ) {
                return None;
            }
        }
        Some(Self { device, backend })
    }

    pub fn buffer(&self, bytes: u32, name: &CStr) -> Option<OfflineBuffer<'_>> {
        // SAFETY: The single-threaded fixture owns this live device. Its
        // backend publishes the allocation only after initializing the map.
        let buffer = unsafe {
            device_ffi::allocate_buffer(self.device.as_ptr(), bytes, name.as_ptr(), true)
        };
        Some(OfflineBuffer {
            owner: self,
            buffer: NonNull::new(buffer)?,
        })
    }

    /// # Safety
    /// Finish the render pass first and retain all referenced mappings.
    /// Serialize access to the device and lend a writable FILE or null.
    pub unsafe fn validate_last(&self, log: *mut c_void) -> u32 {
        // SAFETY: Initialization zeroed all log slots. The last published
        // submission and all resident BOs stay idle through validation.
        unsafe {
            let state = self.backend.assume_init_ref();
            let count = state.buffers.bo_count as usize;
            let bos = &state.buffers.bos[..count];
            let last = state.cl_count.checked_sub(1).expect("render submission");
            let submit = state.cl[last as usize].as_ptr();
            crate::decoder::validate_record(
                self.device.as_ptr(),
                submit,
                bos,
                core::ptr::null_mut(),
                log,
            )
        }
    }
}

impl Drop for OfflineDevice {
    fn drop(&mut self) {
        // SAFETY: The last private allocation has been dropped, every pass is
        // retired and the backend is still live until this method returns.
        unsafe { device_ffi::finish(self.device.as_ptr()) }
    }
}

pub struct OfflineBuffer<'a> {
    owner: &'a OfflineDevice,
    buffer: NonNull<Buffer>,
}

impl OfflineBuffer<'_> {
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

impl Drop for OfflineBuffer<'_> {
    fn drop(&mut self) {
        // SAFETY: The fixture ends all passes using this private allocation
        // before dropping its owner. The backend still belongs to the device.
        unsafe { device_ffi::release_buffer(self.owner.device.as_ptr(), self.buffer.as_ptr()) }
    }
}
