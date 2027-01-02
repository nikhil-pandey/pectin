//! Offline queue, coverage and texture transfers from test_mip_cache.c at
//! c908691f. The fixture owns the entire compiler on one thread. No workers
//! are started, so the private locked operations have exclusive access.

mod formats;
mod queue;
mod transfers;

use super::{bounds, finish, pending, wrappers::Wrappers};
use crate::pass::Texture;
use crate::shadow_ffi::{acquisition, storage::Cache};
use core::ffi::{c_int, c_void};
use core::mem::MaybeUninit;
use core::ptr;
use core::sync::atomic::AtomicU32;
use pectin_graphics_layout::image::format::RGBA8_UNORM;
use pectin_graphics_layout::transfer::Surface;
use pectin_graphics_v3d::compiler::{OfflineDevice, mip};
pub(super) use queue::mark;

type Ptr = *mut c_void;

#[repr(C)]
struct Globals {
    client: Ptr,
    used: *mut Ptr,
    queued: *mut bool,
    pending: *mut AtomicU32,
    waiting: *mut Ptr,
    count: &'static AtomicU32,
    ops: &'static pending::Ops,
    shadow: &'static acquisition::Ops,
}

#[repr(C)]
pub(super) struct Pass {
    pub(super) raw: Ptr,
    wrappers: Wrappers,
    pub(super) job: Ptr,
    pub(super) draws: Ptr,
    receipt: *mut u64,
    post: *mut bool,
}

#[repr(C)]
struct Request {
    pass: Ptr,
    error: *mut u8,
    capacity: usize,
}

#[repr(C, align(8))]
struct Completion([MaybeUninit<u8>; 632]);

const _: () = {
    assert!(size_of::<Globals>() == 64);
    assert!(size_of::<Pass>() == 56);
    assert!(size_of::<Request>() == 24);
    assert!(size_of::<Completion>() == 632 && align_of::<Completion>() == 8);
};

// SAFETY: compiler_abi.c checks these views against the actual private
// records and lends stationary storage for the duration of the workload.
unsafe extern "C" {
    fn pectin_fixture_device() -> Ptr;
    fn pectin_mip_ready() -> Globals;
    fn pectin_mip_allocate(out: *mut Pass) -> bool;
    fn pectin_mip_shape(pass: Ptr, width: u32, height: u32);
    fn pectin_mip_completion(
        job: *mut Completion,
        pass: Ptr,
        error: *mut u8,
        size: usize,
    ) -> *const finish::Ops;
}

struct Fixture<'a> {
    device: &'a OfflineDevice,
    globals: Globals,
}

impl Fixture<'_> {
    fn pending(&self) -> pending::Pending<'_> {
        // SAFETY: This fixture is the sole owner of the retained jobs.
        unsafe { pending::Pending::locked(self.globals.ops) }
    }

    fn cache(&self) -> Cache<'_> {
        self.pending().cache()
    }

    fn release(&self, pass: Pass) {
        // SAFETY: The completed or aborted pass is no longer referenced
        // by the queue. Native release consumes its allocation and BOs.
        unsafe { self.globals.ops.storage.release(pass.raw) }
    }

    fn shadow(&self, pass: &Pass, texture: &Texture, format: u32, error: &mut [u8]) -> Surface {
        let mut request = Request {
            pass: pass.raw,
            error: error.as_mut_ptr(),
            capacity: error.len(),
        };
        let job = acquisition::Job {
            context: (&raw mut request).cast(),
            ops: self.globals.shadow,
        };
        // SAFETY: The live, exclusive pass owns the current shadow prefix.
        // Copy the returned view before any split or release.
        unsafe {
            let surface = job.render(texture, format).cast::<Surface>();
            assert!(!surface.is_null());
            *surface
        }
    }
}

impl Pass {
    pub(super) fn new() -> Self {
        let mut pass = MaybeUninit::uninit();
        // SAFETY: The native allocator fills the complete pass view on success.
        unsafe {
            assert!(pectin_mip_allocate(pass.as_mut_ptr()));
            pass.assume_init()
        }
    }

    pub(super) fn shape(&self, width: u32, height: u32) {
        // SAFETY: This is a fresh and exclusively owned pass.
        unsafe { pectin_mip_shape(self.raw, width, height) }
    }

    fn complete(&self, error: Option<&mut [u8]>) -> bool {
        let mut frame = MaybeUninit::uninit();
        let (message, capacity) =
            error.map_or((ptr::null_mut(), 0), |buf| (buf.as_mut_ptr(), buf.len()));
        // SAFETY: The adapter initializes the whole frame, including a zero
        // submission. The pass and optional message remain live for either
        // synchronous operation. Submit can only retire earlier passes.
        unsafe {
            let ops = pectin_mip_completion(frame.as_mut_ptr(), self.raw, message, capacity);
            let job = finish::Native::new(frame.as_mut_ptr().cast(), &*ops);
            if message.is_null() {
                job.submit(false)
            } else {
                job.copy()
            }
        }
    }

    fn copy(&self, error: &mut [u8]) {
        assert!(self.complete(Some(error)));
    }
}

// SAFETY: This link has a single native entry point and its own global device.
#[unsafe(export_name = "main")]
extern "C" fn run() -> c_int {
    // SAFETY: The process owns unused device storage through the final drop.
    let device = unsafe { OfflineDevice::open(pectin_fixture_device()) }.expect("offline device");
    // SAFETY: The initialized device may now be used by the compiler.
    let globals = unsafe { pectin_mip_ready() };
    mip::install(globals.client, globals.count);
    let fixture = Fixture {
        device: &device,
        globals,
    };
    bounds::mip::separated_triangles(&device);
    bounds::mip::joining();
    formats::packed();
    fixture.dependencies();
    fixture.readers();
    fixture.desktop();
    fixture.handover();
    let source = device.buffer(16384, c"mip_test").expect("mip source");
    fixture.astc_mips(source.binding());
    formats::astc_sizes();
    formats::etc_sizes();
    fixture.transfers(source.as_ptr(), source.binding());
    drop(source);
    drop(device);
    println!(
        "PASS queue dependencies, shared readers, writers, failure, mip transfers, aliases and abort"
    );
    0
}
