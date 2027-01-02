//! Synchronous IOKit calls, Mach mappings and the shared writer table.
#![allow(
    unsafe_code,
    reason = "IOKitLib.h, pthread.h and time.h require native pointers and process-owned resources"
)]

#[cfg(not(test))]
use super::GpuInfo;
use super::{Client, QUEUE_WORDS, Request, Writes};
use core::ffi::{c_int, c_long, c_void};
use core::ptr::{null, null_mut};

#[cfg(native_shared_jobs)]
pub mod shared;
#[cfg(native_shared_jobs)]
use shared::{
    map as IOConnectMapMemory64, scalar as IOConnectCallScalarMethod,
    submit as IOConnectCallMethod, unmap as IOConnectUnmapMemory64,
};

#[cfg(test)]
mod tests;
#[cfg(test)]
use tests::{call_method as IOConnectCallMethod, call_scalar_method as IOConnectCallScalarMethod};

// drivers/gpu/jobs.h, enum PectinV3DMethod and the optional WAIT_SEQNO argument.
#[cfg(not(test))]
const GPU_INFO: u32 = 0;
const CREATE_BUFFER: u32 = 2;
const RELEASE_BUFFER: u32 = 3;
const SUBMIT_TFU: u32 = 4;
const SUBMIT_CL: u32 = 5;
const SUBMIT_CSD: u32 = 6;
const SYNC_BUFFER: u32 = 7;
const SUBMIT_CL2: u32 = 12;
const SUBMIT_TFU2: u32 = 13;
const WAIT_SEQNO: u32 = 14;
const QUERY_QUEUE: u32 = 15;
const SUBMIT_CSD2: u32 = 22;
const WAIT_RELEASE: u64 = 1;

// SAFETY: IOKit/IOKitLib.h uses 32-bit Mach names, options and kern_return_t,
// and 64-bit Mach VM addresses and sizes. mach/mach_init.h defines
// mach_task_self() as libSystem's current task port. All calls are synchronous.
unsafe extern "C" {
    #[cfg(not(test))]
    static mut mach_task_self_: u32;
    #[cfg(not(test))]
    fn IOObjectRelease(service: u32) -> i32;
    #[cfg(not(test))]
    fn IOServiceClose(conn: u32) -> i32;
    #[cfg(not(any(test, native_shared_jobs)))]
    fn IOConnectCallScalarMethod(
        conn: u32,
        method: u32,
        input: *const u64,
        inputs: u32,
        output: *mut u64,
        outputs: *mut u32,
    ) -> i32;
    #[cfg(not(test))]
    fn IOConnectCallStructMethod(
        conn: u32,
        method: u32,
        input: *const c_void,
        bytes: usize,
        output: *mut c_void,
        capacity: *mut usize,
    ) -> i32;
    #[cfg(not(any(test, native_shared_jobs)))]
    fn IOConnectCallMethod(
        conn: u32,
        method: u32,
        input: *const u64,
        inputs: u32,
        request: *const c_void,
        bytes: usize,
        output: *mut u64,
        outputs: *mut u32,
        reply: *mut c_void,
        capacity: *mut usize,
    ) -> i32;
    #[cfg(not(any(test, native_shared_jobs)))]
    fn IOConnectMapMemory64(
        conn: u32,
        handle: u32,
        task: u32,
        address: *mut u64,
        size: *mut u64,
        options: u32,
    ) -> i32;
    #[cfg(not(any(test, native_shared_jobs)))]
    fn IOConnectUnmapMemory64(conn: u32, handle: u32, task: u32, address: u64) -> i32;
}

impl Client {
    #[cfg(any(native_mfcs_test, native_window_test, feature = "diagnostic"))]
    pub(super) fn open(&mut self, report: impl FnOnce(Option<u32>)) -> bool {
        use core::ffi::c_char;

        // SAFETY: IOKit consumes the matching dictionaries and returns 32-bit Mach ports.
        unsafe extern "C" {
            fn IOServiceMatching(name: *const c_char) -> *mut c_void;
            fn IOServiceNameMatching(name: *const c_char) -> *mut c_void;
            fn IOServiceGetMatchingService(port: u32, matching: *mut c_void) -> u32;
            fn IOServiceOpen(service: u32, task: u32, kind: u32, conn: *mut u32) -> i32;
        }

        let name = c"PectinV3DAccelerator".as_ptr();
        // SAFETY: Each lookup consumes its own matching dictionary. The name
        // is a static C string. Zero is kIOMainPortDefault.
        let mut service = unsafe { IOServiceGetMatchingService(0, IOServiceMatching(name)) };
        if service == 0 {
            // SAFETY: Retry by service name under the same ownership contract.
            service = unsafe { IOServiceGetMatchingService(0, IOServiceNameMatching(name)) };
        }
        if service == 0 {
            report(None);
            return false;
        }
        let mut conn = 0;
        // SAFETY: We hold a service reference, the task is stable and conn is exclusive.
        let status = unsafe { IOServiceOpen(service, mach_task_self_, 0, &mut conn) };
        if status != 0 {
            report(Some(status as u32));
            // SAFETY: No client acquired this reference.
            unsafe { IOObjectRelease(service) };
            return false;
        }
        self.service = service;
        self.conn = conn;
        true
    }

    /// # Safety
    /// Release only the service and connection acquired by this client. End
    /// all pending operations and mapping use before closing an owned port.
    #[cfg(not(test))]
    pub(crate) unsafe fn close(&mut self) {
        if self.conn != 0 && !self.borrowed {
            // SAFETY: The owned connection is idle and has not yet been closed.
            unsafe { IOServiceClose(self.conn) };
        }
        if self.service != 0 {
            // SAFETY: open transferred this service reference on success.
            unsafe { IOObjectRelease(self.service) };
        }
        self.conn = 0;
        self.service = 0;
    }

    #[cfg(not(test))]
    pub(crate) fn get_info(&mut self) -> (u32, usize) {
        let mut size = size_of::<GpuInfo>();
        // SAFETY: GET_INFO takes no input and writes at most the supplied
        // capacity. All bit patterns are valid for the identity and counters.
        let status = unsafe {
            IOConnectCallStructMethod(
                self.conn,
                GPU_INFO,
                null(),
                0,
                (&raw mut self.info).cast(),
                &mut size,
            )
        };
        (status as u32, size)
    }

    fn scalar<const N: usize>(&self, method: u32, input: &[u64]) -> (u32, [u64; N], u32) {
        let mut output = [0; N];
        let mut count = N as u32;
        let (out, nout) = if N == 0 {
            (null_mut(), null_mut())
        } else {
            (output.as_mut_ptr(), &raw mut count)
        };
        let ptr = if input.is_empty() {
            null()
        } else {
            input.as_ptr()
        };
        // SAFETY: These methods take at most three inputs and seven outputs.
        // The caller selects the matching selector. No pointer is retained.
        let status = unsafe {
            IOConnectCallScalarMethod(self.conn, method, ptr, input.len() as u32, out, nout)
        };
        (status as u32, output, count)
    }

    pub(super) fn query_queue(&self) -> (u32, [u64; QUEUE_WORDS], u32) {
        self.scalar(QUERY_QUEUE, &[])
    }

    pub(super) fn wait(&self, seqno: u64) -> (u32, [u64; 5]) {
        let input = [seqno, self.wait_timeout_us.into(), WAIT_RELEASE];
        let n = if self.queued_compute { 3 } else { 2 };
        let (status, state, _) = self.scalar(WAIT_SEQNO, &input[..n]);
        (status, state)
    }

    pub(super) fn wait_for_room(&self, seqno: u64) -> u32 {
        self.scalar::<0>(WAIT_SEQNO, &[seqno, self.wait_timeout_us.into()])
            .0
    }

    pub(super) fn sync_buffer(&self, handle: u32) -> u32 {
        self.scalar::<0>(SYNC_BUFFER, &[handle.into()]).0
    }

    pub(super) fn create_buffer(&self, size: u32) -> (u32, [u64; 3], u32) {
        self.scalar(CREATE_BUFFER, &[size.into()])
    }

    /// # Safety
    /// Transfer this client's last use of an owned handle, with no CPU or GPU
    /// accesses pending. The caller must not use the handle after release.
    pub(super) unsafe fn release_buffer(&self, handle: u64) {
        self.scalar::<0>(RELEASE_BUFFER, &[handle]);
    }

    /// # Safety
    /// Map a freshly allocated buffer on its originating connection. Take
    /// ownership of the returned mapping and unmap after the last GPU use.
    #[cfg(not(test))]
    pub(super) unsafe fn map(&self, handle: u32, bytes: u32) -> Result<*mut c_void, u32> {
        let mut address = 0;
        let mut size = 0;
        // IOUserClient replaces the driver's cache bits with the caller's.
        // kIOMapAnywhere | kIOMapCopybackCache is required for normal ARM
        // stores, including the zero-fill below.
        // SAFETY: The caller owns the fresh handle and both outputs are exclusive.
        let status = unsafe {
            IOConnectMapMemory64(
                self.conn,
                handle,
                mach_task_self_,
                &mut address,
                &mut size,
                0x301,
            )
        };
        if status != 0 || address == 0 || size < u64::from(bytes) {
            return Err(status as u32);
        }
        let map = address as *mut u8;
        // SAFETY: The new mapping is exclusively writable and at least bytes
        // long. No GPU work references the allocation until it is published.
        unsafe { map.write_bytes(0, bytes as usize) };
        Ok(map.cast())
    }

    /// # Safety
    /// Consume one outstanding mapping of this handle on the same connection
    /// in this task. No references to the mapping may remain live.
    #[cfg(not(test))]
    pub(super) unsafe fn unmap(&self, handle: u32, map: *mut c_void) {
        // SAFETY: The caller transfers this task's original live mapping.
        unsafe { IOConnectUnmapMemory64(self.conn, handle, mach_task_self_, map as u64) };
    }

    pub(super) fn submit(&self, request: Request<'_>) -> (u32, u64) {
        fn packet<T>(method: u32, job: &T) -> (u32, *const c_void, usize) {
            (method, (&raw const *job).cast(), size_of::<T>())
        }
        let (method, data, bytes) = match request {
            Request::Cl(job) => packet(SUBMIT_CL, job),
            Request::Tfu(job) => packet(SUBMIT_TFU, job),
            Request::Csd(job) => packet(SUBMIT_CSD, job),
            Request::QueuedCl(job) => packet(SUBMIT_CL2, job),
            Request::QueuedTfu(job) => packet(SUBMIT_TFU2, job),
            Request::QueuedCsd(job) => packet(SUBMIT_CSD2, job),
        };
        let mut output = 0;
        let mut count = 1;
        // SAFETY: The match pairs each selector with its fully initialized,
        // padding-free jobs.h record. IOKit copies it before returning. The
        // single scalar result is either a duration or a queue sequence number.
        let status = unsafe {
            IOConnectCallMethod(
                self.conn,
                method,
                null(),
                0,
                data,
                bytes,
                &mut output,
                &mut count,
                null_mut(),
                null_mut(),
            )
        };
        (status as u32, output)
    }
}

#[repr(C)]
#[derive(Default)]
pub(super) struct Timespec {
    sec: c_long,
    nsec: c_long,
}

// SAFETY: LP64 time.h and pthread.h. mfv3d_iokit_abi.c supplies the native
// clock constant and initializer. Only the mutex address crosses into Rust.
unsafe extern "C" {
    static pectin_v3d_monotonic: c_int;
    fn clock_gettime(clock: c_int, time: *mut Timespec) -> c_int;
    static mut pectin_v3d_writes_lock: c_void;
    fn pthread_mutex_lock(lock: *mut c_void) -> c_int;
    fn pthread_mutex_unlock(lock: *mut c_void) -> c_int;
    safe fn abort() -> !;
}

pub(super) fn monotonic() -> Timespec {
    let mut time = Timespec::default();
    // SAFETY: CLOCK_MONOTONIC writes two longs into the exclusive output.
    unsafe { clock_gettime(pectin_v3d_monotonic, &mut time) };
    time
}

/// Read CLOCK_MONOTONIC in microseconds for compositor timings. Truncate
/// each timestamp before subtraction, as in the original compositor.
#[cfg(not(test))]
pub fn monotonic_us() -> u64 {
    let time = monotonic();
    (time.sec as u64)
        .wrapping_mul(1_000_000)
        .wrapping_add(time.nsec as u64 / 1_000)
}

impl Timespec {
    pub(super) fn elapsed_us(self) -> u64 {
        let end = monotonic();
        // Preserve C's signed truncation of a negative subsecond difference.
        (end.sec.wrapping_sub(self.sec) as u64)
            .wrapping_mul(1_000_000)
            .wrapping_add((end.nsec.wrapping_sub(self.nsec) / 1000) as u64)
    }
}

static mut WRITES: Writes = Writes::EMPTY;

pub(super) fn with_writes<R>(run: impl FnOnce(&mut Writes) -> R) -> R {
    let lock = &raw mut pectin_v3d_writes_lock;
    // SAFETY: This process-lifetime mutex has the native static initializer.
    if unsafe { pthread_mutex_lock(lock) } != 0 {
        abort();
    }
    let writes = &raw mut WRITES;
    // SAFETY: All access is serialized by this mutex. The closure cannot
    // return a borrow and never waits on a kernel job while holding the lock.
    let result = run(unsafe { &mut *writes });
    // SAFETY: This thread acquired the mutex and still owns it.
    if unsafe { pthread_mutex_unlock(lock) } != 0 {
        abort();
    }
    result
}
