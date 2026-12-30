//! A retained pipeline owns every claimed variant. Only inspect the list and
//! demand counters under its lock. Unclaimed queued variants can disappear as
//! soon as that lock is dropped. Native compile storage stays on the caller's
//! stack through publication and any worker joins.

mod attributes;
mod fragment;
mod instructions;
mod lender;

use super::{Descriptor, lifetime, translation};
use crate::compiler_ffi::snprintf;
use crate::pass::BindingStatus;
use crate::pass::Texture;
use crate::pass_ffi::{Buffer, copy_fragment_value};
use crate::render::stage::{self, KeyState, Samplers, StageStatus, VariantKey};
use crate::render::{Primitive, ShaderIo};
use crate::schedule::{self, Action, Request, Translation, Variant, compile};
use crate::specialization::{Fields, Wanted};
use crate::texture::{INLINE, SLOTS, Sampler};
use crate::texture_ffi::{bound_sampler, bound_texture, inline_samplers};
use core::ffi::{c_char, c_void};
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

#[repr(C)]
struct StageInputs<'a> {
    texture_mask: u32,
    sampler_mask: u32,
    inline_count: u32,
    dimensions: &'a [MaybeUninit<u8>; SLOTS],
    inline_bits: &'a [MaybeUninit<u64>; INLINE],
    textures: &'a [MaybeUninit<Texture>; SLOTS],
    samplers: &'a [MaybeUninit<Sampler>; SLOTS],
}

const _: () = {
    assert!(size_of::<StageInputs>() == 48 && align_of::<StageInputs>() == 8);
    assert!(
        offset_of!(StageInputs, texture_mask) == 0 && offset_of!(StageInputs, sampler_mask) == 4
    );
    assert!(
        offset_of!(StageInputs, inline_count) == 8 && offset_of!(StageInputs, dimensions) == 16
    );
    assert!(offset_of!(StageInputs, inline_bits) == 24 && offset_of!(StageInputs, textures) == 32);
    assert!(offset_of!(StageInputs, samplers) == 40);
};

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
    half_to_float: extern "C" fn(u16) -> f32,
) -> StageStatus {
    let key = output.write(VariantKey::new(state.raster_mask, stages[1].texture_mask));
    key.prepare(
        state,
        texture_samplers,
        |index, stage| {
            let input = &stages[index];
            // SAFETY: Only declared inline words are decoded during this call.
            let inline =
                unsafe { inline_samplers(input.inline_bits, input.inline_count, half_to_float) };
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
/// Lend the initialized key exclusively. Keep the disjoint 64-byte input
/// live and immutable, with its first min(size, 64) bytes initialized.
unsafe fn config_key(key: &mut VariantKey, size: u8, config: &[MaybeUninit<u8>; 64], stencil: u8) {
    // SAFETY: configure visits only the declared, capacity-limited prefix.
    key.configure(size, stencil, |i| unsafe { config[i].assume_init() });
}

type Pipeline = *mut c_void;
type State = *const c_void;
type Entry = *mut c_void;
type Scratch = *mut c_void;

#[repr(C)]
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

const _: () = {
    assert!(size_of::<Shader>() == 48 && align_of::<Shader>() == 8);
    assert!(offset_of!(Shader, io) == 0);
    assert!(offset_of!(Shader, topology) == 3);
    assert!(offset_of!(Shader, vertex_only) == 4);
    assert!(offset_of!(Shader, vs_tex) == 8);
    assert!(offset_of!(Shader, vs_smp) == 12);
    assert!(offset_of!(Shader, fs_tex) == 16);
    assert!(offset_of!(Shader, fs_smp) == 20);
    assert!(offset_of!(Shader, tmu_tex) == 24);
    assert!(offset_of!(Shader, tmu_smp) == 28);
    assert!(offset_of!(Shader, texture_samplers) == 32 && offset_of!(Shader, name) == 40);
};

#[repr(C)]
struct Config {
    bytes: *const [MaybeUninit<u8>; 64],
    size: u8,
    stencil: u8,
}

const _: () = {
    assert!(size_of::<Config>() == 16 && align_of::<Config>() == 8);
    assert!(offset_of!(Config, bytes) == 0);
    assert!(offset_of!(Config, size) == 8);
    assert!(offset_of!(Config, stencil) == 9);
};

#[repr(C)]
struct Values {
    fields: *const Fields,
    buffers: *const [MaybeUninit<Buffer>; crate::compiler::BUFFERS],
    wanted: *mut [Wanted; 8],
    versions: *mut u32,
    count: u32,
    enabled: bool,
}

const _: () = {
    assert!(size_of::<Values>() == 40 && align_of::<Values>() == 8);
    assert!(offset_of!(Values, fields) == 0);
    assert!(offset_of!(Values, buffers) == 8);
    assert!(offset_of!(Values, wanted) == 16);
    assert!(offset_of!(Values, versions) == 24);
    assert!(offset_of!(Values, count) == 32);
    assert!(offset_of!(Values, enabled) == 36);
};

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
struct Lookup {
    jobs: &'static lifetime::Jobs,
    shader: unsafe extern "C" fn(Pipeline) -> Shader,
    stages: unsafe extern "C" fn(Pipeline, State, Scratch, *mut [StageInputs<'_>; 2]) -> u32,
    half_to_float: extern "C" fn(u16) -> f32,
    config: unsafe extern "C" fn(State) -> Config,
}

const _: () = {
    assert!(size_of::<Lookup>() == 40 && align_of::<Lookup>() == 8);
    assert!(offset_of!(Lookup, jobs) == 0);
    assert!(offset_of!(Lookup, shader) == 8);
    assert!(offset_of!(Lookup, stages) == 16);
    assert!(offset_of!(Lookup, half_to_float) == 24);
    assert!(offset_of!(Lookup, config) == 32);
};

#[repr(C)]
pub(crate) struct Ops {
    lenders: &'static lender::Lenders,
    prediction: unsafe extern "C" fn(*mut Scratch) -> *mut [Texture; SLOTS],
    free_prediction: unsafe extern "C" fn(Scratch),
    values: unsafe extern "C" fn(Pipeline, State) -> Values,
    claim: unsafe extern "C" fn(Pipeline, Entry),
    begin: unsafe extern "C" fn(Scratch, Pipeline, Entry) -> compile::Options,
    compile: unsafe extern "C" fn(Scratch, compile::Step) -> bool,
    vertex: unsafe extern "C" fn(Scratch) -> lender::VertexTarget,
    stats: unsafe extern "C" fn(*const c_void) -> lender::Stats,
    wait: unsafe extern "C" fn(Pipeline, Entry) -> Translation,
    descriptor: unsafe extern "C" fn(Pipeline) -> *const Descriptor,
    discard: unsafe extern "C" fn(Pipeline, *const c_char),
    templates: &'static translation::Ops,
    fragments: &'static fragment::Ops,
    attributes: &'static attributes::Ops,
    open: crate::nir_ffi::Open,
}

const _: () = {
    assert!(size_of::<Ops>() == 128 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, lenders) == 0);
    assert!(offset_of!(Ops, prediction) == 8);
    assert!(offset_of!(Ops, free_prediction) == 16);
    assert!(offset_of!(Ops, values) == 24);
    assert!(offset_of!(Ops, claim) == 32);
    assert!(offset_of!(Ops, begin) == 40);
    assert!(offset_of!(Ops, compile) == 48);
    assert!(offset_of!(Ops, vertex) == 56);
    assert!(offset_of!(Ops, stats) == 64);
    assert!(offset_of!(Ops, wait) == 72);
    assert!(offset_of!(Ops, descriptor) == 80);
    assert!(offset_of!(Ops, discard) == 88);
    assert!(offset_of!(Ops, templates) == 96);
    assert!(offset_of!(Ops, fragments) == 104);
    assert!(offset_of!(Ops, attributes) == 112);
    assert!(offset_of!(Ops, open) == 120);
};

// Created only by entries that retain the pipeline and a disjoint error
// buffer for the whole request. Workers never report to a draw buffer.
struct Context<'a> {
    lookup: &'a Lookup,
    pipeline: Pipeline,
    error: *mut c_char,
    size: usize,
}

impl Context<'_> {
    fn lock(&self) -> (Translation, bool) {
        let mut state = Translation::Done;
        // SAFETY: The pipeline is retained. Do not borrow counts across unlock.
        let destroyed =
            unsafe { (*(self.lookup.jobs.lock_refs)(self.pipeline, &mut state)).destroyed };
        (state, destroyed)
    }

    fn unlock(&self) {
        // SAFETY: Each lock has one matching unlock on this thread.
        unsafe { (self.lookup.jobs.unlock_refs)(self.pipeline) };
    }

    /// # Safety
    /// Hold the pipeline lock until the iterator and all key borrows have
    /// expired. Only a claimed or completed entry may survive unlock.
    unsafe fn entries(&self) -> impl Iterator<Item = (Entry, &VariantKey)> {
        // SAFETY: The caller pins the list until all key borrows expire.
        unsafe { self.lookup.jobs.entries(self.pipeline) }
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
        unsafe { self.lookup.jobs.status(entry) }
    }

    /// # Safety
    /// The pipeline lock pins the completed variant and its diagnostic.
    unsafe fn check(&self, entry: Entry) -> bool {
        // SAFETY: The native entry owns a 256-byte terminated error, and
        // the caller's disjoint output stays live until after unlock.
        unsafe {
            let fields = (self.lookup.jobs.variant)(entry);
            if *fields.ok {
                return true;
            }
            let message = if *fields.error == 0 {
                c"variant failed to compile".as_ptr()
            } else {
                fields.error.cast_const()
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
        let jobs = self.lookup.jobs;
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
                        *(jobs.variant)(entry).state = Variant::Compiling as u32;
                        (ops.claim)(self.pipeline, entry);
                    }
                }
                Release => {
                    // SAFETY: The queue handed this entry to the worker. The
                    // retained pipeline name and entry's error are disjoint.
                    unsafe {
                        let fields = (jobs.variant)(entry);
                        *fields.state = Variant::Done as u32;
                        *fields.ok = false;
                        snprintf(
                            fields.error,
                            256,
                            c"%s: released before it was compiled".as_ptr(),
                            (jobs.pipeline)(self.pipeline).name,
                        );
                    }
                }
                BeginWait => wait_start = (ops.lenders.now)(),
                Wait => {
                    // SAFETY: A compiling entry cannot be detached while the
                    // wait drops the lock. Read its state only after reacquiring.
                    unsafe {
                        (ops.wait)(self.pipeline, entry);
                        return *(jobs.variant)(entry).state == Variant::Done as u32;
                    }
                }
                EndWait => {
                    let ms = (ops.lenders.now)().wrapping_sub(wait_start) / 1000;
                    // SAFETY: The pipeline retains its name. The native logger
                    // consumes a terminated string and an unsigned long long.
                    unsafe {
                        (jobs.log)(
                            c"mfrp: %s: waited %llu ms for its compile".as_ptr(),
                            (jobs.pipeline)(self.pipeline).name,
                            ms,
                        );
                    }
                }
                Unlock => self.unlock(),
                Compile => self.compile(ops, job, entry),
                Relock => {
                    // SAFETY: The draw retains the pipeline through compilation.
                    unsafe { (jobs.lock_refs)(self.pipeline, ptr::null_mut()) };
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
        let mut stages = MaybeUninit::uninit();
        // SAFETY: Translation is complete. Exactly one of the draw state
        // and prediction supplies live stage bindings, immutable until return.
        let raster_mask =
            unsafe { (self.lookup.stages)(self.pipeline, state, prediction, stages.as_mut_ptr()) };
        // SAFETY: The callback initialized both views, including empty stages.
        let stages = unsafe { stages.assume_init() };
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
        let binding = unsafe {
            key(
                output,
                inputs,
                &stages,
                &*shader.texture_samplers,
                original,
                self.lookup.half_to_float,
            )
        };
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
                let config = (self.lookup.config)(state);
                config_key(
                    output.assume_init_mut(),
                    config.size,
                    &*config.bytes,
                    config.stencil,
                );
            }
        }
        true
    }

    fn predict(&self, ops: &Ops, output: &mut MaybeUninit<VariantKey>) -> bool {
        // SAFETY: Prediction starts after translation is published.
        let shader = unsafe { (self.lookup.shader)(self.pipeline) };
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
        let mut bindings = ptr::null_mut();
        // SAFETY: On success the allocator returns the exclusive, zeroed
        // fragment textures inside a fresh pair of stage bindings.
        let Some(textures) = (unsafe { (ops.prediction)(&mut bindings).as_mut() }) else {
            return false;
        };
        stage::predict_bindings(shader.fs_tex, textures);
        let mut error = [0; 64];
        let prediction = Context {
            lookup: self.lookup,
            pipeline: self.pipeline,
            error: error.as_mut_ptr(),
            size: error.len(),
        };
        let primitive = shader.io.predict(shader.topology);
        let ok = prediction.build(ptr::null(), bindings, &shader, &primitive, output, None);
        // SAFETY: No stage borrow survives construction of the owned key.
        unsafe { (ops.free_prediction)(bindings) };
        ok
    }

    fn values(&self, ops: &Ops, state: State, general: &VariantKey) -> Entry {
        let mut specialized = *general;
        // SAFETY: The translated pipeline and draw are retained. The native
        // views name demand counters but do not read them before locking.
        let inputs = unsafe { (ops.values)(self.pipeline, state) };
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
                self.lookup
                    .jobs
                    .enqueue(self.pipeline, ptr::from_ref(&specialized).cast())
            };
        }
        selected
    }

    fn translate(&self, ops: &Ops, job: Scratch) {
        use schedule::TranslationStep::*;
        let mut error = [0; 256];
        let mut prediction = MaybeUninit::uninit();
        let source = translation::Source {
            pipeline: self.pipeline,
            // SAFETY: Only the translator may access the retained descriptor
            // before publication. The native getter counts this translation.
            descriptor: unsafe { (ops.descriptor)(self.pipeline) },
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
                unsafe { ops.fragments.find_fields(job, self.pipeline) };
                true
            }
            Predict => self.predict(ops, &mut prediction),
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
                // SAFETY: Native cleanup logs before releasing the two graphs.
                // The diagnostic stays alive through the following publication.
                unsafe { (ops.discard)(self.pipeline, source.error) };
                true
            }
            PublishFailure | PublishSuccess => {
                let jobs = self.lookup.jobs;
                // SAFETY: The worker retains the pipeline through prediction.
                // Publish the state and any diagnostic before waking waiters.
                // The two 256-byte arrays are disjoint and the source is terminated.
                unsafe {
                    (jobs.lock_refs)(self.pipeline, ptr::null_mut());
                    let fields = (jobs.pipeline)(self.pipeline);
                    if matches!(step, PublishFailure) {
                        *fields.translation = Translation::Failed as i32;
                        let message = if *source.error == 0 {
                            c"the AIR does not translate".as_ptr()
                        } else {
                            source.error.cast_const()
                        };
                        snprintf(fields.error, 256, c"%s".as_ptr(), message);
                    } else {
                        *fields.translation = Translation::Done as i32;
                    }
                    (jobs.notify)(self.pipeline);
                    self.unlock();
                }
                true
            }
        });
    }

    /// # Safety
    /// Hold the pipeline lock over the transition from pending or queued.
    unsafe fn claim_translation(&self, ops: &Ops) {
        // SAFETY: Only this thread can change the state and runner until unlock.
        unsafe {
            *(self.lookup.jobs.pipeline)(self.pipeline).translation = Translation::Running as i32;
            (ops.claim)(self.pipeline, ptr::null_mut());
        }
    }

    /// # Safety
    /// Hold the pipeline lock over the published failure and its diagnostic.
    unsafe fn translation_error(&self) {
        // SAFETY: The terminated diagnostic is separate from the caller's output.
        unsafe {
            let error = (self.lookup.jobs.pipeline)(self.pipeline).error;
            snprintf(self.error, self.size, c"%s".as_ptr(), error.cast_const());
        }
    }

    fn ensure(&self, ops: &Ops, job: Scratch) -> bool {
        let (translation, _) = self.lock();
        let ok = schedule::ensure_translated(translation, |action| {
            if matches!(action, Action::Run) {
                // SAFETY: The lock pins the pending or queued translation.
                unsafe { self.claim_translation(ops) };
                self.unlock();
                self.translate(ops, job);
                self.lock().0
            } else {
                // SAFETY: Wait on the translator's runner and return the
                // translation state observed under the reacquired mutex.
                unsafe { (ops.wait)(self.pipeline, ptr::null_mut()) }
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
        let shader = unsafe { (self.lookup.shader)(self.pipeline) };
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
        let context = self.context(ops);
        if !context.ensure(ops, self.job) {
            return false;
        }
        // SAFETY: Translation is complete and the draw retains the pipeline.
        let shader = unsafe { (ops.lenders.lookup.shader)(self.pipeline) };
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

    fn context<'a>(&self, ops: &'a Ops) -> Context<'a> {
        Context {
            lookup: ops.lenders.lookup,
            pipeline: self.pipeline,
            error: self.error,
            size: self.size,
        }
    }

    /// # Safety
    /// Supply the same draw after successful preparation, before the global
    /// lock is acquired. A specialized miss must precede the general request.
    pub(crate) unsafe fn select(&self, ops: &Ops, specialized: bool) -> bool {
        let context = self.context(ops);
        // SAFETY: Preparation initialized the draw's key for this subdraw.
        let key = unsafe { (*self.key).assume_init_ref() };
        let entry = if specialized {
            context.values(ops, self.state, key)
        } else {
            context.request(ops, Request::Draw, key, ptr::null_mut(), self.job)
        };
        // SAFETY: Each subdraw owns the slot, including on a failed request.
        unsafe { self.selected.write(entry) };
        !entry.is_null()
    }
}

/// # Safety
/// The caller retains the pipeline, operation table and exclusive compile
/// scratch throughout translation and the following stage mask lookup.
// SAFETY: Unique render texture query in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pipeline_unsampled(
    ops: &Ops,
    pipeline: Pipeline,
    fragment: bool,
    job: Scratch,
) -> u32 {
    let mut error = [0; 256];
    let context = Context {
        lookup: ops.lenders.lookup,
        pipeline,
        error: error.as_mut_ptr(),
        size: error.len(),
    };
    if !context.ensure(ops, job) {
        return 0;
    }
    // SAFETY: Completion publishes both stage masks before releasing waiters.
    let shader = unsafe { (context.lookup.shader)(pipeline) };
    crate::render::draw::unsampled(fragment, shader.vs_tex, shader.fs_tex, shader.tmu_tex)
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
        lookup: ops.lenders.lookup,
        pipeline,
        error,
        size,
    }
    .ensure(ops, job)
}

/// # Safety
/// The configuration fixture supplies the same retained pipeline, writable
/// error span and exclusive scratch as an ordinary draw.
// SAFETY: Comparison-only synchronous translation entry in mfcs_render.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pipeline_ensure(
    ops: &Ops,
    pipeline: Pipeline,
    error: *mut c_char,
    size: usize,
    job: Scratch,
) -> bool {
    // SAFETY: The fixture retains every input through translation and waits.
    unsafe { ensure(ops, pipeline, error, size, job) }
}

/// # Safety
/// Supply process-lifetime operation tables and the unique native scratch
/// frame belonging to this thread. The queue lock covers the job list and
/// idle count. Wait releases and reacquires that same lock without unwinding.
// SAFETY: Sole detached worker loop declared in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pipeline_worker(
    ops: &Ops,
    lifetime: &lifetime::Ops,
    job: Scratch,
    idle: *mut u32,
    wait: unsafe extern "C" fn(),
) -> ! {
    let jobs = lifetime.jobs;
    loop {
        // SAFETY: Hold the queue lock for each pop. No reference into
        // the queue or idle count survives the condition-variable wait.
        let (pipeline, entry) = unsafe {
            (jobs.lock)();
            let node = loop {
                let node = (*jobs.queue).pop();
                if !node.is_null() {
                    break node;
                }
                *idle = (*idle).wrapping_add(1);
                wait();
                *idle = (*idle).wrapping_sub(1);
            };
            (jobs.unlock)(false);
            let inputs = ((*node).pipeline, (*node).variant);
            (jobs.free)(node);
            inputs
        };
        // SAFETY: Pop transferred the pipeline reference and any queued
        // variant to this thread. Joins finish before scratch is reused.
        unsafe { work(ops, lifetime, pipeline, entry, job) };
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
        lookup: ops.lenders.lookup,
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
            unsafe { worker.claim_translation(ops) };
        } else if matches!(action, Action::Reset) {
            // SAFETY: The queue handed the worker a retained pipeline. Only
            // the locked owner may return this translation to pending.
            unsafe {
                *(worker.lookup.jobs.pipeline)(pipeline).translation = Translation::Pending as i32
            };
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
/// Retain any supplied pipeline and the selected draw bindings. The separate
/// error span has a writable first byte even for a zero formatting limit.
// SAFETY: Sole nonblocking poll entry declared in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pipeline_ready(
    lookup: &Lookup,
    pipeline: Pipeline,
    state: State,
    error: *mut c_char,
    size: usize,
) -> i32 {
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
    let context = Context {
        lookup,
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
    let jobs = lookup.jobs;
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

#[cfg(feature = "comparison")]
mod comparison {
    use super::*;

    /// # Safety
    /// Retain the translated pipeline, initialized key, output and job as for a draw.
    // SAFETY: Only the direct clip, argument buffer and configuration fixtures use this entry.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_test_variant(
        ops: &Ops,
        pipeline: Pipeline,
        key: &VariantKey,
        error: *mut c_char,
        size: usize,
        job: Scratch,
    ) -> Entry {
        Context {
            lookup: ops.lenders.lookup,
            pipeline,
            error,
            size,
        }
        .request(ops, Request::Draw, key, ptr::null_mut(), job)
    }

    /// # Safety
    /// Retain a translated pipeline and distinct output storage.
    // SAFETY: The configuration fixture supplies the usual immutable stage metadata.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_test_prediction(
        ops: &Ops,
        pipeline: Pipeline,
        output: &mut MaybeUninit<VariantKey>,
    ) -> bool {
        Context {
            lookup: ops.lenders.lookup,
            pipeline,
            error: ptr::null_mut(),
            size: 0,
        }
        .predict(ops, output)
    }

    /// # Safety
    /// Retain the pipeline, prepared general key and selected immutable buffers.
    // SAFETY: The configuration fixture performs a nonblocking draw specialization.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_test_values(
        ops: &Ops,
        pipeline: Pipeline,
        state: State,
        key: &VariantKey,
    ) -> Entry {
        Context {
            lookup: ops.lenders.lookup,
            pipeline,
            error: ptr::null_mut(),
            size: 0,
        }
        .values(ops, state, key)
    }

    /// # Safety
    /// Supply the initialized fields and selected bindings required by values_key.
    // SAFETY: Sole direct values-key probe for the configuration fixture.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_render_values_key(
        key: &mut VariantKey,
        fields: &Fields,
        count: u32,
        buffers: &[MaybeUninit<Buffer>; crate::compiler::BUFFERS],
    ) -> bool {
        // SAFETY: The caller owns the key and retains all selected bytes.
        unsafe { values_key(key, fields, count, buffers) }
    }

    /// # Safety
    /// Supply an initialized key and the declared configuration prefix.
    // SAFETY: Sole direct configuration-key probe for the configuration fixture.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_render_config_key(
        key: &mut VariantKey,
        size: u8,
        config: &[MaybeUninit<u8>; 64],
        stencil: u8,
    ) {
        // SAFETY: The prefix stays immutable while the separate key is updated.
        unsafe { config_key(key, size, config, stencil) };
    }
}
