//! A retained pipeline owns every claimed variant. Only inspect the list and
//! demand counters under its lock. Unclaimed queued variants can disappear as
//! soon as that lock is dropped. Native compile storage stays on the caller's
//! stack through publication and any worker joins.

#[cfg(native_attribute_test)]
mod attribute_test;
mod attributes;
#[cfg(all(native_pipeline_test, feature = "comparison"))]
pub(crate) mod fixture;
mod fragment;
mod instructions;
mod lender;

use super::{
    lifetime,
    pipeline::{PipelineStorage, Runner, VariantStorage, pthread_self},
    translation,
};
use crate::compiler_ffi::{calloc, free, pectin_cs_half_to_float, snprintf};
use crate::pass::BindingStatus;
use crate::pass::Texture;
use crate::pass_ffi::{Buffer, DrawRecord, StageBindings, copy_fragment_value};
use crate::render::stage::{self, KeyState, Samplers, StageStatus, VariantKey};
use crate::render::{Primitive, ShaderIo};
use crate::schedule::{self, Action, Request, Translation, Variant, compile};
use crate::specialization::{Fields, Wanted};
use crate::texture::{INLINE, SLOTS, Sampler};
use crate::texture_ffi::{bound_sampler, bound_texture, inline_samplers};
use core::ffi::{c_char, c_int, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;

/// # Safety
/// Lend the initialized fields, immutable buffer descriptors and a disjoint
/// initialized draw key. Each selected binding initializes bytes, contents
/// when bytes is null, and the length for a present source. Its in-bounds
/// field bytes stay initialized, readable and unchanged for this call.
unsafe fn values_key(
    key: &mut VariantKey,
    fields: &Fields,
    count: u32,
    buffers: &[MaybeUninit<Buffer>; crate::compiler::BUFFERS],
) -> bool {
    key.specialize(fields, count, |slot, offset, out| {
        let Some(buffer) = buffers.get(slot) else {
            return false;
        };
        // SAFETY: Only a selected binding and its in-bounds source bytes are read.
        unsafe { copy_fragment_value(buffer, offset, out) }
    })
}

struct StageInputs<'a> {
    texture_mask: u32,
    sampler_mask: u32,
    inline_count: u32,
    dimensions: [MaybeUninit<u8>; SLOTS],
    inline_bits: [MaybeUninit<u64>; INLINE],
    textures: &'a [MaybeUninit<Texture>; SLOTS],
    samplers: &'a [MaybeUninit<Sampler>; SLOTS],
}

impl<'a> StageInputs<'a> {
    /// # Safety
    /// Supply a translated, published stage and matching stage bindings.
    /// Retain the immutable texture and sampler slots through the key build.
    unsafe fn read(stage: *const super::NativeStage, bindings: *const StageBindings) -> Self {
        // SAFETY: AIR initializes every metadata word. Keep unbound Metal
        // slots opaque until the texture or sampler mask selects them.
        unsafe {
            let info = &(*stage).info;
            Self {
                texture_mask: (*stage).tex_mask,
                sampler_mask: (*stage).smp_mask,
                inline_count: info.inline_sampler_count(),
                dimensions: info.texture_dimensions().map(MaybeUninit::new),
                inline_bits: info.inline_sampler_bits().map(MaybeUninit::new),
                textures: &(*bindings).textures,
                samplers: &(*bindings).samplers,
            }
        }
    }
}

/// # Safety
/// Both stages and all their arrays remain immutable and live until return.
/// Initialize selected handles and valid flags, bound descriptors and their
/// dimensions, the first min(inline_count, 8) words, and all TMU masks.
/// Lend exclusive disjoint output storage for the key and any sampler snapshot.
unsafe fn key(
    output: &mut MaybeUninit<VariantKey>,
    state: KeyState,
    stages: &[StageInputs<'_>; 2],
    texture_samplers: &[u32; SLOTS],
    samplers: Option<&mut MaybeUninit<Samplers>>,
) -> StageStatus {
    let key = output.write(VariantKey::new(state.raster_mask, stages[1].texture_mask));
    key.prepare(
        state,
        texture_samplers,
        |index, stage| {
            let input = &stages[index];
            // SAFETY: Only declared inline words are decoded during this call.
            let inline = unsafe {
                inline_samplers(&input.inline_bits, input.inline_count, |bits| {
                    pectin_cs_half_to_float(bits)
                })
            };
            stage.prepare(
                input.texture_mask,
                input.sampler_mask,
                // SAFETY: Only selected slots reach the readers. Bound slots are initialized.
                |slot| unsafe { bound_texture(&input.textures[slot], &input.dimensions[slot]) },
                // SAFETY: The selected flag and any valid sampler are initialized.
                |slot| unsafe { bound_sampler(&input.samplers[slot]) }.unwrap_or_default(),
                inline,
            )
        },
        |original| {
            if let Some(samplers) = samplers {
                samplers.write(*original);
            }
        },
    )
}

/// # Safety
/// Lend an initialized key and retain the disjoint draw record with all
/// bytes of the selected configuration prefix initialized.
unsafe fn config_key(key: &mut VariantKey, state: State) {
    let state = state.cast::<DrawRecord>();
    // SAFETY: configure visits only the declared, capacity-limited prefix.
    unsafe {
        key.configure((*state).fs_config_size, (*state).stencil_step, |i| {
            (*state).fs_config[i].assume_init()
        });
    }
}

type Pipeline = *mut c_void;
type State = *const c_void;
type Entry = *mut c_void;
type Scratch = *mut c_void;

// The job owns the source, lowering and worker records. Keep
// those fields in place until the last worker joins. Never borrow the
// whole frame while one of its disjoint outputs is being initialized.
#[repr(C)]
struct CompileJob {
    source: [MaybeUninit<u64>; 2],
    lower: [MaybeUninit<u64>; 18],
    pipeline: Pipeline,
    variant: Entry,
    fs: Scratch,
    vs: Scratch,
    samples: [MaybeUninit<u8>; 55],
    coordinate: [MaybeUninit<u64>; 12],
    coordinate_thread: Runner,
    vertex: [MaybeUninit<u64>; 24],
    fs_us: u64,
    start: u64,
    attributes: pectin_graphics_v3d::compiler::Builder,
}

const _: () = {
    assert!(size_of::<CompileJob>() == 600 && align_of::<CompileJob>() == 8);
    assert!(offset_of!(CompileJob, source) == 0);
    assert!(offset_of!(CompileJob, lower) == 16 && offset_of!(CompileJob, pipeline) == 160);
    assert!(offset_of!(CompileJob, variant) == 168 && offset_of!(CompileJob, fs) == 176);
    assert!(offset_of!(CompileJob, vs) == 184 && offset_of!(CompileJob, samples) == 192);
    assert!(
        offset_of!(CompileJob, coordinate) == 248
            && offset_of!(CompileJob, coordinate_thread) == 344
    );
    assert!(offset_of!(CompileJob, vertex) == 352 && offset_of!(CompileJob, fs_us) == 544);
    assert!(offset_of!(CompileJob, start) == 552 && offset_of!(CompileJob, attributes) == 560);
};

/// # Safety
/// Retain the packed stage and its original compiler options. Each
/// compiler gets a private Mesa reader and owns the returned graph.
unsafe fn clone_template(stage: *const super::NativeStage) -> Scratch {
    // SAFETY: Translation packed this immutable template before publication.
    unsafe { (*stage).packed.deserialize((*stage).options) }
}

/// # Safety
/// Retain the translated pipeline until the clone has been deserialized.
/// Transfer the graph to the compiler or release it after inspection.
pub(crate) unsafe fn clone_vertex(pipeline: Pipeline) -> Scratch {
    let p = pipeline.cast::<PipelineStorage>();
    // SAFETY: The vertex template stays immutable for the pipeline lifetime.
    unsafe { clone_template(&raw const (*p).prefix.vs) }
}

struct Shader {
    io: ShaderIo,
    topology: u8,
    vertex_only: bool,
    vs_tex: u32,
    vs_smp: u32,
    fs_tex: u32,
    fs_smp: u32,
    tmu_tex: u32,
    tmu_smp: u32,
    texture_samplers: *const [u32; SLOTS],
    name: *const c_char,
}

impl Shader {
    /// # Safety
    /// Keep the translated pipeline alive and immutable through key selection.
    unsafe fn read(pipeline: Pipeline) -> Self {
        let p = pipeline.cast::<PipelineStorage>();
        // SAFETY: Publication freezes the pipeline's stage metadata, masks
        // and name before either a draw or a prediction can inspect them.
        unsafe {
            let vs = &raw const (*p).prefix.vs;
            let fs = &raw const (*p).prefix.fs;
            Self {
                io: ShaderIo {
                    writes_layer: (*vs).info.writes_layer(),
                    writes_point_size: (*vs).info.writes_point_size(),
                    reads_point_coord: (*fs).info.reads_point_coord(),
                },
                topology: (*p).topology_class,
                vertex_only: (*p).prefix.vertex_only,
                vs_tex: (*vs).tex_mask,
                vs_smp: (*vs).smp_mask,
                fs_tex: (*fs).tex_mask,
                fs_smp: (*fs).smp_mask,
                tmu_tex: (*fs).tmu_tex_mask,
                tmu_smp: (*fs).tmu_smp_mask,
                texture_samplers: &raw const (*fs).tmu_tex_smp,
                name: (*p).prefix.name.as_ptr(),
            }
        }
    }
}

struct Values {
    fields: *const Fields,
    buffers: *const [MaybeUninit<Buffer>; crate::compiler::BUFFERS],
    wanted: *mut [Wanted; 8],
    versions: *mut u32,
    count: u32,
    enabled: bool,
}

impl Values {
    /// # Safety
    /// Retain the translated pipeline and live draw state through use.
    /// Only access the demand counters under the pipeline mutex.
    unsafe fn read(pipeline: Pipeline, state: State) -> Self {
        let p = pipeline.cast::<PipelineStorage>();
        let state = state.cast::<DrawRecord>();
        // SAFETY: Translation published the immutable field set. Take
        // only raw addresses of the two separately locked outputs.
        unsafe {
            Self {
                fields: &raw const (*p).field,
                buffers: &raw const (*state).fs.buffers,
                count: (*p).nfields,
                enabled: (*state).fs_values != 0,
                wanted: &raw mut (*p).wanted,
                versions: &raw mut (*p).nvalue_variants,
            }
        }
    }
}

#[repr(C)]
pub(crate) struct Draw {
    pipeline: Pipeline,
    state: State,
    key: *mut MaybeUninit<VariantKey>,
    original: *mut MaybeUninit<Samplers>,
    selected: *mut Entry,
    primitive: *mut Primitive,
    error: *mut c_char,
    size: usize,
    job: Scratch,
    metal: u8,
    fill: u8,
    flip: bool,
    restart: u8,
}

const _: () = {
    assert!(size_of::<Draw>() == 80 && align_of::<Draw>() == 8);
    assert!(offset_of!(Draw, pipeline) == 0);
    assert!(offset_of!(Draw, state) == 8);
    assert!(offset_of!(Draw, key) == 16);
    assert!(offset_of!(Draw, original) == 24);
    assert!(offset_of!(Draw, selected) == 32);
    assert!(offset_of!(Draw, primitive) == 40);
    assert!(offset_of!(Draw, error) == 48);
    assert!(offset_of!(Draw, size) == 56);
    assert!(offset_of!(Draw, job) == 64);
    assert!(offset_of!(Draw, metal) == 72);
    assert!(offset_of!(Draw, fill) == 73);
    assert!(offset_of!(Draw, flip) == 74);
    assert!(offset_of!(Draw, restart) == 75);
};

#[repr(C)]
pub(crate) struct Ops {
    lenders: &'static lender::Lenders,
    begin: unsafe extern "C" fn(Scratch, Pipeline, Entry) -> compile::Options,
    compile: unsafe extern "C" fn(Scratch, compile::Step) -> bool,
    vertex: unsafe extern "C" fn(Scratch) -> lender::VertexTarget,
    stats: unsafe extern "C" fn(*const c_void) -> lender::Stats,
    wait: unsafe extern "C" fn(Pipeline, Runner),
    pub(super) templates: &'static translation::Ops,
    fragments: &'static fragment::Ops,
    attributes: &'static attributes::Ops,
    open: crate::nir_ffi::Open,
}

const _: () = {
    assert!(size_of::<Ops>() == 80 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, lenders) == 0);
    assert!(offset_of!(Ops, begin) == 8);
    assert!(offset_of!(Ops, compile) == 16);
    assert!(offset_of!(Ops, vertex) == 24);
    assert!(offset_of!(Ops, stats) == 32);
    assert!(offset_of!(Ops, wait) == 40);
    assert!(offset_of!(Ops, templates) == 48);
    assert!(offset_of!(Ops, fragments) == 56);
    assert!(offset_of!(Ops, attributes) == 64);
    assert!(offset_of!(Ops, open) == 72);
};

// Created only by entries that retain the pipeline and a disjoint error
// buffer for the whole request. Workers never report to a draw buffer.
struct Context<'a> {
    jobs: &'a lifetime::Jobs,
    pipeline: Pipeline,
    error: *mut c_char,
    size: usize,
}

impl Context<'_> {
    fn lock(&self) -> (Translation, bool) {
        // SAFETY: The pipeline is retained. No reference into its fields
        // escapes the matching unlock.
        unsafe {
            let p = PipelineStorage::lock(self.pipeline);
            (PipelineStorage::translation(p), (*p).refs.destroyed)
        }
    }

    fn unlock(&self) {
        // SAFETY: Each lock has one matching unlock on this thread.
        unsafe { PipelineStorage::unlock(self.pipeline) };
    }

    /// # Safety
    /// Hold the pipeline lock until the iterator and all key borrows have
    /// expired. Only a claimed or completed entry may survive unlock.
    unsafe fn entries(&self) -> impl Iterator<Item = (Entry, &VariantKey)> {
        // SAFETY: The caller pins the list until all key borrows expire.
        unsafe { self.jobs.entries(self.pipeline) }
    }

    // The caller holds the pipeline lock through the last use of the
    // pointer or until it has claimed the variant for compilation.
    fn find(&self, key: &VariantKey) -> Entry {
        // SAFETY: Only the matched pointer leaves this locked search.
        key.find(unsafe { self.entries() })
            .unwrap_or(ptr::null_mut())
    }

    fn status(&self, entry: Entry) -> (Variant, bool) {
        // SAFETY: The locked pipeline pins the selected entry.
        unsafe { self.jobs.status(entry) }
    }

    /// # Safety
    /// The pipeline lock pins the completed variant and its diagnostic.
    unsafe fn check(&self, entry: Entry) -> bool {
        // SAFETY: The native entry owns a 256-byte terminated error, and
        // the caller's disjoint output stays live until after unlock.
        unsafe {
            let node = entry.cast::<VariantStorage>();
            if (*node).ok {
                return true;
            }
            let message = if (*node).error[0] == 0 {
                c"variant failed to compile".as_ptr()
            } else {
                (*node).error.as_ptr()
            };
            snprintf(self.error, self.size, c"%s".as_ptr(), message);
        }
        false
    }

    // Worker requests already own a dequeued job. Other requests look up
    // and claim the variant in one critical section, before cancellation.
    fn request(
        &self,
        ops: &Ops,
        mode: Request,
        key: *const VariantKey,
        worker: Entry,
        job: Scratch,
    ) -> Entry {
        let (_, destroyed) = self.lock();
        let mut entry = if mode == Request::Worker {
            worker
        } else {
            // SAFETY: Draws and predictions supply a complete private key.
            self.find(unsafe { &*key })
        };
        let (state, _) = self.status(entry);
        let mut wait_start = 0;
        let jobs = self.jobs;
        let ready = schedule::schedule_variant(state, mode, destroyed, |step| {
            use schedule::VariantStep::*;
            match step {
                Create => {
                    // SAFETY: Only a locked draw or predictor with a complete
                    // key can claim a missing variant for immediate compilation.
                    entry =
                        unsafe { jobs.new_variant(self.pipeline, key.cast(), Variant::Compiling) };
                    return !entry.is_null();
                }
                TakeOver => {
                    // SAFETY: Under the pipeline lock this queued entry cannot
                    // be cancelled or claimed by another worker.
                    unsafe {
                        let node = entry.cast::<VariantStorage>();
                        (*node).state = Variant::Compiling as u32;
                        (*node).runner = pthread_self();
                    }
                }
                Release => {
                    // SAFETY: The queue handed this entry to the worker. The
                    // retained pipeline name and entry's error are disjoint.
                    unsafe {
                        let node = entry.cast::<VariantStorage>();
                        (*node).state = Variant::Done as u32;
                        (*node).ok = false;
                        snprintf(
                            (*node).error.as_mut_ptr(),
                            256,
                            c"%s: released before it was compiled".as_ptr(),
                            (*self.pipeline.cast::<PipelineStorage>())
                                .prefix
                                .name
                                .as_ptr(),
                        );
                    }
                }
                BeginWait => wait_start = (ops.lenders.now)(),
                Wait => {
                    // SAFETY: A compiling entry cannot be detached while the
                    // wait drops the lock. Read its state only after reacquiring.
                    unsafe {
                        let node = entry.cast::<VariantStorage>();
                        (ops.wait)(self.pipeline, (*node).runner);
                        return (*node).state == Variant::Done as u32;
                    }
                }
                EndWait => {
                    let ms = (ops.lenders.now)().wrapping_sub(wait_start) / 1000;
                    // SAFETY: The pipeline retains its name. The native logger
                    // consumes a terminated string and an unsigned long long.
                    unsafe {
                        (jobs.log)(
                            c"mfrp: %s: waited %llu ms for its compile".as_ptr(),
                            (*self.pipeline.cast::<PipelineStorage>())
                                .prefix
                                .name
                                .as_ptr(),
                            ms,
                        );
                    }
                }
                Unlock => self.unlock(),
                Compile => self.compile(ops, job, entry),
                Relock => {
                    // SAFETY: The draw retains the pipeline through compilation.
                    unsafe { PipelineStorage::lock(self.pipeline) };
                }
                // SAFETY: Only draws inspect completed entries under the lock.
                CheckResult => return unsafe { self.check(entry) },
                OutOfMemory => {
                    // SAFETY: Only a draw reports allocation failure after unlocking.
                    unsafe {
                        crate::pass_ffi::report(
                            self.error.cast(),
                            self.size,
                            format_args!("out of memory"),
                        )
                    };
                    return false;
                }
            }
            true
        });
        if ready { entry } else { ptr::null_mut() }
    }

    fn build(
        &self,
        state: State,
        prediction: Scratch,
        shader: &Shader,
        primitive: &Primitive,
        output: &mut MaybeUninit<VariantKey>,
        original: Option<&mut MaybeUninit<Samplers>>,
    ) -> bool {
        // SAFETY: A translated pipeline supplies both stages. The draw
        // state or the prediction allocation lends two live binding sets.
        let (stages, raster_mask) = unsafe {
            let p = self.pipeline.cast::<PipelineStorage>();
            let (vs, fs, mask) = if state.is_null() {
                let pair = prediction.cast::<StageBindings>();
                (pair.cast_const(), pair.add(1).cast_const(), 0)
            } else {
                let draw = state.cast::<DrawRecord>();
                (
                    &raw const (*draw).vs,
                    &raw const (*draw).fs,
                    (*draw).raster_fragment_mask,
                )
            };
            (
                [
                    StageInputs::read(&raw const (*p).prefix.vs, vs),
                    StageInputs::read(&raw const (*p).prefix.fs, fs),
                ],
                mask,
            )
        };
        let inputs = KeyState {
            raster_mask,
            tmu_textures: shader.tmu_tex,
            tmu_samplers: shader.tmu_smp,
            layer_prim: primitive.layer_prim,
            points: primitive.points,
            prediction: state.is_null(),
        };
        // SAFETY: Read only selected texture handles, dimensions, sampler
        // flags, bound descriptors and the declared inline sampler prefix.
        let binding = unsafe { key(output, inputs, &stages, &*shader.texture_samplers, original) };
        if !matches!(binding.status, BindingStatus::Ready) {
            let texture =
                &stages[usize::from(binding.fragment)].textures[usize::from(binding.slot)];
            let reason = binding
                .status
                .diagnostic(binding.slot, binding.expected, 0, true, || {
                    // SAFETY: Only a bound texture can fail format or layout validation.
                    unsafe { texture.assume_init_ref() }
                });
            let stage = if binding.fragment {
                c"fragment"
            } else {
                c"vertex"
            };
            // SAFETY: The retained pipeline name and local diagnostic are
            // terminated and disjoint from the caller's error span.
            unsafe {
                snprintf(
                    self.error,
                    self.size,
                    c"%s: %s %s".as_ptr(),
                    shader.name,
                    stage.as_ptr(),
                    reason.text.as_ptr().cast::<c_char>(),
                );
            }
            return false;
        }
        if !state.is_null() {
            // SAFETY: Only a successful draw key uses the initialized config
            // prefix. The descriptor and key scratch are disjoint.
            unsafe {
                config_key(output.assume_init_mut(), state);
            }
        }
        true
    }

    fn predict(&self, output: &mut MaybeUninit<VariantKey>) -> bool {
        // SAFETY: Prediction starts after translation is published.
        let shader = unsafe { Shader::read(self.pipeline) };
        if !stage::predictable(
            shader.vs_tex,
            shader.vs_smp,
            shader.fs_tex,
            shader.fs_smp,
            shader.tmu_tex,
            shader.tmu_smp,
        ) {
            return false;
        }
        // SAFETY: calloc reserves two complete binding records. All-zero
        // texture records are valid empty bindings; write only the fragment
        // textures selected by the prediction before building the key.
        let bindings = unsafe { calloc(2, size_of::<StageBindings>()) };
        if bindings.is_null() {
            return false;
        }
        // SAFETY: The private second record has the checked Metal layout.
        unsafe {
            let fs = bindings.cast::<StageBindings>().add(1);
            let textures = (&raw mut (*fs).textures).cast::<[Texture; SLOTS]>();
            stage::predict_bindings(shader.fs_tex, &mut *textures);
        }
        let mut error = [0; 64];
        let prediction = Context {
            jobs: self.jobs,
            pipeline: self.pipeline,
            error: error.as_mut_ptr(),
            size: error.len(),
        };
        let primitive = shader.io.predict(shader.topology);
        let ok = prediction.build(ptr::null(), bindings, &shader, &primitive, output, None);
        // SAFETY: No stage borrow survives construction of the owned key.
        unsafe { free(bindings) };
        ok
    }

    fn values(&self, state: State, general: &VariantKey) -> Entry {
        let mut specialized = *general;
        // SAFETY: The translated pipeline and draw are retained. Only the
        // addresses of demand counters are taken before locking.
        let inputs = unsafe { Values::read(self.pipeline, state) };
        if !inputs.enabled {
            return ptr::null_mut();
        }
        // SAFETY: Only selected bindings and in-range field bytes are read.
        if !unsafe {
            values_key(
                &mut specialized,
                &*inputs.fields,
                inputs.count,
                &*inputs.buffers,
            )
        } {
            return ptr::null_mut();
        }
        self.lock();
        let entry = self.find(&specialized);
        let (variant, ok) = self.status(entry);
        // SAFETY: Both demand outputs are exclusive under this lock.
        let action = unsafe {
            specialized.values_action(variant, ok, &mut *inputs.wanted, &mut *inputs.versions)
        };
        let selected = if matches!(action, Action::Ready) {
            entry
        } else {
            ptr::null_mut()
        };
        self.unlock();
        if matches!(action, Action::Queue) {
            // SAFETY: The job copies the complete key before publication.
            unsafe {
                self.jobs
                    .enqueue(self.pipeline, ptr::from_ref(&specialized).cast())
            };
        }
        selected
    }

    fn translate(&self, ops: &Ops, job: Scratch) {
        use schedule::TranslationStep::*;
        let mut error = [0; 256];
        let mut prediction = MaybeUninit::uninit();
        lifetime::count_translation();
        let source = translation::Source {
            pipeline: self.pipeline,
            // SAFETY: Only the translator may access the retained descriptor
            // before publication. The worker retains the pipeline throughout.
            descriptor: unsafe { (*self.pipeline.cast::<PipelineStorage>()).ddesc },
            error: error.as_mut_ptr(),
            size: error.len(),
        };
        // SAFETY: The worker retains this descriptor through publication.
        let configured = unsafe { source.configured() };
        schedule::run_translation(configured, |step| match step {
            // SAFETY: This worker has exclusive stage access and its private
            // diagnostic array stays live until publication copies the error.
            Translate => unsafe { source.translate(ops.templates) },
            FindFields => {
                // SAFETY: The translator owns the unpublished fields and
                // reuses its private job for prediction only after this walk.
                unsafe { ops.fragments.find_fields(self.pipeline) };
                true
            }
            Predict => self.predict(&mut prediction),
            CompilePrediction => {
                // A draw may already have claimed this key since publication.
                self.request(
                    ops,
                    Request::Predict,
                    prediction.as_ptr(),
                    ptr::null_mut(),
                    job,
                );
                true
            }
            Discard => {
                // SAFETY: The translator owns both graphs. Log before release.
                // The diagnostic stays alive through the following publication.
                unsafe {
                    ops.templates.refused(self.pipeline, source.error);
                    translation::release(self.pipeline);
                }
                true
            }
            PublishFailure | PublishSuccess => {
                // SAFETY: The worker retains the pipeline through prediction.
                // Publish the state and any diagnostic before waking waiters.
                // The two 256-byte arrays are disjoint and the source is terminated.
                unsafe {
                    let p = PipelineStorage::lock(self.pipeline);
                    if matches!(step, PublishFailure) {
                        (*p).xlate = Translation::Failed as i32;
                        let message = if *source.error == 0 {
                            c"the AIR does not translate".as_ptr()
                        } else {
                            source.error.cast_const()
                        };
                        snprintf((*p).xlate_err.as_mut_ptr(), 256, c"%s".as_ptr(), message);
                    } else {
                        (*p).xlate = Translation::Done as i32;
                    }
                    PipelineStorage::notify(self.pipeline);
                    self.unlock();
                }
                true
            }
        });
    }

    /// # Safety
    /// Hold the pipeline lock over the transition from pending or queued.
    unsafe fn claim_translation(&self) {
        // SAFETY: Only this thread can change the state and runner until unlock.
        unsafe {
            (*self.pipeline.cast::<PipelineStorage>()).xlate = Translation::Running as i32;
            (*self.pipeline.cast::<PipelineStorage>()).runner = pthread_self();
        }
    }

    /// # Safety
    /// Hold the pipeline lock over the published failure and its diagnostic.
    unsafe fn translation_error(&self) {
        // SAFETY: The terminated diagnostic is separate from the caller's output.
        unsafe {
            let error = (*self.pipeline.cast::<PipelineStorage>())
                .xlate_err
                .as_ptr();
            snprintf(self.error, self.size, c"%s".as_ptr(), error);
        }
    }

    fn ensure(&self, ops: &Ops, job: Scratch) -> bool {
        let (translation, _) = self.lock();
        let ok = schedule::ensure_translated(translation, |action| {
            if matches!(action, Action::Run) {
                // SAFETY: The lock pins the pending or queued translation.
                unsafe { self.claim_translation() };
                self.unlock();
                self.translate(ops, job);
                self.lock().0
            } else {
                // SAFETY: Wait on the translator's runner and return the
                // translation state observed under the reacquired mutex.
                unsafe {
                    let p = self.pipeline.cast::<PipelineStorage>();
                    (ops.wait)(self.pipeline, (*p).runner);
                    PipelineStorage::translation(p)
                }
            }
        });
        if !ok {
            // SAFETY: The failure message has been published under this lock.
            unsafe { self.translation_error() };
        }
        self.unlock();
        ok
    }

    fn poll(&self, state: State, output: &mut MaybeUninit<VariantKey>) -> Action {
        // SAFETY: draw_ready invokes lookup only after a successful translation.
        let shader = unsafe { Shader::read(self.pipeline) };
        let primitive = shader.io.predict(shader.topology);
        if !self.build(state, ptr::null_mut(), &shader, &primitive, output, None) {
            return Action::Failed;
        }
        self.lock();
        // SAFETY: Successful construction initialized the complete key.
        let entry = self.find(unsafe { output.assume_init_ref() });
        let (variant, ok) = self.status(entry);
        let action = variant.action(Request::Poll, ok, false);
        if matches!(action, Action::Failed) {
            // SAFETY: The lock pins the finished variant and its diagnostic.
            unsafe { self.check(entry) };
        }
        self.unlock();
        action
    }
}

impl Draw {
    /// # Safety
    /// Supply a nonempty draw with a retained pipeline, immutable bindings
    /// and disjoint writable scratch. Keep all inputs live through selection.
    pub(crate) unsafe fn prepare(&self, ops: &Ops) -> bool {
        let context = self.context();
        if !context.ensure(ops, self.job) {
            return false;
        }
        // SAFETY: Translation is complete and the draw retains the pipeline.
        let shader = unsafe { Shader::read(self.pipeline) };
        let primitive = shader.io.primitive(
            self.metal,
            shader.vertex_only,
            self.fill,
            self.flip,
            self.restart,
        );
        if primitive.kind == u8::MAX {
            // SAFETY: The draw retains the diagnostic buffer before selecting a variant.
            unsafe {
                crate::pass_ffi::report(
                    self.error.cast(),
                    self.size,
                    format_args!("primitive type {} is not supported", self.metal),
                );
            }
            return false;
        }
        // SAFETY: The three outputs are disjoint scratch in the current
        // native draw. Publish the primitive before computing the key.
        unsafe {
            self.primitive.write(primitive);
            context.build(
                self.state,
                ptr::null_mut(),
                &shader,
                &*self.primitive,
                &mut *self.key,
                self.original.as_mut(),
            )
        }
    }

    fn context(&self) -> Context<'static> {
        Context {
            jobs: lifetime::creation().lifetime.jobs,
            pipeline: self.pipeline,
            error: self.error,
            size: self.size,
        }
    }

    /// # Safety
    /// Supply the same draw after successful preparation, before the global
    /// lock is acquired. A specialized miss must precede the general request.
    pub(crate) unsafe fn select(&self, ops: &Ops, specialized: bool) -> bool {
        let context = self.context();
        // SAFETY: Preparation initialized the draw's key for this subdraw.
        let key = unsafe { (*self.key).assume_init_ref() };
        let entry = if specialized {
            context.values(self.state, key)
        } else {
            context.request(ops, Request::Draw, key, ptr::null_mut(), self.job)
        };
        // SAFETY: Each subdraw owns the slot, including on a failed request.
        unsafe { self.selected.write(entry) };
        !entry.is_null()
    }
}

/// # Safety
/// Retain the pipeline throughout translation and the stage mask lookup.
// SAFETY: Unique Metal render texture query declared in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pipeline_unsampled_textures(pipeline: Pipeline, stage: c_int) -> u32 {
    let ops = lifetime::creation().variants;
    let mut job = MaybeUninit::<CompileJob>::uninit();
    let mut error = [0; 256];
    let context = Context {
        jobs: lifetime::creation().lifetime.jobs,
        pipeline,
        error: error.as_mut_ptr(),
        size: error.len(),
    };
    if !context.ensure(ops, job.as_mut_ptr().cast()) {
        return 0;
    }
    let p = pipeline.cast::<PipelineStorage>();
    // SAFETY: Completion publishes both immutable stage masks before
    // releasing waiters. The Metal caller retains their owning pipeline.
    unsafe {
        crate::render::draw::unsampled(
            stage != 0,
            (*p).prefix.vs.tex_mask,
            (*p).prefix.fs.tex_mask,
            (*p).prefix.fs.tmu_tex_mask,
        )
    }
}

/// # Safety
/// Retain the pipeline and exclusive diagnostic and native compile scratch
/// for every wait, translation and nested compile. Callbacks must not unwind.
pub(crate) unsafe fn ensure(
    ops: &Ops,
    pipeline: Pipeline,
    error: *mut c_char,
    size: usize,
    job: Scratch,
) -> bool {
    Context {
        jobs: lifetime::creation().lifetime.jobs,
        pipeline,
        error,
        size,
    }
    .ensure(ops, job)
}

/// # Safety
/// Enter as a detached compiler thread after publishing the immutable
/// native operation tables. All compile callbacks must finish or join
/// before reusing the private stack frame for another queued job.
pub(super) unsafe extern "C" fn worker(_: *mut c_void) -> *mut c_void {
    let creation = lifetime::creation();
    let mut job = MaybeUninit::<CompileJob>::uninit();
    loop {
        let (pipeline, entry) = creation.lifetime.jobs.queue().receive();
        // SAFETY: Pop transferred the pipeline reference and queued
        // variant to this thread. The queue mutex has been released.
        unsafe {
            work(
                creation.variants,
                creation.lifetime,
                pipeline,
                entry,
                job.as_mut_ptr().cast(),
            )
        };
    }
}

/// # Safety
/// Transfer the dequeued reference outside both locks. Lend the native
/// scratch frame exclusively through publication and all compiler joins.
unsafe fn work(
    ops: &Ops,
    lifetime: &lifetime::Ops,
    pipeline: Pipeline,
    entry: Entry,
    job: Scratch,
) {
    let worker = Context {
        jobs: lifetime::creation().lifetime.jobs,
        pipeline,
        error: ptr::null_mut(),
        size: 0,
    };
    if entry.is_null() {
        let (translation, destroyed) = worker.lock();
        let action = translation.action(Request::Worker, destroyed);
        let run = matches!(action, Action::Run);
        if run {
            // SAFETY: This worker claimed an outstanding queued translation.
            unsafe { worker.claim_translation() };
        } else if matches!(action, Action::Reset) {
            // SAFETY: The queue handed the worker a retained pipeline. Only
            // the locked owner may return this translation to pending.
            unsafe { (*pipeline.cast::<PipelineStorage>()).xlate = Translation::Pending as i32 };
        }
        worker.unlock();
        if run {
            worker.translate(ops, job);
        }
    } else {
        worker.request(ops, Request::Worker, ptr::null(), entry, job);
    }
    // SAFETY: All compilation and publication has completed outside the
    // queue lock. This consumes the worker reference exactly once.
    unsafe { lifetime.release(pipeline) };
}

/// # Safety
/// Retain the draw state and selected resources through this nonblocking
/// query. The separate error span must have at least one writable byte.
// SAFETY: Sole implementation of Metal's nonblocking query from mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_draw_ready(state: State, error: *mut c_char, size: usize) -> c_int {
    // SAFETY: Metal retains the inputs and lends the output synchronously.
    unsafe { poll_pipeline(state, error, size) }
}

/// # Safety
/// Keep the state, any selected pipeline and bindings live through the poll.
/// Enter without locks and supply a writable error buffer of at least one byte.
pub(crate) unsafe fn poll_pipeline(state: State, error: *mut c_char, size: usize) -> i32 {
    // SAFETY: Every draw supplies the pipeline field, which may be null.
    let pipeline = unsafe { (*state.cast::<DrawRecord>()).pipeline.cast_mut() };
    use schedule::PollStep::*;
    // SAFETY: The native entry always requires a writable first byte.
    unsafe { error.write(0) };
    if pipeline.is_null() {
        // SAFETY: The caller supplies the writable diagnostic span.
        unsafe {
            crate::pass_ffi::report(error.cast(), size, format_args!("draw without a pipeline"))
        };
        return -1;
    }
    let jobs = lifetime::creation().lifetime.jobs;
    let context = Context {
        jobs,
        pipeline,
        error,
        size,
    };
    let (translation, _) = context.lock();
    if matches!(translation, Translation::Failed) {
        // SAFETY: Polling sees the same locked failure as a waiting draw.
        unsafe { context.translation_error() };
    }
    context.unlock();
    let mut output = MaybeUninit::uninit();
    let key = &raw mut output;
    schedule::draw_ready(
        translation,
        // SAFETY: Only this closure initializes the scratch. Later polling
        // steps read it only after a successful lookup.
        || context.poll(state, unsafe { &mut *key }),
        |step| match step {
            QueueTranslation => {
                // SAFETY: Translation jobs never read a key.
                unsafe { jobs.enqueue(pipeline, ptr::null()) };
                true
            }
            StillMissing => {
                context.lock();
                // SAFETY: Lookup completed and initialized the key. The lock
                // pins this new search even if the earlier list changed.
                let missing = context.find(unsafe { (*key).assume_init_ref() }).is_null();
                context.unlock();
                missing
            }
            QueueVariant => {
                // SAFETY: Only a successful lookup followed by another miss
                // reaches this step. Publication copies the complete key.
                unsafe { jobs.enqueue(pipeline, key.cast()) };
                true
            }
            NoWorkers => jobs.no_workers(),
        },
    )
}
