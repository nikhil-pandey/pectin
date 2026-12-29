//! The Metal compiler borrows its device and current IOKit connection under
//! the compiler lock. The comparison archive also accepts the six scripted
//! operations supplied by the mip cache workload.
#![allow(
    unsafe_code,
    reason = "The compiler lends native device slots, command records and BOs under its lock"
)]

use super::{Client, ffi};
use crate::abi::{Buffer, Device, SubmitCl, SubmitTfu};
use crate::job_ffi;
use core::ffi::c_void;
use core::mem::offset_of;

#[repr(C)]
struct Hooks {
    wait: unsafe extern "C" fn(*mut Client, u64) -> bool,
    writer: unsafe extern "C" fn(*mut Client, u32) -> bool,
    note: unsafe extern "C" fn(u32, u64),
    transfer: unsafe extern "C" fn(*mut Client, &SubmitTfu) -> u64,
    submit: unsafe extern "C" fn(*mut Client, *const SubmitCl, *mut bool) -> u64,
    finish: unsafe extern "C" fn(*mut Client, *const SubmitCl, u64, bool) -> bool,
}

#[repr(C)]
pub struct RenderQueue {
    device: *mut Device,
    client: *const *mut Client,
    hooks: Option<&'static Hooks>,
}

const _: () = {
    assert!(size_of::<Hooks>() == 48 && align_of::<Hooks>() == 8);
    assert!(offset_of!(Hooks, wait) == 0 && offset_of!(Hooks, writer) == 8);
    assert!(offset_of!(Hooks, note) == 16 && offset_of!(Hooks, transfer) == 24);
    assert!(offset_of!(Hooks, submit) == 32 && offset_of!(Hooks, finish) == 40);
    assert!(size_of::<RenderQueue>() == 24 && align_of::<RenderQueue>() == 8);
    assert!(offset_of!(RenderQueue, device) == 0 && offset_of!(RenderQueue, client) == 8);
    assert!(offset_of!(RenderQueue, hooks) == 16);
};

impl RenderQueue {
    /// # Safety
    /// Hold the compiler lock and retain the submitting client and buffers
    /// through the wait, including after a timeout.
    pub unsafe fn wait(&self, sequence: u64) -> bool {
        // SAFETY: The locked connection stays live through this wait.
        unsafe {
            let client = *self.client;
            #[cfg(feature = "compiler-test")]
            if let Some(hooks) = self.hooks {
                return (hooks.wait)(client, sequence);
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
            #[cfg(feature = "compiler-test")]
            if let Some(hooks) = self.hooks {
                return (hooks.writer)(client, handle);
            }
            (*client).wait_writer(handle)
        }
    }

    /// # Safety
    /// Hold the compiler lock. The handle must be writable by this receipt.
    pub unsafe fn note_write(&self, handle: u32, sequence: u64) {
        #[cfg(feature = "compiler-test")]
        if let Some(hooks) = self.hooks {
            // SAFETY: The scripted writer observes only these scalar values.
            return unsafe { (hooks.note)(handle, sequence) };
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
            #[cfg(feature = "compiler-test")]
            if let Some(hooks) = self.hooks {
                return (hooks.transfer)(client, job);
            }
            (*client).submit_tfu_async(job)
        }
    }

    /// # Safety
    /// Hold the compiler lock with a live device and a complete mf_submit_cl.
    /// Retain all BOs without conflicting access until this call returns.
    pub unsafe fn submit(&self, commands: *const c_void) -> bool {
        // SAFETY: Both the command descriptor and its device remain live.
        unsafe { job_ffi::finish::submit(self.device, &*commands.cast()) }
    }

    /// # Safety
    /// Hold the compiler lock with a connected client, an initialized
    /// mf_submit_cl and a separate writable post flag. Retain the buffers
    /// until retirement and any required cache maintenance finish.
    pub unsafe fn enqueue(&self, commands: *const c_void, post: *mut bool) -> u64 {
        // SAFETY: The connection and command list are stable through submit.
        // Publish the post flag even when the returned receipt is zero.
        unsafe {
            let client = *self.client;
            #[cfg(feature = "compiler-test")]
            if let Some(hooks) = self.hooks {
                return (hooks.submit)(client, commands.cast(), post);
            }
            let mut required = false;
            let sequence = (*client).submit_cl_async(&*commands.cast(), &mut required);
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
            #[cfg(feature = "compiler-test")]
            if let Some(hooks) = self.hooks {
                return (hooks.finish)(client, commands.cast(), sequence, post);
            }
            (*client).finish_cl(&*commands.cast(), sequence, post)
        }
    }
}
