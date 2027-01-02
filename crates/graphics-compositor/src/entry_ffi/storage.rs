//! Stationary compositor storage from compositor_abi.c at 87efd6a6.
//! Initialization, recording, parking and retirement all use the same
//! addresses. Nothing borrows the whole state or an inactive V3D job.

use super::Context;
use crate::draw_job::ActiveJob;
use crate::draw_plan_ffi::DrawJob;
use crate::drawing_ffi::{
    self, DrawOps, Source,
    render::{Blur, Commands},
};
use crate::flight::Queue;
use crate::geometry::{MAX_TRIANGLES, Rect};
use crate::order_ffi::{BatchStorage, Native};
use crate::pipeline::{CACHE_SIZE, CacheSlot};
use crate::pipeline_ffi::Pipelines;
use crate::runtime_ffi::{Session, Setup};
use crate::storage::{Snapshot, UploadPool};
use crate::storage_ffi::{StreamStorage, SubmissionSlot, UploadOps};
use crate::submission::{Recovery, SLOTS};
use crate::{flight_ffi, pool_ffi, scanout_ffi, v3d};
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::sync::atomic::AtomicBool;

// SAFETY: The process-lifetime pthread initializer lives in compositor_abi.c.
// Rust passes only the lock's address to the platform pthread functions.
unsafe extern "C" {
    static mut pectin_compositor_lock: c_void;
}

struct Storage {
    device: v3d::DeviceStorage,
    client: v3d::ClientStorage,
    open: BatchStorage,
    parked: BatchStorage,
    held: crate::schedule::HeldClear,
    clear: Source,
    streams: [SubmissionSlot; SLOTS as usize],
    uploads: UploadPool,
    cached: Snapshot,
    used: bool,
    switches: crate::runtime::Switches,
    displays: crate::display::Displays,
    drawn: [crate::picture::Drawn; 256],
    synced: crate::batch::SyncHistory,
    programs: [u32; 31],
    slots: [CacheSlot; CACHE_SIZE],
    pipelines: [v3d::RenderStorage; CACHE_SIZE],
    touch: [Rect; MAX_TRIANGLES],
    full: [Rect; MAX_TRIANGLES / 2],
}

// Initially all stored addresses, counts and presence bits are zero.
// Device setup, job creation and pipeline compilation initialize the
// opaque records before use. The open batch can acquire unwritten bytes,
// so parking always moves the complete representation without reading it.
static mut STORAGE: MaybeUninit<Storage> = MaybeUninit::zeroed();
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static mut QUEUE: Queue = {
    // SAFETY: The queue contains integer counters, flags and empty BO
    // handles. No parking slot or command sequence has been assigned yet.
    let mut queue: Queue = unsafe { core::mem::zeroed() };
    queue.slots.parked = -1;
    queue
};
static mut RECOVERY: Recovery = {
    // SAFETY: All recovery fields are unsigned counters or durations.
    let mut recovery: Recovery = unsafe { core::mem::zeroed() };
    recovery.next_pause = 1_000_000_000;
    recovery
};

// Keep the views immutable. The two cycles link job ordering with pool
// and submission operations. Creating them projects addresses only.
struct Operations {
    context: Context<'static>,
    session: Session,
    setup: Setup,
    streams: StreamStorage,
    pipelines: Pipelines,
    wait: flight_ffi::Operations,
    finish: flight_ffi::Finish<'static>,
    order: Native,
    pool: pool_ffi::Operations<'static>,
    allocator: UploadOps,
    textures: drawing_ffi::Operations<'static>,
    job: DrawJob,
    blur: Blur,
    render: Commands<'static>,
    draw: DrawOps<'static>,
    scanout: scanout_ffi::Operations<'static>,
}

// SAFETY: All references are immutable and all target addresses are stable.
// Recording mutations require the single compositor mutex. The startup flag
// is atomic. Display waits retain a published client outside the mutex and
// only read its thread-safe completion state.
unsafe impl Sync for Operations {}

// SAFETY: All projected fields belong to process-lifetime storage. Raw
// projections initialize no references to mutable bytes. Only immutable
// operation records and the startup flag are borrowed by this initializer.
static OPS: Operations = unsafe {
    let state = (&raw mut STORAGE).cast::<Storage>();
    let device = &raw mut (*state).device;
    let client = (&raw mut (*state).client).cast();
    let open = &raw mut (*state).open;
    let queue = &raw mut QUEUE;
    let job = &raw mut (*open).job;
    let fields = v3d::JobStorage::fields(job);
    let target = &raw mut (*open).dst_bo;
    let twin = &raw mut (*open).twin_bo;
    let foreign = &raw mut (*open).foreign;
    let uploads = &raw mut (*state).uploads;
    let displays = &raw mut (*state).displays;
    let synced = &raw mut (*state).synced;
    Operations {
        context: Context {
            draw: &OPS.draw,
            pool: &OPS.pool,
            scanout: &OPS.scanout,
        },
        session: Session {
            lock: &raw mut pectin_compositor_lock,
            recovery: &raw mut RECOVERY,
        },
        setup: Setup {
            device: device.cast(),
            client,
            initialized: &INITIALIZED,
            slots: &raw mut (*queue).slots,
            streams: &OPS.streams,
        },
        streams: StreamStorage {
            current: &raw const (*queue).slots.current,
            slots: (&raw mut (*state).streams).cast(),
            compact: (&raw mut (*uploads).compact).cast(),
        },
        pipelines: Pipelines {
            programs: &raw mut (*state).programs,
            slots: &raw mut (*state).slots,
            device: device.cast(),
            pipelines: (&raw mut (*state).pipelines).cast(),
        },
        wait: flight_ffi::Operations {
            queue,
            parts: &raw const (*open).record.parts,
            order: &OPS.order,
            drawn: &raw mut (*state).drawn,
            recovery: &raw mut RECOVERY,
            client,
        },
        finish: flight_ffi::Finish {
            waits: &OPS.wait,
            client: v3d::DeviceStorage::backend(device),
            sources: foreign,
            synced,
            target,
            twin: &raw const (*twin).handle,
            uploads,
            streams: &OPS.streams,
            job: job.cast(),
            device: device.cast(),
            job_failed: fields.failed,
        },
        order: Native {
            queue,
            open,
            held: &raw mut (*state).held,
            cache: &raw mut (*state).used,
            load: fields.load,
            color: fields.color,
            switches: &raw mut (*state).switches,
            parked: &raw mut (*state).parked,
            pool: &OPS.pool,
            finish: &OPS.finish,
        },
        pool: pool_ffi::Operations {
            order: &OPS.order,
            displays,
            held: &raw mut (*state).clear,
            saved: &raw mut (*open).dst,
            streams: &OPS.streams,
            dst: target,
            twin,
            foreign_count: &raw mut (*foreign).count,
            blur: (&raw mut (*open).blur).cast(),
        },
        allocator: UploadOps {
            device: device.cast(),
        },
        textures: drawing_ffi::Operations {
            order: &OPS.order,
            foreign,
            synced,
            uploads: &raw mut (*open).uploads,
            cache: &raw mut (*state).cached,
            pool: uploads,
            allocator: &OPS.allocator,
        },
        job: DrawJob {
            active: ActiveJob {
                job: job.cast(),
                buffers: fields.buffers.cast(),
                count: fields.count,
                foreign: &raw const (*foreign).count,
                second_store: fields.second_store,
                copy: fields.copy,
            },
            streams: &OPS.streams,
        },
        blur: Blur {
            device: device.cast(),
            streams: &OPS.streams,
        },
        render: Commands {
            textures: &OPS.textures,
            job: &OPS.job,
            blur: &OPS.blur,
            pipelines: &OPS.pipelines,
            touch: &raw mut (*state).touch,
            full: &raw mut (*state).full,
        },
        draw: DrawOps {
            setup: &OPS.setup,
            render: &OPS.render,
            session: &OPS.session,
        },
        scanout: scanout_ffi::Operations {
            order: &OPS.order,
            displays,
            job: &OPS.job,
            pipelines: &OPS.pipelines,
            twin,
            second: fields.second,
        },
    }
};

pub(super) fn context() -> &'static Context<'static> {
    &OPS.context
}
