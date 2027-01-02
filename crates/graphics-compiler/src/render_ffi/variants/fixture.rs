//! Offline variant requests use the production pipeline and worker joins.

use super::{Context, Entry, Pipeline, Request, VariantKey, VariantStorage, lifetime};
use core::ptr;

#[cfg(native_config_test)]
mod config;
#[cfg(native_config_test)]
pub(crate) use config::*;

pub(crate) struct Vertex {
    pub(crate) name: *const core::ffi::c_char,
    pub(crate) attributes: u32,
    pub(crate) targets: u32,
    pub(crate) types: [u8; 2],
    pub(crate) components: [u8; 2],
    pub(crate) write_mask: u8,
    pub(crate) blend: u8,
    pub(crate) read_only: bool,
}

/// # Safety
/// Retain the translated pipeline until the test finishes reading its name.
pub(crate) unsafe fn vertex(pipeline: Pipeline) -> Vertex {
    let p = pipeline.cast::<super::PipelineStorage>();
    // SAFETY: Variant completion publishes these immutable fields. No
    // borrow touches the reference count, runner or live variant chain.
    unsafe {
        Vertex {
            name: (*p).prefix.name.as_ptr(),
            attributes: (*p).nattrs,
            targets: (*p).prefix.fs.info.render_target_mask(),
            types: [(*p).attr_type[0], (*p).attr_type[1]],
            components: [(*p).attr_comps[0], (*p).attr_comps[1]],
            write_mask: (*p).color[0].write_mask,
            blend: (*p).color[0].blend,
            read_only: (*p)
                .prefix
                .fs
                .read_only
                .load(core::sync::atomic::Ordering::SeqCst),
        }
    }
}

/// # Safety
/// Supply a completed variant retained by its pipeline through all input checks.
pub(crate) unsafe fn program(entry: Entry) -> pectin_graphics_v3d::compiler::FragmentProgram {
    // SAFETY: The retained variant owns this initialized program.
    unsafe {
        pectin_graphics_v3d::compiler::FragmentProgram::inspect(VariantStorage::program(entry))
    }
}

/// # Safety
/// Supply a retained, translated pipeline. Keep it alive for any subsequent
/// observations of the returned variant.
pub(crate) unsafe fn variant(pipeline: Pipeline, key: &VariantKey, error: &mut [u8]) -> Entry {
    Context {
        jobs: lifetime::creation().jobs,
        pipeline,
        error: error.as_mut_ptr().cast(),
        size: error.len(),
    }
    .request(Request::Draw, key, ptr::null_mut())
}
