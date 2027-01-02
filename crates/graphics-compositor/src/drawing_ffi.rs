//! drawing.h interface. Inactive arguments, client rows and color program
//! tails may be uninitialized. Keep the native draw behind a raw pointer.
#![allow(
    unsafe_code,
    reason = "Native texture storage and synchronous compositor operations"
)]

mod client;
mod descriptor;
#[cfg(not(feature = "comparison"))]
mod frame;
#[cfg(not(feature = "comparison"))]
pub(crate) mod inputs;
#[cfg(not(feature = "comparison"))]
mod parameters;
mod render;
#[cfg(not(feature = "comparison"))]
pub(crate) use render::submit_clear;
#[cfg(not(feature = "comparison"))]
mod surface;
#[cfg(not(feature = "comparison"))]
pub(crate) use surface::attach_scanout;

use crate::batch::SyncHistory;
use crate::drawing::{self, Fields, ResultCode, Tables, Texture, Textures};
use crate::order_ffi::Native;
use crate::recording::MAX_UPLOADS;
use crate::storage::{Binding, Client, Foreign, Handle, Snapshot, Storage, UploadPool, UploadSlot};
use crate::storage_ffi::UploadOps;
#[cfg(feature = "comparison")]
use crate::{
    batch::SurfaceRef,
    draw_plan::{Action, Inputs, Plan, Room},
    drawing::{BlurCopy, Bound, Failure, Prepared, Stages},
    geometry::Crop,
    order::Jobs,
    schedule::Pending,
};
use core::ffi::c_char;
use core::ptr::NonNull;
#[cfg(feature = "comparison")]
use core::{
    ffi::{CStr, c_void},
    ptr::null,
};
#[cfg(not(feature = "comparison"))]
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
    #[cfg(feature = "comparison")]
    fields: unsafe extern "C" fn(Draw, u32, i32) -> Fields,
    #[cfg(feature = "comparison")]
    texture: unsafe extern "C" fn(Draw, u32) -> Texture,
    #[cfg(feature = "comparison")]
    matches: unsafe extern "C" fn(Draw, u32, i32, Binding) -> bool,
    allocator: &'a UploadOps,
    #[cfg(feature = "comparison")]
    copy: unsafe extern "C" fn(Draw, u32, i32, Binding, bool) -> bool,
    #[cfg(feature = "comparison")]
    held_matches: unsafe extern "C" fn(Draw) -> bool,
    #[cfg(feature = "comparison")]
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
    #[cfg(not(feature = "comparison"))]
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
        #[cfg(feature = "comparison")]
        // SAFETY: The scripted comparison supplies one active slot.
        unsafe {
            (self.ops.fields)(self.draw, slot as u32, format)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: Stages selects a used slot and its resolved format.
        unsafe {
            Source::fields(ClientDraw::texture(self.draw, slot), format)
        }
    }

    fn texture(&self, slot: usize) -> Texture {
        #[cfg(feature = "comparison")]
        // SAFETY: The scripted slot passed BO validation.
        unsafe {
            (self.ops.texture)(self.draw, slot as u32)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: This slot passed validation as a BO-backed texture.
        unsafe {
            Source::binding(ClientDraw::texture(self.draw, slot))
        }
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
        #[cfg(feature = "comparison")]
        // SAFETY: The script owns the validated staging allocation.
        unsafe {
            (self.ops.copy)(self.draw, slot as u32, format, binding, cache)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The idle allocation covers both validated planes. The
        // locked device owns the mapping and any required IOKit sync.
        unsafe {
            let source = Source::upload(ClientDraw::texture(self.draw, slot), format);
            let client = crate::v3d::iokit_client(self.ops.allocator.device);
            crate::upload_ffi::copy_upload(binding, source, cache, client)
        }
    }

    fn held_matches(&self) -> bool {
        #[cfg(feature = "comparison")]
        // SAFETY: Queried only while the locked clear surface is active.
        unsafe {
            (self.ops.held_matches)(self.draw)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The saved surface is locked and the target validated.
        unsafe {
            self.ops.order.held_matches(self.target)
        }
    }

    fn begin(&mut self) -> bool {
        #[cfg(feature = "comparison")]
        // SAFETY: The validated target stays live through the scripted begin.
        unsafe {
            (self.ops.begin)(self.draw)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: drawing.h checks that dst is the first field of mfws_draw.
        // The live draw lends that validated surface throughout job creation.
        unsafe {
            self.ops.order.begin(self.draw, None)
        }
    }
}

#[cfg(feature = "comparison")]
#[repr(C)]
struct Status {
    reason: *const c_char,
    ready: bool,
}

#[cfg(feature = "comparison")]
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
pub(crate) struct DrawOps<'a> {
    pub(crate) setup: &'a crate::runtime_ffi::Setup,
    #[cfg(feature = "comparison")]
    prepare: unsafe extern "C" fn(*mut c_void, &Stages) -> crate::display::Target,
    render: &'a render::Commands<'a>,
    log: unsafe extern "C" fn(u32, *const c_char, Draw),
    pub(crate) session: &'a crate::runtime_ffi::Session,
}

#[cfg(feature = "comparison")]
/// # Safety
/// Enter unlocked with a live client draw, a private frame and synchronous
/// callbacks. A non-null sequence is an exclusive standalone draw output.
// SAFETY: Unique drawing.h comparison definition.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_submit_draw(
    ops: &DrawOps<'_>,
    connection: u32,
    draw: Draw,
    frame: *mut c_void,
    sequence: *mut u64,
) -> i32 {
    // SAFETY: The fixture supplies the draw, callbacks and optional output.
    unsafe { submit(ops, connection, draw, frame, sequence) }
}

/// # Safety
/// Enter unlocked with a live client draw and the operations in drawing.h.
/// A non-null sequence output must stay writable until the call returns.
pub(crate) unsafe fn submit(
    ops: &DrawOps<'_>,
    connection: u32,
    draw: Draw,
    #[cfg(feature = "comparison")] frame: *mut c_void,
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
            let result = submit_locked(
                ops,
                connection,
                draw,
                #[cfg(feature = "comparison")]
                frame,
                alone,
            );
            if alone {
                sequence.write(result.sequence);
            }
            result.status
        })
    }
}

/// # Safety
/// Hold g_lock with the controller and client storage required by drawing.h.
unsafe fn submit_locked(
    ops: &DrawOps<'_>,
    connection: u32,
    draw: Draw,
    #[cfg(feature = "comparison")] frame: *mut c_void,
    alone: bool,
) -> ResultCode {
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
        // SAFETY: Validation enables the full target key. Only the scripted
        // frame needs a copy of the stages before recording.
        |stages| unsafe {
            #[cfg(feature = "comparison")]
            let target = (ops.prepare)(frame, stages);
            #[cfg(not(feature = "comparison"))]
            let target = Source::target(draw.cast());
            render::record(
                ops.render,
                #[cfg(feature = "comparison")]
                frame,
                draw,
                stages,
                target,
            )
        },
        // SAFETY: The draw and static reason remain live through logging.
        |number, reason| unsafe { (ops.log)(number, reason.as_ptr(), draw) },
    )
}

const _: () = {
    use core::mem::offset_of;
    type Request = DrawOps<'static>;
    assert!(offset_of!(Request, setup) == 0 && align_of::<Request>() == 8);
    #[cfg(feature = "comparison")]
    {
        assert!(size_of::<Request>() == 40 && offset_of!(Request, prepare) == 8);
        assert!(offset_of!(Request, render) == 16 && offset_of!(Request, log) == 24);
        assert!(offset_of!(Request, session) == 32);
    }
    #[cfg(not(feature = "comparison"))]
    {
        assert!(size_of::<Request>() == 32 && offset_of!(Request, render) == 8);
        assert!(offset_of!(Request, log) == 16 && offset_of!(Request, session) == 24);
    }
    type Ops = Operations<'static>;
    assert!(align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, order) == 0 && offset_of!(Ops, foreign) == 8);
    assert!(offset_of!(Ops, synced) == 16 && offset_of!(Ops, uploads) == 24);
    assert!(offset_of!(Ops, cache) == 32 && offset_of!(Ops, pool) == 40);
    #[cfg(feature = "comparison")]
    {
        assert!(offset_of!(Ops, fields) == 48 && offset_of!(Ops, texture) == 56);
        assert!(offset_of!(Ops, allocator) == 72);
        assert!(offset_of!(Ops, matches) == 64 && offset_of!(Ops, copy) == 80);
        assert!(offset_of!(Ops, held_matches) == 88 && offset_of!(Ops, begin) == 96);
        assert!(offset_of!(Ops, wait) == 104 && size_of::<Ops>() == 112);
    }
    #[cfg(not(feature = "comparison"))]
    {
        assert!(offset_of!(Ops, allocator) == 48 && size_of::<Ops>() == 56);
    }
    #[cfg(feature = "comparison")]
    {
        assert!(size_of::<Status>() == 16 && align_of::<Status>() == 8);
        assert!(offset_of!(Status, reason) == 0 && offset_of!(Status, ready) == 8);
    }
};
