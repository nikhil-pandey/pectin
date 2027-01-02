//! The Metal compiler borrows its device and current IOKit connection under
//! the compiler lock. The mip-cache workload scripts only the six queue operations.
#![allow(
    unsafe_code,
    reason = "The compiler lends native device slots, command records and BOs under its lock"
)]

use super::{Client, ffi};
use crate::abi::{Buffer, Device, SubmitTfu};
use crate::job_ffi::{self, finish::RenderCommands};
use core::ffi::c_void;
use core::sync::atomic::Ordering::Relaxed;

#[cfg(all(feature = "compiler-test", feature = "hosted"))]
pub mod mip;

/// The compiler identifies its active IOKit client by table address, including
/// when a fixture supplies an independently opened user client.
pub fn iokit_operations() -> *const c_void {
    core::ptr::from_ref(ffi::IOKIT.table).cast()
}

/// Addresses of the compiler's stationary device and client slot. Only
/// operations performed under its lock may dereference either pointer.
pub struct RenderQueue {
    device: *mut Device,
    client: *const *mut Client,
}

impl RenderQueue {
    /// Record the device address before initialization. The active client
    /// can change when the compiler installs a different backend.
    pub const fn new(
        device: *mut crate::compositor::DeviceStorage,
        client: *const *mut c_void,
    ) -> Self {
        Self {
            device: device.cast(),
            client: client.cast(),
        }
    }

    /// # Safety
    /// Hold the compiler lock through the active client check.
    pub unsafe fn has_client(&self) -> bool {
        // SAFETY: The locked compiler retains the slot even when empty.
        unsafe { !(*self.client).is_null() }
    }

    /// # Safety
    /// Hold the compiler lock with an active client and a newly queued pass.
    pub unsafe fn add_render(&self) {
        // SAFETY: The locked client remains live during this atomic update.
        unsafe { (**self.client).render_pending.fetch_add(1, Relaxed) };
    }

    /// # Safety
    /// Hold the compiler lock while retiring one previously queued pass.
    pub unsafe fn remove_render(&self) {
        // SAFETY: The same client retains this pass's pending reference.
        unsafe { (**self.client).render_pending.fetch_sub(1, Relaxed) };
    }

    /// # Safety
    /// Hold the compiler lock with an active client through retirement.
    pub unsafe fn clear_fault(&self) {
        // SAFETY: The client owns a live atomic fault slot.
        unsafe { (**self.client).last_fault.store(0, Relaxed) };
    }

    /// # Safety
    /// Hold the compiler lock with an active client through retirement.
    pub unsafe fn last_fault(&self) -> u32 {
        // SAFETY: No other thread can replace the active client.
        unsafe { (**self.client).last_fault.load(Relaxed) }
    }

    /// # Safety
    /// Hold the compiler lock so the active client cannot be replaced.
    pub unsafe fn queued_compute(&self) -> bool {
        // SAFETY: A non-null slot retains the client's queue capability.
        unsafe {
            let client = *self.client;
            !client.is_null() && (*client).queued_compute
        }
    }

    /// # Safety
    /// Hold the compiler lock and retain the active client, if any. The
    /// render count can change independently of the compiler lock.
    pub unsafe fn compute_overlap(&self) -> (bool, bool) {
        // SAFETY: The locked slot points to a live client or is null for
        // a different backend. Read the queue capability only if needed.
        unsafe {
            let client = *self.client;
            let pending = !client.is_null() && (*client).render_pending.load(Relaxed) != 0;
            (pending, pending && (*client).queued_compute)
        }
    }

    /// # Safety
    /// The compiler lock must pin the client slot through this read.
    pub unsafe fn last_status(&self) -> u32 {
        // SAFETY: Other submitters may update the live atomic concurrently.
        unsafe {
            let client = *self.client;
            if client.is_null() {
                0
            } else {
                crate::compositor::last_kr(client.cast())
            }
        }
    }

    /// # Safety
    /// The compiler lock must pin the client slot through this read.
    pub unsafe fn last_job_us(&self) -> u64 {
        // SAFETY: Other submitters may update the live atomic concurrently.
        unsafe {
            let client = *self.client;
            if client.is_null() {
                0
            } else {
                (*client).last_job_us.load(Relaxed)
            }
        }
    }

    /// # Safety
    /// Hold the compiler lock and retain the submitting client and buffers
    /// through the wait, including after a timeout.
    pub unsafe fn wait(&self, sequence: u64) -> bool {
        // SAFETY: The locked connection stays live through this wait.
        unsafe {
            let client = *self.client;
            #[cfg(all(feature = "compiler-test", feature = "hosted"))]
            if let Some(result) = mip::wait(client, sequence) {
                return result;
            }
            (*client).wait_seqno(sequence).is_ok()
        }
    }

    /// # Safety
    /// Hold the compiler lock and retain the client and buffer until the
    /// last writer has finished.
    pub unsafe fn wait_writer(&self, handle: u32) -> bool {
        // SAFETY: The compiler holds the current connection through the wait.
        unsafe {
            let client = *self.client;
            #[cfg(all(feature = "compiler-test", feature = "hosted"))]
            if let Some(result) = mip::writer(client, handle) {
                return result;
            }
            (*client).wait_writer(handle)
        }
    }

    /// # Safety
    /// Hold the compiler lock. The handle must be writable by this receipt.
    pub unsafe fn note_write(&self, handle: u32, sequence: u64) {
        #[cfg(all(feature = "compiler-test", feature = "hosted"))]
        if mip::note(handle, sequence) {
            return;
        }
        ffi::note_write(handle, sequence);
    }

    /// # Safety
    /// Hold the compiler lock with a live device and retained source BO.
    /// Complete previous writes before requesting GPU access.
    pub unsafe fn sync(&self, buffer: *const Buffer) -> bool {
        // SAFETY: Read the two immutable backend fields only. A copied
        // operation table may override synchronization independently.
        unsafe {
            let ops = &*(*self.device).ops;
            let backend = (*self.device).backend;
            match ops.builtin() {
                Some(builtin) => builtin.sync.is_none_or(|sync| sync(backend, buffer)),
                None => ops.bo_sync.is_none_or(|sync| sync(backend, buffer)),
            }
        }
    }

    /// # Safety
    /// Hold the compiler lock with a live device and, for queued work, a
    /// connected IOKit client. Retain all buffers without conflicting access
    /// through completion.
    pub unsafe fn transfer(&self, job: &SubmitTfu, queued: bool) -> u64 {
        // SAFETY: The backend copies the complete request before returning.
        unsafe {
            if !queued {
                return u64::from(job_ffi::submit_tfu(self.device, job));
            }
            let client = *self.client;
            #[cfg(all(feature = "compiler-test", feature = "hosted"))]
            if let Some(result) = mip::copy(client, job) {
                return result;
            }
            (*client).submit_tfu_async(job)
        }
    }

    /// # Safety
    /// Hold the compiler lock with a live device and a complete mf_submit_cl.
    /// Retain all BOs without conflicting access until this call returns.
    pub unsafe fn submit(&self, commands: &RenderCommands) -> bool {
        // SAFETY: Both the command descriptor and its device remain live.
        unsafe { job_ffi::finish::submit(self.device, &commands.0) }
    }

    /// # Safety
    /// Hold the compiler lock with a connected client, an initialized
    /// mf_submit_cl and a separate writable post flag. Retain the buffers
    /// until retirement and any required cache maintenance finish.
    pub unsafe fn enqueue(&self, commands: &RenderCommands, post: *mut bool) -> u64 {
        // SAFETY: The connection and command list are stable through submit.
        // Publish the post flag even when the returned receipt is zero.
        unsafe {
            let client = *self.client;
            #[cfg(all(feature = "compiler-test", feature = "hosted"))]
            if let Some(result) = mip::enqueue(client) {
                post.write(true);
                return result;
            }
            let mut required = false;
            let sequence = (*client).submit_cl_async(&commands.0, &mut required);
            post.write(required);
            sequence
        }
    }

    /// # Safety
    /// Hold the compiler lock with the submitting client, original
    /// mf_submit_cl and all its BOs through completion and post-sync.
    pub unsafe fn finish(&self, commands: *const c_void, sequence: u64, post: bool) -> bool {
        // SAFETY: The retiring pass retains the submitted descriptor.
        unsafe {
            let client = *self.client;
            #[cfg(all(feature = "compiler-test", feature = "hosted"))]
            if let Some(result) = mip::finish(client, sequence) {
                return result;
            }
            (*client).finish_cl(&*commands.cast(), sequence, post)
        }
    }
}
