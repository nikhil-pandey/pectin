//! Jobs are stationary because each CL points back to its job.

use super::pack::encode;
use super::render::add_buffer;
use crate::abi::{Buffer, Device};
use crate::device_ffi::{allocate_buffer, release_buffer};
use crate::job::render::{ControlList, Job, Pool, Target};
use crate::job::setup::{Storage, Tiles};
use crate::job::{Surface, blends};
use core::ffi::{CStr, c_void};
use core::ptr::{null, null_mut};

// SAFETY: Mesa 26.3.2 v3d_util.h and the readahead getter in mfv3d_device_abi.c.
// The device info is opaque and live from mf_device_init to mf_device_finish.
unsafe extern "C" {
    fn v3d_choose_tile_size(
        info: *const c_void,
        count: u32,
        bpp: u32,
        total: u32,
        msaa: bool,
        double_buffer: bool,
        width: *mut u32,
        height: *mut u32,
    );
    fn pectin_v3d_cle_readahead(info: *const c_void) -> u32;
}

/// # Safety
/// Supply a live device and a pool owned exclusively by this job, after
/// completion of any earlier use. Existing buffers must belong to dev.
unsafe fn allocate(dev: *mut Device, pool: &mut Pool, sizes: Storage) {
    let create = |size, name: &CStr, mapped| {
        // SAFETY: The allocator copies the name and borrows the device for
        // one call. It returns an owned allocation or null.
        unsafe { allocate_buffer(dev, size, name.as_ptr(), mapped) }
    };
    // SAFETY: The pooled RCL is null or a retained allocation.
    if !pool.rcl.is_null() && unsafe { (*pool.rcl).size } < sizes.rcl {
        // SAFETY: All prior submissions using this pool have retired.
        unsafe { release_buffer(dev, pool.rcl) }
        pool.rcl = create(sizes.rcl, c"RCL", true);
    }
    if pool.bcl.is_null() {
        pool.bcl = create(sizes.bcl, c"BCL", true);
        pool.rcl = create(sizes.rcl, c"RCL", true);
        pool.indirect = create(sizes.indirect, c"indirect", true);
    }
    if pool.tiles < sizes.tiles || pool.tile_alloc.is_null() || pool.tile_state.is_null() {
        // SAFETY: The two pool-owned buffers are distinct retired allocations
        // or null after a previous partial allocation.
        unsafe {
            release_buffer(dev, pool.tile_alloc);
            release_buffer(dev, pool.tile_state);
        }
        pool.tile_alloc = create(sizes.tile_alloc, c"tile_alloc", false);
        pool.tile_state = create(sizes.tile_state, c"TSDA", false);
        pool.tiles = sizes.tiles;
    }
}

/// # Safety
/// Supply the stationary job address and one live CPU-mapped BO. The caller
/// retains the BO through encoding, submission and GPU completion.
unsafe fn control_list(job: *mut Job, bo: *mut Buffer, readahead: u32) -> ControlList {
    // SAFETY: Read only the mapping address and size of the retained BO.
    let (base, size) = unsafe { ((*bo).map.cast(), (*bo).size) };
    // Keep CLE prefetches inside the allocation.
    ControlList {
        job,
        bo,
        base,
        next: base,
        size: size.saturating_sub(readahead),
    }
}

/// # Safety
/// Lend exclusive, aligned output with no pending job. All job fields have
/// valid zero representations, including the integer enum fields.
unsafe fn initialize(dev: *mut Device, job: *mut Job, layers: u32) {
    // SAFETY: Native callers provide uninitialized, stationary job storage.
    unsafe {
        job.write_bytes(0, 1);
        (*job).dev = dev;
        (*job).layers = layers.max(1);
    }
}

/// # Safety
/// Supply a live device, a stationary job initialized above and its nullable
/// exclusive pool. The buffer lifetime requirements of allocate apply. Color
/// targets, when present, are retained by the caller until GPU completion.
unsafe fn begin(raw: *mut Job, pool: *mut Pool, config: Tiles) -> bool {
    // SAFETY: The job is exclusively owned for preparation.
    let job = unsafe { &mut *raw };
    // SAFETY: Device info is immutable while the device remains live.
    let info = unsafe { (*job.dev).devinfo };
    // SAFETY: The known Mesa device supplies tile dimensions for at most 8
    // attachments. The two output slots are initialized and disjoint.
    unsafe {
        v3d_choose_tile_size(
            info,
            config.targets.max(1),
            config.max_bpp,
            config.total_bytes.max(4),
            config.msaa,
            false,
            &mut job.tile_w,
            &mut job.tile_h,
        );
    }
    // SAFETY: This helper reads the same live opaque Mesa device info.
    let ra = unsafe { pectin_v3d_cle_readahead(info) };
    let mut owned = Pool::default();
    job.pooled = !pool.is_null();
    // SAFETY: A non-null pool is caller-owned and disjoint from the job.
    let pool = unsafe { pool.as_mut() }.unwrap_or(&mut owned);
    let sizes = job.storage(pool, ra);
    // SAFETY: Earlier uses of a supplied pool have completed.
    unsafe { allocate(job.dev, pool, sizes) }
    // Preserve partial allocations for the corresponding job or pool cleanup.
    job.bcl_bo = pool.bcl;
    job.rcl_bo = pool.rcl;
    job.indirect_bo = pool.indirect;
    job.tile_alloc = pool.tile_alloc;
    job.tile_state = pool.tile_state;
    let buffers = [
        pool.bcl,
        pool.rcl,
        pool.indirect,
        pool.tile_alloc,
        pool.tile_state,
    ];
    if buffers.iter().any(|bo| bo.is_null()) {
        return false;
    }
    // SAFETY: The first three BOs are mapped command storage. The stationary
    // raw job address is stored without being dereferenced during this borrow.
    unsafe {
        job.bcl = control_list(raw, pool.bcl, ra);
        job.rcl = control_list(raw, pool.rcl, ra);
        job.indirect = control_list(raw, pool.indirect, ra);
    }
    for bo in buffers {
        // SAFETY: The pool or this job owns all five allocations.
        unsafe { add_buffer(job, bo) }
    }
    for bo in [job.color.bo, job.color1.bo] {
        if !bo.is_null() {
            // SAFETY: The caller retains attached color BOs.
            unsafe { add_buffer(job, bo) }
        }
    }
    // SAFETY: The job has just acquired its command storage. No earlier GPU
    // use is pending, and the caller will synchronize it before submission.
    job.failed |= !unsafe {
        encode(&mut job.bcl, |commands| {
            commands.prologue(job.width, job.height, job.tile_w, job.tile_h, job.layers);
        })
    };
    job.draws_at = job.bcl.offset();
    !job.failed
}

/// # Safety
/// Supply a live device, exclusive stationary job output, and an initialized
/// surface with a BO retained through completion. Clear may be null or four floats.
// SAFETY: Unique mfv3d.h entry point for an unpooled single target.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_begin(
    dev: *mut Device,
    job: *mut Job,
    color: *const Surface,
    load: u32,
    clear: *const [f32; 4],
) -> bool {
    // SAFETY: Forward the caller's arguments without pooling or a second target.
    unsafe { begin_color(dev, job, null_mut(), color, null(), load, clear) }
}

/// # Safety
/// Same inputs as mf_job_begin and a nullable pool owned exclusively after
/// all previous GPU uses have retired.
// SAFETY: Unique mfv3d.h pooled single-target entry point.
#[cfg(not(feature = "hosted"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_begin_pooled(
    dev: *mut Device,
    job: *mut Job,
    pool: *mut Pool,
    color: *const Surface,
    load: u32,
    clear: *const [f32; 4],
) -> bool {
    // SAFETY: Forward the caller's borrows with no second target.
    unsafe { begin_color(dev, job, pool, color, null(), load, clear) }
}

/// # Safety
/// Supply the inputs of mf_job_begin_pooled and optionally a second retained
/// target. Descriptors and clear values are disjoint from the writable job.
// SAFETY: The job comparison runs separately from the compositor comparison.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_begin_pooled_mrt(
    dev: *mut Device,
    raw: *mut Job,
    pool: *mut Pool,
    color: *const Surface,
    second: *const Surface,
    load: u32,
    clear: *const [f32; 4],
) -> bool {
    // SAFETY: The caller supplies the same exclusive job and idle pool.
    unsafe { begin_color(dev, raw, pool, color, second, load, clear) }
}

/// # Safety
/// Supply a live device, stationary job output, optional idle pool, and
/// readable surface and clear records with BOs retained through completion.
pub(crate) unsafe fn begin_color(
    dev: *mut Device,
    raw: *mut Job,
    pool: *mut Pool,
    color: *const Surface,
    second: *const Surface,
    load: u32,
    clear: *const [f32; 4],
) -> bool {
    // SAFETY: Initialize the entire job before creating a reference.
    unsafe { initialize(dev, raw, 1) }
    // SAFETY: The caller supplies live inputs and an exclusive disjoint output.
    let (job, color, second) = unsafe { (&mut *raw, color.as_ref(), second.as_ref()) };
    if let Some(surface) = second {
        job.has_color1 = true;
        job.color1 = *surface;
    }
    let Some(surface) = color else {
        return false;
    };
    job.has_color = true;
    job.color = *surface;
    job.width = surface.width;
    job.height = surface.height;
    job.load = load;
    job.clear_depth = 1.0;
    // SAFETY: When present, clear points to four initialized floats.
    if let Some(values) = unsafe { clear.as_ref() } {
        job.clear_color = *values;
    }
    let config = Tiles::simple(color, second.is_some());
    // SAFETY: Setup borrows the newly initialized job and caller's pool.
    unsafe { begin(raw, pool, config) }
}

/// # Safety
/// Supply a live device, exclusive job output and nullable idle pool. Keep
/// the supplied depth/stencil BO alive until the job retires.
// SAFETY: Unique mfv3d.h depth-only entry point.
#[cfg(any(test, not(feature = "hosted"), feature = "compiler-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_begin_depth_only(
    dev: *mut Device,
    raw: *mut Job,
    pool: *mut Pool,
    zs: *const Surface,
    load: u32,
    store: bool,
    depth: f32,
    stencil: u8,
) -> bool {
    // SAFETY: Forward the same device and retained depth/stencil BO.
    unsafe { begin_depth(dev, raw, pool, zs, load, store, (depth, stencil)) }
}

/// # Safety
/// Lend a live device, exclusive stationary job, optional idle pool and
/// retained depth/stencil surface through completion.
#[cfg(any(
    test,
    not(feature = "hosted"),
    feature = "compiler-test",
    feature = "diagnostic"
))]
pub(crate) unsafe fn begin_depth(
    dev: *mut Device,
    raw: *mut Job,
    pool: *mut Pool,
    zs: *const Surface,
    load: u32,
    store: bool,
    (depth, stencil): (f32, u8),
) -> bool {
    // SAFETY: The supplied descriptor is null or initialized and immutable.
    let Some(surface) = (unsafe { zs.as_ref() }) else {
        return false;
    };
    // SAFETY: The job is a separate writable output and receives the required
    // dimensions before any device allocation.
    unsafe {
        initialize(dev, raw, 1);
        (*raw).width = surface.width;
        (*raw).height = surface.height;
        (*raw).clear_depth = 1.0;
    }
    // SAFETY: The caller supplies an idle pool and live device.
    if !unsafe { begin(raw, pool, Tiles::simple(None, false)) } {
        return false;
    }
    // SAFETY: The caller retains the surface BO for this job.
    unsafe {
        super::render::set_zs(
            raw,
            Some(surface),
            surface.format,
            load,
            store,
            depth,
            stencil,
        );
        !(*raw).failed
    }
}

/// # Safety
/// Supply the same inputs as mf_job_begin_targets_layers with one layer.
// SAFETY: Unique mfv3d.h general-pass entry point.
#[cfg(any(not(feature = "hosted"), feature = "compiler-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_begin_targets(
    dev: *mut Device,
    raw: *mut Job,
    pool: *mut Pool,
    rts: *const Target,
    count: u32,
    width: u32,
    height: u32,
    samples: u32,
) -> bool {
    // SAFETY: All borrowed inputs and output lifetimes are unchanged.
    unsafe { begin_targets(dev, raw, pool, (rts, count), [width, height], samples, 1) }
}

/// # Safety
/// Supply a live device, stationary job output and nullable idle pool. For
/// accepted dimensions provide count initialized, immutable render targets
/// outside the output, with all non-null BOs retained through completion.
// SAFETY: Unique mfv3d.h layered-pass entry point.
#[cfg(any(test, feature = "prepared-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_begin_targets_layers(
    dev: *mut Device,
    raw: *mut Job,
    pool: *mut Pool,
    rts: *const Target,
    count: u32,
    width: u32,
    height: u32,
    samples: u32,
    layers: u32,
) -> bool {
    // SAFETY: The caller keeps the target array and its BOs live.
    unsafe {
        begin_targets(
            dev,
            raw,
            pool,
            (rts, count),
            [width, height],
            samples,
            layers,
        )
    }
}

#[cfg(not(test))]
pub struct RenderConfig {
    pub targets: u32,
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub layers: u32,
    pub bounds_only: bool,
}

/// # Safety
/// Lend an initialized device, a stationary, exclusive mf_job allocation
/// and its idle, exclusively reserved mf_job_pool. Supply an initialized
/// array of eight mf_rt_target records and retain every attached BO until
/// this job and all of its GPU work have finished.
#[cfg(not(test))]
pub unsafe fn begin_compiler_job(
    device: *mut c_void,
    job: *mut c_void,
    pool: *mut c_void,
    colors: *const c_void,
    config: RenderConfig,
) -> bool {
    let job = job.cast::<Job>();
    // SAFETY: All arguments are disjoint. The encoder validates target
    // count and geometry before reading the supplied prefix.
    let ready = unsafe {
        begin_targets(
            device.cast(),
            job,
            pool.cast(),
            (colors.cast(), config.targets),
            [config.width, config.height],
            config.samples,
            config.layers,
        )
    };
    if ready {
        // SAFETY: Begin has initialized the exclusive job in place.
        unsafe { (*job).render_bbox_only = config.bounds_only };
    }
    ready
}

/// # Safety
/// Lend the same job and pool as begin_color and retain the validated
/// target prefix with all attachments through completion.
unsafe fn begin_targets(
    dev: *mut Device,
    raw: *mut Job,
    pool: *mut Pool,
    (rts, count): (*const Target, u32),
    [width, height]: [u32; 2],
    samples: u32,
    layers: u32,
) -> bool {
    if !Tiles::valid(count, width, height, samples, layers) {
        return false;
    }
    let targets = if count == 0 {
        &[]
    } else {
        // SAFETY: The caller lends at most eight contiguous target records.
        unsafe { core::slice::from_raw_parts(rts, count as usize) }
    };
    let config = Tiles::general(targets, samples);
    let used = config.targets;
    // SAFETY: The output is exclusively lent and initialized before use.
    unsafe {
        initialize(dev, raw, layers);
        (*raw).width = width;
        (*raw).height = height;
        (*raw).clear_depth = 1.0;
    }
    // SAFETY: The pool and this new job remain exclusively owned.
    if !unsafe { begin(raw, pool, config) } {
        return false;
    }
    // SAFETY: The initialized job is still exclusively owned.
    let job = unsafe { &mut *raw };
    job.general = true;
    job.msaa = samples == 4;
    job.nrt = used;
    for (index, &target) in targets[..used as usize].iter().enumerate() {
        job.rt[index] = target;
        if !target.surf.bo.is_null() {
            // SAFETY: The caller retains all present target buffers.
            unsafe { add_buffer(job, target.surf.bo) }
        }
        if !job.msaa || target.surf.bo.is_null() {
            job.rt[index].resolve = Surface::default();
        } else if !target.resolve.bo.is_null() {
            if blends(target.surf.format) {
                // SAFETY: The owner also retains the resolve buffer.
                unsafe { add_buffer(job, target.resolve.bo) }
            } else {
                job.failed = true;
            }
        }
    }
    !job.failed
}

#[cfg(test)]
/// # Safety
/// Supply the two jobs and retained storage required by call.
// SAFETY: Unique mfv3d.h entry point in the V3D job comparison archive.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_call(raw: *mut Job, called: *mut Job) -> bool {
    // SAFETY: Native clients retain all referenced BOs through completion.
    unsafe { call(raw, called) }
}

/// # Safety
/// Supply two distinct, exclusive initialized jobs. The parent takes over
/// the part's binning work. Retain the part's CL storage and all referenced
/// BOs through parent completion. Keep BO metadata stable and grant write
/// access to the parent wrappers' synchronization flags and both jobs' CLs.
pub(crate) unsafe fn call(raw: *mut Job, called: *mut Job) -> bool {
    if raw == called {
        return false;
    }
    // SAFETY: Caller and called job remain exclusively accessible throughout encoding.
    let (job, part) = unsafe { (&mut *raw, &mut *called) };
    if !job.can_call(part) {
        return false;
    }
    // SAFETY: Both surfaces have retained BOs. Test their GPU identities,
    // since two independently owned wrappers may share an allocation.
    if unsafe { (*job.color.bo).handle != (*part.rt[0].surf.bo).handle } {
        return false;
    }
    let Some(current) = job.bos.get(..job.bo_count as usize) else {
        return false;
    };
    let Some(incoming) = part.bos.get(..part.bo_count as usize) else {
        return false;
    };
    // The parent supplies rendering and tile memory. Only the part's BCL,
    // indirect storage and external resources need to stay resident.
    let used = incoming
        .iter()
        .copied()
        .filter(|&bo| bo != part.rcl_bo && bo != part.tile_alloc && bo != part.tile_state);
    let mut count = current.len();
    for bo in used.clone() {
        // SAFETY: Both jobs retain the initialized prefixes of their BO lists.
        if !unsafe { super::render::contains(current, bo) } {
            count += 1;
        }
    }
    if count > job.bos.len() {
        return false;
    }

    for bo in used {
        // SAFETY: Read the retained part wrapper's immutable synchronization
        // requirement and update any matching parent wrappers exclusively.
        unsafe {
            if !(*bo).no_sync {
                for &known in &job.bos[..job.bo_count as usize] {
                    if (*known).handle == (*bo).handle {
                        (*known).no_sync = false;
                    }
                }
            }
            add_buffer(job, bo);
        }
    }
    // SAFETY: Both lists have reserved capacity, and neither is in GPU use.
    part.failed |= !unsafe { encode(&mut part.bcl, |cl| cl.return_from_sub_list()) };
    // SAFETY: The CLs belong to the unsubmitted part. Publish the upload
    // ranges and register the BCL relocation with the parent.
    let address = unsafe {
        (*part.bcl_bo).upload_bytes = part.bcl.offset().max(1);
        (*part.indirect_bo).upload_bytes = part.indirect.offset().max(1);
        add_buffer(job, part.bcl_bo);
        (*part.bcl_bo).offset.wrapping_add(part.draws_at)
    };
    // SAFETY: The parent BCL is separate exclusive storage before submission.
    job.failed |= !unsafe { encode(&mut job.bcl, |cl| cl.branch_to_sub_list(address)) };
    job.merge_coverage(part);
    !job.failed
}
