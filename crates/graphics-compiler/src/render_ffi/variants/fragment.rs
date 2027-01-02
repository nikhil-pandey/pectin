//! The translator collects constant addresses before publication. Later
//! compilations read the same fields while specializing private clones.

use super::{Entry, Pipeline, Scratch, VariantKey, translation::storage};
use crate::nir_ffi::{self, Kind};
use crate::pass::bindings;
use crate::render_ffi::{NativeStage, PipelinePrefix};
use crate::sampling_nir::{Alu, instruction, lower::Inputs};
use crate::specialization::{self, Fields};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use pectin_graphics_v3d::compiler::{AirCache, deserialize_nir};

// The Mesa cursor remains opaque. The compiler owns this private fragment
// and all its cache state while the published pipeline stays immutable.
#[repr(C)]
struct Fragment {
    cursor: [MaybeUninit<u64>; 18],
    pipeline: *const PipelinePrefix,
    key: *const VariantKey,
    stage: NativeStage,
    digest: [u8; 32],
}

const _: () = {
    assert!(size_of::<Fragment>() == 1032 && align_of::<Fragment>() == 8);
    assert!(offset_of!(Fragment, cursor) == 0 && offset_of!(Fragment, pipeline) == 144);
    assert!(offset_of!(Fragment, key) == 152 && offset_of!(Fragment, stage) == 160);
    assert!(offset_of!(Fragment, digest) == 1000);
};

#[repr(C)]
struct Source {
    context: Scratch,
    fields: *mut Fields,
    count: *mut u32,
    instructions: u32,
    threshold: u32,
    cacheable: bool,
    shader: *mut *mut c_void,
    installed: *mut *mut c_void,
}

#[repr(C)]
pub(super) struct Ops {
    begin: unsafe extern "C" fn(Scratch, Pipeline, Entry) -> Source,
    apply: unsafe extern "C" fn(Scratch, specialization::Step) -> bool,
    digest: unsafe extern "C" fn(Scratch) -> AirCache,
    open: nir_ffi::Open,
}

const _: () = {
    assert!(size_of::<Source>() == 56 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, context) == 0 && offset_of!(Source, fields) == 8);
    assert!(offset_of!(Source, count) == 16 && offset_of!(Source, instructions) == 24);
    assert!(offset_of!(Source, threshold) == 28 && offset_of!(Source, cacheable) == 32);
    assert!(offset_of!(Source, shader) == 40 && offset_of!(Source, installed) == 48);
    assert!(size_of::<Ops>() == 32 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, begin) == 0 && offset_of!(Ops, apply) == 8);
    assert!(offset_of!(Ops, digest) == 16 && offset_of!(Ops, open) == 24);
};

impl Source {
    /// # Safety
    /// The compile job must own a finished private clone. Keep its stage
    /// and output slots alive until every function has been visited.
    unsafe fn install(&self) {
        // SAFETY: Publish into this private job before starting the first
        // function, even for a shader with no buffer loads. The walk saves
        // each successor before inserting a constant ahead of the load.
        unsafe {
            let shader = *self.shader;
            *self.installed = shader;
            for implementation in nir_ffi::functions(shader) {
                let mut builder = nir_ffi::pectin_sample_inline_builder_create(implementation);
                let b = Alu::borrow(&mut builder);
                for instr in nir_ffi::instructions(implementation) {
                    if instruction::tag(instr) != instruction::INTRINSIC {
                        continue;
                    }
                    let input = Inputs::new(instr);
                    // The buffer index must be constant. The byte offset may be dynamic.
                    if let Some(index) = input.ubo_index() {
                        let index = index as u32;
                        let slot = bindings::fragment_ubo(index);
                        if slot != index {
                            input.remap(b, slot);
                        }
                    }
                }
                // The original remap invalidates metadata even for unchanged functions.
                nir_ffi::nir_progress(true, implementation, nir_ffi::pectin_nir_control_flow);
            }
        }
    }
}

impl Ops {
    /// # Safety
    /// Borrow a private fragment clone and its immutable key and fields.
    /// Only Config and Values may use this intrinsic cursor.
    unsafe fn replace_loads(
        &self,
        context: Scratch,
        key: &VariantKey,
        fields: &Fields,
        count: u32,
        config: bool,
    ) -> bool {
        let kind = if config { Kind::Config } else { Kind::Values };
        // SAFETY: Both kinds visit only intrinsics in this private clone.
        let pass = unsafe { nir_ffi::begin(self.open, context, kind) };
        let b = pass.alu;
        // SAFETY: The cursor saves the successor before each edit. Keep
        // the current load linked until every replacement lane is built.
        unsafe {
            pass.run(|instr| {
                let input = Inputs::new(instr);
                let Some(load) = input.constant_load() else {
                    return false;
                };
                let bits = load.bits;
                let components = load.components;
                let replacement = if config {
                    let Some(constants) = load.config(&key.config, key.config_size) else {
                        return false;
                    };
                    b.before(instr);
                    b.constants(constants, components, bits)
                } else {
                    let Some(values) = load.values(fields, count, &key.values) else {
                        return false;
                    };
                    b.before(instr);
                    let mut lanes = [None; 16];
                    let lanes = &mut lanes[..usize::from(components)];
                    for (index, lane) in lanes.iter_mut().enumerate() {
                        *lane = Some(match values[index] {
                            specialization::ANY => b.load_lane(&input, index, bits),
                            specialization::ONE_FLOAT => b.float_lane(bits),
                            value => b.integer_lane(value == specialization::ONE_INT, bits),
                        });
                    }
                    b.vector(lanes)
                };
                instruction::remove(instr, Some(replacement));
                true
            })
        }
    }

    /// # Safety
    /// The translator exclusively owns the unpublished pipeline fields and
    /// count. Keep its private compile storage live through clone disposal.
    pub(super) unsafe fn find_fields(&self, job: Scratch, pipeline: Pipeline) {
        // SAFETY: A null entry initializes only the field walk in the job.
        let source = unsafe { (self.begin)(job, pipeline, ptr::null_mut()) };
        let scan = specialization::find_fields(source.instructions, source.threshold, |step| {
            // SAFETY: Only clone and folding steps run without a key.
            unsafe { (self.apply)(source.context, step) }
        });
        if !scan {
            return;
        }
        // SAFETY: Field discovery owns the folded clone and the disjoint
        // unpublished table. No handles survive disposal of the clone.
        unsafe {
            let shader = *source.shader;
            for implementation in nir_ffi::functions(shader) {
                for instr in nir_ffi::instructions(implementation) {
                    if instruction::tag(instr) == instruction::INTRINSIC
                        && let Some(load) = Inputs::new(instr).constant_load()
                    {
                        load.record(&mut *source.fields, &mut *source.count);
                    }
                }
            }
            nir_ffi::ralloc_free(shader);
        }
    }

    /// # Safety
    /// Keep the pipeline, claimed entry and its immutable key alive. The
    /// caller exclusively owns the initialized compile job through install.
    pub(super) unsafe fn compile(
        &self,
        job: Scratch,
        pipeline: Pipeline,
        entry: Entry,
        key: &VariantKey,
    ) {
        // SAFETY: The non-null entry supplies the key for this private clone.
        let source = unsafe { (self.begin)(job, pipeline, entry) };
        // SAFETY: The published fields and count stay immutable across
        // specialization. Only the private stage and digest are mutable.
        unsafe {
            self.specialize(
                source.context,
                key,
                source.cacheable,
                &*source.fields,
                *source.count,
            )
        };
        // SAFETY: Both cache hits and fresh specializations leave the
        // private clone in the current stage's shader slot.
        unsafe { source.install() };
    }

    /// # Safety
    /// Retain the immutable key, published pipeline and device while the
    /// synchronous passes mutate the exclusive fragment stage and digest.
    pub(super) unsafe fn specialize(
        &self,
        context: Scratch,
        key: &VariantKey,
        cacheable: bool,
        fields: &Fields,
        count: u32,
    ) {
        let fragment = context.cast::<Fragment>();
        // SAFETY: The job owns this private fragment until all cache and
        // transformation operations have completed.
        let stage = unsafe { &raw mut (*fragment).stage };
        let mut cache = None;
        key.specialize_fragment(cacheable, |step| {
            if matches!(
                step,
                specialization::Step::Config | specialization::Step::Values
            ) {
                let config = matches!(step, specialization::Step::Config);
                // SAFETY: Clone supplied a private shader. Folding resumes
                // only after the visitor has finished all replacements.
                return unsafe { self.replace_loads(context, key, fields, count, config) };
            }
            if matches!(step, specialization::Step::Read) {
                // SAFETY: Both digest inputs stay immutable. The job owns
                // the resulting digest through any later cache write.
                let entry = unsafe { (self.digest)(context) };
                // SAFETY: Mesa borrows the cache allocation only during
                // deserialization and takes ownership of the new graph.
                if let Some(bytes) = unsafe { entry.read() } {
                    // SAFETY: The entry contains this build's complete shader
                    // and the pipeline retains its original compiler options.
                    unsafe {
                        let options = (*(*fragment).pipeline).fs.options;
                        (*stage).template = deserialize_nir(options, &bytes);
                    }
                    return true;
                }
                cache = Some(entry);
                return false;
            }
            match step {
                specialization::Step::Pack => {
                    // SAFETY: The private specialized graph and empty blob
                    // belong to this job through the final Finish step.
                    return unsafe { storage::pack(stage) };
                }
                specialization::Step::Store => {
                    let entry = cache.as_ref().expect("missing specialized fragment digest");
                    // SAFETY: Only a cache miss followed by successful packing
                    // reaches Store. Reload the shader after queuing the copy.
                    unsafe { storage::reload(stage, entry) };
                    return false;
                }
                specialization::Step::Finish => {
                    // SAFETY: Both successful and failed packing initialized
                    // the blob. No caller borrows its bytes after Store.
                    unsafe { storage::finish_fragment(stage) };
                    return false;
                }
                _ => {}
            }
            // SAFETY: Each pass only mutates this private shader and blob.
            unsafe { (self.apply)(context, step) }
        });
    }
}
