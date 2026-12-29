//! drawing.h interface. The native draw stays opaque because inactive
//! arguments, client rows and color program tails may be uninitialized.
#![allow(
    unsafe_code,
    reason = "Native texture storage and synchronous compositor operations"
)]

mod render;

use crate::batch::SyncHistory;
use crate::drawing::{self, Failure, Fields, ResultCode, Stages, Tables, Texture, Textures};
use crate::order_ffi::Native;
use crate::recording::MAX_UPLOADS;
use crate::storage::{Binding, Client, Foreign, Handle, Snapshot, Storage, UploadPool, UploadSlot};
use crate::storage_ffi::UploadOps;
#[cfg(feature = "comparison")]
use crate::{
    batch::SurfaceRef,
    draw_plan::{Action, Inputs, Plan, Room},
    drawing::{BlurCopy, Bound, Prepared},
    geometry::Crop,
    order::Jobs,
    schedule::Pending,
};
use core::ffi::{CStr, c_char, c_void};
use core::ptr::{NonNull, null};

type Draw = *const c_void;

#[repr(C)]
struct Operations<'a> {
    order: &'a Native,
    foreign: *mut Foreign,
    synced: *const SyncHistory,
    uploads: *mut [Snapshot; MAX_UPLOADS],
    cache: *mut Snapshot,
    pool: *mut UploadPool,
    fields: unsafe extern "C" fn(Draw, u32, i32) -> Fields,
    texture: unsafe extern "C" fn(Draw, u32) -> Texture,
    #[cfg(not(feature = "comparison"))]
    upload: unsafe extern "C" fn(Draw, u32, i32) -> crate::upload_ffi::Upload,
    #[cfg(feature = "comparison")]
    matches: unsafe extern "C" fn(Draw, u32, i32, Binding) -> bool,
    allocator: &'a UploadOps,
    #[cfg(feature = "comparison")]
    copy: unsafe extern "C" fn(Draw, u32, i32, Binding, bool) -> bool,
    held_matches: unsafe extern "C" fn(Draw) -> bool,
    begin: unsafe extern "C" fn(Draw) -> bool,
    #[cfg(feature = "comparison")]
    wait: unsafe extern "C" fn(i32),
}

impl Operations<'_> {
    /// # Safety
    /// Hold g_lock with a valid producer slot and no outstanding queue borrow.
    unsafe fn wait_slot(&self, slot: i32) {
        #[cfg(feature = "comparison")]
        // SAFETY: The scripted waiter borrows only the selected slot.
        unsafe {
            (self.wait)(slot)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The caller releases all state borrows before this wait.
        unsafe {
            self.order.wait_slot(slot)
        }
    }
}

// Created only at the locked entry points below. The native operations
// keep all storage live and never retain a borrow of this draw.
struct SourceDraw<'a> {
    ops: &'a Operations<'a>,
    draw: Draw,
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
        // SAFETY: Stages selects a used slot in the live draw. Native code
        // projects only initialized fields of that texture's format.
        unsafe { (self.ops.fields)(self.draw, slot as u32, format) }
    }

    fn texture(&self, slot: usize) -> Texture {
        // SAFETY: This slot passed validation as a BO-backed texture.
        unsafe { (self.ops.texture)(self.draw, slot as u32) }
    }

    fn matches(&self, slot: usize, format: i32, binding: Binding) -> bool {
        #[cfg(feature = "comparison")]
        // SAFETY: The scripted comparison receives a validated snapshot.
        unsafe {
            (self.ops.matches)(self.draw, slot as u32, format, binding)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: Only the active snapshot prefix can match. Its BO remains
        // mapped and only this draw's client addresses may be read.
        unsafe {
            let source = (self.ops.upload)(self.draw, slot as u32, format);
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
        #[cfg(feature = "comparison")]
        // SAFETY: The script owns the validated staging allocation.
        unsafe {
            (self.ops.copy)(self.draw, slot as u32, format, binding, cache)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The idle allocation covers both validated planes. The
        // locked device owns the mapping and any required IOKit sync.
        unsafe {
            let source = (self.ops.upload)(self.draw, slot as u32, format);
            let client = crate::v3d::iokit_client(self.ops.allocator.device);
            crate::upload_ffi::copy_upload(binding, source, cache, client)
        }
    }

    fn held_matches(&self) -> bool {
        // SAFETY: Queried only while the locked clear surface is active.
        unsafe { (self.ops.held_matches)(self.draw) }
    }

    fn begin(&mut self) -> bool {
        // SAFETY: The validated target stays live through the native job begin.
        unsafe { (self.ops.begin)(self.draw) }
    }
}

#[repr(C)]
struct Status {
    reason: *const c_char,
    ready: bool,
}

impl From<Result<bool, Failure>> for Status {
    fn from(result: Result<bool, Failure>) -> Self {
        match result {
            Ok(ready) => Self {
                ready,
                reason: null(),
            },
            Err(Failure::Stopped) => Self {
                ready: false,
                reason: null(),
            },
            Err(Failure::Declined(reason)) => Self {
                ready: false,
                reason: reason.as_ptr(),
            },
        }
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the initialized prefix of room.count BO pointers from this same
/// active job. Hold g_lock until the query returns.
unsafe fn admission(
    plan: &Plan,
    inputs: &Inputs,
    room: &Room,
    buffers: *const Handle,
    readers: &Pending,
) -> Action {
    let list = if room.active && room.count != 0 {
        // SAFETY: Inspect only the active prefix, before any submission.
        unsafe { core::slice::from_raw_parts(buffers, room.count as usize) }
    } else {
        &[]
    };
    plan.action(inputs, room, readers, list)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply drawing.h storage, callbacks and a live draw under g_lock. Lend
/// zeroed metadata exclusively and normalized stage data for this draw.
// SAFETY: Unique drawing.h definition returning null or a static diagnostic.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_prepare_textures(
    ops: &Operations<'_>,
    draw: Draw,
    stages: &Stages,
    target: u32,
    prepared: &mut Prepared,
) -> *const c_char {
    // SAFETY: The native compositor lock grants unique access per order.h.
    let mut jobs = unsafe { ops.order.driver() };
    let mut source = SourceDraw { ops, draw };
    prepared
        .prepare(&mut jobs, &mut source, stages, target)
        .err()
        .map_or(null(), CStr::as_ptr)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the same validated draw, plan, normalized stages and two initialized
/// read references. The active job supplies room.count BO pointers. Lend a
/// disjoint zeroed output. Keep drawing.h storage live and locked throughout.
// SAFETY: Unique drawing.h definition.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bind_textures(
    ops: &Operations<'_>,
    draw: Draw,
    stages: &Stages,
    target: u32,
    reads: &[SurfaceRef; 2],
    prepared: &Prepared,
    plan: &Plan,
    room: &Room,
    buffers: *const Handle,
    bound: &mut Bound,
) -> Status {
    // SAFETY: The caller grants unique access per order.h, including any
    // submission or clear replay before texture binding.
    let mut jobs = unsafe { ops.order.driver() };
    // SAFETY: The supplied job snapshot and BO list remain live until bind.
    let action = unsafe {
        admission(
            plan,
            &prepared.inputs,
            room,
            buffers,
            &jobs.state().queue.cache_readers,
        )
    };
    let mut source = SourceDraw { ops, draw };
    prepared
        .bind(&mut jobs, &mut source, stages, target, reads, action)
        .map(|data| {
            *bound = data;
            true
        })
        .into()
}

#[cfg(feature = "comparison")]
/// # Safety
/// Provide drawing.h operations under g_lock and a bound first texture
/// selected for a tiled RGBA16F crop. Capacity is the slot's UIF size in bytes.
// SAFETY: Unique drawing.h definition.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_prepare_blur(
    ops: &Operations<'_>,
    textures: &Bound,
    crop: Crop,
    capacity: u32,
) -> BlurCopy {
    // SAFETY: The caller grants exclusive access to the locked queue.
    let mut jobs = unsafe { ops.order.driver() };
    textures.blur(&mut jobs, crop, capacity, |slot| {
        // SAFETY: Each index is a pending producer and the temporary queue
        // borrow has ended before the native wait mutates that slot.
        unsafe { ops.wait_slot(slot) }
    })
}

#[repr(C)]
struct DrawOps<'a> {
    order: &'a Native,
    initialize: unsafe extern "C" fn(u32) -> bool,
    normalise: unsafe extern "C" fn(Draw, *mut Stages) -> bool,
    validate: unsafe extern "C" fn(Draw, &Stages) -> *const c_char,
    render: unsafe extern "C" fn(Draw, &Stages) -> Status,
    log: unsafe extern "C" fn(u32, *const c_char, Draw),
}

/// # Safety
/// Supply a locked controller and synchronous callbacks per drawing.h.
/// The client draw stays live through this call. Normalisation initializes
/// stages on success. Validation and rendering return only null or static
/// NUL-terminated diagnostics. Neither may retain the borrowed stages.
// SAFETY: Unique drawing.h definition.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_submit_draw(
    ops: &DrawOps<'_>,
    connection: u32,
    draw: Draw,
    alone: bool,
) -> ResultCode {
    // SAFETY: g_lock grants access between native operations.
    let mut jobs = unsafe { ops.order.driver() };
    let check = |reason: *const c_char| {
        if reason.is_null() {
            Ok(())
        } else {
            // SAFETY: Both callbacks return static validation or render diagnostics.
            Err(unsafe { CStr::from_ptr(reason) })
        }
    };
    drawing::draw(
        &mut jobs,
        alone,
        // SAFETY: The device initializes under g_lock before any draw projection.
        || unsafe { (ops.initialize)(connection) },
        || {
            let mut stages = core::mem::MaybeUninit::uninit();
            // SAFETY: The callback only reads active fields and writes all
            // stage fields before returning true.
            let valid = unsafe { (ops.normalise)(draw, stages.as_mut_ptr()) };
            // SAFETY: A failed normalization leaves the output unread.
            valid.then(|| unsafe { stages.assume_init() })
        },
        // SAFETY: The normalized stages select the active target fields.
        |stages| check(unsafe { (ops.validate)(draw, stages) }),
        |stages| {
            // SAFETY: The native frame borrows the validated draw and stages
            // while no mutable order state is outstanding.
            let status = unsafe { (ops.render)(draw, stages) };
            check(status.reason).map(|()| status.ready)
        },
        // SAFETY: The draw and static reason remain live through logging.
        |number, reason| unsafe { (ops.log)(number, reason.as_ptr(), draw) },
    )
}

const _: () = {
    use core::mem::offset_of;
    type Request = DrawOps<'static>;
    assert!(size_of::<Request>() == 48 && align_of::<Request>() == 8);
    assert!(offset_of!(Request, order) == 0 && offset_of!(Request, initialize) == 8);
    assert!(offset_of!(Request, normalise) == 16 && offset_of!(Request, validate) == 24);
    assert!(offset_of!(Request, render) == 32 && offset_of!(Request, log) == 40);
    type Ops = Operations<'static>;
    assert!(align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, order) == 0 && offset_of!(Ops, foreign) == 8);
    assert!(offset_of!(Ops, synced) == 16 && offset_of!(Ops, uploads) == 24);
    assert!(offset_of!(Ops, cache) == 32 && offset_of!(Ops, pool) == 40);
    assert!(offset_of!(Ops, fields) == 48 && offset_of!(Ops, texture) == 56);
    assert!(offset_of!(Ops, allocator) == 72);
    #[cfg(feature = "comparison")]
    {
        assert!(offset_of!(Ops, matches) == 64 && offset_of!(Ops, copy) == 80);
        assert!(offset_of!(Ops, held_matches) == 88 && offset_of!(Ops, begin) == 96);
        assert!(offset_of!(Ops, wait) == 104 && size_of::<Ops>() == 112);
    }
    #[cfg(not(feature = "comparison"))]
    {
        assert!(offset_of!(Ops, upload) == 64 && offset_of!(Ops, held_matches) == 80);
        assert!(offset_of!(Ops, begin) == 88 && size_of::<Ops>() == 96);
    }
    assert!(size_of::<Status>() == 16 && align_of::<Status>() == 8);
    assert!(offset_of!(Status, reason) == 0 && offset_of!(Status, ready) == 8);
};
