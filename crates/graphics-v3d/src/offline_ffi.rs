//! Native callbacks from graphics/v3d/mfv3d.h and mfv3d_offline.h.

#![allow(
    unsafe_code,
    reason = "The backend owns POSIX mappings and borrows C buffers and per-queue logs"
)]

use crate::offline::{Buffers, FIRST_ADDRESS, Identity, MAX_SUBMITS, PAGE_SIZE, record};
use core::ffi::{c_char, c_int, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::ptr::null_mut;

#[repr(C)]
struct Buffer {
    handle: u32,
    offset: u32,
    size: u32,
    map: *mut c_void,
    no_sync: bool,
    no_post_sync: bool,
    client_mapped: bool,
    shared_read: bool,
    binning: bool,
    upload_bytes: u32,
    name: [c_char; 32],
    surface_id: u32,
}

// The offline backend copies these records verbatim. Keep unused fields and
// padding opaque, since the native producer need not initialize those bytes.
#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct SubmitCl([MaybeUninit<u8>; 568]);
#[repr(C, align(4))]
#[derive(Clone, Copy)]
struct SubmitTfu([MaybeUninit<u8>; 72]);
#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct SubmitCsd([MaybeUninit<u8>; 312]);

#[repr(C)]
struct Offline {
    buffers: Buffers<*mut Buffer>,
    cl: [SubmitCl; MAX_SUBMITS],
    cl_count: u32,
    tfu: [SubmitTfu; MAX_SUBMITS],
    tfu_count: u32,
    csd: [SubmitCsd; MAX_SUBMITS],
    csd_count: u32,
    identity: Identity,
}

#[repr(C)]
struct BackendOps {
    bo_alloc: unsafe extern "C" fn(*mut c_void, u32, *const c_char, *mut Buffer) -> bool,
    bo_alloc_ex: unsafe extern "C" fn(*mut c_void, u32, *const c_char, bool, *mut Buffer) -> bool,
    bo_free: unsafe extern "C" fn(*mut c_void, *mut Buffer),
    bo_sync: Option<unsafe extern "C" fn(*mut c_void, *const Buffer) -> bool>,
    submit_cl: unsafe extern "C" fn(*mut c_void, *const SubmitCl) -> bool,
    submit_tfu: unsafe extern "C" fn(*mut c_void, *const SubmitTfu) -> bool,
    submit_csd: unsafe extern "C" fn(*mut c_void, *const SubmitCsd) -> bool,
    wait_idle: extern "C" fn(*mut c_void) -> bool,
    get_param: unsafe extern "C" fn(*mut c_void, u32, *mut u64) -> bool,
}

// Match the C assertions in tests/graphics/offline_parity.c on LP64.
const _: () = {
    assert!(size_of::<Buffer>() == 72 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, handle) == 0);
    assert!(offset_of!(Buffer, offset) == 4);
    assert!(offset_of!(Buffer, size) == 8);
    assert!(offset_of!(Buffer, map) == 16);
    assert!(offset_of!(Buffer, no_sync) == 24);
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
    assert!(size_of::<BackendOps>() == 72 && align_of::<BackendOps>() == 8);
    assert!(offset_of!(BackendOps, bo_alloc) == 0);
    assert!(offset_of!(BackendOps, bo_alloc_ex) == 8);
    assert!(offset_of!(BackendOps, bo_free) == 16);
    assert!(offset_of!(BackendOps, bo_sync) == 24);
    assert!(offset_of!(BackendOps, submit_cl) == 32);
    assert!(offset_of!(BackendOps, submit_tfu) == 40);
    assert!(offset_of!(BackendOps, submit_csd) == 48);
    assert!(offset_of!(BackendOps, wait_idle) == 56);
    assert!(offset_of!(BackendOps, get_param) == 64);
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
/// Supply an initialized backend and serialize access to its buffer table as
/// mf_bo_create_ex does. Lend a separate writable mf_bo slot, kept at a stable
/// address until bo_free on success. The name is never dereferenced.
unsafe extern "C" fn bo_alloc_ex(
    ctx: *mut c_void,
    size: u32,
    _name: *const c_char,
    need_map: bool,
    out: *mut Buffer,
) -> bool {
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
unsafe extern "C" fn bo_alloc(
    ctx: *mut c_void,
    size: u32,
    name: *const c_char,
    out: *mut Buffer,
) -> bool {
    // SAFETY: The legacy callback always requests a mapping under the same contract.
    unsafe { bo_alloc_ex(ctx, size, name, true, out) }
}

/// # Safety
/// Lend the original backend's exclusive buffer table and a writable mf_bo.
/// Its map must be null or owned and returned by this backend, with all use finished.
unsafe extern "C" fn bo_free(ctx: *mut c_void, bo: *mut Buffer) {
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
    ($callback:ident, $ty:ty, $log:ident, $count:ident) => {
        /// # Safety
        /// Supply an initialized backend, serialize this queue and lend a
        /// readable, aligned submission for the callback.
        unsafe extern "C" fn $callback(ctx: *mut c_void, job: *const $ty) -> bool {
            let state = ctx.cast::<Offline>();
            // SAFETY: Read the opaque record before borrowing the log. A caller
            // may be submitting an earlier entry again. No bytes are interpreted.
            let Some(job) = (unsafe { job.as_ref() }).copied() else {
                return false;
            };
            // SAFETY: The caller lends exclusive access to this log and its distinct count.
            unsafe { record(&mut (*state).$log, &mut (*state).$count, job) }
        }
    };
}

submit!(submit_cl, SubmitCl, cl, cl_count);
submit!(submit_tfu, SubmitTfu, tfu, tfu_count);
submit!(submit_csd, SubmitCsd, csd, csd_count);

extern "C" fn wait_idle(_ctx: *mut c_void) -> bool {
    true
}

/// # Safety
/// Supply a live backend with readable identity registers and an exclusive
/// uint64_t output for supported queries.
unsafe extern "C" fn get_param(ctx: *mut c_void, param: u32, value: *mut u64) -> bool {
    // SAFETY: Device initialization lends the identity fields for the query.
    let identity = unsafe { &(*ctx.cast::<Offline>()).identity };
    let Some(result) = identity.param(param) else {
        return false;
    };
    // SAFETY: The caller supplied a writable output. No previous value is read.
    unsafe { value.write(result) };
    true
}

// SAFETY: mfv3d_offline.h declares this unique, immutable callback table.
#[unsafe(no_mangle)]
static mf_offline_ops: BackendOps = BackendOps {
    bo_alloc,
    bo_alloc_ex,
    bo_free,
    bo_sync: None,
    submit_cl,
    submit_tfu,
    submit_csd,
    wait_idle,
    get_param,
};

/// # Safety
/// Lend aligned, exclusive storage for one mf_offline, possibly uninitialized.
/// Release all live mappings before reinitializing it.
// SAFETY: Export the sole constructor declared by mfv3d_offline.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_offline_init(state: *mut Offline) {
    // SAFETY: All fields accept zero bits. Initialize in place so no second
    // copy of the nearly 2 MiB command logs lives on the caller's stack.
    unsafe {
        state.write_bytes(0, 1);
        (*state).buffers.next_va = FIRST_ADDRESS;
        (*state).identity = Identity::PI5;
    }
}
