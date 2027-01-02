//! Validate before allocating. Keep the recording stationary from its
//! first attachment through release, including pool exhaustion and retry.

use super::{pending, record::Record, wrappers::Wrappers};
use crate::compiler_ffi::{calloc, snprintf, startup};
use crate::pass::creation::{Descriptor, Surface};
use crate::pass::targets::{Aspect, Color};
use crate::pass::{Attachment, Pass, Target, V3d};
use crate::resources::Pools;
use core::ffi::{CStr, c_char, c_void};
use core::ptr::{self, NonNull};
use pectin_graphics_v3d::compiler as v3d;

struct View {
    pass: *mut Record,
    colors: [Color; 8],
    width: u32,
    height: u32,
}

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

impl Targets {
    /// # Safety
    /// Borrow fields of a locked recording. Refresh after a restart.
    pub(super) unsafe fn new(pass: *mut c_void) -> Self {
        let pass = pass.cast::<Record>();
        // SAFETY: The caller retains these disjoint fields through setup.
        unsafe {
            Self {
                device: startup::state().device,
                job: (&raw mut (*pass).job).cast(),
                pool: &raw mut (*pass).pool,
                colors: &raw mut (*pass).rts,
                aspects: &raw const (*pass).zs,
                count: &raw mut (*pass).nrt,
                jobs: &raw mut (*pass).njobs,
                depth: &raw mut (*pass).zs_clear_depth,
                stencil: &raw mut (*pass).zs_clear_stencil,
                width: (*pass).width,
                height: (*pass).height,
                samples: (*pass).samples,
                layers: (*pass).layers,
                format: (*pass).zs_fmt,
                zs: (*pass).zs_on,
            }
        }
    }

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

struct Snapshot {
    pools: *mut [*mut c_void; 16],
    busy: *mut [bool; 16],
    device: *mut c_void,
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
                pool = v3d::prepare_pool(self.device, pool, calloc, plan.binning, plan.indirect);
                (*self.pools)[plan.index] = pool;
            }
            let pool = NonNull::new(pool)?;
            (*self.busy)[plan.index] = true;
            Some(pool)
        }
    }
}

impl View {
    fn allocate(plan: &Pass) -> Option<Self> {
        let pass = Record::allocate()?.as_ptr();
        // SAFETY: This fresh allocation remains private until binding.
        unsafe {
            (*pass).samples = plan.samples;
            (*pass).layers = plan.layers;
            (*pass).has_depth = plan.has_depth;
            (*pass).has_stencil = plan.has_stencil;
            (*pass).zs_on = plan.zs_on;
            if plan.zs_on {
                (*pass).zs_fmt = plan.zs_format.into();
            }
        }
        Some(Self {
            pass,
            colors: [Color::default(); 8],
            width: plan.width,
            height: plan.height,
        })
    }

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
        let bo = unsafe {
            Wrappers {
                head: &raw mut (*self.pass).wraps,
            }
            .wrap(kind.client(attachment, target.bytes))
        };
        if bo.is_null() {
            return false;
        }
        let surface = target.surface(bo, matches!(kind, Surface::Stencil));
        let slot = index as usize;
        // SAFETY: Only validated slots are written. Resolve follows its own
        // primary target and is retained even for a late store decision.
        unsafe {
            match kind {
                Surface::Color => self.colors[slot] = target.color_target(surface, attachment),
                Surface::Resolve => {
                    (*self.pass).resolve_surf[slot] = surface;
                    target.resolve_target(&mut self.colors[slot], surface);
                }
                Surface::Depth | Surface::Stencil => (*self.pass).zs[slot] = target.aspect(surface),
            }
        }
        true
    }
}

/// # Safety
/// Supply a complete descriptor for a ready backend and a disjoint writable
/// error span with a first byte even at size zero. Enter without the compiler
/// lock and retain all resources of a successful pass through completion.
// SAFETY: Sole implementation of the Metal pass constructor in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pass_begin(
    descriptor: *const Descriptor,
    error: *mut u8,
    size: usize,
) -> *mut c_void {
    // SAFETY: Forward the descriptor and diagnostic with their original lifetime.
    unsafe { begin_pass(descriptor, error, size) }
}

/// # Safety
/// Meet mfrp_pass_begin's descriptor and diagnostic requirements. Compiler
/// startup must have finished before this thread begins encoding passes.
pub(crate) unsafe fn begin_pass(
    descriptor: *const Descriptor,
    error: *mut u8,
    size: usize,
) -> *mut c_void {
    // SAFETY: Clear the diagnostic before the readiness check or any lock.
    unsafe { error.write(0) };
    let error = error.cast();
    let state = startup::state();
    // SAFETY: The renderer publishes readiness before admitting new passes.
    let ready = unsafe { *state.ready };
    if !ready {
        // SAFETY: The caller lends an error span before descriptor validation.
        unsafe { snprintf(error, size, c"GPU back end not initialised".as_ptr()) };
        return ptr::null_mut();
    }
    // SAFETY: A ready device requires a complete, immutable descriptor.
    let descriptor = unsafe { &*descriptor };
    let mut owner = None;
    let reason = descriptor.begin(
        &V3d,
        |plan| {
            let view = View::allocate(plan)?;
            // SAFETY: Only a successful allocation acquires the lock. Keep
            // it through all callbacks and release of any initialized prefix.
            let lock = unsafe { startup::acquire() };
            owner = Some((view.pass, lock));
            // SAFETY: Earlier queued jobs own distinct, locked recordings.
            unsafe { pending::Pending::locked(state.pending) }.make_room();
            Some(view)
        },
        // SAFETY: The planner supplies a validated index and a matching target.
        |view, kind, slot, attachment, target| unsafe { view.bind(kind, slot, attachment, target) },
        |view, count| {
            // SAFETY: Publish dimensions only after binding. Refresh the
            // locked pool snapshot after each retirement before retrying.
            let current = unsafe {
                (*view.pass).width = view.width;
                (*view.pass).height = view.height;
                Snapshot {
                    pools: state.pending.storage.pools,
                    busy: state.pending.storage.busy,
                    device: state.device,
                    window_server: pending::Pending::locked(state.pending).window_server(),
                }
            };
            let compact = descriptor
                .job(count)
                .compact(current.window_server, current.compact_disabled());
            // SAFETY: The lock protects selection through assignment. Success
            // transfers this reservation to the partially initialized pass.
            unsafe {
                let Some(pool) = current.reserve(compact) else {
                    return false;
                };
                let targets = Targets::new(view.pass.cast());
                *targets.pool = pool.as_ptr();
                *targets.colors = view.colors;
                *targets.count = count;
                if targets.zs {
                    (*targets.depth, *targets.stencil) = descriptor.clears();
                }
            }
            true
        },
        // SAFETY: Only older pending passes can be retired while allocating.
        || unsafe { pending::Pending::locked(state.pending).retire_if_pending() },
        |view, bounds| {
            // SAFETY: The eight temporary slots were zeroed before binding.
            // A new pass has no prior jobs, so its load actions are unchanged.
            unsafe { Targets::new(view.pass.cast()).begin(&view.colors, bounds) }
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
    let Some((pass, lock)) = owner else {
        return ptr::null_mut();
    };
    if refused {
        // SAFETY: The locked queue retains no reference to this rejected pass.
        unsafe { state.pending.storage.release(pass.cast()) };
    }
    drop(lock);
    if refused {
        // SAFETY: Log only failures after allocation and after releasing the
        // mutex, using the caller's possibly truncated diagnostic.
        unsafe { (state.log)(c"mfrp: pass refused: %s".as_ptr(), error) };
        return ptr::null_mut();
    }
    pass.cast()
}

/// # Safety
/// Enter unlocked with an open unqueued pass or null. Transfer all pass
/// storage and end every borrow before aborting.
// SAFETY: Sole implementation of the Metal cancellation entry in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pass_abort(pass: *mut c_void) {
    // SAFETY: The caller relinquishes the unsubmitted recording.
    unsafe { abort_pass(pass) };
}

/// # Safety
/// Meet mfrp_pass_abort's ownership and locking requirements.
pub(crate) unsafe fn abort_pass(pass: *mut c_void) {
    if !pass.is_null() {
        // SAFETY: The open pass is private to this caller. Release all
        // wrappers and BOs under the same mutex as normal completion.
        unsafe { startup::locked(|state| state.pending.storage.release(pass)) };
    }
}
