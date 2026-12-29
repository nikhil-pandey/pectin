//! Both potential lender searches use the published variant list. The
//! early prediction has only fragment input slots. The final decision
//! compares the compiled V3D fragment programs after both workers finish.

use super::{Context, Entry, Lookup, Pipeline, Scratch, VariantKey};
use crate::schedule::{VertexStep, compile};
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr;

type Inputs = *const c_void;

#[repr(C)]
pub(super) struct Lenders {
    pub(super) lookup: &'static Lookup,
    key: unsafe extern "C" fn(Entry) -> *const VariantKey,
    probe: unsafe extern "C" fn(Entry, Entry, Inputs, compile::Probe) -> bool,
    predict: unsafe extern "C" fn(Scratch, Inputs, compile::Prediction) -> bool,
}

const _: () = {
    assert!(size_of::<Lenders>() == 32 && align_of::<Lenders>() == 8);
    assert!(offset_of!(Lenders, lookup) == 0 && offset_of!(Lenders, key) == 8);
    assert!(offset_of!(Lenders, probe) == 16 && offset_of!(Lenders, predict) == 24);
};

impl Context<'_> {
    // The requester owns the compiling variant and its immutable key. A
    // completed lender stays pinned by the same pipeline after unlocking.
    fn lender(&self, ops: &Lenders, requested: Entry, inputs: Inputs) -> Entry {
        self.lock();
        // SAFETY: The requester is already linked. Both the key and list
        // are immutable throughout this locked search.
        let key = unsafe { &*(ops.key)(requested) };
        // SAFETY: Consume every native key borrow before unlocking below.
        let candidates = unsafe { self.entries() }.map(|(entry, key)| {
            let (state, ok) = self.status(entry);
            (entry, state, ok, key)
        });
        let found = compile::lender(
            requested,
            key,
            inputs.is_null(),
            candidates,
            |entry, probe| {
                // SAFETY: Only a published, successful candidate reaches a
                // probe. The prediction supplies input slots. A final comparison
                // instead uses the requester's completed fragment program.
                unsafe { (ops.probe)(entry, requested, inputs, probe) }
            },
        );
        self.unlock();
        found.unwrap_or(ptr::null_mut())
    }

    // The native job owns all shader and thread storage through both joins.
    // Only the Borrow step can consume a completed lender after the search.
    pub(super) fn compile(&self, ops: &super::Ops, job: Scratch, entry: Entry) {
        // SAFETY: The lock was released after claiming the variant. The
        // private job is reused only after every started worker has joined.
        let options = unsafe { (ops.begin)(job, self.pipeline, entry) };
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
                        _ => return (ops.compile)(job, step, layer),
                    }
                }
                true
            },
            |step| {
                if matches!(step, VertexStep::FindLender) {
                    lender = self.lender(ops.lenders, entry, ptr::null());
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
}

#[repr(C)]
struct VertexEvent {
    lenders: &'static Lenders,
    pipeline: Pipeline,
    entry: Entry,
    job: Scratch,
    started: *mut bool,
}

const _: () = {
    assert!(size_of::<VertexEvent>() == 40 && align_of::<VertexEvent>() == 8);
    assert!(offset_of!(VertexEvent, lenders) == 0 && offset_of!(VertexEvent, pipeline) == 8);
    assert!(offset_of!(VertexEvent, entry) == 16 && offset_of!(VertexEvent, job) == 24);
    assert!(offset_of!(VertexEvent, started) == 32);
};

/// # Safety
/// V3D lends the immutable mf_fs_inputs and invokes this callback at most
/// once, synchronously on the fragment compiler thread. The event belongs
/// to its caller and points to a private vertex job. The started flag is
/// disjoint from all fields touched by the worker. Join any started worker
/// before releasing the job, including if the fragment compilation fails.
// SAFETY: Implements the mf_fs_inputs_cb callback in mfv3d.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_start_vertex(event: &VertexEvent, inputs: Inputs) {
    let ops = event.lenders;
    let context = Context {
        lookup: ops.lookup,
        pipeline: event.pipeline,
        error: ptr::null_mut(),
        size: 0,
    };
    // SAFETY: Check the native environment on the fragment thread at
    // notification time. V3D initializes the leading bool even on failure.
    let enabled = unsafe { (ops.predict)(event.job, inputs, compile::Prediction::Enabled) };
    // SAFETY: mfcs_render.h checks that valid is the first byte of mf_fs_inputs.
    let valid = unsafe { *inputs.cast::<bool>() };
    let started = compile::start_vertex(enabled, valid, |step| match step {
        compile::Prediction::FindLender => !context.lender(ops, event.entry, inputs).is_null(),
        // SAFETY: Only Start copies the input slots and clones the shader.
        // Only a failed thread start can release that unpublished clone.
        _ => unsafe { (ops.predict)(event.job, inputs, step) },
    });
    // SAFETY: The caller owns this flag until it decides whether to join.
    unsafe { event.started.write(started) };
}
