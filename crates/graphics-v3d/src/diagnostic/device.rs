//! The standalone launcher borrows the native records for reporting and
//! fault recovery. All device and buffer operations stay in this backend.

use super::{Context, calloc, free};
use crate::abi::{Buffer, Device};
use crate::device_ffi::{allocate_buffer, finish, initialize, release_buffer};
use crate::iokit::{self, Client};
use crate::offline_ffi::{self, Offline};
use core::ffi::c_void;
use core::ptr::NonNull;
use core::sync::atomic::Ordering::Relaxed;

// Keep the device first. Its pointer owns this allocation, including the
// nearly 2 MiB offline logs that must never be materialized on the stack.
#[repr(C)]
struct Storage {
    device: Device,
    client: Client,
    offline: Offline,
}

// SAFETY: gpu_test_abi.c reads the mfv3d.h and mfv3d_iokit.h records only
// during these calls. The signal probe accepts a null allocation and catches
// faults entirely within its C frame, without jumping over a Rust frame.
unsafe extern "C" {
    fn pectin_gpu_identify(client: &Client, failed: bool);
    fn pectin_gpu_describe(device: &Device);
    fn pectin_gpu_probe(bo: *mut Buffer) -> i32;
    fn pectin_gpu_counters(client: &Client);
}

impl Context {
    /// Initialize the offline shader compiler without the GPU tool's
    /// signal probe, diagnostic output or preliminary buffer allocation.
    ///
    /// # Safety
    /// Use exclusively on the host's main thread with stable environment.
    pub unsafe fn offline() -> Option<Self> {
        // SAFETY: The zeroed storage provides disjoint stationary slots
        // for the device and backend. Its client never opens a connection.
        let storage = NonNull::new(unsafe { calloc(1, size_of::<Storage>()) }.cast::<Storage>())?;
        let device = storage.cast::<Device>();
        // SAFETY: Both slots live until finish, or are released together
        // if device initialization fails.
        unsafe {
            let state = &raw mut (*storage.as_ptr()).offline;
            offline_ffi::initialize(state);
            if !initialize(device.as_ptr(), offline_ffi::OFFLINE.table, state.cast()) {
                free(storage.as_ptr().cast());
                return None;
            }
        }
        Some(Self {
            device,
            log: core::ptr::null_mut(),
            report_counters: None,
        })
    }

    /// # Safety
    /// Lend a writable FILE, or null, until the next change or teardown.
    pub unsafe fn set_log(&mut self, log: *mut c_void) {
        self.log = log;
    }

    /// # Safety
    /// Open once on the diagnostic's main thread, with exclusive use of the
    /// signal handlers during the probe. Lend stdout through teardown and
    /// keep the process environment stable. The live driver must initialize
    /// mappings and synchronize CPU and GPU accesses at synchronous submit.
    pub unsafe fn open(offline: bool, log: *mut c_void) -> Option<Self> {
        let context = if offline {
            // SAFETY: The launcher supplies a stable environment and keeps
            // its diagnostic stream open until the device is released.
            let mut context = unsafe { Self::offline()? };
            context.log = log;
            context
        } else {
            // SAFETY: The fresh client owns its connection through teardown.
            unsafe { Self::connected(log)? }
        };
        let device = context.device;
        // SAFETY: The new device is idle. The probe borrows only this private
        // allocation and returns after restoring the process signal handlers.
        let result = unsafe {
            pectin_gpu_describe(device.as_ref());
            let bo = allocate_buffer(device.as_ptr(), 8192, c"probe".as_ptr(), true);
            let result = pectin_gpu_probe(bo);
            // As in the native launcher, leave a faulting mapping alone.
            if result >= 0 {
                release_buffer(device.as_ptr(), bo);
            }
            result
        };
        (result > 0).then_some(context)
    }

    /// # Safety
    /// Follow open's main-thread, stream and IOKit contract.
    unsafe fn connected(log: *mut c_void) -> Option<Self> {
        // SAFETY: Device and client are disjoint, zeroed and stationary.
        let storage = NonNull::new(unsafe { calloc(1, size_of::<Storage>()) }.cast::<Storage>())?;
        let device = storage.cast::<Device>();
        // SAFETY: The fresh client borrows an immutable IOKit table.
        // Failed initialization releases the connection and storage here.
        unsafe {
            let client = &raw mut (*storage.as_ptr()).client;
            if !iokit::ffi::open(client, log) {
                free(storage.as_ptr().cast());
                return None;
            }
            pectin_gpu_identify(&*client, false);
            if !initialize(device.as_ptr(), iokit::ffi::IOKIT.table, client.cast()) {
                pectin_gpu_identify(&*client, true);
                (*client).close();
                free(storage.as_ptr().cast());
                return None;
            }
        }
        Some(Self {
            device,
            log,
            report_counters: None,
        })
    }

    fn client(&self) -> &Client {
        // SAFETY: The device is the first field of our live Storage. Only
        // atomic counters change while the client is shared.
        unsafe { &(*self.device.cast::<Storage>().as_ptr()).client }
    }

    pub fn kernel_us(&self) -> u64 {
        self.client().last_job_us.load(Relaxed)
    }

    pub fn last_error(&self) -> u32 {
        self.client().last_kr.load(Relaxed)
    }

    pub fn report_counters_on_close(&mut self) {
        self.report_counters = Some(pectin_gpu_counters);
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        let storage = self.device.cast::<Storage>().as_ptr();
        // SAFETY: All dependent jobs and mappings have been retired before
        // their borrowed context. Release scratch BOs before reading counters
        // and close the idle connection before returning its backing storage.
        unsafe {
            finish(self.device.as_ptr());
            let client = &mut (*storage).client;
            if let Some(report) = self.report_counters {
                report(client);
            }
            client.close();
            free(storage.cast());
        }
    }
}
