//! Device setup and synchronous observations for the desktop compositor workload.

use super::Offline;
use crate::device::Counters;
use crate::device_ffi;
use crate::iokit::{Client, ffi};
use core::ffi::c_void;
use core::mem::MaybeUninit;
use std::boxed::Box;

// SAFETY: The platform C library keeps stdout open throughout the workload.
unsafe extern "C" {
    #[cfg_attr(target_vendor = "apple", link_name = "__stdoutp")]
    static stdout: *mut c_void;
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

pub fn shader_cache() -> (u32, u32, u32) {
    let mut counters = MaybeUninit::<Counters>::uninit();
    // SAFETY: The frame lock protects a complete snapshot into fresh storage.
    unsafe {
        device_ffi::take_counters(counters.as_mut_ptr());
        counters.assume_init().shader_cache()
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
    use crate::decoder::{Stats, validate_record};
    // SAFETY: The workload serializes access to both devices and the log.
    let log = unsafe { &*backend.cast::<Offline>() };
    if index >= log.cl_count {
        return None;
    }
    let job = log.cl.get(index as usize)?.as_ptr();
    let buffers = &log.buffers.bos[..log.buffers.bo_count as usize];
    let mut stats = Stats::default();
    // SAFETY: The recorded job and buffer prefix remain resident throughout
    // synchronous validation. The native decoder reads only submitted fields.
    let errors = unsafe { validate_record(device.cast(), job, buffers, &mut stats, stdout) };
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
