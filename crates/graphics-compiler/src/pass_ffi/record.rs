//! Stationary storage shared by the render encoder and the native draw adapter.
//! The compositor may publish the receipt on another thread. Borrow only
//! individual fields and keep the recording at its allocated address.

use super::{bounds::Draw, pending::Output, wrappers::Chunk};
use crate::compiler_ffi::calloc;
use crate::pass::targets::{Aspect, Color, Surface};
use crate::shadow_ffi::Render;
use core::ffi::{c_int, c_void};
use core::mem::offset_of;
use core::ptr::NonNull;
use pectin_graphics_layout::transfer::Buffer;
use pectin_graphics_v3d::compiler::RenderCommands;
use pectin_graphics_v3d::compositor::JobStorage;

#[repr(C)]
pub(crate) struct Record {
    pub(super) output: Output,
    pub writes_memory: bool,
    pub ticket: *const super::pending::tickets::Ticket,
    pub submitted: RenderCommands,
    pub receipt: u64,
    pub share: *const c_void,
    pub shared: bool,
    pub post_sync: bool,
    pub job: JobStorage,
    pub pool: *mut c_void,
    pub arena: [*mut Buffer; 64],
    pub narena: u32,
    pub arena_used: u32,
    pub wraps: *mut Chunk,
    pub width: u32,
    pub height: u32,
    pub has_depth: bool,
    pub has_stencil: bool,
    pub zero_bo: *mut Buffer,
    pub zero_off: u32,
    pub shadow: [Render; 32],
    pub nshadow: u32,
    pub nshadow_copied: u32,
    pub failed: bool,
    pub rts: [Color; 8],
    pub nrt: u32,
    pub samples: u32,
    pub layers: u32,
    pub resolve_surf: [Surface; 8],
    pub zs_on: bool,
    pub zs_fmt: u32,
    pub zs_clear_depth: f32,
    pub zs_clear_stencil: u8,
    pub zs: [Aspect; 2],
    pub zs_scratch: [*mut Buffer; 2],
    pub vis_results: *mut u8,
    pub vis_size: usize,
    pub vis_add: bool,
    pub vis_mode: *mut u8,
    pub vis_bo: [*mut Buffer; 32],
    pub njobs: u32,
    pub draws_done: u32,
    pub barriers: u32,
    pub prepare_split: Option<unsafe extern "C" fn(*mut c_void)>,
    pub prepare_ctx: *mut c_void,
    pub(super) qc: [Draw; 64],
    pub gpu_us: u64,
}

const _: () = {
    assert!(size_of::<Record>() == 33360 && align_of::<Record>() == 8);
    assert!(offset_of!(Record, output) == 0);
    assert!(offset_of!(Record, writes_memory) == 32);
    assert!(offset_of!(Record, ticket) == 40);
    assert!(offset_of!(Record, submitted) == 48);
    assert!(offset_of!(Record, receipt) == 616);
    assert!(offset_of!(Record, share) == 624);
    assert!(offset_of!(Record, shared) == 632);
    assert!(offset_of!(Record, post_sync) == 633);
    assert!(offset_of!(Record, job) == 640);
    assert!(offset_of!(Record, pool) == 2800);
    assert!(offset_of!(Record, arena) == 2808);
    assert!(offset_of!(Record, narena) == 3320);
    assert!(offset_of!(Record, arena_used) == 3324);
    assert!(offset_of!(Record, wraps) == 3328);
    assert!(offset_of!(Record, width) == 3336);
    assert!(offset_of!(Record, height) == 3340);
    assert!(offset_of!(Record, has_depth) == 3344);
    assert!(offset_of!(Record, has_stencil) == 3345);
    assert!(offset_of!(Record, zero_bo) == 3352);
    assert!(offset_of!(Record, zero_off) == 3360);
    assert!(offset_of!(Record, shadow) == 3368);
    assert!(offset_of!(Record, nshadow) == 26920);
    assert!(offset_of!(Record, nshadow_copied) == 26924);
    assert!(offset_of!(Record, failed) == 26928);
    assert!(offset_of!(Record, rts) == 26936);
    assert!(offset_of!(Record, nrt) == 27960);
    assert!(offset_of!(Record, samples) == 27964);
    assert!(offset_of!(Record, layers) == 27968);
    assert!(offset_of!(Record, resolve_surf) == 27976);
    assert!(offset_of!(Record, zs_on) == 28296);
    assert!(offset_of!(Record, zs_fmt) == 28300);
    assert!(offset_of!(Record, zs_clear_depth) == 28304);
    assert!(offset_of!(Record, zs_clear_stencil) == 28308);
    assert!(offset_of!(Record, zs) == 28312);
    assert!(offset_of!(Record, zs_scratch) == 28408);
    assert!(offset_of!(Record, vis_results) == 28424);
    assert!(offset_of!(Record, vis_size) == 28432);
    assert!(offset_of!(Record, vis_add) == 28440);
    assert!(offset_of!(Record, vis_mode) == 28448);
    assert!(offset_of!(Record, vis_bo) == 28456);
    assert!(offset_of!(Record, njobs) == 28712);
    assert!(offset_of!(Record, draws_done) == 28716);
    assert!(offset_of!(Record, barriers) == 28720);
    assert!(offset_of!(Record, prepare_split) == 28728);
    assert!(offset_of!(Record, prepare_ctx) == 28736);
    assert!(offset_of!(Record, qc) == 28744);
    assert!(offset_of!(Record, gpu_us) == 33352);
};

impl Record {
    /// # Safety
    /// Retain the recording and its current job under the compiler lock
    /// or with exclusive encoder ownership before publication.
    pub(super) unsafe fn shape(pass: *const Self) -> crate::resources::Job {
        // SAFETY: Read only the immutable attachment counts and the current
        // job number. A compositor receipt may be published concurrently.
        unsafe {
            crate::resources::Job {
                targets: (*pass).nrt,
                samples: (*pass).samples,
                layers: (*pass).layers,
                jobs: (*pass).njobs,
                depth_stencil: (*pass).zs_on,
            }
        }
    }

    pub(super) fn allocate() -> Option<NonNull<Self>> {
        // SAFETY: All fields admit zero bits, including the optional
        // callback and initially empty job. The final owner uses free.
        NonNull::new(unsafe { calloc(1, size_of::<Self>()).cast() })
    }
}

/// # Safety
/// Lend a live pass whose encoder has finished updating the write flag.
// SAFETY: Sole implementation of the Metal pass query in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pass_writes_memory(pass: *const Record) -> c_int {
    // SAFETY: Only the encoder-owned write flag is sampled here.
    unsafe { (*pass).writes_memory }.into()
}
