//! One locked cache request, including any lowering of the newly inserted
//! variant. Mesa owns the clone and its current shared-memory requirement.

use super::{CacheStep, NextVariant, VariantKey};
use crate::coarsen_ffi::instructions::Edit;
use crate::compiler::pipeline::{self, Cache};
use crate::compiler::variant::{Cleanup, CleanupPass, Stage, Step, Variant};
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_v3d::compiler::{ComputeStage, now_ns, record_setup};

// SAFETY: Sole process-wide cache writer switch from mfcs.h.
#[unsafe(no_mangle)]
extern "C" fn mfcs_write_cache_behind() {
    pectin_graphics_v3d::compiler::write_cache_behind();
}

type Entry = *mut c_void;

#[repr(C)]
pub(super) struct Request {
    context: *mut c_void,
    current: *const Entry,
    output: *mut Entry,
    count: u32,
    exact: u32,
    writes: u32,
}

#[repr(C)]
struct Program {
    variant: Variant,
    shader: *mut c_void,
    shared: *const u32,
}

#[repr(C)]
pub(super) struct Ops {
    next: NextVariant,
    perform: CacheStep,
    describe: unsafe extern "C" fn(*mut c_void) -> Program,
    apply: unsafe extern "C" fn(*mut c_void, Step, u32),
    cleanup: unsafe extern "C" fn(*mut c_void, CleanupPass) -> bool,
    analysis: &'static crate::coarsen_ffi::analysis::Ops,
    passes: &'static crate::coarsen_ffi::passes::Ops,
    target: unsafe extern "C" fn(*mut c_void, bool) -> ComputeStage,
    open: crate::nir_ffi::Open,
}

const _: () = {
    assert!(size_of::<Request>() == 40 && align_of::<Request>() == 8);
    assert!(offset_of!(Request, context) == 0 && offset_of!(Request, current) == 8);
    assert!(offset_of!(Request, output) == 16 && offset_of!(Request, count) == 24);
    assert!(offset_of!(Request, exact) == 28 && offset_of!(Request, writes) == 32);
    assert!(size_of::<Program>() == 56 && align_of::<Program>() == 8);
    assert!(offset_of!(Program, variant) == 0 && offset_of!(Program, shader) == 40);
    assert!(offset_of!(Program, shared) == 48);
    assert!(size_of::<Ops>() == 72 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, next) == 0 && offset_of!(Ops, perform) == 8);
    assert!(offset_of!(Ops, describe) == 16 && offset_of!(Ops, apply) == 24);
    assert!(offset_of!(Ops, cleanup) == 32 && offset_of!(Ops, analysis) == 40);
    assert!(offset_of!(Ops, passes) == 48 && offset_of!(Ops, target) == 56);
    assert!(offset_of!(Ops, open) == 64);
};

impl Request {
    /// # Safety
    /// Hold the compiler lock throughout. Each cursor result denotes a live
    /// immutable key. Current tracks the cursor or new record and output is
    /// an exclusive, disjoint slot. Keep the node even on failure. Describe
    /// lends the clone and its shared-size field until Compile or Discard.
    /// All callbacks are synchronous, never unwind and retain no temporaries.
    pub(super) unsafe fn resolve(self, key: &VariantKey, ops: &Ops) -> bool {
        let context = self.context;
        // SAFETY: The checked layout of VariantKey has no padding. The
        // comparison includes all explicit reserved bytes of sampler keys.
        let bytes = unsafe { &*ptr::from_ref(key).cast::<pipeline::Key>() };
        let mut start = 0;
        let ok = pipeline::request(
            bytes,
            self.count,
            || {
                let mut compiled = false;
                // SAFETY: Each step advances the private cursor. The returned
                // key stays live under the lock, including on a failed hit.
                let candidate = unsafe {
                    (ops.next)(context, &mut compiled)
                        .cast::<pipeline::Key>()
                        .as_ref()
                }?;
                Some((candidate, compiled))
            },
            |step, serial| {
                let argument = match step {
                    Cache::Insert => {
                        start = now_ns();
                        serial
                    }
                    Cache::Lower => key.forbidden(self.exact, self.writes),
                    Cache::Pack => {
                        // SAFETY: The shared clone is exclusively owned until Compile.
                        return unsafe { Edit::Pack.run(ops.open, context) };
                    }
                    Cache::Compile => {
                        // SAFETY: All lowering and packing has completed.
                        // Validate this variant and analyze a private clone of
                        // its template before the backend consumes the shader.
                        let uneven = unsafe { ops.analysis.uneven(context, ops.cleanup) };
                        record_setup(0, now_ns().wrapping_sub(start));
                        // SAFETY: Only the inserted, unpublished entry can
                        // receive this shader. Compilation takes it on every
                        // path before the native diagnostic reads the result.
                        u32::from(unsafe { (ops.target)(context, uneven).compile() })
                    }
                    _ => serial,
                };
                // SAFETY: Insert publishes the node before lowering. Only
                // Compile and Discard consume the clone, exactly once.
                let lower = matches!(step, Cache::Lower);
                // SAFETY: Only Lower returns a cloned shader with an initialized context.
                let ok = unsafe { (ops.perform)(context, step, argument) };
                if ok && lower {
                    // SAFETY: Successful setup lends a private compute clone to this worker.
                    return unsafe {
                        crate::nir_ffi::textures(ops.open, context, crate::nir_ffi::Kind::Compute)
                    };
                }
                ok
            },
            || {
                // SAFETY: Lower succeeded, so the active clone is live.
                let program = unsafe { (ops.describe)(context) };
                let local = program.variant.local;
                let whole = program.variant.whole;
                program.variant.prepare(|step| {
                    match step.stage {
                        Stage::Partial => {
                            // SAFETY: The untouched clone retains its original ID loads.
                            return unsafe { Edit::Partial(whole).run(ops.open, context) };
                        }
                        Stage::Hoist => {
                            Cleanup::Hoist.run(|pass| {
                                // SAFETY: Each synchronous pass operates only on this clone.
                                unsafe { (ops.cleanup)(program.shader, pass) }
                            });
                            // SAFETY: Cleanup left a valid graph with no
                            // outstanding cursors. Read shared size before
                            // emitting any mailboxes.
                            unsafe { ops.passes.hoist(context, &local, *program.shared) };
                            return true;
                        }
                        Stage::Guard => {
                            // SAFETY: The private shader stays live until
                            // its guarded body has been reinserted.
                            unsafe { ops.passes.guard(context) };
                            return true;
                        }
                        Stage::Coarsen => {
                            // SAFETY: The job retains the entry point and
                            // local dimensions through all edits.
                            return unsafe { ops.passes.coarsen(context, &local) };
                        }
                        Stage::Flush => {
                            // SAFETY: The clone has its final workgroup
                            // shape and live slice-store operands.
                            return unsafe { ops.passes.flush(context, key, step.physical_size()) };
                        }
                        Stage::Place => {
                            // SAFETY: Read the current field after any mailbox
                            // created during hoisting and before placement.
                            let placement = key.placement(unsafe { *program.shared });
                            // SAFETY: Set the explicit layout before opening the
                            // pass. Its offset table lives through all rewrites.
                            unsafe {
                                (ops.apply)(context, step, placement.total);
                                return Edit::Place(&placement).run(ops.open, context);
                            }
                        }
                        Stage::Image | Stage::Workgroup => {
                            // SAFETY: Only native shader metadata changes here.
                            unsafe { (ops.apply)(context, step, 0) };
                        }
                    }
                    true
                })
            },
        );
        let selected = if ok {
            // SAFETY: A successful hit or compile left its live node selected.
            unsafe { *self.current }
        } else {
            ptr::null_mut()
        };
        // SAFETY: Publish once after lookup or compilation has completed.
        unsafe { *self.output = selected };
        ok
    }
}
