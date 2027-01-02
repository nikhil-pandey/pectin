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
