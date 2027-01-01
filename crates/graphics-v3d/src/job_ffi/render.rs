//! Native render-job storage, buffer ownership and borrowed rectangle lists.

use crate::abi::{Buffer, Device, SubmitCl};
use crate::device_ffi::{record_sync, release_buffer};
use crate::job::Surface;
use crate::job::render::{DepthTarget, Job, Pool, Rect, Sync};
use core::ptr::null_mut;

// SAFETY: Only the job and fixed draw comparisons call graphics/v3d/grid.h.
// Both production encoders use the layout crate directly.
#[cfg(any(test, feature = "compositor-test"))]
#[unsafe(no_mangle)]
extern "C" fn pectin_grid(x: u32, y: u32, budget: u32) -> pectin_graphics_layout::Grid {
    pectin_graphics_layout::Grid::new(x, y, budget)
}

/// # Safety
/// The caller lends an initialized array valid and immutable for 'a. A zero
/// count accepts a null pointer. The 32-bit count fits an LP64 slice.
unsafe fn rectangles<'a>(rects: *const Rect, count: u32) -> &'a [Rect] {
    if count == 0 {
        return &[];
    }
    // SAFETY: Nonempty lists have count contiguous, aligned mf_rect elements.
    unsafe { core::slice::from_raw_parts(rects, count as usize) }
}

/// # Safety
/// Supply live buffer records with readable handles for the entire list.
pub(super) unsafe fn contains(buffers: &[*mut Buffer], bo: *mut Buffer) -> bool {
    // SAFETY: The incoming and previously registered descriptors are live.
    // Read only the handle, since other BO fields may change independently.
    let handle = unsafe { (*bo).handle };
    for &known in buffers {
        // SAFETY: Only the job's initialized, retained list prefix is inspected.
        if known == bo || (handle != 0 && unsafe { (*known).handle } == handle) {
            return true;
        }
    }
    false
}

/// # Safety
/// Supply a live BO and the exclusive, initialized job. Existing BO handles
/// and the incoming handle must stay readable while the list is examined.
pub(super) unsafe fn add_buffer(job: &mut Job, bo: *mut Buffer) {
    let count = job.bo_count as usize;
    let Some(buffers) = job.bos.get(..count) else {
        job.failed = true;
        return;
    };
    // SAFETY: The job retains both the registered list and the new wrapper.
    if unsafe { contains(buffers, bo) } {
        return;
    }
    if let Some(slot) = job.bos.get_mut(count) {
        *slot = bo;
        job.bo_count += 1;
    } else {
        job.failed = true;
    }
}

/// # Safety
/// Supply an exclusive initialized job and a retained BO. The caller keeps
/// referenced buffers live through submission and GPU completion.
// SAFETY: mfv3d_cl.h's generated relocation callback targets this symbol.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_add_bo(job: *mut Job, bo: *mut Buffer) {
    // SAFETY: Packet emission serializes job changes and retains all BOs.
    unsafe { add_buffer(&mut *job, bo) }
}

/// # Safety
/// Lend an initialized job and its two control lists for the call.
// SAFETY: Unique mfv3d.h entry point, reading only control-list metadata.
#[cfg(any(test, feature = "compositor-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_has_room(job: *const Job, bcl: u32, indirect: u32) -> bool {
    // SAFETY: The job is shared and stable for this query.
    unsafe { &*job }.has_room(bcl, indirect)
}

/// # Safety
/// Lend an exclusive initialized job and two readable targets. All non-null
/// BOs must remain live until the job and its GPU work are finished.
// SAFETY: The fixed-size array decays to a pointer in mfv3d.h.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_set_zs_targets(
    job: *mut Job,
    targets: *const [DepthTarget; 2],
    format: u32,
    clear_depth: f32,
    clear_stencil: u8,
) {
    // SAFETY: Copy both targets before taking the exclusive job borrow.
    let targets = unsafe { targets.read() };
    // SAFETY: Only the caller can mutate this job before submission.
    unsafe { set_zs_targets(&mut *job, targets, format, clear_depth, clear_stencil) }
}

/// # Safety
/// Lend an exclusive, initialized mf_job and two initialized mf_zs_target
/// records. Keep any non-null BOs alive through the last GPU use.
#[cfg(not(test))]
pub unsafe fn attach_compiler_aspects(
    job: *mut core::ffi::c_void,
    targets: *const core::ffi::c_void,
    format: u32,
    clear_depth: f32,
    clear_stencil: u8,
) -> bool {
    // SAFETY: Copy both targets before borrowing the job exclusively.
    let targets = unsafe { targets.cast::<[DepthTarget; 2]>().read() };
    // SAFETY: The job is initialized, stationary and exclusively lent.
    let job = unsafe { &mut *job.cast::<Job>() };
    // SAFETY: The pass retains both target BOs until completion.
    unsafe { set_zs_targets(job, targets, format, clear_depth, clear_stencil) };
    !job.failed
}

/// # Safety
/// Retain all attached BOs through completion of this exclusive job.
unsafe fn set_zs_targets(
    job: &mut Job,
    targets: [DepthTarget; 2],
    format: u32,
    clear_depth: f32,
    clear_stencil: u8,
) {
    job.has_zs = true;
    job.zs_format = format;
    job.clear_depth = clear_depth;
    job.clear_stencil = clear_stencil;
    job.zs = targets;
    for target in targets {
        if !target.surf.bo.is_null() {
            // SAFETY: The caller retains the target's buffer and job BOs.
            unsafe { add_buffer(job, target.surf.bo) }
        }
    }
}

/// # Safety
/// Supply an exclusive, initialized job. If present, zs describes a live
/// surface whose BO the caller retains through GPU completion.
// SAFETY: Unique mfv3d.h attachment entry point.
#[cfg(any(test, not(feature = "hosted"), feature = "compiler-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_set_zs(
    job: *mut Job,
    zs: *const Surface,
    format: u32,
    load: u32,
    store: bool,
    clear_depth: f32,
    clear_stencil: u8,
) {
    // SAFETY: Keep the caller’s surface borrowed only until the job copies it.
    unsafe {
        set_zs(
            job,
            zs.as_ref(),
            format,
            load,
            store,
            clear_depth,
            clear_stencil,
        )
    }
}

/// # Safety
/// Lend an initialized job exclusively. Retain the surface BO through completion.
#[cfg(any(
    test,
    not(feature = "hosted"),
    feature = "compiler-test",
    feature = "diagnostic"
))]
pub(crate) unsafe fn set_zs(
    job: *mut Job,
    zs: Option<&Surface>,
    mut format: u32,
    load: u32,
    store: bool,
    clear_depth: f32,
    clear_stencil: u8,
) {
    let mut targets = [DepthTarget::default(); 2];
    if let Some(&surf) = zs {
        format = surf.format;
        targets[0] = DepthTarget {
            surf,
            load: load == crate::job::render::LOAD,
            store,
            ..DepthTarget::default()
        };
    }
    // SAFETY: Targets are local initialized records copied during this call.
    unsafe { set_zs_targets(&mut *job, targets, format, clear_depth, clear_stencil) }
}

/// # Safety
/// Supply an initialized job, with all pending GPU uses retired. Non-pooled
/// control lists and tile BOs are exclusively owned by this job and must
/// belong to its device. Pooled BOs remain the pool owner's responsibility.
// SAFETY: Unique mfv3d.h job cleanup entry point.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_destroy(job: *mut Job) {
    // SAFETY: The caller owns the job through completion of cleanup.
    unsafe { destroy(&mut *job) }
}

/// # Safety
/// Return this job after retirement of any GPU work. Non-pooled buffers
/// belong exclusively to the job and must be released on its device.
pub(crate) unsafe fn destroy(job: &mut Job) {
    if !job.pooled {
        for bo in [
            job.bcl_bo,
            job.rcl_bo,
            job.indirect_bo,
            job.tile_alloc,
            job.tile_state,
        ] {
            // SAFETY: Each allocation belongs to this device, or is null
            // after partial setup. No submitted work still references it.
            unsafe { release_buffer(job.dev, bo) }
        }
    }
    job.bcl_bo = null_mut();
    job.rcl_bo = null_mut();
    job.indirect_bo = null_mut();
    job.tile_alloc = null_mut();
    job.tile_state = null_mut();
}

/// # Safety
/// Return an exclusive pool to its allocating device after every job using
/// it has retired. Each non-null BO is a distinct pool-owned allocation.
// SAFETY: Unique mfv3d.h pool cleanup entry point.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_pool_finish(dev: *mut Device, pool: *mut Pool) {
    // SAFETY: The fixture transfers all buffers back to the original device.
    unsafe { release_pool(dev, pool) }
}

/// # Safety
/// Lend an initialized, idle mf_job_pool under the compiler lock.
#[cfg(not(test))]
pub unsafe fn compact_pool(pool: *const core::ffi::c_void) -> bool {
    // SAFETY: Only the compiler changes the list sizes of an idle pool.
    unsafe { (*pool.cast::<Pool>()).bcl_size == 0 }
}

/// # Safety
/// Supply the active device and either null or one idle, exclusively
/// owned mf_job_pool. All its GPU uses must have retired. The allocator
/// returns zeroed C storage or null, retained by the caller on success.
#[cfg(not(test))]
pub unsafe fn prepare_pool(
    device: *mut core::ffi::c_void,
    pool: *mut core::ffi::c_void,
    calloc: unsafe extern "C" fn(usize, usize) -> *mut core::ffi::c_void,
    binning: u32,
    indirect: u32,
) -> *mut core::ffi::c_void {
    let mut pool = pool.cast::<Pool>();
    if pool.is_null() {
        // SAFETY: Every Pool field is a raw pointer or integer word.
        pool = unsafe { calloc(1, size_of::<Pool>()).cast() };
        if pool.is_null() {
            return null_mut();
        }
    } else {
        // SAFETY: All previous uses retired before changing list sizes.
        unsafe { release_pool(device.cast(), pool) };
    }
    // SAFETY: The compiler exclusively owns this reset allocation.
    unsafe {
        (*pool).bcl_size = binning;
        (*pool).indirect_size = indirect;
    }
    pool.cast()
}

/// # Safety
/// Return the idle pool's live, distinct BOs to their allocating device.
unsafe fn release_pool(dev: *mut Device, pool: *mut Pool) {
    // SAFETY: The caller initialized the pool and holds it exclusively.
    let p = unsafe { &*pool };
    for bo in [p.bcl, p.rcl, p.indirect, p.tile_alloc, p.tile_state] {
        // SAFETY: These are retired allocations from dev, or null.
        unsafe { release_buffer(dev, bo) }
    }
    // SAFETY: All fields are pointer or integer words. Reset the complete
    // native allocation, including its tail padding, for pool reuse.
    unsafe { pool.write_bytes(0, 1) }
}

/// # Safety
/// Lend the initialized job and one readable rectangle for the call.
// SAFETY: Unique mfv3d.h query for standalone callers and job_parity.c.
#[cfg(any(test, not(feature = "hosted")))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_touches(job: *const Job, rect: *const Rect) -> bool {
    // SAFETY: Both inputs stay live and immutable for this query.
    unsafe { touches(&*job, rect) }
}

/// # Safety
/// Supply a readable rectangle if this job has usable tile coverage.
pub(crate) unsafe fn touches(job: &Job, rect: *const Rect) -> bool {
    // SAFETY: Only read the caller's rectangle when coverage is available.
    !job.cover_usable() || job.touches(unsafe { rect.read() })
}

/// # Safety
/// Lend an initialized, exclusive job and two disjoint-from-job rectangle
/// arrays of the requested lengths. Empty arrays may be null.
// SAFETY: Unique mfv3d.h update for standalone callers and job_parity.c.
#[cfg(any(test, not(feature = "hosted")))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_cover(
    job: *mut Job,
    touch: *const Rect,
    ntouch: u32,
    full: *const Rect,
    nfull: u32,
) {
    // SAFETY: The native caller retains the initialized rectangle lists.
    unsafe { cover(job, touch, ntouch, full, nfull) }
}

/// # Safety
/// Lend an exclusive job and separate rectangle lists as for mf_job_cover.
pub(crate) unsafe fn cover(
    job: *mut Job,
    touch: *const Rect,
    ntouch: u32,
    full: *const Rect,
    nfull: u32,
) {
    // SAFETY: The caller mutates this job only through the encoder.
    let job = unsafe { &mut *job };
    if job.tile_cover {
        // SAFETY: The two rectangle lists are shared only for this call.
        let (touch, full) = unsafe { (rectangles(touch, ntouch), rectangles(full, nfull)) };
        job.cover(touch, full);
    }
}

/// # Safety
/// Lend a stable initialized job for this query.
// SAFETY: Unique mfv3d.h coverage query.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_render_px(job: *const Job) -> u64 {
    // SAFETY: The immutable job borrow ends before return.
    let job = unsafe { &*job };
    job.render_pixels()
}

/// # Safety
/// Supply an exclusive, initialized job and a readable copy surface. Retain
/// all BOs through completion and lend n rectangles outside the job.
pub(crate) unsafe fn copy_target(
    job: *mut Job,
    copy: *const Surface,
    rects: *const Rect,
    count: u32,
    only: bool,
) -> bool {
    // SAFETY: Copy the surface before borrowing the initialized job.
    let Some(&copy) = (unsafe { copy.as_ref() }) else {
        return false;
    };
    // SAFETY: Job mutation is exclusive before submission.
    let job = unsafe { &mut *job };
    if !job.can_copy(&copy, only) || copy.bo.is_null() || job.color.bo.is_null() {
        return false;
    }
    // SAFETY: Both surface BOs are retained and their handles immutable.
    if unsafe { (*copy.bo).handle == (*job.color.bo).handle } {
        return false;
    }
    // SAFETY: Retain the copy target in the job's list. Its owner keeps it live.
    unsafe { add_buffer(job, copy.bo) }
    // SAFETY: The borrowed list is valid and does not overlap the mutable job.
    let rects = unsafe { rectangles(rects, count) };
    job.attach_copy(copy, rects, only);
    true
}

/// # Safety
/// See copy_target for the required job, surface and rectangle lifetimes.
// SAFETY: The job comparison runs separately from the compositor comparison.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_copy(
    job: *mut Job,
    copy: *const Surface,
    rects: *const Rect,
    count: u32,
) -> bool {
    // SAFETY: Forward the caller's borrows unchanged.
    unsafe { copy_target(job, copy, rects, count, false) }
}

/// # Safety
/// See copy_target for the required job, surface and rectangle lifetimes.
// SAFETY: The job comparison runs separately from the compositor comparison.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_copy_only(
    job: *mut Job,
    copy: *const Surface,
    rects: *const Rect,
    count: u32,
) -> bool {
    // SAFETY: Forward the caller's borrows unchanged.
    unsafe { copy_target(job, copy, rects, count, true) }
}

/// # Safety
/// Lend two distinct, exclusive initialized jobs after mf_job_call has
/// checked compatible grids, attachments and a nonempty part bounding box.
// SAFETY: Only exposed for comparison against the original coverage logic.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_v3d_merge_coverage(job: *mut Job, part: *mut Job) {
    // SAFETY: The parent encoder owns both the caller and called list.
    let (job, part) = unsafe { (&mut *job, &mut *part) };
    job.merge_coverage(part);
}

/// # Safety
/// Supply an exclusively owned, successfully encoded job and the separate
/// zeroed submit record from mf_job_end. Its control-list BOs are exclusively
/// writable until submission. Every referenced BO must have live metadata
/// through GPU completion. No mapping is accessed here.
// SAFETY: Only test builds expose this private entry point for comparison.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_v3d_finish_submission(
    job: *mut Job,
    submit: *mut SubmitCl,
    bcl_start: u32,
    bcl_end: u32,
) -> bool {
    // SAFETY: Both descriptors are initialized and exclusively lent.
    unsafe { finish_submission(&mut *job, &mut *submit, bcl_start, bcl_end) }
}

/// # Safety
/// The encoded job exclusively owns its command uploads until submission.
/// All referenced BO metadata stays live through GPU completion.
pub(super) unsafe fn finish_submission(
    job: &mut Job,
    submit: &mut SubmitCl,
    bcl_start: u32,
    bcl_end: u32,
) -> bool {
    let Some(buffers) = job.bos.get(..job.bo_count as usize) else {
        return false;
    };
    submit.bcl_start = bcl_start;
    submit.bcl_end = bcl_end;
    // SAFETY: The native encoder retains the three required job BOs.
    unsafe {
        submit.rcl_start = (*job.rcl_bo).offset;
        submit.qma = (*job.tile_alloc).offset;
        submit.qms = (*job.tile_alloc).size;
        submit.qts = (*job.tile_state).offset;
    }
    submit.rcl_end = submit.rcl_start.wrapping_add(job.rcl.offset());
    for (bo, written) in job.uploads() {
        // SAFETY: Completed CL writes precede publishing the upload range.
        unsafe { (*bo).upload_bytes = written }
    }
    let mut sync = Sync::default();
    for (index, &bo) in buffers.iter().enumerate() {
        // SAFETY: Registered buffers stay live, with stable metadata while
        // the caller composes the submission. No CPU mapping is borrowed.
        sync.record(submit, index, unsafe { &*bo });
    }
    if sync.synced != 0 || sync.skipped != 0 {
        record_sync(0, sync.synced, sync.skipped, 0, 0);
    }
    job.perf_sync_bytes = sync.synced;
    job.perf_skip_bytes = sync.skipped;
    submit.bo_handle_count = job.bo_count;
    true
}
