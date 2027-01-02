//! Both potential lender searches use the published variant list. The
//! early prediction has only fragment input slots. The final decision
//! compares the compiled V3D fragment programs after both workers finish.

use super::{Context, Entry, Scratch, VariantStorage, instructions, snprintf};
use crate::schedule::{VertexStep, compile};
use core::cell::Cell;
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_v3d::compiler::{
    self as v3d, Fragment, LenderInputs, Prediction, VertexStages, VertexWork,
};

#[repr(C)]
pub(super) struct VertexTarget {
    stages: VertexStages,
    coordinate: *mut VertexWork,
    prepared: unsafe extern "C" fn(Scratch),
}

const _: () = {
    assert!(size_of::<VertexTarget>() == 64 && align_of::<VertexTarget>() == 8);
    assert!(offset_of!(VertexTarget, stages) == 0 && offset_of!(VertexTarget, coordinate) == 48);
    assert!(offset_of!(VertexTarget, prepared) == 56);
};

#[repr(C)]
pub(super) struct Stats {
    start: u64,
    fragment: u64,
    coordinate: u64,
    parallel: u64,
    vs: u32,
    gs: u32,
    fs: u32,
    spill: u32,
    units: u32,
}

const _: () = {
    assert!(size_of::<Stats>() == 56 && align_of::<Stats>() == 8);
    assert!(offset_of!(Stats, start) == 0 && offset_of!(Stats, fragment) == 8);
    assert!(offset_of!(Stats, coordinate) == 16 && offset_of!(Stats, parallel) == 24);
    assert!(offset_of!(Stats, vs) == 32 && offset_of!(Stats, gs) == 36);
    assert!(offset_of!(Stats, fs) == 40 && offset_of!(Stats, spill) == 44);
    assert!(offset_of!(Stats, units) == 48);
};

/// # Safety
/// Transfer a private clone, task and program slot to this pthread. Retain
/// the device, log, optional prediction and job until the caller joins.
// SAFETY: Sole pthread entry for the native coordinate and vertex tasks.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compile_vertex_worker(task: Scratch) -> Scratch {
    // SAFETY: pthread_create publishes the initialized task to one worker.
    unsafe { (*task.cast::<VertexWork>()).run() };
    ptr::null_mut()
}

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
    predict: unsafe extern "C" fn(Scratch, &Prediction, compile::Prediction) -> bool,
    target: unsafe extern "C" fn(Scratch, bool) -> Target,
    pub(super) now: extern "C" fn() -> u64,
}

const _: () = {
    assert!(size_of::<Lenders>() == 24 && align_of::<Lenders>() == 8);
    assert!(offset_of!(Lenders, predict) == 0);
    assert!(offset_of!(Lenders, target) == 8 && offset_of!(Lenders, now) == 16);
};

impl Context<'_> {
    // The requester owns the compiling variant and its immutable key. A
    // completed lender stays pinned by the same pipeline after unlocking.
    fn lender(&self, requested: Entry, inputs: Option<&Prediction>) -> Entry {
        self.lock();
        // SAFETY: The requester is already linked. Both the key and list
        // are immutable throughout this locked search.
        let key = unsafe { &(*requested.cast::<VariantStorage>()).key };
        // SAFETY: Consume every native key borrow before unlocking below.
        let candidates = unsafe { self.entries() }.map(|(entry, key)| {
            let (state, ok) = self.status(entry);
            (entry, state, ok, key)
        });
        let inputs = match inputs {
            Some(inputs) => LenderInputs::Predicted(inputs),
            // SAFETY: Only the final search reads the completed requester.
            None => LenderInputs::Compiled(unsafe { VariantStorage::program(requested) }),
        };
        let found = compile::lender(requested, key, candidates, |entry| {
            // SAFETY: Only published, successful candidates pass the key
            // filter. The lock pins their programs through this comparison.
            unsafe { v3d::compatible(VariantStorage::program(entry), inputs) }
        });
        self.unlock();
        found.unwrap_or(ptr::null_mut())
    }

    // The native job owns all shader and thread storage through both joins.
    // Only the Borrow step can consume a completed lender after the search.
    pub(super) fn compile(&self, ops: &super::Ops, job: Scratch, entry: Entry) {
        crate::render_ffi::lifetime::count_compile();
        // SAFETY: The lock was released after claiming the variant. The
        // private job is reused only after every started worker has joined.
        let options = unsafe { (ops.begin)(job, self.pipeline, entry) };
        // SAFETY: The job lends stable slots. Each shader is accessed only
        // before its worker starts or after the corresponding join.
        let vertex = unsafe { (ops.vertex)(job) };
        let prediction = Cell::new(None);
        let mut lender = ptr::null_mut();
        let mut packed = false;
        let start = Cell::new(0);
        let mut elapsed = 0;
        let jobs = self.jobs;
        let result = compile::run(
            options,
            |step, layer| {
                use crate::nir_ffi::{self, Kind};
                use compile::Step::*;
                // SAFETY: The claimed variant's key is immutable. All
                // specializations run on private graphs before either
                // worker starts. Later steps retain the job through both
                // joins, including on compile failure.
                unsafe {
                    match step {
                        CloneFragment => {
                            let key = &(*entry.cast::<VariantStorage>()).key;
                            ops.fragments.compile(job, self.pipeline, key);
                        }
                        PackXr => {
                            let Ok(output) = instructions::run(ops.open, job, Kind::Xr) else {
                                return false;
                            };
                            packed = output;
                        }
                        XrPacked => return packed,
                        CleanXr => ops.attributes.clean_xr(job),
                        FlipPoints => return instructions::run(ops.open, job, Kind::Point).is_ok(),
                        FreeFragment => nir_ffi::ralloc_free((*job.cast::<super::CompileJob>()).fs),
                        FreeVertex => nir_ffi::ralloc_free((*job.cast::<super::CompileJob>()).vs),
                        CloneVertex => {
                            (*job.cast::<super::CompileJob>()).vs =
                                super::clone_vertex(self.pipeline);
                            ops.attributes.lower_returns(job);
                            return instructions::run(ops.open, job, Kind::Base).is_ok();
                        }
                        LowerFragment => return nir_ffi::textures(ops.open, job, Kind::Fragment),
                        LowerVertex => return nir_ffi::textures(ops.open, job, Kind::Vertex),
                        LowerStencil => {
                            let key = &(*entry.cast::<VariantStorage>()).key;
                            ops.attributes.stencil(job, u32::from(key.stencil_step));
                        }
                        LowerPointSize => ops.attributes.point(job),
                        PrepareVertex => {
                            (ops.compile)(job, step);
                            vertex.stages.prepare();
                            (vertex.prepared)(job);
                        }
                        CompileLayerVertex => return vertex.stages.layered(layer),
                        RunCoordinate => return (*vertex.coordinate).run(),
                        CompileLayerFragment | CompileFragment => {
                            return self.fragment(
                                ops.lenders,
                                job,
                                entry,
                                &prediction,
                                matches!(step, CompileLayerFragment),
                            );
                        }
                        StopTimer => elapsed = (ops.lenders.now)().wrapping_sub(start.get()),
                        _ => return (ops.compile)(job, step),
                    }
                }
                true
            },
            |step| {
                // SAFETY: Both workers are finished. The scheduler consumes
                // each source and program exactly once. A successful search
                // pins the compatible lender until pipeline release.
                unsafe {
                    match step {
                        VertexStep::InputsMatch => {
                            return prediction.take().is_some_and(|inputs| {
                                v3d::inputs_equal(VariantStorage::program(entry), &inputs)
                            });
                        }
                        VertexStep::FindLender => {
                            lender = self.lender(entry, None);
                            return !lender.is_null();
                        }
                        VertexStep::DropVertex => vertex.stages.discard_vertex(),
                        VertexStep::ReportMismatch => (jobs.log)(
                            c"mfrp: %s variant #%u: FS inputs differ from the predicted ones, VS compiled again".as_ptr(),
                            (*self.pipeline.cast::<super::PipelineStorage>()).prefix.name.as_ptr(),
                            (*entry.cast::<VariantStorage>()).serial,
                        ),
                        VertexStep::DropCoordinate => vertex.stages.discard_coordinate(),
                        VertexStep::FreeSource => vertex.stages.discard_source(),
                        VertexStep::DropPipeline => vertex.stages.discard_pipeline(),
                        VertexStep::StartTimer => start.set((ops.lenders.now)()),
                        VertexStep::Borrow => {
                            return vertex.stages.borrow(VariantStorage::program(lender));
                        }
                        VertexStep::Finish => return vertex.stages.finish(),
                        VertexStep::Compile => return vertex.stages.compile(),
                    }
                }
                true
            },
        );
        let ok = result.succeeded();
        // SAFETY: Reporting reads the joined job and writes the private
        // diagnostic before publication wakes any waiting draws.
        unsafe {
            self.report(ops, job, entry, options, result, elapsed);
            jobs.publish_compile(self.pipeline, entry, ok);
        }
    }

    /// # Safety
    /// Hold the exclusive compiling claim through this call. The joined job
    /// and both programs must stay live for a successful compilation.
    unsafe fn report(
        &self,
        ops: &super::Ops,
        job: Scratch,
        entry: Entry,
        options: compile::Options,
        result: compile::Outcome,
        elapsed: u64,
    ) {
        use compile::Outcome::*;
        let jobs = self.jobs;
        // SAFETY: The retained pipeline's name and the entry's serial
        // stay immutable. Only this thread writes the 256-byte diagnostic
        // before publication. Lowering has already terminated any error.
        let (name, serial, error) = unsafe {
            let node = entry.cast::<VariantStorage>();
            (
                (*self.pipeline.cast::<super::PipelineStorage>())
                    .prefix
                    .name
                    .as_ptr(),
                (*node).serial,
                (*node).error.as_mut_ptr(),
            )
        };
        // SAFETY: Each message consumes terminated names. Counts are
        // unsigned int and millisecond values are unsigned long long.
        unsafe {
            match result {
                InvalidXr => {
                    snprintf(
                        error,
                        256,
                        c"BGR10_XR requires a floating RGB or RGBA colour".as_ptr(),
                    );
                    return;
                }
                LowerFailed => {
                    (jobs.log)(c"mfrp: %s: %s".as_ptr(), name, error);
                    return;
                }
                CompileFailed | LayerFailed => {
                    let reason = if matches!(result, LayerFailed) {
                        c"V3D compile of the layered vertex stage failed"
                    } else {
                        c"V3D compile failed"
                    };
                    snprintf(error, 256, c"%s: %s".as_ptr(), name, reason.as_ptr());
                    (jobs.log)(c"mfrp: %s".as_ptr(), error);
                    return;
                }
                Layered | Borrowed | Parallel | Serial => {}
            }
            let stats = (ops.stats)(job);
            let ms = (ops.lenders.now)().wrapping_sub(stats.start) / 1000;
            let points = if options.points != 0 {
                c" (points)"
            } else {
                c""
            };
            if matches!(result, Layered) {
                let primitive = match options.layer {
                    1 => c"points",
                    2 => c"lines",
                    _ => c"triangles",
                };
                (jobs.log)(
                    c"mfrp: %s variant #%u%s: VS %u, layer GS %u (%s), FS %u QPU instructions (%llu ms: FS %llu)".as_ptr(),
                    name, serial, points.as_ptr(), stats.vs, stats.gs, primitive.as_ptr(),
                    stats.fs, ms, stats.fragment / 1000,
                );
                return;
            }
            let shared = if matches!(result, Borrowed) {
                c" (shared)"
            } else {
                c""
            };
            let (vertex, suffix) = if matches!(result, Parallel) {
                (stats.parallel, c" alongside")
            } else {
                (elapsed, c"")
            };
            (jobs.log)(
                c"mfrp: %s variant #%u%s: VS %u%s, FS %u QPU instructions, spill %u bytes/thread, %u TMU units (%llu ms: FS %llu, CS %llu alongside, VS %llu%s)".as_ptr(),
                name, serial, points.as_ptr(), stats.vs, shared.as_ptr(), stats.fs,
                stats.spill, stats.units, ms, stats.fragment / 1000, stats.coordinate / 1000,
                vertex / 1000, suffix.as_ptr(),
            );
        }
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
            let enabled = crate::render_ffi::integer_setting(c"MFRP_VS_ALONGSIDE") != Some(0);
            let started = compile::start_vertex(enabled, inputs.valid, |action| match action {
                compile::Prediction::FindLender => !self.lender(entry, Some(inputs)).is_null(),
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
