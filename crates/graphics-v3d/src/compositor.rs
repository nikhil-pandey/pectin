//! Access to the compositor's native device, command list and job storage.
//! The compositor owns the underlying records. Display completion can
//! wait on the stable IOKit client outside the compositor's queue lock.
//! Keep raw pointers at that boundary and interpret them only in this crate.
#![allow(
    unsafe_code,
    reason = "The native compositor owns these opaque records"
)]

use crate::abi::{Device, SubmitCl};
use crate::iokit::Client;
use crate::job::draw::Draw;
use crate::job::render::{DepthTarget, Job, Target};
use crate::{device_ffi, job_ffi};
use core::ffi::{CStr, c_void};
use core::mem::MaybeUninit;

pub use crate::device_ffi::{
    append_trace, now_ns, record_flush, record_latency, record_mfws, record_sync, tracing,
};
pub use crate::iokit::ffi::note_write;
pub use crate::iokit::monotonic_us;
pub use crate::job::Surface;
pub use crate::job::format::{BGRA8_UNORM, R8_UINT, RGBA16F};
#[cfg(native_window_test)]
pub use crate::offline_ffi::window;
pub use crate::shader::builder::Builder as ShaderBuilder;
pub use crate::shader::ffi::{RenderStorage, compile_compositor as compile_pipeline};
pub use crate::shader::{
    set_variable_location, set_variable_smooth, variable_mode, variable_width,
};

/// Stationary compositor storage. Setup initializes the selected backend
/// and owns its lifetime through all asynchronous submissions.
#[repr(transparent)]
pub struct DeviceStorage(MaybeUninit<Device>);

#[repr(transparent)]
pub struct ClientStorage(MaybeUninit<Client>);

impl DeviceStorage {
    /// # Safety
    /// Supply stationary device storage. Read the returned slot only after
    /// setup and keep the backend live through the end of each operation.
    pub const unsafe fn backend(storage: *mut Self) -> *const *mut c_void {
        // SAFETY: Take the field address without reading the device.
        unsafe { &raw const (*storage.cast::<Device>()).backend }
    }
}

/// Opaque, stationary mf_job_pool storage embedded in each submission slot.
/// Only the V3D job implementation accesses the pool's fields.
#[repr(transparent)]
pub struct PoolStorage(MaybeUninit<crate::job::render::Pool>);

/// Storage for the embedded mf_job. A parked byte copy still contains
/// pointers relative to the open batch and cannot be submitted in place.
#[repr(transparent)]
pub struct JobStorage(MaybeUninit<Job>);

/// Addresses within the open recording. A parked job must be restored to
/// this same address before reading its command lists or status fields.
pub struct JobFields {
    pub buffers: *const *mut c_void,
    pub count: *const u32,
    pub second_store: *const bool,
    pub second: *const bool,
    pub copy: *const bool,
    pub load: *const u32,
    pub color: *const [f32; 4],
    pub failed: *const bool,
}

impl JobStorage {
    /// # Safety
    /// Supply stationary, aligned job storage. Only read initialized fields
    /// under the compositor lock and limit BO access to the active prefix.
    pub const unsafe fn fields(storage: *mut Self) -> JobFields {
        let job = storage.cast::<Job>();
        // SAFETY: These raw projections borrow no bytes of the inactive job.
        unsafe {
            JobFields {
                buffers: (&raw const (*job).bos).cast(),
                count: &raw const (*job).bo_count,
                second_store: &raw const (*job).color1_store,
                second: &raw const (*job).color1_out,
                copy: &raw const (*job).has_copy,
                load: &raw const (*job).load,
                color: &raw const (*job).clear_color,
                failed: &raw const (*job).failed,
            }
        }
    }

    /// # Safety
    /// Own an initialized job exclusively. The encoder can trim trailing
    /// color targets when the retained pass has empty attachment slots.
    pub unsafe fn colors(&mut self) -> &mut [Target] {
        // SAFETY: Job creation validates the active prefix of its eight slots.
        let job = unsafe { self.0.assume_init_mut() };
        &mut job.rt[..job.nrt as usize]
    }

    /// # Safety
    /// Own the initialized job exclusively through this store update.
    pub unsafe fn aspects(&mut self) -> &mut [DepthTarget; 2] {
        // SAFETY: Both slots stay initialized even for an absent attachment.
        let job = unsafe { self.0.assume_init_mut() };
        &mut job.zs
    }
}

pub struct JobView {
    pub buffers: *const *const c_void,
    pub count: u32,
    pub failed: bool,
    pub second_store: bool,
    pub copy: bool,
}

/// # Safety
/// Supply stationary open and selected job storage under the queue lock.
/// The selected job supplies the initialized BO prefix. The open job
/// supplies the status flags, including when the selected job is parked.
/// Finish using the prefix before either job can move or be destroyed.
pub unsafe fn job_view(open: *const JobStorage, selected: *const JobStorage) -> JobView {
    let open = open.cast::<Job>();
    let selected = selected.cast::<Job>();
    // SAFETY: Only project the two jobs' initialized fields. The buffer
    // list can still contain pointers into the original open batch.
    unsafe {
        JobView {
            buffers: (&raw const (*selected).bos).cast(),
            count: (*selected).bo_count,
            failed: (*open).failed,
            second_store: (*open).color1_store,
            copy: (*open).has_copy,
        }
    }
}

mod target;
pub use target::PipelineTarget;

/// Build a description without accessing the borrowed mf_bo.
pub fn raster(
    bo: *mut c_void,
    offset: u32,
    width: u32,
    height: u32,
    pitch: u32,
    format: u32,
) -> Surface {
    crate::job::raster_surface(bo.cast(), offset, width, height, pitch, format)
}

/// # Safety
/// Supply a live device, exclusive stationary job, retired pool, initialized
/// targets and either null or four clear floats. Retain all BOs through
/// completion. The descriptors and color themselves are copied on entry.
pub unsafe fn begin_pooled(
    dev: *mut c_void,
    job: *mut c_void,
    pool: *mut c_void,
    color: *const Surface,
    second: *const Surface,
    load: u32,
    clear: *const [f32; 4],
) -> bool {
    // SAFETY: The caller holds the idle slot and recording exclusively.
    unsafe {
        job_ffi::setup::begin_color(
            dev.cast(),
            job.cast(),
            pool.cast(),
            color,
            second,
            load,
            clear,
        )
    }
}

/// # Safety
/// Hold an exclusive job initialized by begin_pooled.
pub unsafe fn configure_pooled(job: *mut c_void, paired: bool, bbox: bool, tile_cover: bool) {
    // SAFETY: The caller has exclusive access after a successful begin.
    let job = unsafe { &mut *job.cast::<Job>() };
    job.color1_out = paired;
    job.render_bbox_only = bbox;
    job.tile_cover = tile_cover;
}

/// # Safety
/// Supply the exclusive active color job selected for a replacement clear.
/// The target and its BOs must remain live through submission.
pub unsafe fn replace_clear(job: *mut c_void, color: [f32; 4]) {
    const LOAD_CLEAR: u32 = 2; // MF_LOAD_CLEAR
    let job = job.cast::<Job>();
    // SAFETY: Only the load action, bounding-box flag and clear color change.
    unsafe {
        (*job).load = LOAD_CLEAR;
        (*job).render_bbox_only = false;
        (*job).clear_color = color;
    }
}

/// # Safety
/// Supply an exclusive recording, a copy surface with BO retained through
/// completion, and a disjoint array of count initialized mf_rect entries.
pub unsafe fn copy_scanout(
    job: *mut c_void,
    copy: *const Surface,
    rects: *const c_void,
    count: u32,
    standalone: bool,
) -> bool {
    // SAFETY: Only the copy's BO is retained beyond this call.
    unsafe { job_ffi::render::copy_target(job.cast(), copy, rects.cast(), count, standalone) }
}

/// Bytes required by a cropped RGBA16F texture in the TFU destination slot.
pub fn blur_uif_bytes(width: u32, height: u32) -> u32 {
    crate::job::uif_size(width, height, crate::job::format::RGBA16F)
}

/// # Safety
/// Lend a live device with a synchronous TFU backend and a ready raster
/// source. The slot's exclusive mf_bo must fit the cropped RGBA16F image.
/// Keep both BOs live during the copy and the output through the last draw.
pub unsafe fn copy_blur(dev: *mut c_void, src: &Surface, bo: *mut c_void) -> Option<Surface> {
    let dst = crate::job::uif_surface(bo.cast(), 0, src.width, src.height, RGBA16F);
    // SAFETY: Both BOs have stable metadata during transfer preparation.
    let (input, output) = unsafe { (src.bo.as_ref()?, dst.bo.as_ref()?) };
    let transfer = pectin_graphics_layout::transfer::transfer(src, &dst, input, output)?;
    transfer.record_sync(crate::device_ffi::record_sync);
    // SAFETY: Producer waits retired outstanding writes. The slot remains
    // unavailable to other GPU or CPU users until submission returns.
    unsafe { job_ffi::submit_tfu(dev.cast(), &transfer.submit) }.then_some(dst)
}

/// # Safety
/// Lend exclusive mf_device storage and a matching immutable mf_backend_ops
/// and backend through teardown. Callbacks may not reenter initialization.
pub unsafe fn initialize(dev: *mut c_void, ops: *const c_void, backend: *mut c_void) -> bool {
    // SAFETY: The caller supplies the native records and their lifetimes.
    unsafe { device_ffi::initialize(dev.cast(), ops.cast(), backend) }
}

/// # Safety
/// Lend exclusive mf_device and mf_iokit storage through teardown. Retain
/// the borrowed connection until all uses end and supply null or a writable
/// FILE for the probe. Keep the environment stable during attachment.
pub unsafe fn initialize_iokit(
    dev: *mut c_void,
    client: *mut c_void,
    connection: u32,
    log: *mut c_void,
) -> bool {
    // SAFETY: Attach initializes the borrowed client before device probing.
    unsafe {
        crate::iokit::ffi::attach(client.cast(), connection, log)
            && device_ffi::initialize(dev.cast(), crate::iokit::ffi::IOKIT.table, client)
    }
}

/// # Safety
/// Lend a live mf_device for configuring the user's shader cache.
pub unsafe fn use_user_cache(dev: *mut c_void) -> bool {
    // SAFETY: The compositor owns this initialized device under its lock.
    unsafe { crate::shader::ffi::use_user_cache(dev.cast()) }
}

/// # Safety
/// Lend an initialized mf_device and a terminated path through configuration.
pub unsafe fn set_cache_directory(dev: *mut c_void, directory: *const core::ffi::c_char) -> bool {
    // SAFETY: The device owns the cache, which copies the path synchronously.
    unsafe { crate::shader::ffi::set_cache_directory(dev.cast(), directory) }
}

/// # Safety
/// Supply stationary mf_device storage with stable ops and backend fields.
/// Only the built-in IOKit table identifies a borrowed mf_iokit client.
pub unsafe fn iokit_client(dev: *const c_void) -> *mut c_void {
    let dev = dev.cast::<Device>();
    // SAFETY: Only inspect the table identity, including before attachment.
    if core::ptr::eq(unsafe { (*dev).ops }, crate::iokit::ffi::IOKIT.table) {
        // SAFETY: The matching built-in device has a live backend.
        unsafe { (*dev).backend }
    } else {
        core::ptr::null_mut()
    }
}

/// # Safety
/// Supply the same device and live backend as iokit_client.
pub unsafe fn asynchronous(dev: *const c_void) -> bool {
    // SAFETY: The device is stationary through this query.
    let client = unsafe { iokit_client(dev) }.cast::<Client>();
    // SAFETY: A non-null result is a live client with a fixed queue version.
    !client.is_null() && unsafe { (*client).has_v2 }
}

/// # Safety
/// Supply a live mf_device and backend. The backend must return an
/// initialized allocation or retain nothing on failure. Release a non-null
/// result on the same device after its last GPU use.
pub unsafe fn create_buffer(
    dev: *mut c_void,
    bytes: u32,
    name: &CStr,
    mapped: bool,
) -> *mut c_void {
    // SAFETY: The name is borrowed only through allocation and the name copy.
    unsafe { device_ffi::allocate_buffer(dev.cast(), bytes, name.as_ptr(), mapped).cast() }
}

/// # Safety
/// Return exclusive ownership of a retired mf_bo to its live mf_device.
pub unsafe fn destroy_buffer(dev: *mut c_void, buffer: *mut c_void) {
    // SAFETY: No command list or mapping user still borrows the allocation.
    unsafe { device_ffi::release_buffer(dev.cast(), buffer.cast()) }
}

/// # Safety
/// Lend a successfully initialized mf_iokit for the duration of the query.
pub unsafe fn client_info(client: *const c_void) -> (u32, u32, bool) {
    // SAFETY: These fields stay fixed after attaching to the user client.
    let client = unsafe { &*client.cast::<Client>() };
    // drivers/gpu/jobs.h checks ver and total_qpus at offsets 28 and 36.
    (
        client.info.details[0],
        client.info.details[2],
        client.has_v2,
    )
}

/// # Safety
/// Supply live mf_iokit storage with an initialized last_kr atomic.
pub unsafe fn last_kr(client: *const c_void) -> u32 {
    // SAFETY: A display completion can update this field concurrently.
    unsafe {
        (*client.cast::<Client>())
            .last_kr
            .load(core::sync::atomic::Ordering::Relaxed)
    }
}

/// Return this wait's fault directly. Another completion can overwrite the
/// client's shared diagnostic before the waiting thread gets to read it.
///
/// # Safety
/// Lend an initialized mf_iokit for the duration of the wait. Retain every
/// submitted BO until its last GPU use ends, even on a timeout.
pub unsafe fn wait_seqno(client: *mut c_void, seqno: u64) -> Result<(), u32> {
    // SAFETY: The client remains live throughout the synchronous wait.
    unsafe { &*client.cast::<Client>() }
        .wait_seqno(seqno)
        .map_err(|error| error.fault)
}

/// # Safety
/// Supply the handle and size of a BO retained by this live mf_iokit.
/// Complete prior CPU or GPU writes before synchronizing for its next reader.
pub unsafe fn cache_sync(client: *mut c_void, handle: u32, size: u32) -> bool {
    // SAFETY: The caller retains the client and BO through the sync.
    unsafe { &*client.cast::<Client>() }.cache_sync(handle, size)
}

/// # Safety
/// Lend a live, initialized mf_job without mutation during the query.
pub unsafe fn has_room(job: *const c_void, bcl: u32, indirect: u32) -> bool {
    // SAFETY: Only the job's control-list state is inspected.
    unsafe { &*job.cast::<Job>() }.has_room(bcl, indirect)
}

/// # Safety
/// Lend an immutable, initialized mf_job. Supply a readable mf_rect
/// if that job has usable tile coverage.
pub unsafe fn job_touches(job: *const c_void, rect: *const c_void) -> bool {
    // SAFETY: The caller retains the job and any required rectangle.
    unsafe { job_ffi::render::touches(&*job.cast(), rect.cast()) }
}

/// # Safety
/// The caller owns a stationary recording and its command mappings. Fill
/// only the checked 2D prefix of the zeroed mf_draw, retaining no pointer
/// to it. All referenced BOs and shaders must survive GPU completion.
pub unsafe fn encode_draw(job: *mut c_void, fill: impl FnOnce(*mut c_void)) -> bool {
    let mut draw = MaybeUninit::<Draw>::uninit();
    // SAFETY: Initialize in place, including padding within unused samplers.
    // Zero is valid for the native pointer, numeric and boolean fields.
    unsafe { draw.as_mut_ptr().write_bytes(0, 1) };
    fill(draw.as_mut_ptr().cast());
    // SAFETY: The prefix now describes a complete 2D draw. The 3D tail
    // remains zero and the exclusive job is disjoint from this local record.
    unsafe { job_ffi::draw::encode(&mut *job.cast(), draw.assume_init_ref()) }
}

/// # Safety
/// Lend the exclusive recording and disjoint mf_rect arrays of the given
/// lengths. Empty lists may be null.
pub unsafe fn cover_job(
    job: *mut c_void,
    touch: *const c_void,
    touched: u32,
    full: *const c_void,
    covered: u32,
) {
    // SAFETY: Only the provided rectangle prefixes are borrowed during coverage.
    unsafe { job_ffi::render::cover(job.cast(), touch.cast(), touched, full.cast(), covered) }
}

/// # Safety
/// Supply a successfully encoded conversion and a separate damage list of
/// count initialized mf_rect records. Retain the second target until completion.
pub unsafe fn store_scanout(job: *mut c_void, damage: *const c_void, count: u32) {
    // SAFETY: The conversion has additional touched tiles and no full overwrites.
    unsafe { cover_job(job, damage, count, core::ptr::null(), 0) };
    // SAFETY: The caller still has exclusive access to the conversion job.
    unsafe { (*job.cast::<Job>()).color1_store = true };
}

/// The queue owns the encoded descriptor after it releases the recording.
/// The underlying BOs remain with the pool until the GPU finishes.
pub struct Submission {
    list: SubmitCl,
    pub sync_bytes: u64,
    pub copy_only: bool,
}

/// # Safety
/// Lend an initialized mf_job before its encoding attempt. Record the job
/// even when the subsequent command list overflows.
pub unsafe fn measure_job(job: *const c_void) -> (u64, i32) {
    // SAFETY: The closed recording remains stationary during measurement.
    let job = unsafe { &*job.cast::<Job>() };
    let target = u64::from(job.width) * u64::from(job.height);
    let render = job.render_pixels();
    let load = job.load as i32;
    device_ffi::record_job(target, render, load);
    (render, load)
}

/// # Safety
/// Lend a stationary, initialized mf_job and its writable command lists
/// exclusively. Retain every referenced BO through completion and keep
/// the upload fields exclusive while encoding.
pub unsafe fn end_job(job: *mut c_void) -> Option<Submission> {
    let mut list = MaybeUninit::uninit();
    let job = job.cast::<Job>();
    // SAFETY: The initialized input and fresh output are disjoint.
    if !unsafe { job_ffi::finish::end(job, list.as_mut_ptr()) } {
        return None;
    }
    // SAFETY: A successful encoding initialized the entire list and its
    // counters. Snapshot these fields before the caller destroys the job.
    unsafe {
        Some(Submission {
            list: list.assume_init(),
            sync_bytes: (*job).perf_sync_bytes,
            copy_only: (*job).copy_only,
        })
    }
}

/// # Safety
/// Supply distinct, exclusive initialized mf_job records. Retain the part's
/// CL storage and BOs through parent completion, with stable BO metadata and
/// exclusive access to the parent's synchronization flags and both CLs.
pub unsafe fn attach_job(job: *mut c_void, part: *mut c_void) -> Option<u32> {
    let part = part.cast::<Job>();
    // SAFETY: Both jobs are disjoint and their owners retain all storage.
    if unsafe { job_ffi::setup::call(job.cast(), part) } {
        // SAFETY: The part remains live after successful attachment.
        Some(unsafe { (*part).draw_count })
    } else {
        None
    }
}

/// # Safety
/// Return an exclusive mf_job after its final GPU use. Pooled storage
/// belongs to the pool owner and must survive pending submissions.
pub unsafe fn destroy_job(job: *mut c_void) {
    // SAFETY: Only non-pooled storage owned by the job is released here.
    unsafe { job_ffi::render::destroy(&mut *job.cast()) }
}

fn skip_pre_sync(mask: u64, index: usize) -> bool {
    index < u64::BITS as usize && mask & (1u64 << index) != 0
}

#[cfg(native_window_test)]
pub fn check_draw_dependencies() -> bool {
    // SAFETY: SubmitCl is a plain native command descriptor. Zero denotes
    // an empty submission with no flags, addresses, handles or upload sizes.
    let mut list: SubmitCl = unsafe { core::mem::zeroed() };
    list.bo_handles[..3].copy_from_slice(&[12, 37, 37]);
    list.bo_handle_count = 2;
    list.prefer_userspace_sync = true;
    list.bo_nosync_mask = 2;
    let mut next = Submission {
        list,
        sync_bytes: 0,
        copy_only: false,
    };
    if !next.needs_wait(37, true, false)
        || next.needs_wait(37, false, false)
        || next.needs_wait(37, true, true)
    {
        return false;
    }
    // The second alias requires a CPU wait even after an exempt entry.
    next.list.bo_handle_count = 3;
    if !next.needs_wait(37, true, true) {
        return false;
    }
    next.list.prefer_userspace_sync = false;
    !next.needs_wait(37, true, true) && skip_pre_sync(1 << 63, 63) && !skip_pre_sync(u64::MAX, 64)
}

impl Submission {
    pub fn user_sync(&self) -> bool {
        self.list.prefer_userspace_sync
    }

    /// A pending render only needs a wait if the CPU must service the shared BO.
    pub fn needs_wait(&self, handle: u32, userspace_post: bool, no_post_sync: bool) -> bool {
        let post = userspace_post && !no_post_sync;
        self.user_sync()
            && self
                .list
                .bo_handles
                .iter()
                .take(self.list.bo_handle_count as usize)
                .enumerate()
                .any(|(i, &bo)| {
                    bo == handle && (post || !skip_pre_sync(self.list.bo_nosync_mask, i))
                })
    }

    /// # Safety
    /// Supply a live mf_device with a synchronous CL backend. Retain the
    /// BOs without conflicting access until submission and sync finish.
    pub unsafe fn submit_cl(&self, dev: *mut c_void) -> bool {
        // SAFETY: The backend retains no pointer to the command record.
        unsafe { job_ffi::finish::submit(dev.cast(), &self.list) }
    }

    /// # Safety
    /// Lend a live mf_iokit. Retain all BOs without conflicting CPU or GPU
    /// access through retirement and any post-sync indicated by the output.
    pub unsafe fn submit_cl_async(&self, client: *mut c_void, post: &mut bool) -> u64 {
        // SAFETY: The queue copies the command descriptor while it is borrowed.
        unsafe { &*client.cast::<Client>() }.submit_cl_async(&self.list, post)
    }
}
