//! Device setup and synchronous observations for the desktop compositor workload.

use super::Offline;
use crate::device::Counters;
use crate::device_ffi;
use crate::iokit::{Client, ffi};
use core::ffi::c_void;
use core::mem::MaybeUninit;
pub use pectin_graphics_layout::image::decode_half;
use std::boxed::Box;

// SAFETY: The platform C library keeps stdout open throughout the workload.
unsafe extern "C" {
    #[cfg_attr(target_vendor = "apple", link_name = "__stdoutp")]
    static stdout: *mut c_void;
}

/// Allocate the workload's process-lifetime device, matching the zeroed
/// storage used by the native application before backend initialization.
pub fn allocation_device() -> *mut c_void {
    Box::into_raw(Box::<crate::abi::Device>::new_zeroed()).cast()
}

/// # Safety
/// The idle offline device must retain the mapped staging buffers for
/// the complete texture, including the most recent sparse update.
pub unsafe fn current_texture(backend: *const c_void, pixels: &[u32]) -> bool {
    // SAFETY: The offline workload serializes allocation and submission.
    let log = unsafe { &*backend.cast::<Offline>() };
    let mut current = false;
    for &ptr in &log.buffers.bos[..log.buffers.bo_count as usize] {
        // SAFETY: The published prefix holds live allocations or null slots.
        if let Some(bo) = unsafe { ptr.as_ref() }
            && bo.name.starts_with(b"mfws_big_cache\0")
            && !bo.map.is_null()
            && bo.size as usize >= core::mem::size_of_val(pixels)
        {
            // SAFETY: The mapped texture is word-aligned and fully staged.
            current = unsafe { core::slice::from_raw_parts(bo.map.cast::<u32>(), pixels.len()) }
                == pixels;
        }
    }
    current
}

/// # Safety
/// Lend the exclusive process-wide mf_device before its first allocation.
/// Keep the connection open until all GPU jobs and CPU checks finish.
pub unsafe fn hardware(device: *mut c_void) -> Option<u32> {
    let client = Box::leak(Box::<Client>::new_uninit()).as_mut_ptr();
    // SAFETY: Both the backend table and newly opened client live until
    // process exit. Reading the connection requires a successful open.
    unsafe {
        if !ffi::open(client, stdout)
            || !device_ffi::initialize(device.cast(), ffi::IOKIT.table, client.cast())
        {
            return None;
        }
        Some((*client).conn)
    }
}

/// # Safety
/// Lend an initialized offline backend between synchronous submissions.
pub unsafe fn submissions(backend: *const c_void) -> u32 {
    // SAFETY: No concurrent writer can change the published count.
    unsafe { (*backend.cast::<Offline>()).cl_count }
}

fn snapshot() -> Counters {
    let mut counters = MaybeUninit::<Counters>::uninit();
    // SAFETY: The frame lock protects a complete snapshot into fresh storage.
    unsafe {
        device_ffi::take_counters(counters.as_mut_ptr());
        counters.assume_init()
    }
}

/// # Safety
/// Lend a live, initialized mf_bo. Keep it allocated until all users of
/// its handle and GPU address have retired.
pub unsafe fn identity(buffer: *const c_void) -> (u32, u32) {
    let bo = buffer.cast::<crate::abi::Buffer>();
    // SAFETY: Allocation initializes both fields before publishing the BO.
    unsafe { ((*bo).handle, (*bo).offset) }
}

/// Return the no-sync bit for the first occurrence of the requested handle.
///
/// # Safety
/// Lend an idle offline backend with initialized handle prefixes for all
/// published records. The log can contain uninitialized command list tails.
pub unsafe fn no_sync(backend: *const c_void, index: u32, handle: u32) -> Option<bool> {
    // SAFETY: No writer can publish or overwrite a record during this read.
    let log = unsafe { &*backend.cast::<Offline>() };
    if index >= log.cl_count {
        return None;
    }
    let job = log.cl.get(index as usize)?.as_ptr();
    // SAFETY: The published record supplies its count and synchronization mask.
    let (count, mask) = unsafe { ((*job).bo_handle_count as usize, (*job).bo_nosync_mask) };
    if count > crate::abi::MAX_JOB_BOS {
        return None;
    }
    // SAFETY: Only the used prefix is initialized, and its length was bounded above.
    let handles =
        unsafe { core::slice::from_raw_parts((&raw const (*job).bo_handles).cast::<u32>(), count) };
    let slot = handles.iter().position(|&h| h == handle)?;
    Some(mask & (1u64 << slot) != 0)
}

#[derive(Default)]
pub struct Scanout {
    pub draws: u32,
    pub shaders: u32,
    pub supertiles: u32,
    pub loads: u32,
    pub stores: u32,
    pub first_load: u32,
    pub targets: [u32; 2],
}

/// # Safety
/// Supply the allocation device and shared offline log between submissions.
/// Decode before the next job can reuse command buffers or release mappings.
pub unsafe fn scanout(device: *mut c_void, backend: *const c_void, index: u32) -> Option<Scanout> {
    // SAFETY: The workload serializes access to both devices and the log.
    let log = unsafe { &*backend.cast::<Offline>() };
    if index >= log.cl_count {
        return None;
    }
    let job = log.cl.get(index as usize)?.as_ptr();
    let buffers = &log.buffers.bos[..log.buffers.bo_count as usize];
    // SAFETY: The recorded job and buffer prefix remain resident throughout
    // synchronous validation. The decoder reads only submitted fields.
    let (errors, stats) = unsafe { crate::decoder::validate(device.cast(), job, buffers, stdout) };
    (errors == 0).then_some(Scanout {
        draws: stats.draws,
        shaders: stats.shader_records,
        supertiles: stats.supertiles,
        loads: stats.loads,
        stores: stats.stores,
        first_load: stats.load_addr[0],
        targets: [stats.store_addr[0], stats.store_addr[1]],
    })
}

pub fn shader_cache() -> (u32, u32, u32) {
    snapshot().shader_cache()
}

pub fn reset_metrics() {
    // SAFETY: Null discards the previous frame under the counter lock.
    unsafe { device_ffi::take_counters(core::ptr::null_mut()) };
}

pub struct Metrics {
    pub jobs: u32,
    pub sync_bytes: u64,
    pub transfers: u32,
    pub transfer_ns: u64,
}

pub fn metrics() -> Metrics {
    let (jobs, sync_bytes, transfers, transfer_ns) = snapshot().window_metrics();
    Metrics {
        jobs,
        sync_bytes,
        transfers,
        transfer_ns,
    }
}

/// # Safety
/// Supply an initialized, mapped allocation and respect its live range,
/// GPU ownership and CPU aliasing rules when accessing the returned address.
pub unsafe fn mapping(buffer: *mut c_void) -> *mut c_void {
    // SAFETY: The driver initializes the stable mapping before publication.
    unsafe { (*buffer.cast::<crate::abi::Buffer>()).map }
}

pub struct Upload {
    pub name: [u8; 32],
    pub size: u32,
    pub bytes: u32,
}

impl Upload {
    pub fn label(&self) -> &[u8] {
        self.name.split(|&b| b == 0).next().unwrap_or_default()
    }
}

/// # Safety
/// Lend the idle offline log immediately following the workload's flush.
/// All listed buffers must be live and the large upload pool CPU-readable.
pub unsafe fn uploads(
    backend: *const c_void,
) -> Option<(std::vec::Vec<Upload>, std::vec::Vec<u32>)> {
    use std::vec::Vec;
    // SAFETY: The process owns the published records and allocation prefix.
    let log = unsafe { &*backend.cast::<Offline>() };
    let job = log.cl.get(log.cl_count.checked_sub(1)? as usize)?.as_ptr();
    let buffers = &log.buffers.bos[..log.buffers.bo_count as usize];
    // SAFETY: The count and used handle and upload-byte prefixes have been
    // submitted. Do not read any padding or the remaining slots.
    let count = unsafe { (*job).bo_handle_count as usize };
    if count > crate::abi::MAX_JOB_BOS {
        return None;
    }
    let mut named = Vec::new();
    for slot in 0..count {
        // SAFETY: Both parallel arrays contain this submitted slot.
        let (handle, bytes) = unsafe { ((*job).bo_handles[slot], (*job).bo_upload_bytes[slot]) };
        for &ptr in buffers {
            // SAFETY: The idle allocation table holds live pointers or null.
            if let Some(bo) = unsafe { ptr.as_ref() }
                && bo.handle == handle
            {
                named.push(Upload {
                    name: bo.name,
                    size: bo.size,
                    bytes,
                });
            }
        }
    }
    let mut first_words = Vec::new();
    for &ptr in buffers {
        // SAFETY: The large texture staging pages are mapped and each was
        // filled with at least one pixel before the frame was flushed.
        unsafe {
            if let Some(bo) = ptr.as_ref()
                && bo.name.starts_with(b"mfws_upload_lg\0")
            {
                first_words.push(bo.map.cast::<u32>().read());
            }
        }
    }
    Some((named, first_words))
}

pub fn half(value: f32) -> u16 {
    crate::job::target::half(value)
}

/// # Safety
/// Supply the workload's IOKit device and a mapped BO from the same
/// connection. Finish all CPU writes before synchronizing it for GPU access.
pub unsafe fn sync(device: *mut c_void, buffer: *const c_void) -> bool {
    let device = device.cast::<crate::abi::Device>();
    // SAFETY: Only the initialized IOKit backend and the retained allocation
    // are lent to the built-in synchronous operation.
    unsafe {
        ffi::IOKIT
            .sync
            .is_some_and(|sync| sync((*device).backend, buffer.cast()))
    }
}
