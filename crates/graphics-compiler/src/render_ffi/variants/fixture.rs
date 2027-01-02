//! Offline variant requests share the native ops and keep each Mesa job
//! on the calling thread's stack through worker joins. compiler_abi.c
//! verifies the size and alignment of each opaque frame.

use super::{
    CompileJob, Context, Entry, Ops, Pipeline, Request, VariantKey, VariantStorage, lifetime,
};
use core::mem::MaybeUninit;
use core::ptr;

#[cfg(native_config_test)]
mod config;
#[cfg(native_config_test)]
pub(crate) use config::*;

fn ops() -> &'static Ops {
    lifetime::creation().variants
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
    let mut job = MaybeUninit::<CompileJob>::uninit();
    Context {
        jobs: lifetime::creation().lifetime.jobs,
        pipeline,
        error: error.as_mut_ptr().cast(),
        size: error.len(),
    }
    .request(
        ops(),
        Request::Draw,
        key,
        ptr::null_mut(),
        job.as_mut_ptr().cast(),
    )
}
