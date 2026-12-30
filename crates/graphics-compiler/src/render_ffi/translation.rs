//! Immediate and deferred translation use the same private AIR context.
//! Mesa owns the shader graphs and packed blobs. Rust owns cache entries.
//! See rp_translate and rp_translate_step in graphics/compiler/mfcs.c.

use super::{
    Constants, Descriptor, OwnedKey, fixed_position, release_key, render_inputs, share_key,
};
use crate::render::{
    InputStatus, ShaderInputs,
    templates::{Header, Step},
};
use crate::texture::tmu::{DRAW_UNITS, Usage};
use crate::tmu_ffi::{NextTexture, scan};
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_air::compiler::{Stage, Varyings};
use pectin_graphics_v3d::compiler::AirCache;

type Pipeline = *mut c_void;

#[repr(C)]
pub(super) struct Source {
    pipeline: Pipeline,
    descriptor: *const Descriptor,
    error: *mut c_char,
    size: usize,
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
pub(super) struct Serialized {
    pub(super) data: *mut c_void,
    pub(super) size: usize,
}

#[repr(C)]
struct Validation {
    stages: ShaderInputs,
    samples: u32,
    arguments: [u32; 2],
    addresses: [bool; 2],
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
    begin: unsafe extern "C" fn(Pipeline) -> u64,
    apply: unsafe extern "C" fn(&mut Context, Step) -> bool,
    digest: unsafe extern "C" fn(&Context, &OwnedKey) -> AirCache,
    restore: unsafe extern "C" fn(&mut Context, *const c_void, Step) -> bool,
    release: unsafe extern "C" fn(*mut c_void),
    sizes: unsafe extern "C" fn(Pipeline, &mut [usize; 2]),
    serialize: unsafe extern "C" fn(Pipeline, Header) -> Serialized,
    inputs: unsafe extern "C" fn(&Context) -> Validation,
    float_input: unsafe extern "C" fn(*const c_void, u8) -> bool,
    append: unsafe extern "C" fn(Pipeline, *const Descriptor, u8, u8, u8),
    report: unsafe extern "C" fn(&Context, InputStatus) -> bool,
    inspect: unsafe extern "C" fn(Pipeline) -> Inspection,
    hash: unsafe extern "C" fn(*const Descriptor, *mut u8),
    next_texture: NextTexture,
    publish: unsafe extern "C" fn(&Context, &Usage, &Usage, &Usage),
    stage: unsafe extern "C" fn(&Context, bool) -> Stage,
}

const _: () = {
    assert!(size_of::<Source>() == 32 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, pipeline) == 0 && offset_of!(Source, descriptor) == 8);
    assert!(offset_of!(Source, error) == 16 && offset_of!(Source, size) == 24);
    assert!(size_of::<Varyings>() == 4100 && align_of::<Varyings>() == 4);
    assert!(size_of::<Context>() == 4168 && align_of::<Context>() == 8);
    assert!(offset_of!(Context, pipeline) == 0 && offset_of!(Context, descriptor) == 8);
    assert!(offset_of!(Context, varyings) == 16 && offset_of!(Context, vs_constants) == 4120);
    assert!(offset_of!(Context, fs_constants) == 4128 && offset_of!(Context, error) == 4136);
    assert!(offset_of!(Context, size) == 4144 && offset_of!(Context, start) == 4152);
    assert!(offset_of!(Context, elapsed) == 4160);
    assert!(size_of::<Serialized>() == 16 && align_of::<Serialized>() == 8);
    assert!(offset_of!(Serialized, data) == 0 && offset_of!(Serialized, size) == 8);
    assert!(size_of::<Validation>() == 36 && align_of::<Validation>() == 4);
    assert!(offset_of!(Validation, stages) == 0 && offset_of!(Validation, samples) == 20);
    assert!(offset_of!(Validation, arguments) == 24 && offset_of!(Validation, addresses) == 32);
    assert!(size_of::<Inspection>() == 48 && align_of::<Inspection>() == 8);
    assert!(offset_of!(Inspection, vertex) == 0 && offset_of!(Inspection, fragment) == 8);
    assert!(offset_of!(Inspection, fixed) == 16 && offset_of!(Inspection, buffers) == 24);
    assert!(offset_of!(Inspection, first) == 28);
    assert!(offset_of!(Inspection, textures) == 32 && offset_of!(Inspection, samplers) == 40);
    assert!(size_of::<Ops>() == 128 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, begin) == 0 && offset_of!(Ops, apply) == 8);
    assert!(offset_of!(Ops, digest) == 16 && offset_of!(Ops, restore) == 24);
    assert!(offset_of!(Ops, release) == 32 && offset_of!(Ops, sizes) == 40);
    assert!(offset_of!(Ops, serialize) == 48 && offset_of!(Ops, inputs) == 56);
    assert!(offset_of!(Ops, float_input) == 64);
    assert!(offset_of!(Ops, append) == 72 && offset_of!(Ops, report) == 80);
    assert!(offset_of!(Ops, inspect) == 88 && offset_of!(Ops, hash) == 96);
    assert!(offset_of!(Ops, next_texture) == 104 && offset_of!(Ops, publish) == 112);
    assert!(offset_of!(Ops, stage) == 120);
};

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
            // SAFETY: Start the native timer only after packing both tables.
            start: unsafe { (ops.begin)(self.pipeline) },
            elapsed: 0,
        };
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
    /// Follow the stage sequence in templates::Stages::translate and uphold
    /// Source::translate's lifetime and exclusivity contract for every call.
    unsafe fn step(
        &mut self,
        d: &Descriptor,
        ops: &Ops,
        cache: &mut Option<AirCache>,
        step: Step,
    ) -> bool {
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
                Header::restore_pair(&pair, |op| {
                    // SAFETY: Both stage lengths and records have been checked.
                    // The malloc-aligned pair stays live until restoration ends.
                    unsafe { (ops.restore)(self, pair.as_ptr().cast(), op) }
                })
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
                    (ops.apply)(self, step);
                    let inputs = (ops.inputs)(self);
                    let status = render_inputs(
                        inputs.stages.with_samples(inputs.samples),
                        d,
                        self.pipeline,
                        || inputs.arguments != [0, 0] || inputs.addresses.contains(&true),
                        ops.float_input,
                        ops.append,
                    );
                    (ops.report)(self, status)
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
                    (ops.apply)(self, step);
                    let vs = scan(stages.vertex, ops.next_texture, None)
                        .include(stages.textures[0], stages.samplers[0]);
                    let fs = scan(stages.fragment, ops.next_texture, None)
                        .include(stages.textures[1], stages.samplers[1]);
                    let tmu = scan(stages.fragment, ops.next_texture, Some(DRAW_UNITS as u32));
                    (ops.publish)(self, &vs, &fs, &tmu);
                }
                true
            }
            Step::Store => {
                let mut sizes = [0; 2];
                // SAFETY: Both serialized blobs are complete at this point.
                unsafe { (ops.sizes)(self.pipeline, &mut sizes) };
                if let Some(cache) = cache
                    && let Some(header) = Header::store(sizes[0], sizes[1], self.varyings.count())
                {
                    // SAFETY: Mesa transfers the initialized malloc-backed pair
                    // or returns null. V3D copies queued writes before release.
                    unsafe {
                        let pair = (ops.serialize)(self.pipeline, header);
                        if !pair.data.is_null() {
                            cache.write(pair.data.cast(), pair.size);
                            (ops.release)(pair.data);
                        }
                    }
                }
                true
            }
            // SAFETY: Remaining steps manipulate private Mesa objects and the
            // frontend lock in the order required by the translation plan.
            _ => unsafe { (ops.apply)(self, step) },
        }
    }
}
