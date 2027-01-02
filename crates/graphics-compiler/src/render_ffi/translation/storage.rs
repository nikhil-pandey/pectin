//! Keep the Mesa allocation and serialization operations behind the native
//! stage handles. Translated pairs and specialized fragments share packing.

use super::{Context, Pipeline};
use crate::render::templates::{Header, Step};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;
use pectin_graphics_v3d::compiler::AirCache;

// Only Mesa accesses these fields. A temporary blob needs the same size
// and alignment as the two embedded blobs in the private pipeline.
#[repr(C, align(8))]
pub(in crate::render_ffi) struct Blob([MaybeUninit<u8>; 32]);

#[repr(C)]
struct View {
    data: *const u8,
    size: usize,
    failed: bool,
}

#[repr(C)]
pub(crate) struct Template {
    stage: NonNull<c_void>,
    packed: *mut Blob,
}

// rp_disk_pair stores the complete native object representations, including
// internal padding. Only the header and stage words have Rust readers.
#[repr(C, align(8))]
struct Pair {
    header: Header,
    records: [MaybeUninit<u8>; 1408],
}

#[repr(C)]
pub(crate) struct Storage {
    select: unsafe extern "C" fn(Pipeline, bool) -> Template,
    serialize: unsafe extern "C" fn(NonNull<c_void>),
    release: unsafe extern "C" fn(NonNull<c_void>),
    copy_info: unsafe extern "C" fn(Pipeline, &mut Pair),
    restore_info: unsafe extern "C" fn(&mut Context, *const Pair),
    restore_stage: unsafe extern "C" fn(NonNull<c_void>) -> bool,
    reset: unsafe extern "C" fn(&mut Context),
    init: unsafe extern "C" fn(*mut Blob),
    finish: unsafe extern "C" fn(*mut Blob),
    write: unsafe extern "C" fn(*mut Blob, *const u8, usize) -> bool,
    view: unsafe extern "C" fn(*const Blob) -> View,
}

const _: () = {
    assert!(size_of::<Blob>() == 32 && align_of::<Blob>() == 8);
    assert!(size_of::<View>() == 24 && align_of::<View>() == 8);
    assert!(
        offset_of!(View, data) == 0
            && offset_of!(View, size) == 8
            && offset_of!(View, failed) == 16
    );
    assert!(size_of::<Template>() == 16 && align_of::<Template>() == 8);
    assert!(offset_of!(Template, stage) == 0 && offset_of!(Template, packed) == 8);
    assert!(size_of::<Pair>() == 1424 && align_of::<Pair>() == 8);
    assert!(offset_of!(Pair, header) == 0 && offset_of!(Pair, records) == 16);
    assert!(size_of::<Storage>() == 88 && align_of::<Storage>() == 8);
    assert!(offset_of!(Storage, select) == 0 && offset_of!(Storage, serialize) == 8);
    assert!(offset_of!(Storage, release) == 16 && offset_of!(Storage, copy_info) == 24);
    assert!(offset_of!(Storage, restore_info) == 32 && offset_of!(Storage, restore_stage) == 40);
    assert!(offset_of!(Storage, reset) == 48 && offset_of!(Storage, init) == 56);
    assert!(offset_of!(Storage, finish) == 64 && offset_of!(Storage, write) == 72);
    assert!(offset_of!(Storage, view) == 80);
};

impl Storage {
    /// # Safety
    /// The exclusive stage owns a live template and an unused blob slot.
    /// A failed serialization retains the shader for use or destruction.
    pub(crate) unsafe fn pack(&self, template: Template) -> bool {
        // SAFETY: Mesa saves the compiler options, initializes the blob
        // and serializes the graph before returning its allocation status.
        unsafe {
            (self.serialize)(template.stage);
            if (self.view)(template.packed).failed {
                return false;
            }
            (self.release)(template.stage);
        }
        true
    }

    /// # Safety
    /// Supply the private pipeline and a fresh shader as required by pack.
    pub(super) unsafe fn pack_stage(&self, pipeline: Pipeline, fragment: bool) -> bool {
        // SAFETY: The selector returns the requested stage and its own blob.
        unsafe { self.pack((self.select)(pipeline, fragment)) }
    }

    /// # Safety
    /// Supply the successfully packed fragment stage and the original cache
    /// entry. The native job retains its device and digest through the copy.
    pub(crate) unsafe fn reload(&self, template: Template, cache: &AirCache) {
        // SAFETY: A complete blob stays live through the queued write and
        // reload. The caller explicitly finishes it after the reload.
        unsafe {
            let packed = (self.view)(template.packed);
            cache.write(packed.data, packed.size);
            (self.restore_stage)(template.stage);
        }
    }

    /// # Safety
    /// Supply the exclusive fragment stage after its only packing attempt.
    pub(crate) unsafe fn finish_fragment(&self, template: Template) {
        // SAFETY: Serialization initialized the blob even on allocation failure.
        unsafe { (self.finish)(template.packed) }
    }

    /// # Safety
    /// The private context owns two empty stage slots. The cache allocation
    /// is malloc-aligned and stays live until any partial failure is reset.
    pub(super) unsafe fn restore(&self, context: &mut Context, bytes: &[u8]) -> bool {
        Header::restore_pair(bytes, |step, payloads| {
            // SAFETY: The validated slices partition the entire payload.
            // Both stage handles are disjoint and stable through restoration.
            let stages =
                unsafe { [false, true].map(|fragment| (self.select)(context.pipeline, fragment)) };
            let [vertex, fragment] = &stages;
            match step {
                Step::Copy => {
                    // SAFETY: Both blobs start empty. Write both stages even
                    // if the vertex allocation failed, then inspect status.
                    unsafe {
                        for stage in &stages {
                            (self.init)(stage.packed);
                        }
                        for (stage, bytes) in stages.iter().zip(payloads) {
                            (self.write)(stage.packed, bytes.as_ptr(), bytes.len());
                        }
                        !(self.view)(vertex.packed).failed && !(self.view)(fragment.packed).failed
                    }
                }
                Step::Clone => {
                    // SAFETY: Both payloads copied successfully. Restore the
                    // original metadata before attempting both private clones.
                    unsafe {
                        (self.restore_info)(context, bytes.as_ptr().cast());
                        let vs = (self.restore_stage)(vertex.stage);
                        let fs = (self.restore_stage)(fragment.stage);
                        vs && fs
                    }
                }
                Step::Reset => {
                    // SAFETY: Copy initialized both blobs. Drop any cloned
                    // graphs before releasing and then resetting both slots.
                    unsafe {
                        (self.reset)(context);
                        for stage in &stages {
                            (self.finish)(stage.packed);
                        }
                        for stage in &stages {
                            (self.init)(stage.packed);
                        }
                    }
                    true
                }
                _ => unreachable!("invalid template restoration step"),
            }
        })
    }

    /// # Safety
    /// Both pipeline stages have complete, immutable serialized templates
    /// and initialized native info records. Keep the cache key and device
    /// live until the queued write has copied the complete pair.
    pub(super) unsafe fn store(&self, context: &Context, cache: &AirCache) {
        // SAFETY: Neither packed allocation can change before publication.
        let [vs, fs] = unsafe {
            [false, true].map(|fragment| {
                let stage = (self.select)(context.pipeline, fragment);
                (self.view)(stage.packed)
            })
        };
        let Some(header) = Header::store(vs.size, fs.size, context.varyings.count()) else {
            return;
        };
        let mut pair = Pair {
            header,
            records: [MaybeUninit::uninit(); 1408],
        };
        let mut blob = MaybeUninit::<Blob>::uninit();
        let out = blob.as_mut_ptr();
        // SAFETY: The native copies preserve both full records. The header
        // lengths select initialized prefixes of the two immutable blobs.
        // Mesa retains ownership of the temporary allocation on every path.
        unsafe {
            (self.copy_info)(context.pipeline, &mut pair);
            (self.init)(out);
            (self.write)(out, core::ptr::from_ref(&pair).cast(), size_of::<Pair>());
            for (stage, length) in [vs, fs].into_iter().zip(header.lengths()) {
                (self.write)(out, stage.data, length);
            }
            let stored = (self.view)(out);
            if !stored.failed && !stored.data.is_null() {
                cache.write(stored.data, stored.size);
            }
            (self.finish)(out);
        }
    }
}
