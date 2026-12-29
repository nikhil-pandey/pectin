//! Bind a pass under the compiler lock. The native context owns the partial
//! pass, the temporary color array and the pool until commit or cleanup.

use super::{pending, wrappers::Wrappers};
use crate::pass::creation::{Descriptor, Surface};
use crate::pass::targets::{Aspect, Color, Surface as Image};
use crate::pass::{Attachment, Diagnostic, Pass, Target, V3d};
use crate::resources::{PoolPlan, Pools};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};

#[repr(C)]
struct View {
    wrappers: Wrappers,
    colors: *mut [Color; 8],
    resolves: *mut Image,
    aspects: *mut Aspect,
}

#[repr(C)]
struct Snapshot {
    pools: Pools,
    window_server: bool,
    disabled: bool,
}

#[repr(C)]
struct Ops {
    allocate: unsafe extern "C" fn(*mut c_void, &Pass, *mut View) -> bool,
    pending: &'static pending::Ops,
    snapshot: unsafe extern "C" fn(*mut c_void) -> Snapshot,
    reserve: unsafe extern "C" fn(*mut c_void, u32, PoolPlan) -> bool,
    start: unsafe extern "C" fn(*mut c_void, bool, &[Color; 8]) -> bool,
}

const _: () = {
    assert!(size_of::<View>() == 40 && align_of::<View>() == 8);
    assert!(offset_of!(View, wrappers) == 0 && offset_of!(View, colors) == 16);
    assert!(offset_of!(View, resolves) == 24 && offset_of!(View, aspects) == 32);
    assert!(size_of::<Snapshot>() == 8 && align_of::<Snapshot>() == 2);
    assert!(offset_of!(Snapshot, pools) == 0 && offset_of!(Snapshot, window_server) == 6);
    assert!(offset_of!(Snapshot, disabled) == 7);
    assert!(size_of::<Ops>() == 40 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, allocate) == 0 && offset_of!(Ops, pending) == 8);
    assert!(offset_of!(Ops, snapshot) == 16 && offset_of!(Ops, reserve) == 24);
    assert!(offset_of!(Ops, start) == 32);
};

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
            let plan = current.pools.plan(compact, current.window_server);
            // SAFETY: No pool is added or released between planning and reserve.
            unsafe { (ops.reserve)(context, count, plan) }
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
