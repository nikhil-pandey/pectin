//! Immediate and deferred translation use the same private AIR context.
//! Mesa owns the shader graphs, packed blobs, cache payloads and diagnostics.
//! See rp_translate and rp_translate_step in graphics/compiler/mfcs.c.

use super::{
    Constants, Descriptor, OwnedKey, fixed_position, release_key, render_inputs, share_key,
};
use crate::render::{
    InputStatus, ShaderInputs,
    templates::{Header, Step},
};
use crate::texture::tmu::{DRAW_UNITS, Usage};
use crate::tmu_ffi::{Walk, scan};
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_air::compiler::{Stage, Varyings};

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
struct Cached {
    pair: *mut c_void,
    header: Header,
    payload: usize,
    vertex: i32,
    fragment: i32,
}

#[repr(C)]
struct Inspection {
    vertex: *mut c_void,
    fragment: *mut c_void,
    fixed: *mut bool,
    buffers: u32,
    first: u8,
}

#[repr(C)]
pub(super) struct Ops {
    begin: unsafe extern "C" fn(Pipeline) -> u64,
    apply: unsafe extern "C" fn(&mut Context, Step) -> bool,
    digest: unsafe extern "C" fn(&Context, &OwnedKey),
    read: unsafe extern "C" fn(Pipeline) -> Cached,
    restore: unsafe extern "C" fn(&mut Context, *const c_void, Step) -> bool,
    release: unsafe extern "C" fn(*mut c_void),
    sizes: unsafe extern "C" fn(Pipeline, &mut [usize; 2]),
    store: unsafe extern "C" fn(Pipeline, Header),
    inputs: unsafe extern "C" fn(&Context) -> ShaderInputs,
    indirect: unsafe extern "C" fn(*const c_void) -> bool,
    float_input: unsafe extern "C" fn(*const c_void, u8) -> bool,
    append: unsafe extern "C" fn(Pipeline, *const Descriptor, u8, u8, u8),
    report: unsafe extern "C" fn(&Context, InputStatus) -> bool,
    inspect: unsafe extern "C" fn(Pipeline) -> Inspection,
    hash: unsafe extern "C" fn(*const Descriptor, *mut u8),
    walk: Walk,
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
    assert!(size_of::<Cached>() == 40 && align_of::<Cached>() == 8);
    assert!(offset_of!(Cached, pair) == 0 && offset_of!(Cached, header) == 8);
    assert!(offset_of!(Cached, payload) == 24 && offset_of!(Cached, vertex) == 32);
    assert!(offset_of!(Cached, fragment) == 36);
    assert!(size_of::<Inspection>() == 32 && align_of::<Inspection>() == 8);
    assert!(offset_of!(Inspection, vertex) == 0 && offset_of!(Inspection, fragment) == 8);
    assert!(offset_of!(Inspection, fixed) == 16 && offset_of!(Inspection, buffers) == 24);
    assert!(offset_of!(Inspection, first) == 28);
    assert!(size_of::<Ops>() == 144 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, begin) == 0 && offset_of!(Ops, apply) == 8);
    assert!(offset_of!(Ops, digest) == 16 && offset_of!(Ops, read) == 24);
    assert!(offset_of!(Ops, restore) == 32 && offset_of!(Ops, release) == 40);
    assert!(offset_of!(Ops, sizes) == 48 && offset_of!(Ops, store) == 56);
    assert!(offset_of!(Ops, inputs) == 64 && offset_of!(Ops, indirect) == 72);
    assert!(offset_of!(Ops, float_input) == 80 && offset_of!(Ops, append) == 88);
    assert!(offset_of!(Ops, report) == 96 && offset_of!(Ops, inspect) == 104);
    assert!(offset_of!(Ops, hash) == 112 && offset_of!(Ops, walk) == 120);
    assert!(offset_of!(Ops, publish) == 128 && offset_of!(Ops, stage) == 136);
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
        d.stages().translate(&d.state, |step| {
            // SAFETY: The context and packed tables stay live until all
            // shader operations and any cache writes have returned.
            unsafe { ctx.step(d, ops, step) }
        })
    }
}

impl Context {
    /// # Safety
    /// Follow the stage sequence in templates::Stages::translate and uphold
    /// Source::translate's lifetime and exclusivity contract for every call.
    unsafe fn step(&mut self, d: &Descriptor, ops: &Ops, step: Step) -> bool {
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
                    (ops.digest)(self, &key);
                    release_key(key);
                }
                true
            }
            Step::Read => {
                // SAFETY: Native cache lookup returns an owned allocation only
                // when the header and both stage records fit in the payload.
                let cached = unsafe { (ops.read)(self.pipeline) };
                if cached.pair.is_null() {
                    return false;
                }
                let hit =
                    cached
                        .header
                        .restore(cached.payload, cached.vertex, cached.fragment, |op| {
                            // SAFETY: Copy, clone and partial reset all use the same
                            // retained native pair. No shader retains its storage.
                            unsafe { (ops.restore)(self, cached.pair, op) }
                        });
                // SAFETY: Release even a rejected pair after its last use.
                unsafe { (ops.release)(cached.pair) };
                hit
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
                    let status = render_inputs(
                        (ops.inputs)(self),
                        d,
                        self.pipeline,
                        ops.indirect,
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
                    let vs = scan(stages.vertex, ops.walk, None);
                    let fs = scan(stages.fragment, ops.walk, None);
                    let tmu = scan(stages.fragment, ops.walk, Some(DRAW_UNITS as u32));
                    (ops.publish)(self, &vs, &fs, &tmu);
                }
                true
            }
            Step::Store => {
                let mut sizes = [0; 2];
                // SAFETY: Both serialized blobs are complete at this point.
                unsafe { (ops.sizes)(self.pipeline, &mut sizes) };
                if let Some(header) = Header::store(sizes[0], sizes[1], self.varyings.count()) {
                    // SAFETY: Native code copies the retained AIR records and
                    // blobs without reading padding as Rust values.
                    unsafe { (ops.store)(self.pipeline, header) };
                }
                true
            }
            // SAFETY: Remaining steps manipulate private Mesa objects and the
            // frontend lock in the order required by the translation plan.
            _ => unsafe { (ops.apply)(self, step) },
        }
    }
}
