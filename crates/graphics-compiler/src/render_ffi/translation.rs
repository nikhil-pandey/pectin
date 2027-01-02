//! Immediate and deferred translation use the same private AIR context.
//! Mesa owns the shader graphs and packed blobs. Rust owns cache entries.
//! See rp_translate and rp_translate_step in graphics/compiler/mfcs.c.

mod stages;
pub(super) mod storage;

use super::pipeline::PipelineStorage;
use super::{Constants, Descriptor, release_key, share_key};
use crate::compiler_ffi::startup;
use crate::render::{InputError, InputStatus, templates::Step};
use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use pectin_graphics_air::compiler::Varyings;
use pectin_graphics_v3d::compiler::{AirCache, Builder, digest};

type Pipeline = *mut c_void;

pub(super) struct Source {
    pub(super) pipeline: Pipeline,
    pub(super) descriptor: *const Descriptor,
    pub(super) error: *mut c_char,
    pub(super) size: usize,
}

struct Context {
    pipeline: Pipeline,
    varyings: Varyings,
    vs_constants: *const Constants,
    fs_constants: *const Constants,
    error: *mut c_char,
    size: usize,
    start: u64,
    elapsed: u64,
}

// Opaque LP64 nir_cursor, passed unchanged between Mesa inlines.
#[repr(C)]
struct Cursor([MaybeUninit<u64>; 2]);

#[repr(C)]
pub(super) struct Ops {
    frontend: *mut c_void,
    entry: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    mark_position: unsafe extern "C" fn(*mut c_void, *mut c_void),
    after_impl: unsafe extern "C" fn(*mut c_void) -> Cursor,
    builder_at: unsafe extern "C" fn(Cursor) -> Builder,
    imm_vec4: unsafe extern "C" fn(&mut Builder, f32, f32, f32, f32) -> *mut c_void,
    store_var: unsafe extern "C" fn(&mut Builder, *mut c_void, *mut c_void, u32),
    is_float: unsafe extern "C" fn(*const c_void) -> bool,
    writes_memory: unsafe extern "C" fn(*const c_void) -> bool,
    pub(super) now: extern "C" fn() -> u64,
    log: unsafe extern "C" fn(*const c_char, ...),
}

const _: () = {
    assert!(size_of::<Varyings>() == 4100 && align_of::<Varyings>() == 4);
    assert!(size_of::<Cursor>() == 16 && align_of::<Cursor>() == 8);
    assert!(size_of::<Ops>() == 88 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, frontend) == 0 && offset_of!(Ops, entry) == 8);
    assert!(offset_of!(Ops, mark_position) == 16 && offset_of!(Ops, after_impl) == 24);
    assert!(offset_of!(Ops, builder_at) == 32 && offset_of!(Ops, imm_vec4) == 40);
    assert!(offset_of!(Ops, store_var) == 48 && offset_of!(Ops, is_float) == 56);
    assert!(offset_of!(Ops, writes_memory) == 64 && offset_of!(Ops, now) == 72);
    assert!(offset_of!(Ops, log) == 80);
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
    /// 16-byte constant rows until return. Lend disjoint writable diagnostic
    /// storage and exclusive access to both unpublished stages. All native
    /// operations are synchronous and must retain no stack pointers.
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
                    // The serializer emits scalar bytes and only the
                    // fully initialized rows selected by the constant masks.
                    let bytes = core::slice::from_raw_parts(key.bytes.cast(), key.len);
                    (*p).digest = digest(&[bytes, d.module(false), d.module(true)]);
                    (*p).cacheable = true;
                    *cache = Some(AirCache::new(startup::state().device, &(*p).digest));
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
                unsafe { self.empty_fragment() }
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
                // SAFETY: The frontend lock covers both stages and their
                // shared varying table. The descriptor remains retained.
                unsafe { self.translate_stage(d, matches!(step, Step::Fragment)) }
            }
            Step::Validate | Step::ValidateVertexOnly => {
                // SAFETY: Both translated graphs remain private and the
                // descriptor retains the selected vertex layouts.
                unsafe { self.validate(d, ops, matches!(step, Step::ValidateVertexOnly)) }
            }
            Step::Inspect => {
                // SAFETY: Only this translator writes the two sets of
                // resource masks before the pipeline is published.
                unsafe { self.inspect(d, ops) };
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
