//! The native mf_iokit API and mf_backend_ops callbacks.
#![allow(
    unsafe_code,
    reason = "mfv3d_iokit.h lends caller-owned storage, native logs and GPU resources"
)]

use super::{Client, GpuInfo, QUEUE_PAIRED, sys};
use crate::abi::{BackendOps, Buffer, Builtin, SubmitCl, SubmitCsd, SubmitTfu};
use core::ffi::{c_char, c_int, c_void};
use core::mem::offset_of;
use core::ptr::null_mut;
use core::sync::atomic::Ordering::Relaxed;

// SAFETY: stdio.h and stdlib.h. FILE is opaque and only passed back to libc.
unsafe extern "C" {
    fn fprintf(log: *mut c_void, format: *const c_char, ...) -> c_int;
    fn getenv(name: *const c_char) -> *const c_char;
}

/// # Safety
/// Supply an exclusive, newly opened or attached client, and null or a live
/// writable FILE. Do not modify the process environment during the probe.
unsafe fn probe(client: &mut Client, log: *mut c_void) -> bool {
    let (status, size) = client.get_info();
    if status != 0 || size < offset_of!(GpuInfo, details) {
        if !log.is_null() {
            // SAFETY: The live FILE receives the unsigned status and size_t byte count.
            unsafe {
                fprintf(
                    log,
                    c"iokit: GET_INFO failed: 0x%x (size %zu)\n".as_ptr(),
                    status,
                    size,
                )
            };
        }
        // SAFETY: No caller has acquired this new connection or allocated a BO yet.
        unsafe { client.close() };
        return false;
    }
    // SAFETY: getenv returns null or a NUL-terminated value, read while the
    // environment remains stable. The first byte alone selects synchronous v1.
    let force_v1 = unsafe {
        let value = getenv(c"MFV3D_UAPI".as_ptr());
        !value.is_null() && *value == b'1' as c_char
    };
    if !force_v1 {
        let (status, _, words) = client.query_queue();
        client.has_v2 = status == 0;
        client.queued_compute = client.has_v2 && words > QUEUE_PAIRED;
    }
    client.wait_timeout_us = 2_000_000;
    if !log.is_null() {
        let version = if client.has_v2 {
            c"v2 (async queue, seqnos, kernel cache sync)"
        } else {
            c"v1 (synchronous)"
        };
        // SAFETY: The caller lends a writable FILE and %s receives a static C string.
        unsafe { fprintf(log, c"iokit: kernel uAPI %s\n".as_ptr(), version.as_ptr()) };
    }
    true
}

/// # Safety
/// Lend aligned, exclusive storage for one client, possibly uninitialized.
/// Finish previous uses before reinitialization. Supply null or a writable
/// FILE and keep the environment stable during the call.
// SAFETY: Unique constructor declared by mfv3d_iokit.h.
#[cfg(any(not(feature = "hosted"), feature = "compiler-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_iokit_open(slot: *mut Client, log: *mut c_void) -> bool {
    // SAFETY: The caller supplies idle client storage and a borrowed log.
    unsafe { open(slot, log) }
}

/// # Safety
/// As for mf_iokit_open, lend an exclusive unused client and null or a live
/// writable FILE. Keep the environment stable during the probe.
#[cfg(any(
    not(feature = "hosted"),
    feature = "compiler-test",
    feature = "diagnostic"
))]
pub(crate) unsafe fn open(slot: *mut Client, log: *mut c_void) -> bool {
    // SAFETY: All client fields, including the atomic integers, accept zero.
    let client = unsafe {
        slot.write_bytes(0, 1);
        &mut *slot
    };
    let opened = client.open(|error| {
        if !log.is_null() {
            // SAFETY: The supplied FILE is live and %x receives a u32.
            unsafe {
                match error {
                    None => fprintf(
                        log,
                        c"iokit: PectinV3DAccelerator service unavailable\n".as_ptr(),
                    ),
                    Some(status) => {
                        fprintf(log, c"iokit: IOServiceOpen failed: 0x%x\n".as_ptr(), status)
                    }
                }
            };
        }
    });
    if !opened {
        return false;
    }
    // SAFETY: The caller lends the log and the client owns this newly opened port.
    unsafe { probe(client, log) }
}

/// # Safety
/// Supply exclusive client storage, a connection borrowed until close and
/// null or a writable FILE. Keep the environment stable during the probe.
#[cfg(not(test))]
pub(crate) unsafe fn attach(slot: *mut Client, conn: u32, log: *mut c_void) -> bool {
    // SAFETY: Zero is valid for all fields. Mark the port borrowed before
    // probing so a failed GET_INFO cannot close another user's connection.
    unsafe {
        slot.write_bytes(0, 1);
        (*slot).conn = conn;
        (*slot).borrowed = true;
        probe(&mut *slot, log)
    }
}

/// # Safety
/// Supply the exclusive client after all pending operations and mapping use end.
// SAFETY: Unique destructor for mfv3d_iokit.h.
#[cfg(any(not(feature = "hosted"), feature = "compiler-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_iokit_close(client: &mut Client) {
    // SAFETY: The caller returns the idle client and its owned references.
    unsafe { client.close() }
}

/// # Safety
/// Supply a live client and a disjoint writable mf_bo. Keep the resulting
/// handle and mapping live until the last GPU use and return them to bo_free.
/// The optional name is never dereferenced.
unsafe extern "C" fn bo_alloc_ex(
    ctx: *mut c_void,
    size: u32,
    _name: *const c_char,
    need_map: bool,
    out: *mut Buffer,
) -> bool {
    // SAFETY: The caller lends the locked backend and a writable BO.
    unsafe { allocate(ctx, size, need_map, out) }
}

/// # Safety
/// Lend the serialized backend and stable, exclusive output as for bo_alloc_ex.
unsafe fn allocate(ctx: *mut c_void, size: u32, need_map: bool, out: *mut Buffer) -> bool {
    // SAFETY: The backend pointer is a live, initialized mf_iokit.
    let client = unsafe { &*ctx.cast::<Client>() };
    let (status, [handle, offset, _], count) = client.create_buffer(size);
    if status != 0 || count < 3 || handle == 0 || offset > u64::from(u32::MAX) {
        client.last_kr.store(status, Relaxed);
        return false;
    }
    // SAFETY: Only initialize the fields assigned by the callback. The BO
    // may contain uninitialized fields. Encoders use the unrounded size.
    unsafe {
        (*out).handle = handle as u32;
        (*out).offset = offset as u32;
        (*out).size = size;
    }
    let map = if need_map {
        // SAFETY: The new BO is exclusively owned and has no CPU or GPU users.
        match unsafe { client.map(handle as u32, size) } {
            Ok(map) => map,
            Err(status) => {
                client.last_kr.store(status, Relaxed);
                // SAFETY: No mapping was published and no job references this handle.
                unsafe { client.release_buffer(handle) };
                return false;
            }
        }
    } else {
        // GPU-only buffers are zeroed and cleaned by the allocator.
        null_mut()
    };
    // SAFETY: The caller takes ownership of the mapping and the handle.
    unsafe {
        (*out).map = map;
        (*out).no_sync = !need_map;
    }
    client.live_bos.fetch_add(1, Relaxed);
    true
}

/// # Safety
/// Same allocation and lifetime contract as bo_alloc_ex.
unsafe extern "C" fn bo_alloc(
    ctx: *mut c_void,
    size: u32,
    _name: *const c_char,
    out: *mut Buffer,
) -> bool {
    // SAFETY: The legacy allocation callback always requests a mapping.
    unsafe { allocate(ctx, size, true, out) }
}

/// # Safety
/// Return an exclusive BO to its originating client after all CPU and GPU
/// access ends. Its map must be null or the mapping returned at allocation.
unsafe extern "C" fn bo_free(ctx: *mut c_void, bo: *mut Buffer) {
    // SAFETY: The caller returns the retired BO to its original backend.
    unsafe { release(ctx, bo) }
}

/// # Safety
/// Lend the serialized backend and return the exclusive BO after all uses.
unsafe fn release(ctx: *mut c_void, bo: *mut Buffer) {
    // SAFETY: The caller lends the live client and transfers the BO's
    // resources. Unmap before releasing the handle and leave the wrapper to C.
    unsafe {
        let client = &*ctx.cast::<Client>();
        let handle = (*bo).handle;
        if !(*bo).map.is_null() {
            client.unmap(handle, (*bo).map);
        }
        client.release_buffer(handle.into());
        (*bo).map = null_mut();
        client.live_bos.fetch_sub(1, Relaxed);
    }
}

/// # Safety
/// Lend a live client and readable handle and size fields. Complete prior
/// CPU or GPU writes before synchronizing for the next reader.
unsafe extern "C" fn bo_sync(ctx: *mut c_void, bo: *const Buffer) -> bool {
    // SAFETY: The backend is this BO's mf_iokit context.
    unsafe { sync(ctx, bo) }
}

/// # Safety
/// Supply a live IOKit client and the immutable BO handle and size.
unsafe fn sync(ctx: *mut c_void, bo: *const Buffer) -> bool {
    // SAFETY: The backend owns the handle until synchronization finishes.
    unsafe { (&*ctx.cast::<Client>()).cache_sync((*bo).handle, (*bo).size) }
}

// SAFETY: The process-wide writer tracker takes two scalar arguments only.
#[cfg(any(test, feature = "compiler-test"))]
#[unsafe(no_mangle)]
extern "C" fn mf_iokit_note_write(handle: u32, seqno: u64) {
    note_write(handle, seqno);
}

pub fn note_write(handle: u32, seqno: u64) {
    sys::with_writes(|writes| writes.note(handle, seqno));
}

// SAFETY: Private observation for tests/graphics/test_queue.c's g_writes.count
// assertion. The locked snapshot exposes no writer table or client memory.
#[cfg(test)]
#[unsafe(no_mangle)]
extern "C" fn pectin_v3d_writer_count() -> usize {
    sys::with_writes(|writes| writes.count)
}

/// # Safety
/// Lend a live client until the wait returns. Keep each submitted buffer
/// alive until its last access ends, including if this call times out.
// SAFETY: Unique mfv3d_iokit.h wait for a queued job.
#[cfg(any(test, feature = "compiler-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_iokit_wait_seqno(client: &Client, seqno: u64) -> bool {
    client.wait_seqno(seqno).is_ok()
}

/// # Safety
/// As for mf_iokit_wait_seqno. If supplied, fault points to an exclusive
/// writable u32 separate from the client and all other active waits.
// SAFETY: Private compositor entry point declared by mfws_wait_job in mfws.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_v3d_wait_job(client: &Client, seqno: u64, fault: *mut u32) -> bool {
    let result = client.wait_seqno(seqno);
    if !fault.is_null() {
        // SAFETY: The caller lends an exclusive output. Success reports PECTIN_FAULT_NONE.
        unsafe { fault.write(result.as_ref().err().map_or(0, |error| error.fault)) };
    }
    result.is_ok()
}

/// # Safety
/// Lend a live client and keep the handle live while waiting for its writer.
// SAFETY: Unique mfv3d_iokit.h wait for a queued writer.
#[cfg(any(test, feature = "compiler-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_iokit_wait_writer(client: &Client, handle: u32) -> bool {
    client.wait_writer(handle)
}

/// # Safety
/// Lend a live client and initialized job, plus null or an exclusive bool
/// output. Keep its buffers pinned and prevent conflicting CPU access until
/// the queue retires the job and any required post-sync finishes.
// SAFETY: Unique queued CL submission declared by mfv3d_iokit.h.
#[cfg(any(test, feature = "compiler-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_iokit_submit_cl_async(
    client: &Client,
    job: &SubmitCl,
    out_post: *mut bool,
) -> u64 {
    let mut post = false;
    let seqno = client.submit_cl_async(job, &mut post);
    if !out_post.is_null() {
        // SAFETY: The exclusive bool slot need not be initialized on entry.
        unsafe { out_post.write(post) };
    }
    seqno
}

/// # Safety
/// Lend the submitting client and original job. Keep all resources live
/// through completion and cache maintenance, even if an earlier wait failed.
// SAFETY: Unique completion operation declared by mfv3d_iokit.h.
#[cfg(any(test, feature = "compiler-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_iokit_finish_cl(
    client: &Client,
    job: &SubmitCl,
    seqno: u64,
    post: bool,
) -> bool {
    client.finish_cl(job, seqno, post)
}

/// # Safety
/// Lend a live client and initialized transfer. Keep all source and destination
/// buffers live and free of conflicting CPU access until completion.
// SAFETY: Unique queued TFU submission declared by mfv3d_iokit.h.
#[cfg(any(test, feature = "compiler-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_iokit_submit_tfu_async(client: &Client, job: &SubmitTfu) -> u64 {
    client.submit_tfu_async(job)
}

macro_rules! submit {
    ($name:ident, $submit:ident, $job:ty) => {
        /// # Safety
        /// Supply a live client and initialized job. Ensure the referenced
        /// buffers stay live without conflicting CPU access through retirement.
        unsafe extern "C" fn $name(ctx: *mut c_void, job: *const $job) -> bool {
            // SAFETY: Forward the caller's live client and retained job.
            unsafe { (IOKIT.$name)(ctx, job) }
        }

        unsafe fn $submit(ctx: *mut c_void, job: *const $job) -> bool {
            // SAFETY: mf_backend_ops passes the backend and job for this
            // queue. The kernel copies its request before returning to Rust.
            unsafe { (&*ctx.cast::<Client>()).$name(&*job) }
        }
    };
}

submit!(submit_cl, dispatch_cl, SubmitCl);
submit!(submit_tfu, dispatch_tfu, SubmitTfu);
submit!(submit_csd, dispatch_csd, SubmitCsd);

extern "C" fn wait_idle(_ctx: *mut c_void) -> bool {
    true // mf_backend_ops submission callbacks wait synchronously
}

/// # Safety
/// Supply a live client and a writable uint64_t for supported queries.
unsafe extern "C" fn get_param(ctx: *mut c_void, param: u32, value: *mut u64) -> bool {
    // SAFETY: The caller lends the live backend while querying its identity.
    let Some(result) = (unsafe { query(ctx, param) }) else {
        return false;
    };
    // SAFETY: A successful query grants a writable output slot.
    unsafe { value.write(result) };
    true
}

/// # Safety
/// The live backend's identity fields remain immutable for this query.
unsafe fn query(ctx: *mut c_void, param: u32) -> Option<u64> {
    // SAFETY: The caller keeps the identity registers live while Mesa probes.
    let info = unsafe { &(*ctx.cast::<Client>()).info };
    info.param(param)
}

// SAFETY: The immutable callback table matches mfv3d.h and is uniquely
// exported as declared by mfv3d_iokit.h.
#[unsafe(no_mangle)]
static mf_iokit_ops: BackendOps = BackendOps {
    bo_alloc: Some(bo_alloc),
    bo_alloc_ex: Some(bo_alloc_ex),
    bo_free: Some(bo_free),
    bo_sync: Some(bo_sync),
    submit_cl: Some(submit_cl),
    submit_tfu: Some(submit_tfu),
    submit_csd: Some(submit_csd),
    wait_idle: Some(wait_idle),
    get_param: Some(get_param),
};

pub(crate) const IOKIT: Builtin = Builtin {
    table: &mf_iokit_ops,
    allocate,
    release,
    param: query,
    submit_csd: dispatch_csd,
    #[cfg(not(test))]
    sync: Some(sync),
    submit_cl: dispatch_cl,
    submit_tfu: dispatch_tfu,
};
