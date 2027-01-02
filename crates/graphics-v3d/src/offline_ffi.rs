//! Native callbacks from graphics/v3d/mfv3d.h and mfv3d_offline.h.

#![allow(
    unsafe_code,
    reason = "The backend owns POSIX mappings and borrows C buffers and per-queue logs"
)]

#[cfg(native_capture)]
pub mod capture;
#[cfg(native_mfcs_test)]
pub mod mfcs;
#[cfg(native_window_test)]
pub mod window;

use crate::abi::{BackendOps, Buffer, Builtin, SubmitCl, SubmitCsd, SubmitTfu};
use crate::device::PAGE_SIZE;
use crate::offline::{Buffers, Identity, MAX_SUBMITS, record};
use core::ffi::{c_char, c_int, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::ptr::null_mut;

#[repr(C)]
pub(crate) struct Offline {
    buffers: Buffers<*mut Buffer>,
    // Native submissions may contain uninitialized fields and padding.
    // Log the object representation without reading any field as a Rust value.
    cl: [MaybeUninit<SubmitCl>; MAX_SUBMITS],
    cl_count: u32,
    tfu: [MaybeUninit<SubmitTfu>; MAX_SUBMITS],
    tfu_count: u32,
    csd: [MaybeUninit<SubmitCsd>; MAX_SUBMITS],
    csd_count: u32,
    identity: Identity,
}

// Match the C assertions in native/mfv3d_device_abi.c on LP64.
const _: () = {
    assert!(size_of::<Offline>() == 1_957_928 && align_of::<Offline>() == 8);
    assert!(offset_of!(Offline, buffers.next_va) == 0);
    assert!(offset_of!(Offline, buffers.last_handle) == 4);
    assert!(offset_of!(Offline, buffers.bos) == 8);
    assert!(offset_of!(Offline, buffers.bo_count) == 8200);
    assert!(offset_of!(Offline, cl) == 8208);
    assert!(offset_of!(Offline, cl_count) == 1_171_472);
    assert!(offset_of!(Offline, tfu) == 1_171_476);
    assert!(offset_of!(Offline, tfu_count) == 1_318_932);
    assert!(offset_of!(Offline, csd) == 1_318_936);
    assert!(offset_of!(Offline, csd_count) == 1_957_912);
    assert!(offset_of!(Offline, identity.core_ident0) == 1_957_916);
    assert!(offset_of!(Offline, identity.core_ident1) == 1_957_920);
    assert!(offset_of!(Offline, identity.hub_ident3) == 1_957_924);
};

// SAFETY: POSIX stdlib.h declares size_t as usize and releases the resulting
// allocation with free. The caller of each function supplies its valid pointer.
unsafe extern "C" {
    fn posix_memalign(out: *mut *mut c_void, alignment: usize, size: usize) -> c_int;
    fn free(map: *mut c_void);
}

fn mapping(size: u32, need_map: bool) -> Option<*mut c_void> {
    let mut map = null_mut();
    if need_map {
        let bytes = size as usize;
        // SAFETY: map is writable. The alignment is a power of two and a multiple of sizeof(void *).
        if unsafe { posix_memalign(&mut map, PAGE_SIZE as usize, bytes) } != 0 {
            return None;
        }
        if bytes != 0 {
            // SAFETY: For a nonzero request, success returns an exclusive region of this size.
            unsafe { map.cast::<u8>().write_bytes(0, bytes) };
        }
    }
    Some(map)
}

/// # Safety
/// Supply an initialized backend and serialize access to its buffer table.
/// Lend a separate writable mf_bo slot, kept at a stable address
/// until bo_free on success. The name is never dereferenced.
#[cfg(not(native_device_test))]
unsafe extern "C" fn bo_alloc_ex(
    ctx: *mut c_void,
    size: u32,
    name: *const c_char,
    need_map: bool,
    out: *mut Buffer,
) -> bool {
    // SAFETY: The caller lends the locked backend and a writable BO.
    unsafe { allocate_request(ctx, size, name, Some(need_map), out) }
}

/// # Safety
/// Lend the serialized backend and stable output as for bo_alloc_ex.
/// The offline backend ignores names. The legacy request always maps.
unsafe fn allocate_request(
    ctx: *mut c_void,
    size: u32,
    _name: *const c_char,
    need_map: Option<bool>,
    out: *mut Buffer,
) -> bool {
    // SAFETY: The caller lends the same backend and output for both requests.
    unsafe { allocate(ctx, size, need_map.unwrap_or(true), out) }
}

/// # Safety
/// Lend the serialized backend and stable, exclusive output as for bo_alloc_ex.
unsafe fn allocate(ctx: *mut c_void, size: u32, need_map: bool, out: *mut Buffer) -> bool {
    // SAFETY: The allocation lock covers only the buffer fields, independently of submission.
    let buffers = unsafe { &mut (*ctx.cast::<Offline>()).buffers };
    let Some((handle, offset, map)) = buffers.allocate(out, size, || mapping(size, need_map))
    else {
        return false;
    };
    // SAFETY: Write only the fields owned by this callback. The caller may
    // have left the other fields uninitialized. bo_free takes back the map.
    unsafe {
        (*out).handle = handle;
        (*out).offset = offset;
        (*out).size = size;
        (*out).map = map;
        (*out).no_sync = !need_map;
    }
    true
}

/// # Safety
/// Same buffer lifetime and serialization requirements as bo_alloc_ex.
#[cfg(not(native_device_test))]
unsafe extern "C" fn bo_alloc(
    ctx: *mut c_void,
    size: u32,
    name: *const c_char,
    out: *mut Buffer,
) -> bool {
    // SAFETY: The legacy callback always requests a mapping under the same contract.
    unsafe { allocate_request(ctx, size, name, None, out) }
}

/// # Safety
/// Lend the original backend's exclusive buffer table and a writable mf_bo.
/// Its map must be null or owned and returned by this backend, with all use finished.
#[cfg(not(native_device_test))]
unsafe extern "C" fn bo_free(ctx: *mut c_void, bo: *mut Buffer) {
    // SAFETY: The caller returns the retired BO to its original backend.
    unsafe { release(ctx, bo) }
}

/// # Safety
/// Lend the serialized backend and return the exclusive BO after all uses.
unsafe fn release(ctx: *mut c_void, bo: *mut Buffer) {
    // SAFETY: mf_bo_destroy holds the allocation lock. Only the table is borrowed.
    unsafe { &mut (*ctx.cast::<Offline>()).buffers }.remove(bo);
    // SAFETY: The mapping has no remaining users. POSIX free accepts null and
    // the pointer from posix_memalign. C retains ownership of the mf_bo itself.
    unsafe {
        free((*bo).map);
        (*bo).map = null_mut();
    }
}

macro_rules! submit {
    ($callback:ident, $submit:ident, $ty:ty, $log:ident, $count:ident) => {
        /// # Safety
        /// Supply an initialized backend, serialize this queue and lend a
        /// readable, aligned submission for the callback.
        unsafe extern "C" fn $callback(ctx: *mut c_void, job: *const $ty) -> bool {
            // SAFETY: The caller lends the queue and a readable record.
            unsafe { (OFFLINE.$callback)(ctx, job) }
        }

        unsafe fn $submit(ctx: *mut c_void, job: *const $ty) -> bool {
            let state = ctx.cast::<Offline>();
            // Typed copies of MaybeUninit<T> need only preserve non-padding
            // bytes of T. The offline log keeps the entire native record.
            type Entry = MaybeUninit<[u8; size_of::<$ty>()]>;
            // SAFETY: Read the opaque record before borrowing the log. A caller
            // may be submitting an earlier entry again. No bytes are interpreted.
            let Some(job) = (unsafe { job.cast::<Entry>().as_ref() }).copied() else {
                return false;
            };
            // SAFETY: The caller lends the log and count exclusively. The
            // byte records have identical stride and require only byte alignment.
            unsafe {
                let log = (&raw mut (*state).$log).cast::<[Entry; MAX_SUBMITS]>();
                record(&mut *log, &mut (*state).$count, job)
            }
        }
    };
}

submit!(submit_cl, dispatch_cl, SubmitCl, cl, cl_count);
submit!(submit_tfu, dispatch_tfu, SubmitTfu, tfu, tfu_count);
submit!(submit_csd, dispatch_csd, SubmitCsd, csd, csd_count);

extern "C" fn wait_idle(_ctx: *mut c_void) -> bool {
    idle()
}

fn idle() -> bool {
    true // All offline submissions complete synchronously.
}

/// # Safety
/// Supply a live backend with readable identity registers and an exclusive
/// uint64_t output for supported queries.
#[cfg(not(native_device_test))]
unsafe extern "C" fn get_param(ctx: *mut c_void, param: u32, value: *mut u64) -> bool {
    // SAFETY: The backend and output are live through the synchronous query.
    unsafe { read_parameter(ctx, param, value) }
}

/// # Safety
/// The identity fields must be readable and a supported parameter must
/// have an exclusive output word.
unsafe fn read_parameter(ctx: *mut c_void, param: u32, value: *mut u64) -> bool {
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
    // SAFETY: Device initialization lends the identity fields for the query.
    let identity = unsafe { &(*ctx.cast::<Offline>()).identity };
    identity.param(param)
}

#[cfg(native_device_test)]
use {
    device_test::{bo_alloc, bo_alloc_ex},
    read_parameter as get_param, release as bo_free,
};

// SAFETY: mfv3d_offline.h declares this unique, immutable callback table.
// The device workload supplies a private table with Rust callbacks.
#[cfg_attr(
    all(not(native_device_test), not(feature = "hosted")),
    unsafe(no_mangle)
)]
#[allow(non_upper_case_globals, reason = "same table name as the native ABI")]
static mf_offline_ops: BackendOps = BackendOps {
    bo_alloc: Some(bo_alloc),
    bo_alloc_ex: Some(bo_alloc_ex),
    bo_free: Some(bo_free),
    bo_sync: None,
    submit_cl: Some(submit_cl),
    submit_tfu: Some(submit_tfu),
    submit_csd: Some(submit_csd),
    wait_idle: Some(wait_idle),
    get_param: Some(get_param),
};

pub(crate) const OFFLINE: Builtin = Builtin {
    table: &mf_offline_ops,
    allocate,
    release,
    param: query,
    submit_csd: dispatch_csd,
    #[cfg(not(test))]
    sync: None,
    #[cfg(native_capture)]
    submit_cl: capture::submit,
    #[cfg(native_mfcs_test)]
    submit_cl: mfcs::submit,
    #[cfg(not(any(native_capture, native_mfcs_test)))]
    submit_cl: dispatch_cl,
    submit_tfu: dispatch_tfu,
};

/// # Safety
/// Lend aligned, exclusive storage for one mf_offline, possibly uninitialized.
/// Release all live mappings before reinitializing it.
// SAFETY: Export the sole constructor declared by mfv3d_offline.h.
#[cfg(not(feature = "hosted"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_offline_init(state: *mut Offline) {
    // SAFETY: The caller lends exclusive, idle backend storage.
    unsafe { initialize(state) }
}

/// # Safety
/// Lend one aligned writable backend without outstanding mappings.
#[cfg(any(
    not(feature = "hosted"),
    test,
    feature = "diagnostic",
    feature = "compiler-test",
    native_byte_dot,
    native_command_list,
    native_prepared_test
))]
pub(crate) unsafe fn initialize(state: *mut Offline) {
    // SAFETY: All fields accept zero bits. Initialize in place so no second
    // copy of the nearly 2 MiB command logs lives on the caller's stack.
    unsafe {
        state.write_bytes(0, 1);
        (*state).buffers.next_va = Identity::FIRST_ADDRESS;
        (*state).identity = Identity::PI5;
    }
}

#[cfg(all(feature = "compiler-test", feature = "hosted", not(test)))]
pub(crate) mod compiler;

#[cfg(native_failure_test)]
pub mod failures;

#[cfg(native_device_test)]
#[path = "device_test.rs"]
mod device_test;

#[cfg(not(native_device_test))]
#[test]
fn offline_callbacks() {
    // Native fixtures also set cfg(test) for the backend. Load the workload
    // only when Rust builds this test harness.
    #[path = "offline_ffi/tests.rs"]
    mod tests;

    tests::run();
}
