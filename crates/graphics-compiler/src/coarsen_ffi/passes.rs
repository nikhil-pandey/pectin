//! Pass-local handles for the locked compute variant driver. Mesa owns the
//! control-flow list, cursors and instructions behind the store handles.

use super::{Builder, Ctx, Def, Emit, apply_coarsening, hoist};
use crate::compiler::prepare::{FlushResult, VariantKey};
use crate::compiler::variant;
use crate::sampling_nir::imageblock::Flush;
use crate::texture::format::Format;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

type Job = *mut c_void;
type Store = NonNull<c_void>;

#[repr(C)]
struct Guard<'a> {
    builder: Builder<'a>,
    id: Def<'a>,
    limit: Def<'a>,
}

#[repr(C)]
pub(crate) struct Ops {
    workgroup: *const c_void,
    hoisting: *const c_void,
    context: unsafe extern "C" fn(Job, bool) -> NonNull<c_void>,
    finish_hoist: unsafe extern "C" fn(Job, u32),
    coarsen_failed: unsafe extern "C" fn(Job),
    guard: for<'a> unsafe extern "C" fn(Job, &mut MaybeUninit<Guard<'a>>),
    finish_guard: unsafe extern "C" fn(Job, Def<'_>),
    flushes: unsafe extern "C" fn(Job),
    next: unsafe extern "C" fn(Job) -> Option<Store>,
    slot: unsafe extern "C" fn(Store) -> u32,
    input: for<'a> unsafe extern "C" fn(
        Job,
        Store,
        &'static Format,
        u32,
        u32,
        &mut MaybeUninit<Flush<'a>>,
    ),
    remove: unsafe extern "C" fn(Store),
    finish_flushes: unsafe extern "C" fn(Job, FlushResult, u32),
}

const _: () = {
    assert!(size_of::<Guard<'_>>() == 24 && align_of::<Guard<'_>>() == 8);
    assert!(offset_of!(Guard<'_>, builder) == 0 && offset_of!(Guard<'_>, id) == 8);
    assert!(offset_of!(Guard<'_>, limit) == 16);
    assert!(size_of::<Ops>() == 104 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, workgroup) == 0 && offset_of!(Ops, hoisting) == 8);
    assert!(offset_of!(Ops, context) == 16 && offset_of!(Ops, finish_hoist) == 24);
    assert!(offset_of!(Ops, coarsen_failed) == 32 && offset_of!(Ops, guard) == 40);
    assert!(offset_of!(Ops, finish_guard) == 48 && offset_of!(Ops, flushes) == 56);
    assert!(offset_of!(Ops, next) == 64 && offset_of!(Ops, slot) == 72);
    assert!(offset_of!(Ops, input) == 80 && offset_of!(Ops, remove) == 88);
    assert!(offset_of!(Ops, finish_flushes) == 96);
};

impl Ops {
    /// # Safety
    /// Supply a locked private variant job and the immutable native tables
    /// from mfcs_coarsen.h and mfcs_hoist.h. All deferred stores must retain
    /// the five live operands required by hoist::apply.
    pub(crate) unsafe fn hoist(&self, job: Job, local: &[u32; 3], shared: u32) {
        // SAFETY: The native context initializes the shader and entry point.
        // Both callback tables borrow handles only for the duration of apply.
        let updated = unsafe {
            let ctx = Ctx((self.context)(job, true), PhantomData);
            let ops = &*self.workgroup.cast::<super::Ops<'_>>();
            let extra = &*self.hoisting.cast::<hoist::HoistOps<'_>>();
            hoist::apply(ops, extra, ctx, local, shared)
        };
        // SAFETY: Cleanup may now invalidate all original graph handles.
        unsafe { (self.finish_hoist)(job, updated) };
    }

    /// # Safety
    /// The private shader and local dimensions must satisfy
    /// apply_coarsening. Supply the native wg_operations table and a live
    /// diagnostic buffer on the variant job.
    pub(crate) unsafe fn coarsen(&self, job: Job, local: &[u32; 3]) -> bool {
        // SAFETY: The context supplies a fresh shader with no live cursors.
        let ok = unsafe {
            let ctx = Ctx((self.context)(job, false), PhantomData);
            let ops = &*self.workgroup.cast::<super::Ops<'_>>();
            apply_coarsening(ops, ctx, local)
        };
        if !ok {
            // SAFETY: The private diagnostic buffer stays live on failure.
            unsafe { (self.coarsen_failed)(job) };
        }
        ok
    }

    /// # Safety
    /// The job exclusively owns the shader. The native guard callback
    /// must extract the body and initialize a cursor after two live
    /// three-component 32-bit values in the same entry point.
    pub(crate) unsafe fn guard(&self, job: Job) {
        let mut guard = MaybeUninit::uninit();
        // SAFETY: The job owns the extracted list and cursor across calls.
        unsafe { (self.guard)(job, &mut guard) };
        // SAFETY: The callback initialized the complete record and the
        // immutable workgroup table remains valid for this cursor.
        let Guard { builder, id, limit } = unsafe { guard.assume_init() };
        // SAFETY: The native wg_operations table supplies this shader's ALU.
        let ops = unsafe { &*self.workgroup.cast::<super::Ops<'_>>() };
        let predicate = variant::grid_guard(&Emit { ops, builder }, id, limit);
        // SAFETY: Reinsert the body exactly once under its new predicate.
        unsafe { (self.finish_guard)(job, predicate) };
    }

    /// # Safety
    /// Keep the private job, its immutable variant key and all original
    /// stores live until each is lowered or the scan finishes. The input
    /// callback must fill a complete Flush with live slice-store sources,
    /// the native sample and imageblock tables and an exclusive builder.
    pub(crate) unsafe fn flush(&self, job: Job, key: &VariantKey, physical: u32) -> bool {
        // SAFETY: Folding completes before the read-only walk begins.
        unsafe { (self.flushes)(job) };
        // SAFETY: The native cursor enumerates each original store once.
        // Collect all handles before graph changes can affect traversal.
        let stores = core::iter::from_fn(|| unsafe { (self.next)(job) }).collect();
        let (result, slot) = key.flushes(
            stores,
            // SAFETY: Inspect the source only before removing this store.
            |store| unsafe { (self.slot)(store) },
            |store, slot, format| {
                let mut input = MaybeUninit::uninit();
                // SAFETY: The selected store is still linked. The descriptor
                // is static and the cursor is private to this replacement.
                unsafe { (self.input)(job, store, format, slot, physical, &mut input) };
                // SAFETY: The callback initialized the entire input. All
                // handles expire before removal changes the instruction list.
                if !unsafe { input.assume_init() }.lower() {
                    return false;
                }
                // SAFETY: Each original store is replaced at most once.
                unsafe { (self.remove)(store) };
                true
            },
        );
        // SAFETY: All handles have expired. Only a completed nonempty
        // pass updates metadata and runs the final graph cleanup.
        unsafe { (self.finish_flushes)(job, result, slot) };
        matches!(result, FlushResult::Empty | FlushResult::Done)
    }
}
