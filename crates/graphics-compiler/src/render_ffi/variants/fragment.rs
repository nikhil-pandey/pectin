//! The translator collects constant addresses before publication. Later
//! compilations read the same fields while specializing private clones.

use super::{Entry, Pipeline, Scratch, VariantKey};
use crate::compiler::BUFFERS;
use crate::pass::bindings;
use crate::specialization::{self, Fields, Load};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;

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
    next: unsafe extern "C" fn(Scratch, &mut MaybeUninit<Load>) -> bool,
    release: unsafe extern "C" fn(Scratch),
    install: unsafe extern "C" fn(Scratch, &[u32; BUFFERS]),
}

const _: () = {
    assert!(size_of::<Source>() == 40 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, context) == 0 && offset_of!(Source, fields) == 8);
    assert!(offset_of!(Source, count) == 16 && offset_of!(Source, instructions) == 24);
    assert!(offset_of!(Source, threshold) == 28 && offset_of!(Source, cacheable) == 32);
    assert!(size_of::<Ops>() == 40 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, begin) == 0 && offset_of!(Ops, apply) == 8);
    assert!(offset_of!(Ops, next) == 16 && offset_of!(Ops, release) == 24);
    assert!(offset_of!(Ops, install) == 32);
};

impl Ops {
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
        while unsafe { (self.next)(source.context, &mut load) } {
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
        key.specialize_fragment(source.cacheable, |step| {
            // SAFETY: The synchronous passes read the key and published
            // fields and mutate only the private graph and cache digest.
            unsafe { (self.apply)(source.context, step) }
        });
        let remap = core::array::from_fn(|index| bindings::fragment_ubo(index as u32));
        // SAFETY: Installation consumes the clone and copies indices into
        // the graph synchronously, retaining no pointer into the table.
        unsafe { (self.install)(job, &remap) };
    }
}
