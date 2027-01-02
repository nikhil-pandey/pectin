//! Job encoding and transfers using the layouts in graphics/v3d/mfv3d.h.

#![allow(
    unsafe_code,
    reason = "The job encoder uses borrowed descriptors and uninitialized GPU storage"
)]

#[cfg(not(test))]
use crate::abi::Device;
use crate::abi::SubmitTfu;
#[cfg(any(native_device_test, native_command_list))]
use crate::job::Surface;
#[cfg(native_device_test)]
use pectin_graphics_layout::image::Miptree;

#[cfg(native_device_test)]
pub(crate) fn write_miptree(
    out: &mut core::mem::MaybeUninit<Miptree>,
    width: u32,
    height: u32,
    format: u32,
    levels: u32,
) -> bool {
    let tree = Miptree::layout(width, height, format, levels);
    let valid = tree.is_some();
    // Initialize the entire output even on failure.
    out.write(tree.unwrap_or_default());
    valid
}

/// # Safety
/// Keep the source and destination BOs live through encoding and provide
/// separate, exclusively writable storage for an accepted descriptor.
#[cfg(any(native_device_test, native_command_list))]
pub(crate) unsafe fn encode_tfu(src: &Surface, dst: &Surface, out: *mut SubmitTfu) -> bool {
    // SAFETY: The owner keeps any non-null buffer records initialized and
    // shared read-only. Only the transfer metadata is used.
    let (Some(input), Some(output)) = (unsafe { (src.bo.as_ref(), dst.bo.as_ref()) }) else {
        return false;
    };
    let Some(transfer) = pectin_graphics_layout::transfer::transfer(src, dst, input, output) else {
        return false;
    };
    // SAFETY: The caller lends the entire output. Leave it untouched on rejection.
    unsafe { out.write(transfer.submit) }
    transfer.record_sync(crate::device_ffi::record_sync);
    true
}

#[cfg(not(test))]
/// # Safety
/// Supply a live device with a synchronous TFU backend. Both BOs must
/// cover the transfer and have no conflicting CPU or GPU access.
pub(crate) unsafe fn submit_tfu(dev: *mut Device, submit: &SubmitTfu) -> bool {
    // SAFETY: The backend borrows the descriptor only through submission.
    // A client-supplied table may override the built-in callbacks.
    unsafe {
        let ops = &*(*dev).ops;
        let backend = (*dev).backend;
        match ops.builtin() {
            Some(builtin) => (builtin.submit_tfu)(backend, submit),
            None => ops.submit_tfu.expect("backend has TFU")(backend, submit),
        }
    }
}

pub(crate) mod draw;
pub(crate) mod finish;
mod pack;
pub(crate) mod render;
pub(crate) mod setup;
