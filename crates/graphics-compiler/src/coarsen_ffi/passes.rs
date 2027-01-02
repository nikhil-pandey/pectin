//! Pass-local handles for the locked compute variant driver. Mesa owns the
//! control-flow list, cursors and instructions behind the store handles.

use super::{Builder, Ctx, Def, Emit, apply_coarsening, hoist};
use crate::compiler::prepare::{FlushResult, flushes};
use crate::compiler::variant::{self, CleanupPass};
use crate::compiler_ffi::Pipeline;
use crate::nir_ffi;
use crate::sampling_nir::imageblock::Input;
use crate::sampling_nir::lower::{Inputs, Lower};
use crate::sampling_nir::{Alu, instruction};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;
use pectin_graphics_v3d::compiler::Builder as MesaBuilder;

#[cfg(native_texture_test)]
pub(crate) mod workload;

type Job = *mut c_void;
// The compiler and its fixtures lend this variant only while holding
// the shader exclusively. The lowering context borrows its binding arrays.
#[repr(C)]
pub(crate) struct Context<'a> {
    cursor: [MaybeUninit<u64>; 18],
    pipeline: *const Pipeline,
    key: *const crate::compiler::prepare::VariantKey,
    variant: Job,
    shader: Job,
    lower: Lower<'a>,
    mask: u32,
    workgroup: [MaybeUninit<u64>; 24],
    error: *mut u8,
    capacity: usize,
}

const _: () = {
    assert!(size_of::<Context>() == 536 && align_of::<Context>() == 8);
    assert!(offset_of!(Context, cursor) == 0 && offset_of!(Context, pipeline) == 144);
    assert!(offset_of!(Context, key) == 152 && offset_of!(Context, variant) == 160);
    assert!(offset_of!(Context, shader) == 168 && offset_of!(Context, lower) == 176);
    assert!(offset_of!(Context, mask) == 320 && offset_of!(Context, workgroup) == 328);
    assert!(offset_of!(Context, error) == 520 && offset_of!(Context, capacity) == 528);
};

#[derive(Clone, Copy)]
struct Store(NonNull<c_void>);

impl Store {
    /// # Safety
    /// Keep the entry point live until each distinct store is consumed.
    /// No graph edits may begin before the entire walk is complete.
    unsafe fn collect(entry: Job) -> Vec<Self> {
        // SAFETY: Only an intrinsic can be an image store. Test the
        // dimension before reading any of its five original operands.
        unsafe {
            nir_ffi::instructions(entry)
                .filter(|&instr| instruction::tag(instr) == instruction::INTRINSIC)
                .filter(|&instr| Inputs::new(instr).is_flush())
                .map(|instr| Self(NonNull::new(instr).expect("linked store")))
                .collect()
        }
    }

    /// # Safety
    /// The original slice store and constant texture slot must remain linked.
    unsafe fn slot(self) -> u32 {
        // SAFETY: AIR lowering emits the slot at source zero of every flush.
        unsafe { Inputs::new(self.0.as_ptr()) }
            .constant(0)
            .expect("imageblock slot")
    }

    /// # Safety
    /// Supply the store's private shader and a fresh builder for its entry
    /// point. Retain all operands through the final use of the result.
    unsafe fn input<'a>(
        self,
        builder: &'a mut MesaBuilder,
        context: &Context<'_>,
        physical: u32,
    ) -> Input<'a> {
        // SAFETY: The pipeline owns the immutable AIR record. Only the
        // current builder mutates this shader before its store is removed.
        unsafe {
            Input::from_store(
                Alu::borrow(builder),
                Inputs::new(self.0.as_ptr()),
                physical,
                context.lower.image_width(),
                &(*context.pipeline).info,
            )
        }
    }

    /// # Safety
    /// Consume a linked original store after all its operands have expired.
    unsafe fn remove(self) {
        // SAFETY: An image store has no result definition.
        unsafe { instruction::remove(self.0.as_ptr(), None) };
    }
}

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
}

const _: () = {
    assert!(size_of::<Guard<'_>>() == 24 && align_of::<Guard<'_>>() == 8);
    assert!(offset_of!(Guard<'_>, builder) == 0 && offset_of!(Guard<'_>, id) == 8);
    assert!(offset_of!(Guard<'_>, limit) == 16);
    assert!(size_of::<Ops>() == 56 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, workgroup) == 0 && offset_of!(Ops, hoisting) == 8);
    assert!(offset_of!(Ops, context) == 16 && offset_of!(Ops, finish_hoist) == 24);
    assert!(offset_of!(Ops, coarsen_failed) == 32 && offset_of!(Ops, guard) == 40);
    assert!(offset_of!(Ops, finish_guard) == 48);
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
    pub(crate) unsafe fn coarsen_graph(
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

    #[cfg(native_coarsen_test)]
    /// # Safety
    /// Use a private shader and the same native operations and cleanup
    /// contract as coarsen_graph. The reference edits this graph in place.
    pub(super) unsafe fn reference_coarsen(
        &self,
        job: Job,
        local: [u32; 3],
        cleanup: impl FnMut(CleanupPass) -> bool,
    ) -> bool {
        // SAFETY: This fresh context exclusively borrows the original
        // shader until the reference releases its final cursor.
        unsafe {
            let ctx = Ctx((self.context)(job, false), PhantomData);
            let ops = &*self.workgroup.cast::<super::Ops<'_>>();
            super::reference::transform::run(ops, ctx, local, cleanup)
        }
    }

    #[cfg(native_variant_test)]
    /// # Safety
    /// As for guard, retain the compute entry point while the native
    /// builder extracts and reinserts its body.
    pub(crate) unsafe fn reference_guard(&self, job: Job) {
        let mut guard = MaybeUninit::uninit();
        // SAFETY: guard supplies two three-component vectors and the
        // cursor preceding the extracted body. Finish the branch once.
        unsafe {
            (self.guard)(job, &mut guard);
            let Guard { builder, id, limit } = guard.assume_init();
            let b = Emit {
                builder,
                ops: &*self.workgroup.cast::<super::Ops<'_>>(),
            };
            let x = b.unsigned_lt(b.channel(id, 0), b.channel(limit, 0));
            let y = b.unsigned_lt(b.channel(id, 1), b.channel(limit, 1));
            let xy = b.and(x, y);
            let z = b.unsigned_lt(b.channel(id, 2), b.channel(limit, 2));
            (self.finish_guard)(job, b.and(xy, z));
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
    /// stores live until each is lowered or the scan finishes. Each slice
    /// store must supply all five original operands and a constant slot.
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
        // SAFETY: Folding is complete. Collect all original stores before
        // any replacements can change the graph or introduce new writes.
        let context = unsafe { &*job.cast::<Context<'_>>() };
        // SAFETY: The private compute shader owns one live entry point.
        let entry = unsafe { nir_ffi::pectin_sample_inline_shader_get_entrypoint(context.shader) };
        // SAFETY: No edits begin before collection returns.
        let stores = unsafe { Store::collect(entry) };
        let ctx = &context.lower;
        let result = flushes(
            stores,
            // SAFETY: Inspect the slot before removing the original store.
            |store| unsafe { store.slot() },
            |slot| ctx.format(slot),
            |store, slot, format| {
                // SAFETY: The store is still linked in this implementation.
                // A fresh builder is positioned just before the store.
                let mut builder = unsafe { nir_ffi::pectin_sample_inline_builder_create(entry) };
                // SAFETY: No operands survive the synchronous replacement.
                let input = unsafe { store.input(&mut builder, context, physical) };
                if !input.bind(ctx, slot, format).lower() {
                    return false;
                }
                // SAFETY: Each original store is replaced at most once.
                unsafe { store.remove() };
                true
            },
        );
        match result {
            FlushResult::Empty => true,
            FlushResult::Done => {
                // SAFETY: Every original store was replaced and all graph
                // handles expired before invalidating the shader metadata.
                unsafe { nir_ffi::nir_progress(true, entry, 0) };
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
