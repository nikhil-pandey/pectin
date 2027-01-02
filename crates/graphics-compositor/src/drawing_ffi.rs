//! drawing.h interface. Inactive arguments, client rows and color program
//! tails may be uninitialized. Keep the native draw behind a raw pointer.
#![allow(
    unsafe_code,
    reason = "Native texture storage and synchronous compositor operations"
)]

mod blur;
mod client;
mod descriptor;
#[cfg(native_failure_test)]
pub(crate) mod failure_test;
mod frame;
pub(crate) mod inputs;
mod parameters;
mod render;
pub(crate) use render::submit_clear;
#[cfg(native_shared_jobs)]
pub mod shared;
mod surface;
#[cfg(native_window_test)]
mod window;
pub(crate) use surface::attach_scanout;

use crate::batch::SyncHistory;
use crate::drawing::{self, Fields, ResultCode, Tables, Texture, Textures};
use crate::order_ffi::Native;
use crate::recording::MAX_UPLOADS;
use crate::storage::{Binding, Client, Foreign, Handle, Snapshot, Storage, UploadPool, UploadSlot};
use crate::storage_ffi::UploadOps;
use core::ffi::c_char;
use core::ptr::NonNull;
pub(crate) use descriptor::Source;
use descriptor::{ClientDraw, Draw};

#[repr(C)]
struct Operations<'a> {
    order: &'a Native,
    foreign: *mut Foreign,
    synced: *const SyncHistory,
    uploads: *mut [Snapshot; MAX_UPLOADS],
    cache: *mut Snapshot,
    pool: *mut UploadPool,
    allocator: &'a UploadOps,
}

impl Operations<'_> {
    /// # Safety
    /// Hold g_lock with a valid producer slot and no outstanding queue borrow.
    unsafe fn wait_slot(&self, slot: i32) {
        // SAFETY: The caller releases all state borrows before this wait.
        unsafe { self.order.wait_slot(slot) }
    }
}

// Created only at the locked entry points below. The native operations
// keep all storage live and never retain a borrow of this draw.
struct SourceDraw<'a> {
    ops: &'a Operations<'a>,
    draw: Draw,
    target: &'a crate::display::Target,
}

impl Textures for SourceDraw<'_> {
    fn tables(&mut self) -> Tables<'_> {
        // SAFETY: drawing.h lends disjoint initialized globals. This borrow
        // ends before any allocation, submission, copy or wait.
        unsafe {
            Tables {
                synced: &*self.ops.synced,
                uploads: &mut *self.ops.uploads,
                cache: &mut *self.ops.cache,
                capacity: (*self.ops.pool).capacity,
            }
        }
    }

    fn fields(&self, slot: usize, format: i32) -> Fields {
        // SAFETY: Stages selects a used slot and its resolved format.
        unsafe { Source::fields(ClientDraw::texture(self.draw, slot), format) }
    }

    fn texture(&self, slot: usize) -> Texture {
        // SAFETY: This slot passed validation as a BO-backed texture.
        unsafe { Source::binding(ClientDraw::texture(self.draw, slot)) }
    }

    fn matches(&self, slot: usize, format: i32, binding: Binding) -> bool {
        // SAFETY: Only the active snapshot prefix can match. Its BO remains
        // mapped and only this draw's client addresses may be read.
        unsafe {
            let source = Source::upload(ClientDraw::texture(self.draw, slot), format);
            crate::upload_ffi::same_upload(binding, source)
        }
    }

    fn wrap(&mut self, client: Client) -> Handle {
        let foreign = self.ops.foreign;
        // SAFETY: The caller exclusively lends the current foreign wrappers.
        let index = unsafe { (*foreign).sample(client) }? as usize;
        // SAFETY: sample returned an initialized slot. Keep the original
        // native address so recording can retain it after this borrow ends.
        let bo = unsafe { &raw mut (*foreign).buffers[index] };
        NonNull::new(bo.cast())
    }

    fn allocate(&mut self, storage: Storage, slot: UploadSlot) -> Handle {
        let ops = self.ops;
        // SAFETY: Admission drained cache readers before replacement. The
        // locked pool is disjoint from the queue and recording, which are
        // unborrowed after staging copied the current slot and storage plan.
        unsafe {
            ops.allocator
                .acquire(&mut *ops.pool, storage, slot, |owner| ops.wait_slot(owner))
        }
    }

    fn copy(&mut self, slot: usize, format: i32, binding: Binding, cache: bool) -> bool {
        // SAFETY: The idle allocation covers both validated planes. The
        // locked device owns the mapping and any required IOKit sync.
        unsafe {
            let source = Source::upload(ClientDraw::texture(self.draw, slot), format);
            let client = crate::v3d::iokit_client(self.ops.allocator.device);
            crate::upload_ffi::copy_upload(binding, source, cache, client)
        }
    }

    fn held_matches(&self) -> bool {
        // SAFETY: The saved surface is locked and the target validated.
        unsafe { self.ops.order.held_matches(self.target) }
    }

    fn begin(&mut self) -> bool {
        // SAFETY: drawing.h checks that dst is the first field of mfws_draw.
        // The live draw lends that validated surface throughout job creation.
        unsafe { self.ops.order.begin(self.draw, None) }
    }
}

#[repr(C)]
pub(crate) struct DrawOps<'a> {
    pub(crate) setup: &'a crate::runtime_ffi::Setup,
    render: &'a render::Commands<'a>,
    log: unsafe extern "C" fn(u32, *const c_char, Draw),
    pub(crate) session: &'a crate::runtime_ffi::Session,
}

/// # Safety
/// Enter unlocked with a live client draw and the operations in drawing.h.
/// A non-null sequence output must stay writable until the call returns.
pub(crate) unsafe fn submit(
    ops: &DrawOps<'_>,
    connection: u32,
    draw: Draw,
    sequence: *mut u64,
) -> i32 {
    let alone = !sequence.is_null();
    if alone {
        // SAFETY: Zero the output even if the GPU is disabled.
        unsafe { sequence.write(0) };
    }
    // SAFETY: The initial availability probe runs without the mutex.
    if !unsafe { ops.session.enabled() } {
        return 0;
    }
    // SAFETY: The client draw stays live through submission. The
    // standalone sequence must be published before another thread can draw.
    unsafe {
        ops.session.locked(|| {
            let result = submit_locked(ops, connection, draw, alone);
            if alone {
                sequence.write(result.sequence);
            }
            result.status
        })
    }
}

/// # Safety
/// Hold g_lock with the controller and client storage required by drawing.h.
unsafe fn submit_locked(ops: &DrawOps<'_>, connection: u32, draw: Draw, alone: bool) -> ResultCode {
    // SAFETY: g_lock grants access between native operations.
    let mut jobs = unsafe { ops.render.textures.order.driver() };
    drawing::draw(
        &mut jobs,
        alone,
        // SAFETY: The device initializes under g_lock before any draw projection.
        || unsafe { ops.setup.initialize(connection) },
        // SAFETY: Initialization succeeded. The selector requests only the
        // active textures and reads blend after resolving the inputs.
        || unsafe { ClientDraw::stages(draw) },
        // SAFETY: The normalized stages select the active target fields.
        |stages| unsafe { ClientDraw::validate(draw, stages) },
        // SAFETY: Validation enables the full target key and active draw fields.
        |stages| unsafe {
            let target = Source::target(draw.cast());
            render::record(ops.render, draw, stages, target)
        },
        // SAFETY: The draw and static reason remain live through logging.
        |number, reason| unsafe { (ops.log)(number, reason.as_ptr(), draw) },
    )
}

const _: () = {
    use core::mem::offset_of;
    type Request = DrawOps<'static>;
    assert!(offset_of!(Request, setup) == 0 && align_of::<Request>() == 8);
    {
        assert!(size_of::<Request>() == 32 && offset_of!(Request, render) == 8);
        assert!(offset_of!(Request, log) == 16 && offset_of!(Request, session) == 24);
    }
    type Ops = Operations<'static>;
    assert!(align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, order) == 0 && offset_of!(Ops, foreign) == 8);
    assert!(offset_of!(Ops, synced) == 16 && offset_of!(Ops, uploads) == 24);
    assert!(offset_of!(Ops, cache) == 32 && offset_of!(Ops, pool) == 40);
    {
        assert!(offset_of!(Ops, allocator) == 48 && size_of::<Ops>() == 56);
    }
};
