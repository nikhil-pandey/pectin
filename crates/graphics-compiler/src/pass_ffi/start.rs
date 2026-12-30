//! Bind a pass under the compiler lock. Commit or release the partial pass
//! before returning the native caller’s temporary color array.

use super::{pending, wrappers::Wrappers};
use crate::pass::creation::{Descriptor, Surface};
use crate::pass::targets::{Aspect, Color, Surface as Image};
use crate::pass::{Attachment, Pass, Target, V3d};
use crate::resources::Pools;
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr::{self, NonNull};
use pectin_graphics_v3d::compiler as v3d;

#[repr(C)]
struct View {
    wrappers: Wrappers,
    colors: *mut [Color; 8],
    resolves: *mut Image,
    aspects: *mut Aspect,
    pass: *mut c_void,
}

#[repr(C)]
pub(super) struct Targets {
    device: *mut c_void,
    job: *mut c_void,
    pool: *mut *mut c_void,
    colors: *mut [Color; 8],
    aspects: *const [Aspect; 2],
    count: *mut u32,
    jobs: *mut u32,
    depth: *mut f32,
    stencil: *mut u8,
    width: u32,
    height: u32,
    samples: u32,
    layers: u32,
    format: u32,
    zs: bool,
}

const _: () = {
    assert!(size_of::<Targets>() == 96 && align_of::<Targets>() == 8);
    assert!(offset_of!(Targets, device) == 0 && offset_of!(Targets, job) == 8);
    assert!(offset_of!(Targets, pool) == 16 && offset_of!(Targets, colors) == 24);
    assert!(offset_of!(Targets, aspects) == 32 && offset_of!(Targets, count) == 40);
    assert!(offset_of!(Targets, jobs) == 48 && offset_of!(Targets, depth) == 56);
    assert!(offset_of!(Targets, stencil) == 64 && offset_of!(Targets, width) == 72);
    assert!(offset_of!(Targets, height) == 76 && offset_of!(Targets, samples) == 80);
    assert!(offset_of!(Targets, layers) == 84 && offset_of!(Targets, format) == 88);
    assert!(offset_of!(Targets, zs) == 92);
};

impl Targets {
    /// # Safety
    /// Supply the locked, initialized recording and retain all referenced
    /// BOs until completion. The job copies the pair before returning.
    pub(super) unsafe fn install(&self, aspects: &[Aspect; 2]) -> bool {
        // SAFETY: The clear values are disjoint from the job and the targets
        // have the checked layout of two mf_zs_target records.
        unsafe {
            v3d::attach_compiler_aspects(
                self.job,
                aspects.as_ptr().cast(),
                self.format,
                *self.depth,
                *self.stencil,
            )
        }
    }

    /// # Safety
    /// The locked pass owns one reserved pool and its stationary job. The
    /// previous job, if any, has retired and been destroyed. Retain every
    /// attached BO across splits, including any temporary scratch aspects.
    pub(super) unsafe fn begin(&self, colors: &[Color; 8], bounds_only: bool) -> bool {
        // SAFETY: The pool and target count are initialized before setup.
        // The encoder copies its inputs into the distinct job allocation.
        let ready = unsafe {
            v3d::begin_compiler_job(
                self.device,
                self.job,
                *self.pool,
                colors.as_ptr().cast(),
                v3d::RenderConfig {
                    targets: *self.count,
                    width: self.width,
                    height: self.height,
                    samples: self.samples,
                    layers: self.layers,
                    bounds_only,
                },
            )
        };
        if !ready {
            return false;
        }
        // SAFETY: The initialized job and both retained targets belong to
        // the current pass. Count a started job even if adding a BO fails.
        unsafe {
            let ok = !self.zs || self.install(&*self.aspects);
            *self.jobs = (*self.jobs).wrapping_add(1);
            ok
        }
    }
}

#[repr(C)]
struct Snapshot {
    pools: *mut [*mut c_void; 16],
    busy: *mut [bool; 16],
    device: *mut c_void,
    calloc: unsafe extern "C" fn(usize, usize) -> *mut c_void,
    window_server: bool,
}

// SAFETY: stdlib.h returns a borrowed process setting or null.
unsafe extern "C" {
    fn getenv(name: *const c_char) -> *const c_char;
}

impl Snapshot {
    fn compact_disabled(&self) -> bool {
        if self.window_server {
            return false;
        }
        // SAFETY: Compare the terminated setting immediately, before any
        // further lookup. Only an exact "0" disables compact test jobs.
        unsafe {
            let value = getenv(c"MFRP_COMPACT_TEST".as_ptr());
            !value.is_null() && CStr::from_ptr(value) == c"0"
        }
    }
}

#[repr(C)]
struct Ops {
    allocate: unsafe extern "C" fn(*mut c_void, &Pass, *mut View) -> bool,
    pending: &'static pending::Ops,
    snapshot: unsafe extern "C" fn(*mut c_void) -> Snapshot,
    targets: unsafe extern "C" fn(*mut c_void) -> Targets,
    unlock: unsafe extern "C" fn(),
    log: unsafe extern "C" fn(*const c_char, ...),
}

const _: () = {
    assert!(size_of::<View>() == 48 && align_of::<View>() == 8);
    assert!(offset_of!(View, pass) == 40);
    assert!(offset_of!(View, wrappers) == 0 && offset_of!(View, colors) == 16);
    assert!(offset_of!(View, resolves) == 24 && offset_of!(View, aspects) == 32);
    assert!(size_of::<Snapshot>() == 40 && align_of::<Snapshot>() == 8);
    assert!(offset_of!(Snapshot, pools) == 0 && offset_of!(Snapshot, busy) == 8);
    assert!(offset_of!(Snapshot, device) == 16 && offset_of!(Snapshot, calloc) == 24);
    assert!(offset_of!(Snapshot, window_server) == 32);
    assert!(size_of::<Ops>() == 48 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, allocate) == 0 && offset_of!(Ops, pending) == 8);
    assert!(offset_of!(Ops, snapshot) == 16 && offset_of!(Ops, targets) == 24);
    assert!(offset_of!(Ops, unlock) == 32 && offset_of!(Ops, log) == 40);
};

impl Snapshot {
    /// # Safety
    /// Hold the compiler lock. Only an idle pool may be reset and all its
    /// retained allocations must belong to this device. Keep the table and
    /// the separate busy array live through reservation.
    unsafe fn reserve(&self, compact: bool) -> Option<NonNull<c_void>> {
        let mut state = Pools::default();
        for i in 0..16 {
            // SAFETY: Both tables have sixteen initialized slots. A non-null
            // pool stays allocated even while checked out to another pass.
            unsafe {
                let pool = (*self.pools)[i];
                if !pool.is_null() {
                    state.allocated |= 1 << i;
                }
                if (*self.busy)[i] {
                    state.busy |= 1 << i;
                } else if !pool.is_null() && v3d::compact_pool(pool) {
                    state.compact |= 1 << i;
                }
            }
        }
        let plan = state.plan(compact, self.window_server)?;
        // SAFETY: The policy selected a free slot in this locked snapshot.
        // No table reference crosses reset or allocation. A failed allocation
        // leaves the slot available for a retry after retiring older passes.
        unsafe {
            let mut pool = (*self.pools)[plan.index];
            if plan.initialize {
                pool =
                    v3d::prepare_pool(self.device, pool, self.calloc, plan.binning, plan.indirect);
                (*self.pools)[plan.index] = pool;
            }
            let pool = NonNull::new(pool)?;
            (*self.busy)[plan.index] = true;
            Some(pool)
        }
    }
}

impl View {
    /// # Safety
    /// The compiler lock is held. All destinations are live and disjoint
    /// from the descriptor, wrappers and each other. The validated index is
    /// below eight for color or resolve and below two for depth or stencil.
    unsafe fn bind(
        &mut self,
        kind: Surface,
        index: u32,
        attachment: &Attachment,
        target: &Target,
    ) -> bool {
        // SAFETY: Each attachment is wrapped before inspecting the next one.
        let bo = unsafe { self.wrappers.wrap(kind.client(attachment, target.bytes)) };
        if bo.is_null() {
            return false;
        }
        let surface = target.surface(bo, matches!(kind, Surface::Stencil));
        let slot = index as usize;
        // SAFETY: Only validated slots are written. Resolve follows its own
        // primary target and is retained even for a late store decision.
        unsafe {
            match kind {
                Surface::Color => (*self.colors)[slot] = target.color_target(surface, attachment),
                Surface::Resolve => {
                    self.resolves.add(slot).write(surface);
                    target.resolve_target(&mut (*self.colors)[slot], surface);
                }
                Surface::Depth | Surface::Stencil => {
                    self.aspects.add(slot).write(target.aspect(surface))
                }
            }
        }
        true
    }
}

/// # Safety
/// A ready backend supplies an initialized descriptor. Lend an exclusive
/// diagnostic buffer, initially empty, through the last synchronous callback.
/// Allocation transfers the initialized view and compiler lock together.
/// The wrapper head, eight colors, eight resolves and two aspects remain
/// live until release or commit. Only older jobs can retire during setup.
// SAFETY: Sole implementation of pectin_begin_pass in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_begin_pass(
    ready: bool,
    descriptor: *const Descriptor,
    context: *mut c_void,
    ops: &Ops,
    error: *mut c_char,
    size: usize,
) -> *mut c_void {
    use crate::compiler_ffi::snprintf;
    if !ready {
        // SAFETY: The caller lends an error span before descriptor validation.
        unsafe { snprintf(error, size, c"GPU back end not initialised".as_ptr()) };
        return ptr::null_mut();
    }
    // SAFETY: A ready device requires a complete, immutable descriptor.
    let descriptor = unsafe { &*descriptor };
    let mut pass = ptr::null_mut();
    let reason = descriptor.begin(
        &V3d,
        |plan| {
            let mut view = MaybeUninit::uninit();
            // SAFETY: Only a successful allocation publishes the complete
            // projection and locks the queue for all remaining operations.
            unsafe {
                if !(ops.allocate)(context, plan, view.as_mut_ptr()) {
                    return None;
                }
                pending::Pending::locked(ops.pending).make_room();
                let view = view.assume_init();
                pass = view.pass;
                Some(view)
            }
        },
        // SAFETY: The planner supplies a validated index and a matching target.
        |view, kind, slot, attachment, target| unsafe { view.bind(kind, slot, attachment, target) },
        |view, count| {
            // SAFETY: Snapshot the locked pools again after each retirement.
            let current = unsafe { (ops.snapshot)(context) };
            let compact = descriptor
                .job(count)
                .compact(current.window_server, current.compact_disabled());
            // SAFETY: The lock protects selection through assignment. Success
            // transfers this reservation to the partially initialized pass.
            unsafe {
                let Some(pool) = current.reserve(compact) else {
                    return false;
                };
                let targets = (ops.targets)(view.pass);
                *targets.pool = pool.as_ptr();
                *targets.colors = *view.colors;
                *targets.count = count;
                if targets.zs {
                    (*targets.depth, *targets.stencil) = descriptor.clears();
                }
            }
            true
        },
        // SAFETY: Only older pending passes can be retired while allocating.
        || unsafe { pending::Pending::locked(ops.pending).retire_if_pending() },
        |view, bounds| {
            // SAFETY: The eight temporary slots were zeroed before binding.
            // A new pass has no prior jobs, so its load actions are unchanged.
            unsafe { (ops.targets)(view.pass).begin(&*view.colors, bounds) }
        },
    );
    let refused = reason.text[0] != 0;
    if refused {
        // SAFETY: Every diagnostic reserves its last byte for the terminator.
        unsafe {
            snprintf(
                error,
                size,
                c"%s".as_ptr(),
                reason.text.as_ptr().cast::<c_char>(),
            )
        };
    }
    if pass.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: Allocation took the lock and returned a unique, unqueued pass.
    // Release every initialized prefix before unlocking. Log only failures
    // after allocation, using the caller's possibly truncated message.
    unsafe {
        if refused {
            ops.pending.storage.release(pass);
        }
        (ops.unlock)();
        if refused {
            (ops.log)(c"mfrp: pass refused: %s".as_ptr(), error);
            return ptr::null_mut();
        }
    }
    pass
}
