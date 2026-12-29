//! Both potential lender searches use the published variant list. The
//! early prediction has only fragment input slots. The final decision
//! compares the compiled V3D fragment programs after both workers finish.

use super::{Context, Entry, Lookup, Scratch, VariantKey};
use crate::schedule::{VertexStep, compile};
use core::cell::Cell;
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_v3d::compiler::{self as v3d, Fragment, LenderInputs, Prediction};

#[repr(C)]
struct Target {
    fragment: Fragment,
    vertex: Scratch,
    started: *mut bool,
    elapsed: *mut u64,
}

const _: () = {
    assert!(size_of::<Target>() == 96 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, fragment) == 0 && offset_of!(Target, vertex) == 72);
    assert!(offset_of!(Target, started) == 80 && offset_of!(Target, elapsed) == 88);
};

#[repr(C)]
pub(super) struct Lenders {
    pub(super) lookup: &'static Lookup,
    key: unsafe extern "C" fn(Entry) -> *const VariantKey,
    pipeline: unsafe extern "C" fn(Entry) -> *const c_void,
    predict: unsafe extern "C" fn(Scratch, &Prediction, compile::Prediction) -> bool,
    target: unsafe extern "C" fn(Scratch, bool) -> Target,
    now: extern "C" fn() -> u64,
}

const _: () = {
    assert!(size_of::<Lenders>() == 48 && align_of::<Lenders>() == 8);
    assert!(offset_of!(Lenders, lookup) == 0 && offset_of!(Lenders, key) == 8);
    assert!(offset_of!(Lenders, pipeline) == 16 && offset_of!(Lenders, predict) == 24);
    assert!(offset_of!(Lenders, target) == 32 && offset_of!(Lenders, now) == 40);
};

impl Context<'_> {
    // The requester owns the compiling variant and its immutable key. A
    // completed lender stays pinned by the same pipeline after unlocking.
    fn lender(&self, ops: &Lenders, requested: Entry, inputs: Option<&Prediction>) -> Entry {
        self.lock();
        // SAFETY: The requester is already linked. Both the key and list
        // are immutable throughout this locked search.
        let key = unsafe { &*(ops.key)(requested) };
        // SAFETY: Consume every native key borrow before unlocking below.
        let candidates = unsafe { self.entries() }.map(|(entry, key)| {
            let (state, ok) = self.status(entry);
            (entry, state, ok, key)
        });
        let inputs = match inputs {
            Some(inputs) => LenderInputs::Predicted(inputs),
            // SAFETY: Only the final search reads the completed requester.
            None => LenderInputs::Compiled(unsafe { (ops.pipeline)(requested) }),
        };
        let found = compile::lender(requested, key, candidates, |entry| {
            // SAFETY: Only published, successful candidates pass the key
            // filter. The lock pins their programs through this comparison.
            unsafe { v3d::compatible((ops.pipeline)(entry), inputs) }
        });
        self.unlock();
        found.unwrap_or(ptr::null_mut())
    }

    // The native job owns all shader and thread storage through both joins.
    // Only the Borrow step can consume a completed lender after the search.
    pub(super) fn compile(&self, ops: &super::Ops, job: Scratch, entry: Entry) {
        // SAFETY: The lock was released after claiming the variant. The
        // private job is reused only after every started worker has joined.
        let options = unsafe { (ops.begin)(job, self.pipeline, entry) };
        let prediction = Cell::new(None);
        let mut lender = ptr::null_mut();
        let result = compile::run(
            options,
            |step, layer| {
                use compile::Step::*;
                // SAFETY: The claimed variant's key is immutable. All
                // specializations run on private graphs before either
                // worker starts. Later steps retain the job through both
                // joins, including on compile failure.
                unsafe {
                    match step {
                        CloneFragment => {
                            let key = &*(ops.lenders.key)(entry);
                            ops.fragments.compile(job, self.pipeline, entry, key);
                        }
                        LowerStencil => {
                            let key = &*(ops.lenders.key)(entry);
                            ops.attributes.stencil(job, u32::from(key.stencil_step));
                        }
                        LowerPointSize => ops.attributes.point(job),
                        CompileLayerFragment | CompileFragment => {
                            return self.fragment(
                                ops.lenders,
                                job,
                                entry,
                                &prediction,
                                matches!(step, CompileLayerFragment),
                            );
                        }
                        _ => return (ops.compile)(job, step, layer),
                    }
                }
                true
            },
            |step| {
                if matches!(step, VertexStep::InputsMatch) {
                    return prediction.take().is_some_and(|inputs| {
                        // SAFETY: Both workers joined successfully. Only
                        // the compiled fragment of this private variant is read.
                        unsafe { v3d::inputs_equal((ops.lenders.pipeline)(entry), &inputs) }
                    });
                }
                if matches!(step, VertexStep::FindLender) {
                    lender = self.lender(ops.lenders, entry, None);
                    return !lender.is_null();
                }
                // SAFETY: Both workers are finished before vertex cleanup.
                // A positive search pins the lender until pipeline release.
                unsafe { (ops.vertex)(job, step, lender) }
            },
        );
        // SAFETY: Publish the result and wake waiters under the lock.
        unsafe { (ops.publish)(job, result) };
    }

    // V3D invokes the prediction once, synchronously, unless the fragment
    // key requires clip distances. Layered programs never predict inputs.
    fn fragment(
        &self,
        ops: &Lenders,
        job: Scratch,
        entry: Entry,
        prediction: &Cell<Option<Prediction>>,
        layered: bool,
    ) -> bool {
        // SAFETY: The private job has prepared both stages. Its fragment
        // root transfers once, even when the compilation fails.
        let target = unsafe { (ops.target)(job, layered) };
        let start = (ops.now)();
        let predict = |inputs: &Prediction| {
            let step = |step| {
                // SAFETY: Only Start copies the slots and starts a worker on
                // a separate clone. FreeClone releases an unpublished clone.
                unsafe { (ops.predict)(target.vertex, inputs, step) }
            };
            let enabled = step(compile::Prediction::Enabled);
            let started = compile::start_vertex(enabled, inputs.valid, |action| match action {
                compile::Prediction::FindLender => !self.lender(ops, entry, Some(inputs)).is_null(),
                _ => step(action),
            });
            if started {
                // Keep an owned copy on the compiler thread for the final
                // check. The worker uses its independent native input copy.
                prediction.set(Some(*inputs));
            }
            // SAFETY: The started flag is disjoint from the worker fields.
            // compile::run joins every started worker, including on failure.
            unsafe { target.started.write(started) };
        };
        // SAFETY: The target lends immutable bindings and exclusive output.
        // The early search inspects only other, completed pipelines.
        let ok = unsafe { target.fragment.compile((!layered).then_some(predict)) };
        if !layered || ok {
            // SAFETY: This timer belongs only to the fragment thread.
            unsafe { target.elapsed.write((ops.now)().wrapping_sub(start)) };
        }
        ok
    }
}
