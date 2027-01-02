//! Open the GPU diagnostic's offline or hardware backend. Keep the original
//! device and counter reports in submission order around the signal probe.

use super::{Context, calloc, free};
use crate::abi::{Buffer, Device};
use crate::device_ffi::{allocate_buffer, finish, initialize, release_buffer};
use crate::iokit::{self, Client};
use crate::offline_ffi::{self, Offline};
use core::ffi::{c_char, c_void};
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

// SAFETY: stdio.h uses the process-wide line-buffered stdout. The native
// probe accepts a null allocation and catches faults within its own C frame.
unsafe extern "C" {
    fn printf(format: *const c_char, ...) -> i32;
    fn pectin_gpu_probe(bo: *mut Buffer) -> i32;
}

fn identify(client: &Client) {
    // PectinGpuInfo in drivers/gpu/jobs.h. The native probe checks the
    // offsets of every identity, frequency, temperature and counter field.
    let [ver, iprev, qpus, va_width, ..] = client.info.details;
    let hz = client.info.details[9];
    let temperature = client.info.details[12];
    let self_test = client.info.details[14];
    let csd_self_test = client.info.details[16];
    let [_, tfu, cl, _] = client.info.counters;
    // SAFETY: GET_INFO supplies unsigned words and two 64-bit job counts.
    unsafe {
        printf(
            c"device:  hub_ident0=0x%08x ver=%u iprev=%u qpus=%u va_width=%u v3d=%u MHz temp=%u.%u C self_test=%u csd_self_test=%u jobs: cl=%llu tfu=%llu\n".as_ptr(),
            client.info.ident[0], ver, iprev, qpus, va_width, hz / 1_000_000,
            temperature / 1000, (temperature % 1000) / 100, self_test, csd_self_test, cl, tfu,
        );
    }
}

fn counters(client: &mut Client) {
    let [_, before_tfu, before_cl, _] = client.info.counters;
    // The client is about to close. Its original identity and counters are
    // no longer needed after this final synchronous GET_INFO.
    if client.get_info().0 == 0 {
        let [_, after_tfu, after_cl, _] = client.info.counters;
        // SAFETY: The four job counts are 64-bit and live_bos is unsigned.
        unsafe {
            printf(
                c"\nkernel job counters: cl %llu -> %llu, tfu %llu -> %llu; BOs still held: %u\n"
                    .as_ptr(),
                before_cl,
                after_cl,
                before_tfu,
                after_tfu,
                client.live_bos.load(Relaxed),
            );
        }
    }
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
            report_counters: false,
        })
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
            // Mesa initializes VPM size with the other V3D 7.1 identity fields.
            let info = &*device.as_ref().devinfo;
            let draw_index = if device.as_ref().has_draw_index_record {
                c"yes"
            } else {
                c"no"
            };
            printf(
                c"device:  V3D %u.%u rev %u, %d QPUs, VPM %d bytes, draw-index record: %s\n"
                    .as_ptr(),
                u32::from(info.version / 10),
                u32::from(info.version % 10),
                u32::from(info.revision),
                info.qpu_count,
                info.vpm_size.assume_init(),
                draw_index.as_ptr(),
            );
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
            identify(&*client);
            if !initialize(device.as_ptr(), iokit::ffi::IOKIT.table, client.cast()) {
                printf(
                    c"FAIL     device init: not a V3D 7.1 (core_ident0=0x%08x core_ident1=0x%08x)\n".as_ptr(),
                    (*client).info.ident[4], (*client).info.ident[5],
                );
                (*client).close();
                free(storage.as_ptr().cast());
                return None;
            }
        }
        Some(Self {
            device,
            log,
            report_counters: false,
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
        self.report_counters = true;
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
            if self.report_counters {
                counters(client);
            }
            client.close();
            free(storage.cast());
        }
    }
}
