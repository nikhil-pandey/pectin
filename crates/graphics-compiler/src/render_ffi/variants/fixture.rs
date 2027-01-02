//! Offline variant requests use the production pipeline and worker joins.

use super::{Context, Entry, Pipeline, Request, VariantKey, VariantStorage, lifetime};
use core::ptr;

#[cfg(native_config_test)]
mod config;
#[cfg(native_config_test)]
pub(crate) use config::*;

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
