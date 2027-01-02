//! The compositor failure executable uses the offline device and replaces
//! just its Rust command-list operation. The renderer submits synchronously.
use super::{OFFLINE, Offline, initialize};
use crate::abi::{Builtin, SubmitCl};
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

// Keep the 2 MiB submission log and all its BO addresses fixed for process life.
static mut GPU: MaybeUninit<Offline> = MaybeUninit::uninit();
static FAULTY: AtomicBool = AtomicBool::new(false);

pub(crate) const BACKEND: Builtin = Builtin {
    submit_cl: submit,
    ..OFFLINE
};

fn gpu() -> *mut Offline {
    (&raw mut GPU).cast()
}

/// # Safety
/// Initialize once, before publishing the table and device to the renderer.
pub unsafe fn start() -> (*const c_void, *mut c_void) {
    // SAFETY: The process has not exposed this stationary device yet.
    unsafe { initialize(gpu()) };
    (core::ptr::from_ref(OFFLINE.table).cast(), gpu().cast())
}

/// # Safety
/// Call between pictures with no concurrent queue submission.
pub unsafe fn reset(faulty: bool) {
    FAULTY.store(faulty, Relaxed);
    // SAFETY: This picture has exclusive use of the idle submission log.
    unsafe { (*gpu()).cl_count = 0 };
}

/// # Safety
/// Call after the synchronous renderer has flushed the picture.
pub unsafe fn submitted() -> u32 {
    // SAFETY: No queue submission can overlap this query.
    unsafe { (*gpu()).cl_count }
}

/// # Safety
/// The built-in dispatch supplies an exclusive queue and a live submission.
unsafe fn submit(ctx: *mut c_void, job: *const SubmitCl) -> bool {
    if ctx == gpu().cast() {
        // SAFETY: The renderer holds the queue exclusively for this callback.
        unsafe { (*gpu()).cl_count = 0 };
        if FAULTY.load(Relaxed) {
            return false;
        }
    }
    // SAFETY: Forward the same synchronous submission to the actual offline log.
    unsafe { (OFFLINE.submit_cl)(ctx, job) }
}

/// # Safety
/// Supply the initialized offline device. Keep the BO alive through the
/// process's last draw, just like the renderer's own stream buffers.
pub unsafe fn target(device: *mut c_void, bytes: u32) -> Option<(u32, u32)> {
    // SAFETY: The caller owns the device and the mapped target it creates.
    let bo = unsafe {
        crate::device_ffi::allocate_buffer(device.cast(), bytes, c"target".as_ptr(), true)
    };
    if bo.is_null() {
        return None;
    }
    // SAFETY: Allocation initializes both identity words on success.
    Some(unsafe { ((*bo).handle, (*bo).offset) })
}
