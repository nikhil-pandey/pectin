//! Bind a pass under the compiler lock. The native context owns the partial
//! pass, the temporary color array and the pool until commit or cleanup.

use super::{pending, wrappers::Wrappers};
use crate::pass::creation::{Descriptor, Surface};
use crate::pass::targets::{Aspect, Color, Surface as Image};
use crate::pass::{Attachment, Diagnostic, Pass, Target, V3d};
use crate::resources::Pools;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;
use pectin_graphics_v3d::compiler as v3d;

#[repr(C)]
struct View {
    wrappers: Wrappers,
    colors: *mut [Color; 8],
    resolves: *mut Image,
    aspects: *mut Aspect,
}

#[repr(C)]
struct Snapshot {
    pools: *mut [*mut c_void; 16],
    busy: *mut [bool; 16],
    device: *mut c_void,
    calloc: unsafe extern "C" fn(usize, usize) -> *mut c_void,
    window_server: bool,
    disabled: bool,
}

#[repr(C)]
struct Ops {
    allocate: unsafe extern "C" fn(*mut c_void, &Pass, *mut View) -> bool,
    pending: &'static pending::Ops,
    snapshot: unsafe extern "C" fn(*mut c_void) -> Snapshot,
    assign: unsafe extern "C" fn(*mut c_void, u32, *mut c_void),
    start: unsafe extern "C" fn(*mut c_void, bool, &[Color; 8]) -> bool,
}

const _: () = {
    assert!(size_of::<View>() == 40 && align_of::<View>() == 8);
    assert!(offset_of!(View, wrappers) == 0 && offset_of!(View, colors) == 16);
    assert!(offset_of!(View, resolves) == 24 && offset_of!(View, aspects) == 32);
    assert!(size_of::<Snapshot>() == 40 && align_of::<Snapshot>() == 8);
    assert!(offset_of!(Snapshot, pools) == 0 && offset_of!(Snapshot, busy) == 8);
    assert!(offset_of!(Snapshot, device) == 16 && offset_of!(Snapshot, calloc) == 24);
    assert!(offset_of!(Snapshot, window_server) == 32 && offset_of!(Snapshot, disabled) == 33);
    assert!(size_of::<Ops>() == 40 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, allocate) == 0 && offset_of!(Ops, pending) == 8);
    assert!(offset_of!(Ops, snapshot) == 16 && offset_of!(Ops, assign) == 24);
    assert!(offset_of!(Ops, start) == 32);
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
/// Supply the initialized descriptor and synchronous callbacks in mfcs_pass.h.
/// Successful allocation initializes the view and takes the compiler lock.
/// Keep its wrapper head, eight colors, eight resolves and two aspects live
/// until return. Retire only older jobs. Release or commit the partial pass
/// before unlocking and do not retain the temporary target array.
// SAFETY: Sole implementation of pectin_begin_pass in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_begin_pass(
    descriptor: &Descriptor,
    context: *mut c_void,
    ops: &Ops,
) -> Diagnostic {
    descriptor.begin(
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
                Some(view.assume_init())
            }
        },
        // SAFETY: The planner supplies a validated index and a matching target.
        |view, kind, slot, attachment, target| unsafe { view.bind(kind, slot, attachment, target) },
        |_, count| {
            // SAFETY: Snapshot the locked pools again after each retirement.
            let current = unsafe { (ops.snapshot)(context) };
            let compact = descriptor
                .job(count)
                .compact(current.window_server, current.disabled);
            // SAFETY: The lock protects selection through assignment. Success
            // transfers this reservation to the partially initialized pass.
            unsafe {
                let Some(pool) = current.reserve(compact) else {
                    return false;
                };
                (ops.assign)(context, count, pool.as_ptr());
            }
            true
        },
        // SAFETY: Only older pending passes can be retired while allocating.
        || unsafe { pending::Pending::locked(ops.pending).retire_if_pending() },
        |view, bounds| {
            // SAFETY: The eight temporary slots were zeroed before binding.
            // A new pass has no prior jobs, so its load actions are unchanged.
            unsafe { (ops.start)(context, bounds, &*view.colors) }
        },
    )
}
