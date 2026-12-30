//! The translator collects constant addresses before publication. Later
//! compilations read the same fields while specializing private clones.

use super::{
    Entry, Pipeline, Scratch, VariantKey,
    translation::storage::{Storage, Template},
};
use crate::nir_ffi::{self, Kind};
use crate::pass::bindings;
use crate::sampling_nir::Def;
use crate::specialization::{self, Fields, Load};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::{self, NonNull};
use pectin_graphics_v3d::compiler::AirCache;

#[repr(C)]
struct Source {
    context: Scratch,
    fields: *mut Fields,
    count: *mut u32,
    instructions: u32,
    threshold: u32,
    cacheable: bool,
}

#[repr(C)]
pub(super) struct Ops {
    begin: unsafe extern "C" fn(Scratch, Pipeline, Entry) -> Source,
    apply: unsafe extern "C" fn(Scratch, specialization::Step) -> bool,
    next: unsafe extern "C" fn(
        Scratch,
        Option<&mut MaybeUninit<Load>>,
        Option<&mut u32>,
    ) -> Option<NonNull<c_void>>,
    release: unsafe extern "C" fn(Scratch),
    rewrite: unsafe extern "C" fn(Scratch, NonNull<c_void>, u32),
    digest: unsafe extern "C" fn(Scratch) -> AirCache,
    deserialize: unsafe extern "C" fn(Scratch, *const u8, usize),
    stage: unsafe extern "C" fn(Scratch) -> Template,
    open: nir_ffi::Open,
    storage: &'static Storage,
}

const _: () = {
    assert!(size_of::<Source>() == 40 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, context) == 0 && offset_of!(Source, fields) == 8);
    assert!(offset_of!(Source, count) == 16 && offset_of!(Source, instructions) == 24);
    assert!(offset_of!(Source, threshold) == 28 && offset_of!(Source, cacheable) == 32);
    assert!(size_of::<Ops>() == 80 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, begin) == 0 && offset_of!(Ops, apply) == 8);
    assert!(offset_of!(Ops, next) == 16 && offset_of!(Ops, release) == 24);
    assert!(offset_of!(Ops, rewrite) == 32 && offset_of!(Ops, digest) == 40);
    assert!(offset_of!(Ops, deserialize) == 48 && offset_of!(Ops, stage) == 56);
    assert!(offset_of!(Ops, open) == 64 && offset_of!(Ops, storage) == 72);
};

#[repr(C)]
struct Loads<'a> {
    project: unsafe extern "C" fn(Scratch, &mut MaybeUninit<Load>) -> bool,
    config: unsafe extern "C" fn(Scratch, Scratch, &specialization::Constants),
    before: unsafe extern "C" fn(Scratch, Scratch),
    load: unsafe extern "C" fn(Scratch, Scratch, u32) -> Option<Def<'a>>,
    floating: unsafe extern "C" fn(Scratch, f64, u8) -> Option<Def<'a>>,
    integer: unsafe extern "C" fn(Scratch, u32, u8) -> Option<Def<'a>>,
    replace: unsafe extern "C" fn(Scratch, Scratch, *mut Option<Def<'a>>),
}

const _: () = {
    assert!(size_of::<Loads>() == 56 && align_of::<Loads>() == 8);
    assert!(offset_of!(Loads, project) == 0 && offset_of!(Loads, config) == 8);
    assert!(offset_of!(Loads, before) == 16 && offset_of!(Loads, load) == 24);
    assert!(offset_of!(Loads, floating) == 32 && offset_of!(Loads, integer) == 40);
    assert!(offset_of!(Loads, replace) == 48);
};

impl Ops {
    /// # Safety
    /// Borrow a private fragment clone and its immutable key and fields.
    /// Only Config and Values may use this generator and its operation table.
    unsafe fn replace_loads(
        &self,
        context: Scratch,
        key: &VariantKey,
        fields: &Fields,
        count: u32,
        config: bool,
    ) -> bool {
        let kind = if config { Kind::Config } else { Kind::Values };
        // SAFETY: Both kinds supply rp_load_ops and an intrinsic cursor.
        let pass = unsafe { nir_ffi::begin(self.open, context, kind) };
        let b = pass.alu.nir;
        // SAFETY: The projection initializes one complete load on success.
        // Emit only before that load. Its sources stay linked until the
        // final replacement. Each inserted SSA definition belongs to b.
        unsafe {
            let ops = &*pass.context.cast::<Loads<'_>>();
            pass.run(|instr| {
                let mut load = MaybeUninit::uninit();
                if !(ops.project)(instr, &mut load) {
                    return false;
                }
                let load = load.assume_init();
                if config {
                    let Some(constants) = load.config(&key.config, key.config_size) else {
                        return false;
                    };
                    (ops.config)(b, instr, &constants);
                    return true;
                }
                let bits = load.bits;
                let components = usize::from(load.components);
                let Some(values) = load.values(fields, count, &key.values) else {
                    return false;
                };
                (ops.before)(b, instr);
                let mut lanes = [None; 16];
                for (index, &value) in values[..components].iter().enumerate() {
                    let lane = match value {
                        specialization::ANY => (ops.load)(b, instr, index as u32),
                        specialization::ONE_FLOAT => (ops.floating)(b, 1.0, bits),
                        _ => (ops.integer)(b, u32::from(value == specialization::ONE_INT), bits),
                    };
                    lanes[index] = Some(lane.expect("specialized UBO component"));
                }
                (ops.replace)(b, instr, lanes.as_mut_ptr());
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
        let mut load = MaybeUninit::uninit();
        // SAFETY: The private clone stays immutable during enumeration,
        // and the callback writes one complete load on success.
        while unsafe { (self.next)(job, Some(&mut load), None) }.is_some() {
            // SAFETY: The separate initialized fields and count are borrowed
            // only while recording this load, between native callbacks.
            unsafe {
                load.assume_init_read()
                    .record(&mut *source.fields, &mut *source.count);
            }
        }
        // SAFETY: No cursor or load references survive the walk.
        unsafe { (self.release)(source.context) };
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
        let mut index = 0;
        // SAFETY: The first index request installs this private clone.
        // The cursor saves the next instruction before lending each load.
        // Only rewrite that load, then finish the walk so Mesa receives
        // the original metadata update even for an unchanged function.
        while let Some(load) = unsafe { (self.next)(job, None, Some(&mut index)) } {
            let slot = bindings::fragment_ubo(index);
            if slot != index {
                // SAFETY: The current load belongs to this job's builder.
                unsafe { (self.rewrite)(source.context, load, slot) };
            }
        }
    }

    /// # Safety
    /// Retain the immutable key, published pipeline and device while the
    /// synchronous passes mutate the exclusive fragment stage and digest.
    unsafe fn specialize(
        &self,
        context: Scratch,
        key: &VariantKey,
        cacheable: bool,
        fields: &Fields,
        count: u32,
    ) {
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
                    // SAFETY: The allocation covers the entire byte range.
                    unsafe { (self.deserialize)(context, bytes.as_ptr(), bytes.len()) };
                    return true;
                }
                cache = Some(entry);
                return false;
            }
            match step {
                specialization::Step::Pack => {
                    // SAFETY: The private specialized graph and empty blob
                    // belong to this job through the final Finish step.
                    return unsafe { self.storage.pack((self.stage)(context)) };
                }
                specialization::Step::Store => {
                    let entry = cache.as_ref().expect("missing specialized fragment digest");
                    // SAFETY: Only a cache miss followed by successful packing
                    // reaches Store. Reload the shader after queuing the copy.
                    unsafe { self.storage.reload((self.stage)(context), entry) };
                    return false;
                }
                specialization::Step::Finish => {
                    // SAFETY: Both successful and failed packing initialized
                    // the blob. No caller borrows its bytes after Store.
                    unsafe { self.storage.finish_fragment((self.stage)(context)) };
                    return false;
                }
                _ => {}
            }
            // SAFETY: Each pass only mutates this private shader and blob.
            unsafe { (self.apply)(context, step) }
        });
    }
}

/// # Safety
/// The configuration fixture lends a private stage with the same lifetime
/// and initialized key as the compiler's fragment job.
// SAFETY: Unique comparison entry used by rp_fragment_shader in mfcs.c.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_specialize_fragment(
    ops: &Ops,
    context: Scratch,
    key: &VariantKey,
    cacheable: bool,
    fields: &Fields,
    count: u32,
) {
    // SAFETY: The fixture retains the pipeline and job until this returns.
    unsafe { ops.specialize(context, key, cacheable, fields, count) }
}
