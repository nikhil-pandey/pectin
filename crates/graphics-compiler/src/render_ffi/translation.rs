//! Immediate and deferred translation use the same private AIR context.
//! Mesa owns the shader graphs and packed blobs. Rust owns cache entries.
//! See rp_translate and rp_translate_step in graphics/compiler/mfcs.c.

pub(super) mod storage;

use super::pipeline::PipelineStorage;
use super::{
    Constants, Descriptor, OwnedKey, fixed_position, release_key, render_inputs, share_key,
};
use crate::compiler_ffi::startup;
use crate::render::{InputError, InputStatus, ShaderInputs, templates::Step};
use crate::texture::tmu::{DRAW_UNITS, Usage};
use crate::tmu_ffi::scan;
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr::{self, NonNull};
use pectin_graphics_air::compiler::{Stage, Varyings};
use pectin_graphics_v3d::compiler::AirCache;

type Pipeline = *mut c_void;

pub(super) struct Source {
    pub(super) pipeline: Pipeline,
    pub(super) descriptor: *const Descriptor,
    pub(super) error: *mut c_char,
    pub(super) size: usize,
}

#[repr(C)]
struct Context {
    pipeline: Pipeline,
    descriptor: *const Descriptor,
    varyings: Varyings,
    vs_constants: *const Constants,
    fs_constants: *const Constants,
    error: *mut c_char,
    size: usize,
    start: u64,
    elapsed: u64,
}

#[repr(C)]
struct Position {
    entry: NonNull<c_void>,
    variable: Option<NonNull<c_void>>,
}

#[repr(C)]
struct Validation {
    stages: ShaderInputs,
    samples: u32,
    arguments: [u32; 2],
    addresses: [bool; 2],
    name: *const c_char,
}

#[repr(C)]
struct Inspection {
    vertex: *mut c_void,
    fragment: *mut c_void,
    fixed: *mut bool,
    buffers: u32,
    first: u8,
    textures: [u32; 2],
    samplers: [u32; 2],
}

#[repr(C)]
pub(super) struct Ops {
    frontend: *mut c_void,
    digest: unsafe extern "C" fn(&Context, &OwnedKey) -> AirCache,
    position: unsafe extern "C" fn(Pipeline) -> Position,
    create_position: unsafe extern "C" fn(Pipeline, *const c_char) -> NonNull<c_void>,
    write_position: unsafe extern "C" fn(NonNull<c_void>, NonNull<c_void>, &[f32; 4], u32),
    inputs: unsafe extern "C" fn(&Context) -> Validation,
    float_input: unsafe extern "C" fn(*const c_void, u8) -> bool,
    append: unsafe extern "C" fn(Pipeline, *const Descriptor, u8, u8, u8),
    inspect: unsafe extern "C" fn(Pipeline) -> Inspection,
    hash: unsafe extern "C" fn(*const Descriptor, *mut u8),
    publish: unsafe extern "C" fn(&Context, &Usage, &Usage, &Usage),
    stage: unsafe extern "C" fn(&Context, bool) -> Stage,
    empty: unsafe extern "C" fn(Pipeline),
    read_only: unsafe extern "C" fn(Pipeline),
    now: extern "C" fn() -> u64,
    log: unsafe extern "C" fn(*const c_char, ...),
}

const _: () = {
    assert!(size_of::<Varyings>() == 4100 && align_of::<Varyings>() == 4);
    assert!(size_of::<Context>() == 4168 && align_of::<Context>() == 8);
    assert!(offset_of!(Context, pipeline) == 0 && offset_of!(Context, descriptor) == 8);
    assert!(offset_of!(Context, varyings) == 16 && offset_of!(Context, vs_constants) == 4120);
    assert!(offset_of!(Context, fs_constants) == 4128 && offset_of!(Context, error) == 4136);
    assert!(offset_of!(Context, size) == 4144 && offset_of!(Context, start) == 4152);
    assert!(offset_of!(Context, elapsed) == 4160);
    assert!(size_of::<Position>() == 16 && align_of::<Position>() == 8);
    assert!(offset_of!(Position, entry) == 0 && offset_of!(Position, variable) == 8);
    assert!(size_of::<Validation>() == 48 && align_of::<Validation>() == 8);
    assert!(offset_of!(Validation, stages) == 0 && offset_of!(Validation, samples) == 20);
    assert!(offset_of!(Validation, arguments) == 24 && offset_of!(Validation, addresses) == 32);
    assert!(offset_of!(Validation, name) == 40);
    assert!(size_of::<Inspection>() == 48 && align_of::<Inspection>() == 8);
    assert!(offset_of!(Inspection, vertex) == 0 && offset_of!(Inspection, fragment) == 8);
    assert!(offset_of!(Inspection, fixed) == 16 && offset_of!(Inspection, buffers) == 24);
    assert!(offset_of!(Inspection, first) == 28);
    assert!(offset_of!(Inspection, textures) == 32 && offset_of!(Inspection, samplers) == 40);
    assert!(size_of::<Ops>() == 128 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, frontend) == 0);
    assert!(offset_of!(Ops, digest) == 8);
    assert!(offset_of!(Ops, position) == 16 && offset_of!(Ops, create_position) == 24);
    assert!(offset_of!(Ops, write_position) == 32 && offset_of!(Ops, inputs) == 40);
    assert!(offset_of!(Ops, float_input) == 48);
    assert!(offset_of!(Ops, append) == 56 && offset_of!(Ops, inspect) == 64);
    assert!(offset_of!(Ops, hash) == 72);
    assert!(offset_of!(Ops, publish) == 80 && offset_of!(Ops, stage) == 88);
    assert!(offset_of!(Ops, empty) == 96);
    assert!(offset_of!(Ops, read_only) == 104);
    assert!(offset_of!(Ops, now) == 112 && offset_of!(Ops, log) == 120);
};

impl Ops {
    /// # Safety
    /// Keep the failed pipeline and its terminated diagnostic live.
    pub(super) unsafe fn refused(&self, pipeline: Pipeline, error: *const c_char) {
        // SAFETY: Both arguments are retained C strings. The native logger
        // consumes them synchronously before either stage is released.
        unsafe {
            let p = pipeline.cast::<PipelineStorage>();
            (self.log)(
                c"mfrp: pipeline %s refused: %s".as_ptr(),
                (*p).prefix.name.as_ptr(),
                error,
            );
        }
    }
}

/// # Safety
/// The translator exclusively owns both shader slots, including on failure.
pub(super) unsafe fn release(pipeline: Pipeline) {
    let p = pipeline.cast::<PipelineStorage>();
    // SAFETY: Each non-null graph is an independent ralloc root. Both slots
    // are cleared before the next observer can dispose of the pipeline.
    unsafe {
        crate::nir_ffi::ralloc_free((*p).prefix.vs.template);
        crate::nir_ffi::ralloc_free((*p).prefix.fs.template);
        (*p).prefix.vs.template = ptr::null_mut();
        (*p).prefix.fs.template = ptr::null_mut();
    }
}

impl Source {
    /// # Safety
    /// The pipeline retains the descriptor while the worker owns translation.
    pub(super) unsafe fn configured(&self) -> bool {
        // SAFETY: The retained descriptor has an initialized configuration flag.
        unsafe { (*self.descriptor).fs_config != 0 }
    }

    /// # Safety
    /// Retain the pipeline, immutable descriptor, names, modules and selected
    /// constant rows until return. Lend disjoint writable diagnostic storage
    /// and exclusive access to both unpublished stages. All operations in
    /// mfcs.c must be synchronous, non-unwinding and retain no stack pointers.
    pub(super) unsafe fn translate(&self, ops: &Ops) -> bool {
        // SAFETY: A vertex-only creation supplies the adjusted descriptor.
        // The worker instead owns a retained copy with rebased constant tables.
        let d = unsafe { &*self.descriptor };
        let constants = |table: *const Constants| {
            // SAFETY: Each non-null descriptor table has an initialized mask
            // and initialized selected rows. Other rows are never inspected.
            unsafe { table.as_ref() }.and_then(Constants::packed_rows)
        };
        let vs = constants(d.vs_constants);
        let fs = constants(d.fs_constants);
        let mut ctx = Context {
            pipeline: self.pipeline,
            descriptor: d,
            varyings: Varyings::default(),
            vs_constants: vs.as_ref().map_or(ptr::null(), ptr::from_ref),
            fs_constants: fs.as_ref().map_or(ptr::null(), ptr::from_ref),
            error: self.error,
            size: self.size,
            start: 0,
            elapsed: 0,
        };
        ctx.start = (ops.now)();
        // SAFETY: The translator exclusively owns the cache status until
        // publishing the stage pair under the pipeline lock.
        unsafe { (*self.pipeline.cast::<PipelineStorage>()).cacheable = false };
        let mut cache = None;
        d.stages().translate(&d.state, |step| {
            // SAFETY: The context and packed tables stay live until all
            // shader operations and any cache writes have returned.
            unsafe { ctx.step(d, ops, &mut cache, step) }
        })
    }
}

impl Context {
    /// # Safety
    /// Supply the validation result for this retained descriptor and pipeline
    /// with the names and error span required by Source::translate.
    unsafe fn report_inputs(
        &self,
        d: &Descriptor,
        name: *const c_char,
        status: InputStatus,
    ) -> bool {
        use crate::compiler_ffi::snprintf;
        use InputError::*;
        let (out, size) = (self.error, self.size);
        let index = u32::from(status.index);
        // SAFETY: Native names stay NUL-terminated and separate from the
        // writable output. The unsupported format is from a visited attribute
        // below 16. Each %u receives a promoted unsigned int.
        unsafe {
            match status.error {
                Ready => return true,
                WrongStages => snprintf(out, size, c"%s / %s are not a vertex and a fragment function".as_ptr(), d.vs_name, d.fs_name),
                IndirectResources => snprintf(out, size, c"%s: textures or addresses in an argument buffer".as_ptr(), name),
                MissingColor => snprintf(out, size, c"%s reads colour attachment %u, which the pipeline does not have".as_ptr(), d.fs_name, index),
                AlphaOutputs => snprintf(out, size, c"%s: alpha to coverage with alpha to one and more than one colour output is not supported".as_ptr(), d.fs_name),
                MultisampleFetch => snprintf(out, size, c"%s reads colour attachments (framebuffer fetch) in a 4x multisampled pipeline, which is not supported".as_ptr(), d.fs_name),
                MissingDescriptor => snprintf(out, size, c"%s has [[stage_in]] attributes but the pipeline has no vertex descriptor".as_ptr(), d.vs_name),
                UnsupportedFormat => snprintf(out, size, c"vertex attribute %u: format %u is not supported".as_ptr(), index, u32::from(d.state.attr[status.index as usize].format)),
                ConstantStep => snprintf(out, size, c"vertex attribute %u: constant step function is not supported".as_ptr(), index),
            };
        }
        false
    }

    /// # Safety
    /// Follow the stage sequence in templates::Stages::translate and uphold
    /// Source::translate's lifetime and exclusivity contract for every call.
    unsafe fn step(
        &mut self,
        d: &Descriptor,
        ops: &Ops,
        cache: &mut Option<AirCache>,
        step: Step,
    ) -> bool {
        let p = self.pipeline.cast::<PipelineStorage>();
        match step {
            Step::DiskKey => {
                // SAFETY: Both names and any constants are live for the disk key.
                let key = unsafe { share_key(d, true) };
                if key.bytes.is_null() {
                    return false;
                }
                // SAFETY: Hash the complete key and both modules synchronously,
                // then reclaim the unique allocation after its sole reader.
                unsafe {
                    *cache = Some((ops.digest)(self, &key));
                    release_key(key);
                }
                true
            }
            Step::Read => {
                // SAFETY: The device and pipeline digest stay live throughout
                // translation. The returned allocation covers any partial reset.
                let Some(pair) = cache.as_ref().and_then(|key| unsafe { key.read() }) else {
                    return false;
                };
                // SAFETY: The owned pair stays live through a partial reset.
                unsafe { storage::restore(self, &pair) }
            }
            Step::Hit => {
                // SAFETY: The pipeline retains its terminated name until release.
                unsafe { (ops.log)(c"mfrp: AIR disk hit %s".as_ptr(), (*p).prefix.name.as_ptr()) };
                true
            }
            Step::Lock => {
                // SAFETY: Only the cache miss path enters the frontend.
                unsafe { startup::pthread_mutex_lock(ops.frontend) };
                true
            }
            Step::NullFragment => {
                // SAFETY: A successful vertex translation and an absent
                // fragment module leave the fragment slot empty and exclusive.
                unsafe {
                    (ops.empty)(self.pipeline);
                    !(*p).prefix.fs.template.is_null()
                }
            }
            Step::Unlock => {
                // SAFETY: This same thread locked the frontend before AIR.
                unsafe { startup::pthread_mutex_unlock(ops.frontend) };
                true
            }
            Step::StagesReady => {
                self.elapsed = (ops.now)().wrapping_sub(self.start);
                // SAFETY: Read the initialized shader pointers only after
                // restoration or the last frontend operation has completed.
                unsafe { !(*p).prefix.vs.template.is_null() && !(*p).prefix.fs.template.is_null() }
            }
            Step::Vertex | Step::Fragment => {
                // SAFETY: The frontend lock covers both calls. The returned
                // input borrows the descriptor and packed constants, with
                // disjoint output fields in the unpublished native pipeline.
                let stage = unsafe { (ops.stage)(self, matches!(step, Step::Fragment)) };
                // SAFETY: This table belongs to the translation context and
                // carries the vertex slots into the fragment translation.
                unsafe { stage.translate(&mut self.varyings) }
            }
            Step::Validate | Step::ValidateVertexOnly => {
                // SAFETY: Position rewriting precedes the native shader queries.
                // Only the translator can append to this pipeline's attributes.
                unsafe {
                    let vertex_only = matches!(step, Step::ValidateVertexOnly);
                    (*p).prefix.vertex_only = vertex_only;
                    if vertex_only {
                        // Keep vertex buffer writes while moving every primitive
                        // outside the view volume for disabled rasterization.
                        let position = (ops.position)(self.pipeline);
                        let variable = position.variable.unwrap_or_else(|| {
                            (ops.create_position)(self.pipeline, c"air.position".as_ptr())
                        });
                        (ops.write_position)(
                            position.entry,
                            variable,
                            &[-3.0, -3.0, -3.0, 1.0],
                            0xf,
                        );
                    }
                    let inputs = (ops.inputs)(self);
                    let status = render_inputs(
                        inputs.stages.with_samples(inputs.samples),
                        d,
                        || inputs.arguments != [0, 0] || inputs.addresses.contains(&true),
                        |i| (ops.float_input)(self.pipeline, i),
                        |i, kind, components| (ops.append)(self.pipeline, d, i, kind, components),
                    );
                    self.report_inputs(d, inputs.name, status)
                }
            }
            Step::Inspect => {
                // SAFETY: Both templates and the exclusive fixed-position flag
                // remain live until packing or release. Publish read-only flags
                // before walking the three instruction streams in order.
                unsafe {
                    let stages = (ops.inspect)(self.pipeline);
                    fixed_position(
                        d,
                        stages.first,
                        stages.buffers,
                        &mut *stages.fixed,
                        ops.hash,
                    );
                    (ops.read_only)(self.pipeline);
                    let vs =
                        scan(stages.vertex, None).include(stages.textures[0], stages.samplers[0]);
                    let fs =
                        scan(stages.fragment, None).include(stages.textures[1], stages.samplers[1]);
                    let tmu = scan(stages.fragment, Some(DRAW_UNITS as u32));
                    (ops.publish)(self, &vs, &fs, &tmu);
                }
                true
            }
            Step::PackVertex | Step::PackFragment => {
                // SAFETY: A cache miss produced a private graph for each stage.
                unsafe { storage::pack_stage(self.pipeline, matches!(step, Step::PackFragment)) }
            }
            Step::Store => {
                if let Some(cache) = cache {
                    // SAFETY: Both serialized templates remain private until
                    // the cache write has copied the data.
                    unsafe { storage::store(self, cache) };
                }
                true
            }
            Step::Release => {
                // SAFETY: Successful restoration owns both temporary graphs.
                // The packed templates remain live after releasing them.
                unsafe { release(self.pipeline) };
                true
            }
            Step::PackFailed => {
                // SAFETY: The creator or worker lends a disjoint diagnostic
                // span until the private template pair is accepted or dropped.
                unsafe {
                    crate::compiler_ffi::snprintf(
                        self.error,
                        self.size,
                        c"out of memory storing translated shader".as_ptr(),
                    );
                }
                true
            }
            Step::Copy | Step::Clone | Step::Reset => {
                unreachable!("restoration handles its own cache steps")
            }
        }
    }
}
