//! Pass-local handles for the locked compute variant driver. Mesa owns the
//! control-flow list, cursors and instructions behind the store handles.

use super::{Builder, Def, Emit, analysis::Cursor, apply_coarsening, hoist};
use crate::compiler::prepare::{FlushResult, flushes};
use crate::compiler::variant::{self, CleanupPass};
use crate::compiler_ffi::{Pipeline, snprintf};
use crate::nir_ffi;
use crate::sampling_nir::imageblock::Input;
use crate::sampling_nir::lower::{Inputs, Lower};
use crate::sampling_nir::{Alu, instruction};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;
use pectin_graphics_air::compiler::Info;
use pectin_graphics_v3d::compiler::Builder as MesaBuilder;

#[cfg(native_texture_test)]
pub(crate) mod workload;

type Job = *mut c_void;
// The compiler and its fixtures lend this variant only while holding
// the shader exclusively. The lowering context borrows its binding arrays.
#[repr(C)]
pub(crate) struct Context<'a> {
    cursor: [MaybeUninit<u64>; 18],
    pub(crate) shader: Job,
    pub(crate) lower: Lower<'a>,
    pub(crate) pipeline: *const Pipeline,
    key: *const crate::compiler::prepare::VariantKey,
}

const _: () = {
    // The native traversal borrows only the prefix before pipeline.
    assert!(offset_of!(Context, cursor) == 0 && align_of::<Context>() == 8);
    assert!(offset_of!(Context, shader) == 144 && offset_of!(Context, lower) == 152);
    assert!(offset_of!(Context, pipeline) == 296);
};

impl<'a> Context<'a> {
    pub(crate) fn new(
        shader: Job,
        lower: Lower<'a>,
        pipeline: *const Pipeline,
        key: &'a crate::compiler::prepare::VariantKey,
    ) -> Self {
        Self {
            cursor: [MaybeUninit::new(0); 18],
            shader,
            lower,
            pipeline,
            key,
        }
    }

    /// # Safety
    /// Keep the pipeline name and key alive with a disjoint diagnostic
    /// span through formatting. Leave the lowering failure flag untouched.
    pub(super) unsafe fn report_offset(&self) {
        let (error, capacity) = self.lower.diagnostic();
        // SAFETY: The borrowed name is terminated and the destination
        // has the same formatting limit used for all lowering messages.
        unsafe {
            snprintf(
                error.cast(),
                capacity,
                c"%s: a threadgroup buffer offset was not resolved".as_ptr(),
                (*self.pipeline).name.as_ptr().cast::<core::ffi::c_char>(),
            )
        };
    }

    /// # Safety
    /// Retain the live, locked pipeline and its key with the same
    /// diagnostic span as report_offset.
    unsafe fn report_coarsening(&self) {
        let (error, capacity) = self.lower.diagnostic();
        // SAFETY: The name is terminated. All three dimensions are u32.
        unsafe {
            let [x, y, z] = (*self.key).local;
            snprintf(
                error.cast(),
                capacity,
                c"%s: workgroup coarsening failed (local %ux%ux%u)".as_ptr(),
                (*self.pipeline).name.as_ptr().cast::<core::ffi::c_char>(),
                x,
                y,
                z,
            )
        };
    }
}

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
        ctx: &Lower<'_>,
        info: &Info,
        physical: u32,
    ) -> Input<'a> {
        // SAFETY: The pipeline owns the immutable AIR record. Only the
        // current builder mutates this shader before its store is removed.
        unsafe {
            Input::from_store(
                Alu::borrow(builder),
                Inputs::new(self.0.as_ptr()),
                physical,
                ctx.image_width(),
                info,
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
pub(crate) struct Ops {
    workgroup: *const c_void,
    hoisting: *const c_void,
}

const _: () = {
    assert!(size_of::<Ops>() == 16 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, workgroup) == 0 && offset_of!(Ops, hoisting) == 8);
};

#[cfg(any(native_texture_test, native_coarsen_test))]
impl Ops {
    pub(crate) fn fixture() -> &'static Self {
        crate::compiler_ffi::fixture_operations().passes
    }

    /// # Safety
    /// Supply one private shader. No original instructions or definitions
    /// may remain borrowed across a cleanup that can replace them.
    pub(crate) unsafe fn cleanup(shader: Job, pass: CleanupPass) -> bool {
        // SAFETY: Run the production Mesa pass under the exclusive shader borrow.
        unsafe { (crate::compiler_ffi::fixture_operations().cleanup)(shader, pass) }
    }
}

impl Ops {
    /// # Safety
    /// Supply a private compute shader and the immutable native tables
    /// from mfcs_coarsen.h and mfcs_hoist.h. All deferred stores must retain
    /// the five live operands required by hoist::apply.
    pub(crate) unsafe fn hoist(
        &self,
        shader: Job,
        local: &[u32; 3],
        shared: u32,
        mut cleanup: impl FnMut(CleanupPass) -> bool,
    ) {
        // SAFETY: The stationary cursor and both native tables lend their
        // handles only for the duration of this synchronous edit.
        unsafe {
            let mut cursor = Cursor::edit(shader, true);
            let ops = &*self.workgroup.cast::<super::Ops<'_>>();
            let extra = &*self.hoisting.cast::<hoist::HoistOps<'_>>();
            let updated = hoist::apply(ops, extra, cursor.handle(), local, shared);
            cursor.finish_hoist(updated);
        }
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
        let ok = unsafe { self.coarsen_graph((*job.cast::<Context<'_>>()).shader, local, cleanup) };
        if !ok {
            // SAFETY: The private diagnostic buffer stays live on failure.
            unsafe { (*job.cast::<Context<'_>>()).report_coarsening() };
        }
        ok
    }

    /// # Safety
    /// Supply the same fresh variant context and cleanup passes as coarsen.
    /// The graph comparison has no diagnostic output or cache entry.
    pub(crate) unsafe fn coarsen_graph(
        &self,
        shader: Job,
        local: &[u32; 3],
        cleanup: impl FnMut(CleanupPass) -> bool,
    ) -> bool {
        // SAFETY: The context supplies a fresh shader with no live cursors.
        unsafe {
            let mut cursor = Cursor::edit(shader, false);
            let ctx = cursor.handle();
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
        shader: Job,
        local: [u32; 3],
        cleanup: impl FnMut(CleanupPass) -> bool,
    ) -> bool {
        // SAFETY: This fresh context exclusively borrows the original
        // shader until the reference releases its final cursor.
        unsafe {
            let mut cursor = Cursor::edit(shader, false);
            let ctx = cursor.handle();
            let ops = &*self.workgroup.cast::<super::Ops<'_>>();
            super::reference::transform::run(ops, ctx, local, cleanup)
        }
    }

    #[cfg(native_variant_test)]
    /// # Safety
    /// As for guard, retain the private shader during extraction and reinsertion.
    pub(crate) unsafe fn reference_guard(&self, job: Job) {
        // SAFETY: The fixture owns this clone through the complete branch edit.
        unsafe {
            self.emit_guard(job, |b, id, limit| {
                let x = b.unsigned_lt(b.channel(id, 0), b.channel(limit, 0));
                let y = b.unsigned_lt(b.channel(id, 1), b.channel(limit, 1));
                let xy = b.and(x, y);
                let z = b.unsigned_lt(b.channel(id, 2), b.channel(limit, 2));
                b.and(xy, z)
            });
        }
    }

    /// # Safety
    /// Retain the private compute shader exclusively through the branch edit.
    pub(crate) unsafe fn guard(&self, job: Job) {
        // SAFETY: The grid predicate uses only the two borrowed vectors.
        unsafe { self.emit_guard(job, variant::grid_guard) };
    }

    /// # Safety
    /// Keep the clone live and return one scalar predicate built from
    /// the global invocation ID and grid limit before reinserting the body.
    unsafe fn emit_guard(
        &self,
        job: Job,
        predicate: impl for<'a> FnOnce(&Emit<'a>, Def<'a>, Def<'a>) -> Def<'a>,
    ) {
        // SAFETY: No other handle edits the entry point during extraction.
        // The temporary builders target the same function and remain local.
        unsafe {
            let shader = (*job.cast::<Context<'_>>()).shader;
            let entry = nir_ffi::pectin_sample_inline_shader_get_entrypoint(shader);
            instruction::guard_body(entry, |alu| {
                let id = alu.load_global_invocation_id(32);
                let limit = alu.parameter(0, 3);
                let b = Emit {
                    builder: Builder(NonNull::new(alu.nir).expect("grid builder"), PhantomData),
                    ops: &*self.workgroup.cast::<super::Ops<'_>>(),
                };
                predicate(&b, id, limit)
            });
        }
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
        cleanup: impl FnMut(CleanupPass) -> bool,
    ) -> bool {
        // SAFETY: The job lends the immutable pipeline metadata and owns
        // the clone and its active lowering context until cleanup finishes.
        unsafe {
            let context = &*job.cast::<Context<'_>>();
            Self::lower_stores(
                context.shader,
                &context.lower,
                &(*context.pipeline).info,
                physical,
                cleanup,
            )
        }
    }

    /// # Safety
    /// As for flush, lend the private shader with its five-operand stores,
    /// original binding table and disjoint diagnostic through the last edit.
    unsafe fn lower_stores(
        shader: Job,
        ctx: &Lower<'_>,
        info: &Info,
        physical: u32,
        mut cleanup: impl FnMut(CleanupPass) -> bool,
    ) -> bool {
        cleanup(CleanupPass::ConstantFolding);
        cleanup(CleanupPass::Algebraic);
        // SAFETY: The private compute shader owns one live entry point.
        let entry = unsafe { nir_ffi::pectin_sample_inline_shader_get_entrypoint(shader) };
        // SAFETY: No edits begin before collection returns.
        let stores = unsafe { Store::collect(entry) };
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
                let input = unsafe { store.input(&mut builder, ctx, info, physical) };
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
