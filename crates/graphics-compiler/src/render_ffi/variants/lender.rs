//! Both potential lender searches use the published variant list. The
//! early prediction has only fragment input slots. The final decision
//! compares the compiled V3D fragment programs after both workers finish.

use super::{
    Context, Entry, PipelineStorage, Runner, Scratch, VariantStorage, attributes, instructions,
    snprintf,
};
use crate::compiler_ffi::startup;
use crate::render_ffi::thread;
use crate::schedule::{VertexStep, compile};
use core::cell::Cell;
use core::mem::MaybeUninit;
use core::ptr;
use pectin_graphics_v3d::compiler::{
    self as v3d, Fragment, LenderInputs, Prediction, VertexOutput, VertexStages, VertexWork,
};

#[derive(Default)]
struct Timings {
    start: u64,
    fragment: u64,
    coordinate: u64,
    parallel: u64,
    serial: u64,
}

/// # Safety
/// Transfer a private clone, task and program slot to this pthread. Retain
/// the device, log, optional prediction and job until the caller joins.
unsafe extern "C" fn compile_vertex(task: Scratch) -> Scratch {
    // SAFETY: pthread_create publishes the initialized task to one worker.
    unsafe { (*task.cast::<VertexWork>()).run() };
    ptr::null_mut()
}

// The task lives separately on the caller's stack. After launch, only the
// pthread may access its fields until finish joins it.
struct Worker {
    slot: *mut VertexWork,
    thread: Option<Runner>,
}

impl Worker {
    fn new(slot: &mut MaybeUninit<VertexWork>) -> Self {
        Self {
            slot: slot.as_mut_ptr(),
            thread: None,
        }
    }

    /// # Safety
    /// Lend a fresh, stationary task slot. Retain its output, device and
    /// stream until finish returns. On launch failure run it here or release
    /// the unpublished clone before reusing the slot.
    unsafe fn launch(&mut self, work: VertexWork) -> bool {
        // SAFETY: A successful launch publishes the initialized task to
        // one helper. A failed launch leaves the entire task with us.
        unsafe {
            self.slot.write(work);
            self.thread = thread::spawn(compile_vertex, self.slot.cast(), false);
        }
        self.thread.is_some()
    }

    /// # Safety
    /// Finish exactly once after launch. A failed launch is eligible only
    /// for coordinate work and keeps its original clone for this thread.
    unsafe fn finish(&mut self, elapsed: &mut u64) -> bool {
        // SAFETY: Joining or running inline gives the caller exclusive
        // access to the task result and initialized output slot.
        unsafe {
            if let Some(thread) = self.thread.take() {
                thread::join(thread);
            } else {
                (*self.slot).run();
            }
            *elapsed = (*self.slot).elapsed;
            (*self.slot).ok
        }
    }
}

/// # Safety
/// Hold the variant's exclusive compiling claim. The private shader and
/// all stage tables must remain live until the traversal finishes.
unsafe fn lower(shader: Scratch, variant: *mut VariantStorage, fragment: bool) -> bool {
    use crate::sampling_nir::lower;
    // SAFETY: The key is immutable. Only the compiling thread accesses these
    // disjoint outputs until it publishes the completed variant.
    unsafe {
        let context = lower::Lower::render(
            &(*variant).key,
            fragment,
            &mut (*variant).units,
            &mut (*variant).nunits,
            &mut (*variant).tex32,
            &mut (*variant).mip_used,
            &mut (*variant).error,
        );
        lower::run(shader, &context)
    }
}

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

    // The calling frame owns all shader and thread storage through both joins.
    // Only the Borrow step can consume a completed lender after the search.
    pub(super) fn compile(&self, entry: Entry) {
        crate::render_ffi::lifetime::count_compile();
        let now = v3d::monotonic_us;
        let mut time = Timings {
            start: now(),
            ..Timings::default()
        };
        let p = self.pipeline.cast::<PipelineStorage>();
        let v = entry.cast::<VariantStorage>();
        let mut fs = ptr::null_mut();
        let vs = Cell::new(ptr::null_mut());
        let mut coordinate_output = VertexOutput::default();
        let mut vertex_output = VertexOutput::default();
        let mut coordinate_slot = MaybeUninit::uninit();
        let mut vertex_slot = MaybeUninit::uninit();
        let mut coordinate = Worker::new(&mut coordinate_slot);
        let mut predicted = Worker::new(&mut vertex_slot);
        let mut samples = MaybeUninit::uninit();
        let state = startup::state();
        // SAFETY: The lock was released after claiming the variant.
        // The pipeline and startup stream are immutable during compilation.
        let (options, vertex) = unsafe {
            let (_, layer, points) = (*v).key.vertex();
            let options = compile::Options {
                layer,
                points,
                stencil: (*p).prefix.fs.info.writes_stencil(),
                targets: (*p).nrt,
                first: (*p).rt_fmt[0],
                outputs: (*p).prefix.fs.info.render_target_mask(),
            };
            let stages = VertexStages::new(
                state.device,
                vs.as_ptr(),
                &raw mut coordinate_output,
                &raw mut vertex_output,
                &raw mut (*v).program,
                *state.stream,
            );
            (options, stages)
        };
        let prediction = Cell::new(None);
        let mut lender = ptr::null_mut();
        let mut packed = false;
        let start = Cell::new(0);
        let jobs = self.jobs;
        let result = compile::run(
            options,
            |step, layer| {
                use crate::nir_ffi;
                use compile::Step::*;
                use instructions::Kind;
                // SAFETY: The claimed variant's key is immutable. All
                // specializations run on private graphs before either
                // worker starts. Later steps retain the job through both
                // joins, including on compile failure.
                unsafe {
                    match step {
                        CloneFragment => {
                            let key = &(*entry.cast::<VariantStorage>()).key;
                            fs = super::fragment::compile(self.pipeline, key);
                        }
                        PackXr => {
                            let mask = u32::from((*p).color[0].write_mask);
                            let Ok(output) = instructions::run(fs, Kind::Xr, mask) else {
                                return false;
                            };
                            packed = output;
                        }
                        XrPacked => return packed,
                        CleanXr => {
                            v3d::NirOptimization::EliminateDeadCode.run(fs);
                            v3d::NirOptimization::RemoveDeadOutputs.run(fs);
                        }
                        FlipPoints => {
                            return instructions::run(fs, Kind::Point, 0).is_ok();
                        }
                        FreeFragment => nir_ffi::ralloc_free(fs),
                        FreeVertex => nir_ffi::ralloc_free(vs.get()),
                        CloneVertex => {
                            vs.set(super::clone_vertex(self.pipeline));
                            v3d::NirOptimization::LowerReturns.run(vs.get());
                            return instructions::run(vs.get(), Kind::Base, 0).is_ok();
                        }
                        LowerFragment => return lower(fs, v, true),
                        LowerVertex => return lower(vs.get(), v, false),
                        LowerStencil => {
                            let key = &(*entry.cast::<VariantStorage>()).key;
                            attributes::stencil(fs, u32::from(key.stencil_step));
                        }
                        LowerPointSize => attributes::point(vs.get()),
                        ValidateFragment => nir_ffi::validate_render(fs, c"mfrp fs"),
                        PrepareVertex => {
                            nir_ffi::validate_render(vs.get(), c"mfrp vs");
                            vertex.prepare();
                            let ms = samples.write((*p).ms);
                            ms.points = options.points != 0;
                            ms.clip_distances = nir_ffi::clip_distances(vs.get());
                        }
                        CompileLayerVertex => return vertex.layered(layer),
                        StartCoordinate => {
                            let clone = nir_ffi::nir_shader_clone(ptr::null_mut(), vs.get());
                            return coordinate.launch(vertex.worker(clone, None));
                        }
                        RunCoordinate | JoinCoordinate => {
                            return coordinate.finish(&mut time.coordinate);
                        }
                        VertexStarted => return predicted.thread.is_some(),
                        JoinVertex => return predicted.finish(&mut time.parallel),
                        CompileLayerFragment | CompileFragment => {
                            let layered = matches!(step, CompileLayerFragment);
                            let fragment = Fragment {
                                dev: state.device,
                                fs,
                                attrs: (*p).attr_comps.as_ptr(),
                                formats: (*p).rt_fmt.as_ptr(),
                                samples: samples.as_ptr().cast(),
                                out: &raw mut (*v).program,
                                log: *state.stream,
                                count: (*p).nattrs,
                                n: (*p).nrt,
                                mask: (*v).tex32,
                            };
                            // V3D invokes this synchronously unless the fragment
                            // key requires clip distances. Layered shaders never
                            // predict. The helper owns a distinct clone and inputs.
                            let before = now();
                            let predict = |inputs: &Prediction| {
                                let enabled =
                                    crate::render_ffi::integer_setting(c"MFRP_VS_ALONGSIDE")
                                        != Some(0);
                                let started =
                                    compile::start_vertex(enabled, inputs.valid, |action| {
                                        match action {
                                            compile::Prediction::FindLender => {
                                                !self.lender(entry, Some(inputs)).is_null()
                                            }
                                            compile::Prediction::Start => {
                                                let clone = nir_ffi::nir_shader_clone(
                                                    ptr::null_mut(),
                                                    vs.get(),
                                                );
                                                predicted
                                                    .launch(vertex.worker(clone, Some(*inputs)))
                                            }
                                            compile::Prediction::FreeClone => {
                                                (*predicted.slot).cancel();
                                                true
                                            }
                                        }
                                    });
                                if started {
                                    prediction.set(Some(*inputs));
                                }
                            };
                            let ok = fragment.compile((!layered).then_some(predict));
                            if !layered || ok {
                                time.fragment = now().wrapping_sub(before);
                            }
                            return ok;
                        }
                        StopTimer => time.serial = now().wrapping_sub(start.get()),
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
                        VertexStep::DropVertex => vertex.discard_vertex(),
                        VertexStep::ReportMismatch => (jobs.log)(
                            c"mfrp: %s variant #%u: FS inputs differ from the predicted ones, VS compiled again".as_ptr(),
                            (*self.pipeline.cast::<super::PipelineStorage>()).prefix.name.as_ptr(),
                            (*entry.cast::<VariantStorage>()).serial,
                        ),
                        VertexStep::DropCoordinate => vertex.discard_coordinate(),
                        VertexStep::FreeSource => vertex.discard_source(),
                        VertexStep::DropPipeline => vertex.discard_pipeline(),
                        VertexStep::StartTimer => start.set(now()),
                        VertexStep::Borrow => {
                            return vertex.borrow(VariantStorage::program(lender));
                        }
                        VertexStep::Finish => return vertex.finish(),
                        VertexStep::Compile => return vertex.compile(),
                    }
                }
                true
            },
        );
        let ok = result.succeeded();
        // SAFETY: Reporting reads the joined job and writes the private
        // diagnostic before publication wakes any waiting draws.
        unsafe {
            self.report(entry, options, result, time);
            jobs.publish_compile(self.pipeline, entry, ok);
        }
    }

    /// # Safety
    /// Hold the exclusive compiling claim through this call. The joined job
    /// and both programs must stay live for a successful compilation.
    unsafe fn report(
        &self,
        entry: Entry,
        options: compile::Options,
        result: compile::Outcome,
        time: Timings,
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
            let node = entry.cast::<VariantStorage>();
            let (vs, gs, fs, spill) = (*node).program.counts();
            let units = (*node).nunits;
            let ms = v3d::monotonic_us().wrapping_sub(time.start) / 1000;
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
                    name, serial, points.as_ptr(), vs, gs, primitive.as_ptr(),
                    fs, ms, time.fragment / 1000,
                );
                return;
            }
            let shared = if matches!(result, Borrowed) {
                c" (shared)"
            } else {
                c""
            };
            let (vertex, suffix) = if matches!(result, Parallel) {
                (time.parallel, c" alongside")
            } else {
                (time.serial, c"")
            };
            (jobs.log)(
                c"mfrp: %s variant #%u%s: VS %u%s, FS %u QPU instructions, spill %u bytes/thread, %u TMU units (%llu ms: FS %llu, CS %llu alongside, VS %llu%s)".as_ptr(),
                name, serial, points.as_ptr(), vs, shared.as_ptr(), fs,
                spill, units, ms, time.fragment / 1000, time.coordinate / 1000,
                vertex / 1000, suffix.as_ptr(),
            );
        }
    }
}
