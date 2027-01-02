//! Device selection and depth-bounds packet checks for the standalone
//! compute and render workload in graphics-compiler/src/mfcs_test.rs.
use super::{Offline, dispatch_cl};
use crate::abi::{Device, SubmitCl};
use crate::decoder;
pub use crate::device_ffi::shadow_frame;
use crate::iokit::{Client, ffi};
use core::ffi::c_void;
use std::boxed::Box;
use std::sync::Mutex;

/// Opaque, process-lifetime storage for the capture device. The workload
/// initializes it once with the same backend as the compiler.
pub fn device_storage() -> *mut c_void {
    static mut DEVICE: core::mem::MaybeUninit<Device> = core::mem::MaybeUninit::uninit();
    (&raw mut DEVICE).cast()
}

/// IEEE binary16 inputs for QuartzCore tile functions.
pub fn half(value: f32) -> u16 {
    crate::job::target::half(value)
}

/// # Safety
/// Open the process-wide user client once with a stable environment.
pub unsafe fn hardware_backend() -> Option<(*const c_void, *mut c_void)> {
    // SAFETY: Darwin and the build host expose stdout as a FILE pointer.
    unsafe extern "C" {
        #[cfg_attr(target_vendor = "apple", link_name = "__stdoutp")]
        static stdout: *mut c_void;
    }
    let mut client = Box::<Client>::new_uninit();
    // SAFETY: The probe has exclusive client storage and a live stream.
    if !unsafe { ffi::open(client.as_mut_ptr(), stdout) } {
        return None;
    }
    // The compiler and test device retain the same backend until exit.
    Some((
        core::ptr::from_ref(ffi::IOKIT.table).cast(),
        Box::into_raw(client).cast(),
    ))
}

/// # Safety
/// Supply the process-wide offline backend after all submissions finish.
pub unsafe fn compute_count(backend: *const c_void) -> u32 {
    // SAFETY: No more submissions update the log.
    unsafe { (*backend.cast::<Offline>()).csd_count }
}

#[derive(Default)]
pub struct DepthBounds {
    pub errors: u32,
    pub draws: u32,
    pub bounded: u32,
    pub min: f32,
    pub max: f32,
}

struct Capture {
    device: *mut Device,
    stats: DepthBounds,
}

// SAFETY: The device has process lifetime. The compiler serializes its
// command submissions and the mutex protects the per-case statistics.
unsafe impl Send for Capture {}

static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);

/// # Safety
/// Retain the initialized test device and matching offline backend until
/// end returns. Begin between submissions and record just one pass.
pub unsafe fn begin(device: *mut c_void) {
    let mut active = CAPTURE.lock().unwrap();
    assert!(active.is_none());
    *active = Some(Capture {
        device: device.cast(),
        stats: DepthBounds::default(),
    });
}

pub fn end() -> DepthBounds {
    CAPTURE
        .lock()
        .unwrap()
        .take()
        .expect("active depth-bounds pass")
        .stats
}

/// # Safety
/// The compiler holds the submission lock. Keep all mappings in the
/// published buffer table live and stable through validation and recording.
pub(super) unsafe fn submit(ctx: *mut c_void, job: *const SubmitCl) -> bool {
    if let Some(capture) = CAPTURE.lock().unwrap().as_mut() {
        // SAFETY: Validate the original list before the backend records
        // it, while all buffers and command allocations are still live.
        let (errors, stats) = unsafe {
            let buffers = &(*ctx.cast::<Offline>()).buffers;
            let bos = &buffers.bos[..buffers.bo_count as usize];
            decoder::validate(capture.device, job, bos, core::ptr::null_mut())
        };
        let total = &mut capture.stats;
        total.errors += errors;
        total.draws += stats.draws;
        total.bounded += stats.depth_bounds_draws;
        if stats.depth_bounds_draws != 0 {
            total.min = stats.depth_bounds_min;
            total.max = stats.depth_bounds_max;
        }
    }
    // SAFETY: The same device and list remain borrowed for the original
    // synchronous offline submission, even when the decoder found errors.
    unsafe { dispatch_cl(ctx, job) }
}
