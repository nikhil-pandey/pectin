//! Mesa owns the NIR graphs and growable blobs embedded in each stage.
//! Cache records retain the full object representations of both AIR
//! records, including native padding, in vertex then fragment order.

use super::{Context, Pipeline};
use crate::compiler_ffi::startup;
use crate::nir_ffi::ralloc_free;
use crate::render::templates::{Header, Step};
use crate::render_ffi::{NativeStage, PipelinePrefix};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use pectin_graphics_air::compiler::Info;
use pectin_graphics_v3d::compiler::{AirCache, Blob, shader_options};

// SAFETY: The V3D adapter supplies Mesa's static shader compiler options
// for the device that created this cache entry.
unsafe extern "C" {
    fn mf_nir_options(device: *mut c_void) -> *const c_void;
}

#[repr(C)]
struct Pair {
    header: Header,
    vertex: MaybeUninit<Info>,
    fragment: MaybeUninit<Info>,
}

const _: () = {
    assert!(size_of::<Pair>() == 1424 && align_of::<Pair>() == 8);
    assert!(offset_of!(Pair, header) == 0 && offset_of!(Pair, vertex) == 16);
    assert!(offset_of!(Pair, fragment) == 720);
};

/// # Safety
/// Keep the pipeline alive and retain translator ownership of both stages.
/// The read-only flags can be sampled independently during translation.
unsafe fn stages(pipeline: Pipeline) -> [*mut NativeStage; 2] {
    let p = pipeline.cast::<PipelinePrefix>();
    // SAFETY: Take only raw addresses. Never borrow an entire stage.
    unsafe { [&raw mut (*p).vs, &raw mut (*p).fs] }
}

/// # Safety
/// The exclusive translator owns a live template and an unused blob slot.
/// A failed serialization retains the shader for use or destruction.
pub(in crate::render_ffi) unsafe fn pack(stage: *mut NativeStage) -> bool {
    // SAFETY: Save the compiler options before dropping the graph. Mesa
    // initializes the blob even when the subsequent allocation fails.
    unsafe {
        let shader = (*stage).template;
        (*stage).options = shader_options(shader);
        Blob::initialize(&raw mut (*stage).packed);
        (*stage).packed.serialize(shader);
        if (*stage).packed.failed() {
            return false;
        }
        ralloc_free(shader);
        (*stage).template = ptr::null_mut();
    }
    true
}

/// # Safety
/// Supply the private pipeline and a fresh shader as required by pack.
pub(super) unsafe fn pack_stage(pipeline: Pipeline, fragment: bool) -> bool {
    // SAFETY: The selected stage owns its graph and unused blob slot.
    unsafe { pack(stages(pipeline)[fragment as usize]) }
}

/// # Safety
/// The exclusive stage holds a complete serialization for its options
/// and an empty shader slot. The caller owns any returned graph.
unsafe fn clone_stage(stage: *mut NativeStage) -> bool {
    // SAFETY: The immutable serialization survives this complete read.
    unsafe {
        (*stage).template = (*stage).packed.deserialize((*stage).options);
        !(*stage).template.is_null()
    }
}

/// # Safety
/// Supply the successfully packed fragment stage and original cache entry.
/// The native job retains its device and digest through the copy.
pub(in crate::render_ffi) unsafe fn reload(stage: *mut NativeStage, cache: &AirCache) {
    // SAFETY: A complete blob stays live through the queued write and
    // reload. The caller explicitly finishes it after the reload.
    unsafe {
        let (bytes, size) = (*stage).packed.storage();
        cache.write(bytes, size);
        clone_stage(stage);
    }
}

/// # Safety
/// Supply the exclusive fragment stage after its only packing attempt.
pub(in crate::render_ffi) unsafe fn finish_fragment(stage: *mut NativeStage) {
    // SAFETY: Serialization initialized the blob even on allocation failure.
    unsafe { (*stage).packed.finish() }
}

/// # Safety
/// The private context owns two empty stage slots. The cache allocation
/// is malloc-aligned and stays live until any partial failure is reset.
pub(super) unsafe fn restore(context: &mut Context, bytes: &[u8]) -> bool {
    Header::restore_pair(bytes, |step, payloads| {
        // SAFETY: Both stages are disjoint and stable through restoration.
        let stages = unsafe { stages(context.pipeline) };
        let [vertex, fragment] = stages;
        match step {
            Step::Copy => {
                // SAFETY: Initialize both blobs and attempt both writes
                // even when the first allocation fails.
                unsafe {
                    for stage in stages {
                        Blob::initialize(&raw mut (*stage).packed);
                    }
                    for (stage, payload) in stages.into_iter().zip(payloads) {
                        (*stage).packed.append(payload.as_ptr(), payload.len());
                    }
                    !(*vertex).packed.failed() && !(*fragment).packed.failed()
                }
            }
            Step::Clone => {
                // SAFETY: The validated pair starts at the allocation's
                // aligned base. Copy opaque AIR records without interpreting
                // padding, then attempt both private clones in order.
                unsafe {
                    let pair = &*bytes.as_ptr().cast::<Pair>();
                    ptr::copy_nonoverlapping(pair.vertex.as_ptr(), &raw mut (*vertex).info, 1);
                    ptr::copy_nonoverlapping(pair.fragment.as_ptr(), &raw mut (*fragment).info, 1);
                    context.varyings.restore_count(pair.header.varyings);
                    let options = mf_nir_options(startup::state().device);
                    (*fragment).options = options;
                    (*vertex).options = options;
                    let vs = clone_stage(vertex);
                    let fs = clone_stage(fragment);
                    vs && fs
                }
            }
            Step::Reset => {
                // SAFETY: Copy initialized both blobs. Release partial clones
                // and clear their records before retiring either allocation.
                unsafe {
                    for stage in stages {
                        ralloc_free((*stage).template);
                    }
                    for stage in stages {
                        (&raw mut (*stage).info).write_bytes(0, 1);
                        (*stage).template = ptr::null_mut();
                    }
                    context.varyings.restore_count(0);
                    for stage in stages {
                        (*stage).packed.finish();
                    }
                    for stage in stages {
                        Blob::initialize(&raw mut (*stage).packed);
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
pub(super) unsafe fn store(context: &Context, cache: &AirCache) {
    // SAFETY: Neither packed allocation can change before publication.
    let stages = unsafe { stages(context.pipeline) };
    // SAFETY: Both successful packing attempts left live blob storage.
    let [vs, fs] = unsafe { stages.map(|stage| (*stage).packed.storage()) };
    let Some(header) = Header::store(vs.1, fs.1, context.varyings.count()) else {
        return;
    };
    let mut pair = Pair {
        header,
        vertex: MaybeUninit::uninit(),
        fragment: MaybeUninit::uninit(),
    };
    let mut out = Blob::default();
    // SAFETY: The raw copies retain the complete native records, including
    // padding. The header lengths select initialized prefixes of both blobs.
    // Mesa retains ownership of the temporary allocation on every path.
    unsafe {
        ptr::copy_nonoverlapping(&raw const (*stages[0]).info, pair.vertex.as_mut_ptr(), 1);
        ptr::copy_nonoverlapping(&raw const (*stages[1]).info, pair.fragment.as_mut_ptr(), 1);
        Blob::initialize(&mut out);
        out.append(ptr::from_ref(&pair).cast(), size_of::<Pair>());
        for ((bytes, _), length) in [vs, fs].into_iter().zip(header.lengths()) {
            out.append(bytes, length);
        }
        let (bytes, size) = out.storage();
        if !out.failed() && !bytes.is_null() {
            cache.write(bytes, size);
        }
        out.finish();
    }
}
