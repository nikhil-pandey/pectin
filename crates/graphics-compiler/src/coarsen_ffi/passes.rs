//! Pass-local handles for the locked compute variant driver. Mesa owns the
//! control-flow list, cursors and instructions behind the store handles.

use super::{Builder, Ctx, Def, Emit, apply_coarsening, hoist};
use crate::compiler::prepare::{FlushResult, flushes};
use crate::compiler::variant::{self, CleanupPass};
use crate::sampling_nir::imageblock::Flush;
use crate::sampling_nir::lower::Lower;
use crate::texture::format::Format;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

#[cfg(native_texture_test)]
pub(crate) mod workload;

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
    flushes: unsafe extern "C" fn(Job) -> *const c_void,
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
    finish_flushes: unsafe extern "C" fn(Job),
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

#[cfg(any(native_texture_test, native_coarsen_test))]
impl Ops {
    pub(crate) fn fixture() -> &'static Self {
        // SAFETY: The comparison adapter shares the production pass
        // table. Its immutable operation pointers live for the process.
        unsafe extern "C" {
            safe fn pectin_fixture_passes() -> &'static Ops;
        }
        pectin_fixture_passes()
    }

    /// # Safety
    /// Supply one private shader. No original instructions or definitions
    /// may remain borrowed across a cleanup that can replace them.
    pub(crate) unsafe fn cleanup(shader: Job, pass: CleanupPass) -> bool {
        // SAFETY: compute_pass.h supplies these exact Mesa pass tags.
        unsafe extern "C" {
            fn pectin_fixture_cleanup(shader: Job, pass: CleanupPass) -> bool;
        }
        // SAFETY: Run synchronously during the exclusive shader borrow.
        unsafe { pectin_fixture_cleanup(shader, pass) }
    }
}

impl Ops {
    /// # Safety
    /// Supply a locked private variant job and the immutable native tables
    /// from mfcs_coarsen.h and mfcs_hoist.h. All deferred stores must retain
    /// the five live operands required by hoist::apply.
    pub(crate) unsafe fn hoist(
        &self,
        job: Job,
        local: &[u32; 3],
        shared: u32,
        mut cleanup: impl FnMut(CleanupPass) -> bool,
    ) {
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
        cleanup(CleanupPass::DeadCode);
    }

    /// # Safety
    /// The private shader and local dimensions must satisfy
    /// apply_coarsening. Supply the native wg_operations table and a live
    /// diagnostic buffer on the variant job.
    pub(crate) unsafe fn coarsen(
        &self,
        job: Job,
        local: &[u32; 3],
        cleanup: impl FnMut(CleanupPass) -> bool,
    ) -> bool {
        // SAFETY: The compiler owns the whole job for this operation.
        let ok = unsafe { self.coarsen_graph(job, local, cleanup) };
        if !ok {
            // SAFETY: The private diagnostic buffer stays live on failure.
            unsafe { (self.coarsen_failed)(job) };
        }
        ok
    }

    /// # Safety
    /// Supply the same fresh variant context and cleanup passes as coarsen.
    /// The graph comparison has no diagnostic output or cache entry.
    pub(super) unsafe fn coarsen_graph(
        &self,
        job: Job,
        local: &[u32; 3],
        cleanup: impl FnMut(CleanupPass) -> bool,
    ) -> bool {
        // SAFETY: The context supplies a fresh shader with no live cursors.
        unsafe {
            let ctx = Ctx((self.context)(job, false), PhantomData);
            let ops = &*self.workgroup.cast::<super::Ops<'_>>();
            apply_coarsening(ops, ctx, local, cleanup)
        }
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
    /// The lowering context retains the stage's format and sampler tables
    /// and an exclusive, writable diagnostic span through the final edit.
    pub(crate) unsafe fn flush(
        &self,
        job: Job,
        physical: u32,
        mut cleanup: impl FnMut(CleanupPass) -> bool,
    ) -> bool {
        cleanup(CleanupPass::ConstantFolding);
        cleanup(CleanupPass::Algebraic);
        // SAFETY: The cursor is initialized after folding. Native callbacks
        // read the live lower_ctx and mutate only disjoint graph storage.
        let ctx = unsafe { &*(self.flushes)(job).cast::<Lower<'_>>() };
        // SAFETY: The native cursor enumerates each original store once.
        // Collect all handles before graph changes can affect traversal.
        let stores = core::iter::from_fn(|| unsafe { (self.next)(job) }).collect();
        let result = flushes(
            stores,
            // SAFETY: Inspect the source only before removing this store.
            |store| unsafe { (self.slot)(store) },
            |slot| ctx.format(slot),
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
        match result {
            FlushResult::Empty => true,
            FlushResult::Done => {
                // SAFETY: Every original store was replaced and all graph
                // handles expired before invalidating the shader metadata.
                unsafe { (self.finish_flushes)(job) };
                cleanup(CleanupPass::LowerVarsToSsa);
                cleanup(CleanupPass::DeadCode);
                cleanup(CleanupPass::RemoveDeadVariables);
                true
            }
            FlushResult::Missing(slot) => ctx.fail(format_args!(
                "texture {slot} (write): no texture bound or unsupported pixel format"
            )),
            FlushResult::Unsupported => {
                ctx.fail(format_args!("imageblock flush: unsupported slice format"))
            }
        }
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the private shader, job, tables and dimensions required by
/// Ops::hoist. The cleanup callback runs synchronously on this shader.
// SAFETY: Sole comparison export for hoist_imageblock_flushes in mfcs.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_imageblock_hoist(
    ops: &Ops,
    job: Job,
    local: &[u32; 3],
    shared: u32,
    shader: Job,
    cleanup: unsafe extern "C" fn(Job, CleanupPass) -> bool,
) {
    // SAFETY: The fixture owns the clone through the last cleanup pass.
    unsafe { ops.hoist(job, local, shared, |pass| cleanup(shader, pass)) };
}

#[cfg(feature = "comparison")]
/// # Safety
/// The fixture supplies the exclusive clone, lowering context and
/// callback tables required by Ops::flush for this synchronous call.
// SAFETY: Sole comparison export for lower_imageblock_flushes in mfcs.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_imageblock_flush(
    ops: &Ops,
    job: Job,
    physical: u32,
    shader: Job,
    cleanup: unsafe extern "C" fn(Job, CleanupPass) -> bool,
) -> bool {
    // SAFETY: The fixture owns the clone through the last cleanup pass.
    unsafe { ops.flush(job, physical, |pass| cleanup(shader, pass)) }
}
