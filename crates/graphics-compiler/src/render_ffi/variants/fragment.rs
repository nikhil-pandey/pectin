//! The translator collects constant addresses before publication. Later
//! compilations read the same fields while specializing private clones.

use super::{
    CompileJob, Pipeline, PipelineStorage, Scratch, VariantKey, clone_template,
    translation::storage,
};
use crate::compiler_ffi::startup;
use crate::nir_ffi;
use crate::pass::bindings;
use crate::render_ffi::NativeStage;
use crate::sampling_nir::{Alu, instruction, lower::Inputs};
use crate::specialization::{self, Fields};
use core::mem::{MaybeUninit, offset_of};
use pectin_graphics_v3d::compiler::{AirCache, deserialize_nir, digest};

// Only the existing configuration workload forces specialization for
// every fragment size. Production retains the 250 LLVM instruction cutoff.
const LARGE_FUNCTION: u32 = if cfg!(native_config_test) { 0 } else { 250 };

#[repr(C)]
pub(super) struct Ops {
    apply: unsafe extern "C" fn(Scratch, specialization::Step) -> bool,
}

const _: () = {
    assert!(size_of::<Ops>() == 8 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, apply) == 0);
};

impl CompileJob {
    /// # Safety
    /// The compile job must own a finished private clone. Keep its stage
    /// and output slots alive until every function has been visited.
    unsafe fn install(job: *mut Self, shader: Scratch) {
        // SAFETY: Publish into this private job before starting the first
        // function, even for a shader with no buffer loads. The walk saves
        // each successor before inserting a constant ahead of the load.
        unsafe {
            (*job).fs = shader;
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
        shader: Scratch,
        key: &VariantKey,
        fields: &Fields,
        count: u32,
        config: bool,
    ) -> bool {
        // SAFETY: Mesa visits intrinsics on this private clone in order.
        // Keep the load linked through the last replacement lane.
        unsafe {
            nir_ffi::Pass::intrinsics(shader).run(|b, instr| {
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
    /// count. The packed fragment remains live through clone disposal.
    pub(super) unsafe fn find_fields(&self, pipeline: Pipeline) {
        let p = pipeline.cast::<PipelineStorage>();
        // SAFETY: The translator retained the packed stage and AIR metadata.
        let instructions = unsafe { (*p).prefix.fs.info.instructions() };
        let mut shader = core::ptr::null_mut();
        let scan = specialization::find_fields(instructions, LARGE_FUNCTION, |step| {
            // SAFETY: The initial clone precedes all folding passes. Lower
            // returns immediately on the private graph, as in specialization.
            unsafe {
                if matches!(step, specialization::Step::Clone) {
                    shader = clone_template(&raw const (*p).prefix.fs);
                }
                (self.apply)(shader, step)
            }
        });
        if !scan {
            return;
        }
        // SAFETY: Field discovery owns the folded clone and the disjoint
        // unpublished table. No handles survive disposal of the clone.
        unsafe {
            for implementation in nir_ffi::functions(shader) {
                for instr in nir_ffi::instructions(implementation) {
                    if instruction::tag(instr) == instruction::INTRINSIC
                        && let Some(load) = Inputs::new(instr).constant_load()
                    {
                        load.record(&mut (*p).field, &mut (*p).nfields);
                    }
                }
            }
            nir_ffi::ralloc_free(shader);
        }
    }

    /// # Safety
    /// Keep the claimed entry, translated pipeline and key alive and lend
    /// the private compile job exclusively through the last installation.
    pub(super) unsafe fn compile(&self, job: Scratch, pipeline: Pipeline, key: &VariantKey) {
        // SAFETY: The private graph remains owned by this job after install.
        unsafe {
            let shader = self.specialize(pipeline, key);
            CompileJob::install(job.cast(), shader);
        }
    }

    /// # Safety
    /// Retain the published fields and immutable key through every shader
    /// and cache operation. Take ownership of the resulting private graph.
    pub(super) unsafe fn specialize(&self, pipeline: Pipeline, key: &VariantKey) -> Scratch {
        let p = pipeline.cast::<PipelineStorage>();
        // SAFETY: Publication froze the selected fields, count and key state.
        let (fields, count, cacheable) = unsafe { (&(*p).field, (*p).nfields, (*p).cacheable) };
        let mut private = MaybeUninit::<NativeStage>::zeroed();
        let stage = private.as_mut_ptr();
        let mut cache_digest = MaybeUninit::uninit();
        let mut cache = None;
        key.specialize_fragment(cacheable, |step| {
            if matches!(
                step,
                specialization::Step::Config | specialization::Step::Values
            ) {
                let config = matches!(step, specialization::Step::Config);
                // SAFETY: Clone supplied a private shader. Folding resumes
                // only after the visitor has finished all replacements.
                return unsafe {
                    self.replace_loads((*stage).template, key, fields, count, config)
                };
            }
            if matches!(step, specialization::Step::Read) {
                // SAFETY: Both digest inputs stay immutable. The job owns
                // the resulting digest through any later cache write.
                let entry = unsafe {
                    let config = &key.config[..usize::from(key.config_size)];
                    let bytes = digest(&[b"configuration", &(*p).digest, config]);
                    AirCache::new(startup::state().device, cache_digest.write(bytes))
                };
                // SAFETY: Mesa borrows the cache allocation only during
                // deserialization and takes ownership of the new graph.
                if let Some(bytes) = unsafe { entry.read() } {
                    // SAFETY: The entry contains this build's complete shader
                    // and the pipeline retains its original compiler options.
                    unsafe {
                        let options = (*p).prefix.fs.options;
                        (*stage).template = deserialize_nir(options, &bytes);
                    }
                    return true;
                }
                cache = Some(entry);
                return false;
            }
            match step {
                specialization::Step::Clone => {
                    // SAFETY: A cache miss or uncached request needs a fresh
                    // graph. The native pass below lowers its returns.
                    unsafe { (*stage).template = clone_template(&raw const (*p).prefix.fs) };
                }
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
            unsafe { (self.apply)((*stage).template, step) }
        });
        // SAFETY: A cache hit, private clone or reload installed this root.
        unsafe { (*stage).template }
    }
}
