//! Access to the compositor's native device, command list and job storage.
//! The compositor holds its queue lock and owns the underlying C records.
//! Keep raw pointers at that boundary and interpret them only in this crate.
#![allow(
    unsafe_code,
    reason = "The native compositor owns these opaque records"
)]

use crate::abi::{Device, SubmitCl};
use crate::iokit::Client;
use crate::job::render::Job;
use crate::{device_ffi, job_ffi};
use core::ffi::c_void;

pub use crate::device_ffi::{now_ns, record_latency, record_mfws, record_sync, tracing};
pub use crate::iokit::ffi::note_write;

/// # Safety
/// Lend exclusive mf_device storage and a matching immutable mf_backend_ops
/// and backend through teardown. Callbacks may not reenter initialization.
pub unsafe fn initialize(dev: *mut c_void, ops: *const c_void, backend: *mut c_void) -> bool {
    // SAFETY: The caller supplies the native records and their lifetimes.
    unsafe { device_ffi::initialize(dev.cast(), ops.cast(), backend) }
}

/// # Safety
/// Lend an initialized mf_iokit for the duration of the wait. Retain every
/// submitted BO until its last GPU use ends, even on a timeout.
pub unsafe fn wait_seqno(client: *mut c_void, seqno: u64) -> bool {
    // SAFETY: The client remains live throughout the synchronous wait.
    unsafe { &*client.cast::<Client>() }
        .wait_seqno(seqno)
        .is_ok()
}

/// # Safety
/// Supply the handle and size of a BO retained by this live mf_iokit.
/// Complete prior CPU or GPU writes before synchronizing for its next reader.
pub unsafe fn cache_sync(client: *mut c_void, handle: u32, size: u32) -> bool {
    // SAFETY: The caller retains the client and BO through the sync.
    unsafe { &*client.cast::<Client>() }.cache_sync(handle, size)
}

/// # Safety
/// Lend a live, initialized mf_job without mutation during the query.
pub unsafe fn has_room(job: *const c_void, bcl: u32, indirect: u32) -> bool {
    // SAFETY: Only the job's control-list state is inspected.
    unsafe { &*job.cast::<Job>() }.has_room(bcl, indirect)
}

/// # Safety
/// Lend an immutable, initialized mf_job. Supply a readable mf_rect
/// if that job has usable tile coverage.
pub unsafe fn job_touches(job: *const c_void, rect: *const c_void) -> bool {
    // SAFETY: The caller retains the job and any required rectangle.
    unsafe { job_ffi::render::touches(&*job.cast(), rect.cast()) }
}

/// # Safety
/// Lend a stationary, initialized mf_job, its writable command lists and a
/// disjoint mf_submit_cl output exclusively. Retain every referenced BO
/// through completion and keep the upload fields exclusive while encoding.
pub unsafe fn end_job(job: *mut c_void, submit: *mut c_void) -> bool {
    // SAFETY: The caller supplies all retained inputs and the exclusive output.
    unsafe { job_ffi::finish::end(job.cast(), submit.cast()) }
}

/// # Safety
/// Return an exclusive mf_job after its final GPU use. Pooled storage
/// belongs to the pool owner and must survive pending submissions.
pub unsafe fn destroy_job(job: *mut c_void) {
    // SAFETY: Only non-pooled storage owned by the job is released here.
    unsafe { job_ffi::render::destroy(&mut *job.cast()) }
}

/// # Safety
/// Supply a live mf_device with a synchronous CL backend and a complete
/// mf_submit_cl. Retain the referenced BOs without conflicting CPU or GPU
/// access until submission and cache maintenance finish.
pub unsafe fn submit_cl(dev: *mut c_void, submit: *const c_void) -> bool {
    let dev = dev.cast::<Device>();
    // SAFETY: Read only the immutable backend fields. The caller supplies
    // a complete submission and the backend retains no descriptor pointer.
    unsafe {
        let ops = &*(*dev).ops;
        let backend = (*dev).backend;
        match ops.builtin() {
            Some(builtin) => (builtin.submit_cl)(backend, submit.cast()),
            None => ops
                .submit_cl
                .is_some_and(|callback| callback(backend, submit.cast())),
        }
    }
}

/// # Safety
/// Lend a live mf_iokit, an initialized mf_submit_cl and a separate output.
/// Retain all BOs without conflicting CPU or GPU access through retirement
/// and any post-sync indicated by the output.
pub unsafe fn submit_cl_async(client: *mut c_void, submit: *const c_void, post: &mut bool) -> u64 {
    // SAFETY: The queue copies the command descriptor while it is borrowed.
    let (client, submit) = unsafe { (&*client.cast::<Client>(), &*submit.cast::<SubmitCl>()) };
    client.submit_cl_async(submit, post)
}
